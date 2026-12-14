//! Cuttlefish sensors host responder over Windows named pipes.
//!
//! crosvm exposes `hvc18` (control) and `hvc19` (data) as named-pipe servers, and the Android
//! guest sub-HAL (`android.hardware.sensors@2.1-impl.cuttlefish`) aborts unless the control
//! channel answers `list-sensors`. This responder connects as a client to both pipes, answers
//! `list-sensors` with a zero mask (`command = 2`, response flag set, payload `0\n`), and drains
//! every other frame so `system_server` finishes boot without needing a Python runtime.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use tokio::sync::watch;
use tokio::task::JoinHandle;

pub const HEADER_LEN: usize = 8;
pub const REPLY_COMMAND: u32 = 2;
pub const MAX_PAYLOAD: usize = 64 * 1024;
/// The old `sensors_host_win.py` window. It is a backstop only: crosvm creates the pipes when it
/// starts, and the supervisor's own connect timeout covers the `hvc3`/`hvc4` channels.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(120);

const CONNECT_RETRY_INTERVAL: Duration = Duration::from_millis(200);
const RESPONSE_FLAG: u32 = 0x8000_0000;
const COMMAND_MASK: u32 = 0x7FFF_FFFF;
const ERROR_PIPE_BUSY: i32 = 231;

#[derive(Debug)]
pub struct SensorsHandle {
    cancel: Option<watch::Sender<bool>>,
    task: Option<JoinHandle<()>>,
}

impl SensorsHandle {
    pub fn spawn(control_path: PathBuf, data_path: PathBuf) -> Self {
        Self::spawn_with_timeout(control_path, data_path, CONNECT_TIMEOUT)
    }

    pub fn spawn_with_timeout(
        control_path: PathBuf,
        data_path: PathBuf,
        connect_timeout: Duration,
    ) -> Self {
        let (cancel, rx) = watch::channel(false);
        let task = tokio::spawn(run_responder(control_path, data_path, connect_timeout, rx));
        Self {
            cancel: Some(cancel),
            task: Some(task),
        }
    }

    pub fn is_finished(&self) -> bool {
        self.task.as_ref().is_none_or(JoinHandle::is_finished)
    }

    pub async fn stop(mut self) {
        if let Some(cancel) = self.cancel.take() {
            let _ = cancel.send(true);
        }
        if let Some(task) = self.task.take() {
            if let Err(error) = task.await {
                eprintln!("sensors: responder task ended abnormally: {error}");
            }
        }
    }
}

impl Drop for SensorsHandle {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            let _ = cancel.send(true);
        }
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

async fn run_responder(
    control_path: PathBuf,
    data_path: PathBuf,
    connect_timeout: Duration,
    cancel: watch::Receiver<bool>,
) {
    let deadline = tokio::time::Instant::now() + connect_timeout;
    let (local_stop_tx, local_stop_rx) = watch::channel(false);

    let mut control_cancel = cancel.clone();
    let control_fut = async move {
        if let Some(control) =
            open_channel(&control_path, deadline, &mut control_cancel, None).await
        {
            serve_control(control, control_cancel).await;
        }
        let _ = local_stop_tx.send(true);
    };

    let mut data_cancel = cancel;
    let mut data_local_stop = local_stop_rx.clone();
    let data_fut = async move {
        if let Some(data) = open_channel(
            &data_path,
            deadline,
            &mut data_cancel,
            Some(&mut data_local_stop),
        )
        .await
        {
            drain_data(data, data_cancel, local_stop_rx).await;
        }
    };

    tokio::join!(control_fut, data_fut);
}

async fn open_channel(
    path: &Path,
    deadline: tokio::time::Instant,
    cancel: &mut watch::Receiver<bool>,
    local_stop: Option<&mut watch::Receiver<bool>>,
) -> Option<NamedPipeClient> {
    match connect_pipe(path, deadline, cancel, local_stop).await {
        Some(Ok(client)) => Some(client),
        Some(Err(error)) => {
            eprintln!("sensors: cannot open {}: {error}", path.display());
            None
        }
        None => None,
    }
}

fn is_retryable_pipe_error(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::WouldBlock | io::ErrorKind::PermissionDenied
    ) || error.raw_os_error() == Some(ERROR_PIPE_BUSY)
}

