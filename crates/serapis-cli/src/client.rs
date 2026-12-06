//! The CLI's end of the supervisor control socket.
//!
//! The caller sends one `RpcRequest` frame and reads one `RpcResponse` frame. The supervisor
//! forwards the frame to the Guest Agent on `hvc3`, so this module never talks to the guest.

use std::path::Path;

use serapis_agent_protocol::rpc::{Request, Response};

/// The supervisor bounds one forwarded call at 35 s (`run.rs` `CONTROL_DEADLINE`); the client
/// waits a little past that so the supervisor's own error arrives first.
#[cfg(unix)]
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
    #[error("the control socket is not available on this platform in M1")]
    Unsupported,
}

/// Send one request to the supervisor and return its response.
#[cfg(unix)]
pub fn call(path: &Path, request: &Request) -> Result<Response, ClientError> {
    use std::io::Write;
    use std::os::unix::net::UnixStream;

    use serapis_agent_protocol::rpc::{decode_response, encode_request};

    let mut stream = UnixStream::connect(path).map_err(|source| ClientError::Connect {
        path: path.display().to_string(),
        source,
    })?;

    // `control-api.md` forbids a call without a deadline; the supervisor also bounds the call.
    let deadline = Some(SUPERVISOR_CALL_DEADLINE);
    stream.set_read_timeout(deadline)?;
    stream.set_write_timeout(deadline)?;

    let bytes =
        encode_request(request).map_err(|error| ClientError::Protocol(error.to_string()))?;
    stream.write_all(&bytes)?;
    stream.flush()?;

    let frame = read_frame_bytes(&mut stream)?;
    decode_response(&frame).map_err(|error| ClientError::Protocol(error.to_string()))
}

#[cfg(not(unix))]
pub fn call(_path: &Path, _request: &Request) -> Result<Response, ClientError> {
    Err(ClientError::Unsupported)
}

/// Read one length-prefixed frame. The prefix is a little-endian `u32` covering kind and payload.
#[cfg(unix)]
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
