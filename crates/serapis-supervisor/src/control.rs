//! Proxies one RPC call from a local client to the Guest Agent over `hvc3`.
//!
//! The supervisor is a transparent hop: it reads one `Kind::RpcRequest` frame from the client,
//! forwards it unchanged on the guest channel, reads one `Kind::RpcResponse` frame back, and
//! writes it to the client. It does not parse `params` or `result`, so a new method does not
//! change this module.
//!
//! The local client is the CLI or the Shell; the guest channel is the two-way `hvc3` stream the
//! supervisor already owns after the handshake.

use serapis_agent_protocol::{Frame, Kind};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::link::{LinkError, read_frame, write_frame};

#[derive(Debug, thiserror::Error)]
pub enum ControlError {
    #[error(transparent)]
    Link(#[from] LinkError),
    #[error("the client sent a {0:?} frame, expected an RPC request")]
    NotRequest(Kind),
    #[error("the guest sent a {0:?} frame, expected an RPC response")]
    NotResponse(Kind),
}

/// Read one request frame from the client. This touches only the client stream, so it is safe to
/// time out: dropping the future loses at most this client's partial frame.
pub async fn read_request<C>(client: &mut C) -> Result<Frame, ControlError>
where
    C: AsyncRead + Unpin,
{
    let request = read_frame(client).await?;
    if request.kind != Kind::RpcRequest {
        return Err(ControlError::NotRequest(request.kind));
    }
    Ok(request)
}

/// Send the request on `guest` and read the response.
///
/// This touches the shared `hvc3` stream, so the caller must not cancel it once it has started: a
/// half-written frame leaves the stream desynchronised. A timeout here is a fatal condition.
pub async fn guest_roundtrip<G>(guest: &mut G, request: &Frame) -> Result<Frame, ControlError>
where
    G: AsyncRead + AsyncWrite + Unpin,
{
    write_frame(guest, request).await?;
    let response = read_frame(guest).await?;
    if response.kind != Kind::RpcResponse {
        return Err(ControlError::NotResponse(response.kind));
    }
    Ok(response)
}

/// Write a response back to the local client.
///
/// This does not touch the guest stream, so a slow or hostile client can be dropped without
/// hurting `hvc3`.
pub async fn write_response<C>(client: &mut C, response: &Frame) -> Result<(), ControlError>
where
    C: AsyncRead + AsyncWrite + Unpin,
{
    write_frame(client, response).await?;
    Ok(())
}

/// The reserved supervisor-level method that stops the session.
///
/// It is a supervisor-level method, not a guest one, so it is never forwarded on `hvc3`. A
/// dotted name cannot collide with a guest method: [`serapis_agent_protocol::rpc::Method`] uses
/// `snake_case` names.
pub const STOP_METHOD: &str = "session.stop";

/// The request id when the frame asks the supervisor to stop, otherwise `None`.
///
/// The supervisor reads only the `method` field here, so a frame with an unknown method (which
/// the guest would reject) is handled locally instead of forwarded.
pub fn supervisor_stop_id(request: &Frame) -> Option<u64> {
    let value: serde_json::Value = serde_json::from_slice(&request.payload).ok()?;
    if value.get("method")?.as_str()? != STOP_METHOD {
        return None;
    }
    value.get("id")?.as_u64()
}

/// The frame that answers a supervisor-level stop.
pub fn stop_response(id: u64) -> Frame {
    let response = serapis_agent_protocol::rpc::Response {
        id,
        ok: true,
        error: None,
        result: Some("\"stopping\"".to_owned()),
    };
    let json = serde_json::to_vec(&response).expect("a Response always serializes");
    Frame::new(Kind::RpcResponse, json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serapis_agent_protocol::rpc::{Method, Request};

    fn raw_request(method: &str, id: u64) -> Frame {
        let json = serde_json::json!({
            "id": id,
            "method": method,
            "params": "{}",
            "deadline_ms": 5_000,
        });
        Frame::new(Kind::RpcRequest, serde_json::to_vec(&json).unwrap())
    }

    #[test]
    fn the_reserved_stop_method_is_detected_with_its_id() {
        assert_eq!(supervisor_stop_id(&raw_request(STOP_METHOD, 9)), Some(9));
    }

    #[test]
    fn a_guest_request_is_not_a_supervisor_method() {
        let request = Request {
            id: 3,
            method: Method::GetStatus,
            params: "{}".to_owned(),
            deadline_ms: 5_000,
        };
        let frame = Frame::new(Kind::RpcRequest, serde_json::to_vec(&request).unwrap());
        assert_eq!(supervisor_stop_id(&frame), None);
    }

    #[test]
    fn a_non_json_payload_is_not_a_supervisor_method() {
        assert_eq!(
            supervisor_stop_id(&Frame::new(Kind::RpcRequest, b"not json".to_vec())),
            None
        );
    }

    #[test]
    fn the_stop_response_is_ok_and_carries_the_id() {
        let frame = stop_response(11);
        assert_eq!(frame.kind, Kind::RpcResponse);
        let response: serapis_agent_protocol::rpc::Response =
            serde_json::from_slice(&frame.payload).unwrap();
        assert_eq!(response.id, 11);
        assert!(response.ok);
    }
}