async fn connect_pipe(
    path: &Path,
    deadline: tokio::time::Instant,
    cancel: &mut watch::Receiver<bool>,
    mut local_stop: Option<&mut watch::Receiver<bool>>,
) -> Option<io::Result<NamedPipeClient>> {
    loop {
        if *cancel.borrow() || local_stop.as_deref().is_some_and(|stop| *stop.borrow()) {
            return None;
        }
        match ClientOptions::new().open(path) {
            Ok(client) => return Some(Ok(client)),
            Err(error) if is_retryable_pipe_error(&error) => {
                let now = tokio::time::Instant::now();
                if now >= deadline {
                    return Some(Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!("timed out waiting for sensors pipe {}", path.display()),
                    )));
                }
                let wait = CONNECT_RETRY_INTERVAL.min(deadline.saturating_duration_since(now));
                match local_stop.as_deref_mut() {
                    Some(stop) => {
                        tokio::select! {
                            biased;
                            _ = cancel.changed() => return None,
                            _ = stop.changed() => return None,
                            _ = tokio::time::sleep(wait) => {}
                        }
                    }
                    None => {
                        tokio::select! {
                            biased;
                            _ = cancel.changed() => return None,
                            _ = tokio::time::sleep(wait) => {}
                        }
                    }
                }
            }
            Err(error) => return Some(Err(error)),
        }
    }
}

async fn serve_control(mut control: NamedPipeClient, mut cancel: watch::Receiver<bool>) {
    loop {
        if *cancel.borrow() {
            break;
        }
        let frame = tokio::select! {
            biased;
            _ = cancel.changed() => break,
            res = read_frame(&mut control) => match res {
                Ok(Some(frame)) => frame,
                Ok(None) => break,
                Err(error) => {
                    if !matches!(
                        error.kind(),
                        io::ErrorKind::BrokenPipe | io::ErrorKind::UnexpectedEof
                    ) {
                        eprintln!("sensors: control read failed: {error}");
                    }
                    break;
                }
            },
        };
        if is_list_sensors(&frame.payload) {
            // Write the reply to completion: cancelling a `write_all` mid-frame would leave a
            // truncated frame on the pipe, and the loop checks `cancel` before the next read.
            if let Err(error) = write_frame(&mut control, REPLY_COMMAND, true, b"0\n").await {
                if error.kind() != io::ErrorKind::BrokenPipe {
                    eprintln!("sensors: control write failed: {error}");
                }
                break;
            }
        }
    }
}

async fn drain_data(
    mut data: NamedPipeClient,
    mut cancel: watch::Receiver<bool>,
    mut local_stop: watch::Receiver<bool>,
) {
    loop {
        if *cancel.borrow() || *local_stop.borrow() {
            break;
        }
        tokio::select! {
            biased;
            _ = cancel.changed() => break,
            _ = local_stop.changed() => break,
            res = read_frame(&mut data) => match res {
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(error) => {
                    if !matches!(
                        error.kind(),
                        io::ErrorKind::BrokenPipe | io::ErrorKind::UnexpectedEof
                    ) {
                        eprintln!("sensors: data read failed: {error}");
                    }
                    break;
                }
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SensorFrame {
    pub command: u32,
    pub is_response: bool,
    pub payload: Vec<u8>,
}

pub fn decode_header(header: [u8; HEADER_LEN]) -> io::Result<(u32, bool, usize)> {
    let word0 = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if size > MAX_PAYLOAD {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("sensors frame payload {size} exceeds {MAX_PAYLOAD}"),
        ));
    }
    Ok((word0 & COMMAND_MASK, (word0 & RESPONSE_FLAG) != 0, size))
}

pub fn encode_frame(command: u32, is_response: bool, payload: &[u8]) -> io::Result<Vec<u8>> {
    if payload.len() > MAX_PAYLOAD {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "sensors frame payload {} exceeds {MAX_PAYLOAD}",
                payload.len()
            ),
        ));
    }
    let word0 = (command & COMMAND_MASK) | if is_response { RESPONSE_FLAG } else { 0 };
    let size = payload.len() as u32;
    let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
    out.extend_from_slice(&word0.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

pub fn is_list_sensors(payload: &[u8]) -> bool {
    let mut end = payload.len();
    while end > 0 && matches!(payload[end - 1], b'\0' | b'\n') {
        end -= 1;
    }
    &payload[..end] == b"list-sensors"
}

pub async fn read_frame<R: AsyncRead + Unpin>(reader: &mut R) -> io::Result<Option<SensorFrame>> {
    let mut header = [0u8; HEADER_LEN];
    let mut read = 0;
    while read < HEADER_LEN {
        let n = reader.read(&mut header[read..]).await?;
        if n == 0 {
            if read == 0 {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated sensors frame header",
            ));
        }
        read += n;
    }

    let (command, is_response, size) = decode_header(header)?;
    let mut payload = vec![0u8; size];
    if size > 0 {
        reader.read_exact(&mut payload).await?;
    }
    Ok(Some(SensorFrame {
        command,
        is_response,
        payload,
    }))
}

