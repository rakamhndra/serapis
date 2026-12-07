//! The CLI's end of the supervisor control socket.
//!
//! The caller sends one `RpcRequest` frame and reads one `RpcResponse` frame. The supervisor
//! forwards the frame to the Guest Agent on `hvc3`, so this module never talks to the guest.
//!
//! On Unix the control socket is a filesystem socket. On Windows it is a loopback TCP listener
//! whose port and session token the supervisor records in `control.json`
//! ([ADR-0014](../../../docs/adr/0014-windows-transport.md)); the client sends the token before
//! its first frame.

use std::path::Path;

use serapis_agent_protocol::rpc::{Request, Response, decode_response, encode_request};
use serapis_agent_protocol::{Frame, Kind, encode};

/// The supervisor bounds one forwarded call at 35 s (`run.rs` `CONTROL_DEADLINE`); the client
/// waits a little past that so the supervisor's own error arrives first.
const SUPERVISOR_CALL_DEADLINE: std::time::Duration = std::time::Duration::from_secs(40);

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("cannot reach the supervisor at {path}: {source}")]
    Connect {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("control channel I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid response: {0}")]
    Protocol(String),
    #[error("the control endpoint at {path} is not readable: {detail}")]
    Endpoint { path: String, detail: String },
    #[error("the control socket is not available on this platform")]
    Unsupported,
}

/// Send one request to the supervisor and return its response.
pub fn call(path: &Path, request: &Request) -> Result<Response, ClientError> {
    let bytes =
        encode_request(request).map_err(|error| ClientError::Protocol(error.to_string()))?;
    let frame = exchange(path, &bytes)?;
    decode_response(&frame).map_err(|error| ClientError::Protocol(error.to_string()))
}

/// Send a request whose method is not in the guest [`serapis_agent_protocol::rpc::Method`] set,
/// such as the supervisor-level `session.stop` (design W3 section 7).
pub fn call_named(
    path: &Path,
    id: u64,
    method: &str,
    params: &str,
    deadline_ms: u64,
) -> Result<Response, ClientError> {
    let json = serde_json::json!({
        "id": id,
        "method": method,
        "params": params,
        "deadline_ms": deadline_ms,
    });
    let payload =
        serde_json::to_vec(&json).map_err(|error| ClientError::Protocol(error.to_string()))?;
    let bytes = encode(&Frame::new(Kind::RpcRequest, payload))
        .map_err(|error| ClientError::Protocol(error.to_string()))?;
    let frame = exchange(path, &bytes)?;
    decode_response(&frame).map_err(|error| ClientError::Protocol(error.to_string()))
}

// ---------------------------------------------------------------- transport

#[cfg(unix)]
fn exchange(path: &Path, bytes: &[u8]) -> Result<Vec<u8>, ClientError> {
    use std::io::Write;
    use std::os::unix::net::UnixStream;

    let mut stream = UnixStream::connect(path).map_err(|source| ClientError::Connect {
        path: path.display().to_string(),
        source,
    })?;
    let deadline = Some(SUPERVISOR_CALL_DEADLINE);
    stream.set_read_timeout(deadline)?;
    stream.set_write_timeout(deadline)?;
    stream.write_all(bytes)?;
    stream.flush()?;
    read_frame_bytes(&mut stream)
}

#[cfg(windows)]
fn exchange(path: &Path, bytes: &[u8]) -> Result<Vec<u8>, ClientError> {
    use std::io::Write;
    use std::net::TcpStream;

    use serapis_core::control::ControlEndpoint;

    let endpoint = ControlEndpoint::read(path).map_err(|error| ClientError::Endpoint {
        path: path.display().to_string(),
        detail: error.to_string(),
    })?;
    let address = format!("{}:{}", endpoint.host, endpoint.port);
    let mut stream = TcpStream::connect(&address).map_err(|source| ClientError::Connect {
        path: address.clone(),
        source,
    })?;
    let deadline = Some(SUPERVISOR_CALL_DEADLINE);
    stream.set_read_timeout(deadline)?;
    stream.set_write_timeout(deadline)?;
    // The token must arrive before the first frame ([ADR-0014]).
    stream.write_all(&endpoint.token.to_le_bytes())?;
    stream.write_all(bytes)?;
    stream.flush()?;
    read_frame_bytes(&mut stream)
}

/// Read one length-prefixed frame. The prefix is a little-endian `u32` covering kind and payload.
fn read_frame_bytes<R: std::io::Read>(reader: &mut R) -> Result<Vec<u8>, ClientError> {
    use serapis_agent_protocol::checked_frame_len;

    let mut header = [0u8; 4];
    reader.read_exact(&mut header)?;
    let declared = u32::from_le_bytes(header);
    let total =
        checked_frame_len(declared).map_err(|error| ClientError::Protocol(error.to_string()))?;
    let mut frame = vec![0u8; total];
    frame[..4].copy_from_slice(&header);
    reader.read_exact(&mut frame[4..])?;
    Ok(frame)
}
