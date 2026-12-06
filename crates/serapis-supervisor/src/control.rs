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
