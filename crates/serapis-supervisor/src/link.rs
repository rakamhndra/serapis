//! Reading and writing one frame at a time over an async byte stream.
//!
//! The byte form is the `serapis-agent-protocol` frame; this module only adds the async I/O
//! and turns a short read into an error instead of a partial frame.

use serapis_agent_protocol::{DecodeError, EncodeError, Frame, checked_frame_len, decode, encode};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    #[error("the stream failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid frame: {0}")]
    Decode(#[from] DecodeError),
    #[error("the stream closed")]
    Closed,
    #[error(transparent)]
    Encode(#[from] EncodeError),
}

pub async fn read_frame<S>(link: &mut S) -> Result<Frame, LinkError>
where
    S: AsyncRead + Unpin,
{
    let mut header = [0u8; 4];
    link.read_exact(&mut header).await?;
    let declared = u32::from_le_bytes(header);
    let total = checked_frame_len(declared)?;

    let mut buffer = vec![0u8; total];
    buffer[..4].copy_from_slice(&header);
    link.read_exact(&mut buffer[4..]).await?;
    let (frame, _) = decode(&buffer)?;
    Ok(frame)
}

/// Read one frame, keeping partial progress in `buffer` across calls.
///
/// [`read_frame`] discards a half-read frame when its future is dropped: `read_exact` consumes
/// bytes before it completes, so a caller that cancels it mid-frame (for example under
/// `tokio::time::timeout`) loses them and the next read misinterprets payload bytes as a length
/// header. This variant appends every byte it has read into `buffer` before awaiting again, so a
/// retry resumes exactly where the last attempt stopped. On success the frame is removed from
/// `buffer`; the buffer is left empty because only the bytes of this frame are ever read.
pub async fn read_frame_into<S>(link: &mut S, buffer: &mut Vec<u8>) -> Result<Frame, LinkError>
where
    S: AsyncRead + Unpin,
{
    fill_buffer(link, buffer, 4).await?;
    let declared = u32::from_le_bytes([buffer[0], buffer[1], buffer[2], buffer[3]]);
    let total = checked_frame_len(declared)?;
    fill_buffer(link, buffer, total).await?;
    let (frame, _) = decode(&buffer[..total])?;
    buffer.drain(..total);
    Ok(frame)
}

/// Read until `buffer` holds at least `n` bytes, reading only what is still missing, so no byte
/// past `n` is consumed and a cancellation keeps whatever was read.
async fn fill_buffer<S>(link: &mut S, buffer: &mut Vec<u8>, n: usize) -> Result<(), LinkError>
where
    S: AsyncRead + Unpin,
{
    while buffer.len() < n {
        let mut chunk = [0u8; 1024];
        let want = (n - buffer.len()).min(chunk.len());
        let read = link.read(&mut chunk[..want]).await?;
        if read == 0 {
            return Err(LinkError::Closed);
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
    Ok(())
}

pub async fn write_frame<S>(link: &mut S, frame: &Frame) -> Result<(), LinkError>
where
    S: AsyncWrite + Unpin,
{
    let bytes = encode(frame)?;
    link.write_all(&bytes).await?;
    link.flush().await?;
    Ok(())
}
