//! Framing for the `hvc3` control channel.
//!
//! Virtio-console is a byte stream, not a message stream. Without framing, two messages sent
//! back to back read as one corrupt message, and that happens exactly when it is hardest to
//! diagnose: when the guest is busy.
//!
//! Format: `[length: u32 LE][kind: u8][payload]`, where `length` covers the kind and the
//! payload. The maximum length is a hard limit, not a suggestion: one large frame must not be
//! able to exhaust host memory.

use std::fmt;

pub mod rpc;
pub mod stats;
pub mod window;

/// The hard limit for one frame, including the kind byte.
pub const MAX_FRAME_BYTES: usize = 1024 * 1024;

/// The payload limit alone.
pub const MAX_PAYLOAD_BYTES: usize = MAX_FRAME_BYTES - 1;

/// Validates a declared frame length and returns the whole frame size in bytes (header included).
///
/// Callers that read a stream use this, so the bounds check lives in one place beside the codec.
pub fn checked_frame_len(declared: u32) -> Result<usize, DecodeError> {
    if declared == 0 {
        return Err(DecodeError::Empty);
    }
    if declared as usize > MAX_FRAME_BYTES {
        return Err(DecodeError::Oversized { declared });
    }
    Ok(4 + declared as usize)
}

/// Frame kind. The values are a contract: never reuse one for a different meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Kind {
    RpcRequest = 1,
    RpcResponse = 2,
    Event = 3,
    Log = 4,
    Heartbeat = 5,
}

/// The kinds with their stable wire names. One table: it is the source for `from_u8` and `name`.
const KINDS: [(Kind, &str); 5] = [
    (Kind::RpcRequest, "rpc-request"),
    (Kind::RpcResponse, "rpc-response"),
    (Kind::Event, "event"),
    (Kind::Log, "log"),
    (Kind::Heartbeat, "heartbeat"),
];

impl Kind {
    pub fn to_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(value: u8) -> Option<Self> {
        KINDS
            .iter()
            .find(|(kind, _)| kind.to_u8() == value)
            .map(|(kind, _)| *kind)
    }

    /// The stable wire name. Every kind is in [`KINDS`], so the fallback is unreachable.
    pub fn name(self) -> &'static str {
        KINDS
            .iter()
            .find(|(kind, _)| *kind == self)
            .map(|(_, name)| *name)
            .unwrap_or("unknown")
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub kind: Kind,
    pub payload: Vec<u8>,
}

impl Frame {
    pub fn new(kind: Kind, payload: impl Into<Vec<u8>>) -> Self {
        Self {
            kind,
            payload: payload.into(),
        }
    }

    pub fn heartbeat() -> Self {
        Self::new(Kind::Heartbeat, Vec::new())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EncodeError {
    PayloadTooLarge(usize),
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EncodeError::PayloadTooLarge(size) => {
                write!(
                    f,
                    "payload {size} bytes exceeds the {MAX_PAYLOAD_BYTES} limit"
                )
            }
        }
    }
}

impl std::error::Error for EncodeError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// The buffer does not hold a whole frame yet. Not an error; wait for the next byte.
    Incomplete,
    /// A declared length over the limit. This is an attack or a bug, not a coincidence.
    Oversized { declared: u32 },
    /// Empty frame: length 0 cannot come from a correct sender.
    Empty,
    /// Unknown kind. Likely an agent version mismatch.
    UnknownKind(u8),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Incomplete => f.write_str("frame is incomplete"),
            DecodeError::Oversized { declared } => {
                write!(f, "length {declared} exceeds the {MAX_FRAME_BYTES} limit")
            }
            DecodeError::Empty => f.write_str("empty frame"),
            DecodeError::UnknownKind(value) => write!(f, "unknown frame kind {value}"),
        }
    }
}

impl std::error::Error for DecodeError {}

pub fn encode(frame: &Frame) -> Result<Vec<u8>, EncodeError> {
    if frame.payload.len() > MAX_PAYLOAD_BYTES {
        return Err(EncodeError::PayloadTooLarge(frame.payload.len()));
    }
    let length = 1 + frame.payload.len();
    let mut out = Vec::with_capacity(4 + length);
    // Safe: `length` is at most 1 MiB, far below u32::MAX.
    out.extend_from_slice(&(length as u32).to_le_bytes());
    out.push(frame.kind.to_u8());
    out.extend_from_slice(&frame.payload);
    Ok(out)
}

/// Parses one frame from the start of `buffer`.
///
/// Returns the frame and the number of bytes it used, so the rest of the buffer can be used
/// for the next frame without copying.
pub fn decode(buffer: &[u8]) -> Result<(Frame, usize), DecodeError> {
    let Some(header) = buffer.get(0..4) else {
        return Err(DecodeError::Incomplete);
    };
    let declared = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let total = checked_frame_len(declared)?;
    if buffer.len() < total {
        return Err(DecodeError::Incomplete);
    }

    let kind = Kind::from_u8(buffer[4]).ok_or(DecodeError::UnknownKind(buffer[4]))?;
    let payload = buffer[5..total].to_vec();
    Ok((Frame { kind, payload }, total))
}