pub async fn write_frame<W: AsyncWrite + Unpin>(
    writer: &mut W,
    command: u32,
    is_response: bool,
    payload: &[u8],
) -> io::Result<()> {
    let bytes = encode_frame(command, is_response, payload)?;
    writer.write_all(&bytes).await?;
    writer.flush().await
}

#[cfg(test)]
mod tests {
    use std::pin::Pin;
    use std::task::{Context, Poll};

    use super::*;

    struct ChunkedReader<'a> {
        data: &'a [u8],
        chunk_size: usize,
    }

    impl AsyncRead for ChunkedReader<'_> {
        fn poll_read(
            mut self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            if self.data.is_empty() {
                return Poll::Ready(Ok(()));
            }
            let take = self.chunk_size.min(self.data.len()).min(buf.remaining());
            buf.put_slice(&self.data[..take]);
            self.data = &self.data[take..];
            Poll::Ready(Ok(()))
        }
    }

    #[test]
    fn encodes_list_sensors_reply_with_response_bit() {
        let bytes = encode_frame(REPLY_COMMAND, true, b"0\n").unwrap();
        assert_eq!(
            bytes,
            [0x02, 0x00, 0x00, 0x80, 0x02, 0x00, 0x00, 0x00, b'0', b'\n']
        );
    }

    #[test]
    fn decodes_command_response_flag_and_rejects_oversized_payload() {
        let mut header = [0u8; HEADER_LEN];
        header[..4].copy_from_slice(&(0x8000_0007u32).to_le_bytes());
        header[4..].copy_from_slice(&(42u32).to_le_bytes());
        assert_eq!(decode_header(header).unwrap(), (7, true, 42));

        let mut too_big = [0u8; HEADER_LEN];
        too_big[..4].copy_from_slice(&1u32.to_le_bytes());
        too_big[4..].copy_from_slice(&((MAX_PAYLOAD as u32) + 1).to_le_bytes());
        assert_eq!(
            decode_header(too_big).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn matches_list_sensors_with_trailing_nul_or_newline() {
        assert!(is_list_sensors(b"list-sensors"));
        assert!(is_list_sensors(b"list-sensors\0"));
        assert!(is_list_sensors(b"list-sensors\n"));
        assert!(is_list_sensors(b"list-sensors\0\n"));
        assert!(is_list_sensors(b"list-sensors\n\0"));
        assert!(!is_list_sensors(b"list-sensors "));
        assert!(!is_list_sensors(b"time:123\0"));
    }

    #[tokio::test]
    async fn reads_fragmented_frames_and_clean_eof() {
        let mut raw = encode_frame(1, false, b"list-sensors\0").unwrap();
        raw.extend_from_slice(&encode_frame(5, true, b"").unwrap());

        let mut reader = ChunkedReader {
            data: &raw,
            chunk_size: 3,
        };
        assert_eq!(
            read_frame(&mut reader).await.unwrap(),
            Some(SensorFrame {
                command: 1,
                is_response: false,
                payload: b"list-sensors\0".to_vec(),
            })
        );
        assert_eq!(
            read_frame(&mut reader).await.unwrap(),
            Some(SensorFrame {
                command: 5,
                is_response: true,
                payload: Vec::new(),
            })
        );
        assert_eq!(read_frame(&mut reader).await.unwrap(), None);
    }

    #[tokio::test]
    async fn truncated_header_is_unexpected_eof() {
        let mut reader = ChunkedReader {
            data: &[1, 2, 3],
            chunk_size: 2,
        };
        let err = read_frame(&mut reader).await.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
    }
}
