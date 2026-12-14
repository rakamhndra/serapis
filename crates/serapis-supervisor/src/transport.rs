//! The host transport seam: the OS-specific pieces, behind one small interface.
//!
//! The Unix and Windows transports differ in the socket type and in the start order
//! ([ADR-0014](../../../docs/adr/0014-windows-transport.md)):
//!
//! - Unix binds the `hvc3`/`hvc4` listeners and the control socket, then spawns crosvm, which
//!   connects as a client.
//! - Windows spawns crosvm first, which creates the `hvc3`/`hvc4` named-pipe servers, then
//!   connects as a client. The control socket is a loopback TCP listener, and the supervisor
//!   records the port and the session token for the CLI ([`serapis_core::control`]).
//!
//! [`prepare`] runs before crosvm is spawned and [`connect`] after, so both orders fit. The
//! run loop in `run.rs` never sees the difference.

use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Child;

use serapis_hypervisor::{
    ConsoleKind, ConsolePort, HVC_EVENT, HVC_KERNEL_LOG, HVC_LOGCAT, HVC_RPC,
};
use tokio::sync::mpsc;

#[cfg(unix)]
pub type RpcStream = tokio::net::UnixStream;
#[cfg(unix)]
pub type EventsStream = tokio::net::UnixStream;
#[cfg(unix)]
pub type ClientStream = tokio::net::UnixStream;

#[cfg(windows)]
pub type RpcStream = tokio::net::windows::named_pipe::NamedPipeClient;
#[cfg(windows)]
pub type EventsStream = tokio::net::windows::named_pipe::NamedPipeClient;
#[cfg(windows)]
pub type ClientStream = tokio::net::TcpStream;

/// How long crosvm has to reach the RPC and event channels before the run is abandoned.
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// Everything the transport needs from the caller. The console list is derived here, so the
/// caller does not build OS-specific paths.
#[derive(Debug, Clone)]
pub struct TransportOpts {
    pub root: PathBuf,
    /// The named-pipe prefix on Windows; ignored on Unix.
    pub session: String,
    pub sensors: bool,
    /// Unix only: path to `tools/m0/sensors_host.py`; ignored on Windows.
    pub sensors_host: PathBuf,
    pub token: u64,
    /// Unix only: a two-way FIFO for the kernel console (the M0/M1 test affordance).
    pub console_input: Option<PathBuf>,
    /// Unix only: a two-way FIFO on one more port.
    pub transfer_port: Option<u8>,
    pub transfer_input: Option<PathBuf>,
}

/// The host streams and the resources that must outlive the run.
#[derive(Debug)]
pub struct Wired {
    pub rpc: RpcStream,
    pub events: EventsStream,
    pub clients: mpsc::Receiver<ClientStream>,
    pub keepalive: Keepalive,
}

/// Keeps the sensors responder and any Unix helper child or FIFO writers alive for the run, and
/// tears them down when dropped or shut down, whichever way `serve` returns.
#[derive(Debug, Default)]
pub struct Keepalive {
    #[cfg(unix)]
    child: Option<Child>,
    #[cfg(unix)]
    #[allow(dead_code)]
    files: Vec<std::fs::File>,
    #[cfg(windows)]
    sensors: Option<crate::sensors::SensorsHandle>,
}

impl Keepalive {
    /// Stop the sensors responder and any Unix helper child cleanly, waiting for the Windows
    /// sensors task to exit before returning.
    pub async fn shutdown(mut self) {
        #[cfg(unix)]
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        #[cfg(windows)]
        if let Some(sensors) = self.sensors.take() {
            sensors.stop().await;
        }
    }
}

impl Drop for Keepalive {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    #[error("transport I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("crosvm did not connect to hvc3 and hvc4 within 15 s")]
    Timeout,
    #[error("{0}")]
    Config(String),
    #[error(transparent)]
    Endpoint(#[from] serapis_core::control::EndpointError),
}

impl TransportOpts {
    /// Reject a transfer port that collides with a channel already wired on the console list.
    ///
    /// The check lives here, not in a platform module, so it is exercised on every platform even
    /// though only the Unix transport applies `--transfer-port`. Transferring onto the kernel
    /// console (0), logcat (2), RPC (3) or event (4) channel would silently overwrite it, and onto
    /// the sensors channels (18/19) when sensors are on.
    pub fn check_transfer_port(&self) -> Result<(), TransportError> {
        let Some(port) = self.transfer_port else {
            return Ok(());
        };
        if self.transfer_input.is_none() {
            return Ok(());
        }
        if matches!(port, HVC_KERNEL_LOG | HVC_LOGCAT | HVC_RPC | HVC_EVENT) {
            return Err(TransportError::Config(format!(
                "--transfer-port {port} is reserved for the console/logcat/RPC/event channels"
            )));
        }
        if self.sensors && matches!(port, 18 | 19) {
            return Err(TransportError::Config(format!(
                "--transfer-port {port} is reserved for the sensors channels"
            )));
        }
        Ok(())
    }
}

#[cfg(unix)]
mod platform {
    use super::*;
    use serapis_hypervisor::{HVC_EVENT, HVC_KERNEL_LOG, HVC_LOGCAT, HVC_RPC};
    use tokio::net::UnixListener;

    /// The bound resources between [`prepare`] and [`connect`].
    #[derive(Debug)]
    pub struct Prepared {
        pub consoles: Vec<ConsolePort>,
        rpc_listener: UnixListener,
        events_listener: UnixListener,
        clients: mpsc::Receiver<ClientStream>,
        keepalive: Keepalive,
    }

    fn rpc_path(root: &Path) -> PathBuf {
        root.join("hvc3.sock")
    }

    fn events_path(root: &Path) -> PathBuf {
        root.join("hvc4.sock")
    }

    fn control_path(root: &Path) -> PathBuf {
        root.join("control.sock")
    }

    fn sensor_paths(root: &Path) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        (
            root.join("sensors_control.out"),
            root.join("sensors_control.in"),
            root.join("sensors_data.out"),
            root.join("sensors_data.in"),
        )
    }

    pub async fn prepare(opts: &TransportOpts) -> Result<Prepared, TransportError> {
        let rpc = rpc_path(&opts.root);
        let events = events_path(&opts.root);
        let control = control_path(&opts.root);
        for path in [&rpc, &events, &control] {
            let _ = std::fs::remove_file(path);
        }

        let mut keepalive = Keepalive::default();
        if opts.sensors {
            let (control_out, control_in, data_out, data_in) = sensor_paths(&opts.root);
            for fifo in [&control_out, &control_in, &data_out, &data_in] {
                make_fifo(fifo)?;
            }
            let child = std::process::Command::new("python3")
                .arg(&opts.sensors_host)
                .arg(&control_out)
                .arg(&control_in)
                .arg(&data_out)
                .arg(&data_in)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()?;
            keepalive.child = Some(child);
        }

        let mut consoles = base_consoles(opts, &rpc, &events);
        if opts.sensors {
            let (control_out, control_in, data_out, data_in) = sensor_paths(&opts.root);
            consoles[18] = ConsolePort {
                hvc: 18,
                path: control_out,
                kind: ConsoleKind::FileTwoWay { input: control_in },
                console: false,
            };
            consoles[19] = ConsolePort {
                hvc: 19,
                path: data_out,
                kind: ConsoleKind::FileTwoWay { input: data_in },
                console: false,
            };
        }

        // A FIFO read-open blocks until a writer exists, and crosvm opens the input for
        // reading, so the writer is held open for the run.
        if let Some(input) = &opts.console_input {
            make_fifo(input)?;
            consoles[0] = ConsolePort {
                hvc: 0,
                path: opts.root.join("hvc0.log"),
                kind: ConsoleKind::FileTwoWay {
                    input: input.clone(),
                },
                console: true,
            };
            keepalive.files.push(open_fifo(input)?);
        }

        opts.check_transfer_port()?;
        if let (Some(port), Some(input)) = (opts.transfer_port, &opts.transfer_input) {
            let slot = consoles.get_mut(port as usize).ok_or_else(|| {
                TransportError::Config(format!("--transfer-port {port} is out of range (0-19)"))
            })?;
            make_fifo(input)?;
            *slot = ConsolePort {
                hvc: port,
                path: opts.root.join(format!("hvc{port}.log")),
                kind: ConsoleKind::FileTwoWay {
                    input: input.clone(),
                },
                console: false,
            };
            keepalive.files.push(open_fifo(input)?);
        }

        let rpc_listener = UnixListener::bind(&rpc)?;
        let events_listener = UnixListener::bind(&events)?;
        let control_listener = UnixListener::bind(&control)?;
        println!("control socket {}", control.display());
        let clients = accept_clients_unix(control_listener);

        Ok(Prepared {
            consoles,
            rpc_listener,
            events_listener,
            clients,
            keepalive,
        })
    }

    pub async fn connect(prepared: Prepared) -> Result<Wired, TransportError> {
        let Prepared {
            rpc_listener,
            events_listener,
            clients,
            keepalive,
            ..
        } = prepared;
        let accepted = async {
            let (rpc, _) = rpc_listener.accept().await?;
            let (events, _) = events_listener.accept().await?;
            Ok::<_, std::io::Error>((rpc, events))
        };
        match tokio::time::timeout(CONNECT_TIMEOUT, accepted).await {
            Ok(result) => {
                let (rpc, events) = result?;
                Ok(Wired {
                    rpc,
                    events,
                    clients,
                    keepalive,
                })
            }
            Err(_) => Err(TransportError::Timeout),
        }
    }

    fn base_consoles(opts: &TransportOpts, rpc: &Path, events: &Path) -> Vec<ConsolePort> {
        (0..20u8)
            .map(|hvc| match hvc {
                HVC_KERNEL_LOG => ConsolePort {
                    hvc,
                    path: opts.root.join("hvc0.log"),
                    kind: ConsoleKind::File,
                    console: true,
                },
                HVC_LOGCAT => ConsolePort {
                    hvc,
                    path: opts.root.join("hvc2.log"),
                    kind: ConsoleKind::File,
                    console: false,
                },
                HVC_RPC => ConsolePort {
                    hvc,
                    path: rpc.to_path_buf(),
                    kind: ConsoleKind::UnixStreamTwoWay,
                    console: false,
                },
                HVC_EVENT => ConsolePort {
                    hvc,
                    path: events.to_path_buf(),
                    kind: ConsoleKind::UnixStream,
                    console: false,
                },
                _ => ConsolePort {
                    hvc,
                    path: PathBuf::new(),
                    kind: ConsoleKind::Sink,
                    console: false,
                },
            })
            .collect()
    }

    /// Best-effort removal of the socket files a run created.
    pub fn cleanup(opts: &TransportOpts) {
        for path in [
            rpc_path(&opts.root),
            events_path(&opts.root),
            control_path(&opts.root),
        ] {
            let _ = std::fs::remove_file(path);
        }
    }

    fn accept_clients_unix(listener: UnixListener) -> mpsc::Receiver<ClientStream> {
        let (tx, rx) = mpsc::channel(4);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                if tx.send(stream).await.is_err() {
                    break;
                }
            }
        });
        rx
    }

    fn open_fifo(path: &Path) -> std::io::Result<std::fs::File> {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
    }

    fn make_fifo(path: &Path) -> std::io::Result<()> {
        let _ = std::fs::remove_file(path);
        let status = std::process::Command::new("mkfifo").arg(path).status()?;
        if !status.success() {
            return Err(std::io::Error::other(format!(
                "mkfifo failed for {}",
                path.display()
            )));
        }
        Ok(())
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use serapis_core::control::{CONTROL_ENDPOINT_FILE, ControlEndpoint};
    use serapis_hypervisor::{HVC_EVENT, HVC_KERNEL_LOG, HVC_LOGCAT, HVC_RPC};
    use tokio::net::windows::named_pipe::ClientOptions;
    use tokio::net::{TcpListener, TcpStream};

    /// The bound resources between [`prepare`] and [`connect`].
    #[derive(Debug)]
    pub struct Prepared {
        pub consoles: Vec<ConsolePort>,
        rpc_pipe: PathBuf,
        events_pipe: PathBuf,
        clients: mpsc::Receiver<ClientStream>,
        keepalive: Keepalive,
    }

    fn rpc_pipe(session: &str) -> PathBuf {
        PathBuf::from(format!(r"\\.\pipe\{session}-hvc3"))
    }

    fn events_pipe(session: &str) -> PathBuf {
        PathBuf::from(format!(r"\\.\pipe\{session}-hvc4"))
    }

    /// crosvm's sensors HAL opens `hvc18` (control) and `hvc19` (data); the built-in Windows
    /// sensors responder (`crate::sensors`) connects to these two named pipes.
    const SENSOR_CONTROL: &str = r"\\.\pipe\serapis-sensors-control";
    const SENSOR_DATA: &str = r"\\.\pipe\serapis-sensors-data";

    pub async fn prepare(opts: &TransportOpts) -> Result<Prepared, TransportError> {
        let control_path = opts.root.join(CONTROL_ENDPOINT_FILE);
        let _ = std::fs::remove_file(&control_path);

        let mut keepalive = Keepalive::default();
        if opts.sensors {
            // crosvm creates the named-pipe servers when it starts, so the responder task opens
            // them with a retry loop in the background; `connect` checks it is still alive.
            keepalive.sensors = Some(crate::sensors::SensorsHandle::spawn(
                PathBuf::from(SENSOR_CONTROL),
                PathBuf::from(SENSOR_DATA),
            ));
        }

        let consoles = base_consoles(opts);

        // The control socket is a loopback TCP listener; the port is OS-assigned, so record it
        // with the token for the CLI to read.
        let control_listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = control_listener.local_addr()?;
        ControlEndpoint::loopback(addr.port(), opts.token).write(&control_path)?;
        println!("control endpoint {}", control_path.display());
        let clients = accept_clients_windows(control_listener, opts.token);

        Ok(Prepared {
            consoles,
            rpc_pipe: rpc_pipe(&opts.session),
            events_pipe: events_pipe(&opts.session),
            clients,
            keepalive,
        })
    }

    pub async fn connect(prepared: Prepared) -> Result<Wired, TransportError> {
        let Prepared {
            rpc_pipe,
            events_pipe,
            clients,
            keepalive,
            ..
        } = prepared;
        let connected = async {
            let rpc = connect_pipe(&rpc_pipe).await?;
            let events = connect_pipe(&events_pipe).await?;
            Ok::<_, std::io::Error>((rpc, events))
        };
        match tokio::time::timeout(CONNECT_TIMEOUT, connected).await {
            Ok(result) => {
                let (rpc, events) = result?;
                Ok(Wired {
                    rpc,
                    events,
                    clients,
                    keepalive,
                })
            }
            Err(_) => {
                // A dead responder explains a connect that never finished; a successful or
                // failed connect keeps its own outcome.
                if keepalive
                    .sensors
                    .as_ref()
                    .is_some_and(crate::sensors::SensorsHandle::is_finished)
                {
                    return Err(TransportError::Config(
                        "the Windows sensors responder stopped before the guest connected"
                            .to_owned(),
                    ));
                }
                Err(TransportError::Timeout)
            }
        }
    }

    /// Open a named pipe crosvm created, retrying while it is not there yet.
    async fn connect_pipe(
        path: &Path,
    ) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeClient> {
        use std::io::ErrorKind;
        loop {
            match ClientOptions::new().open(path) {
                Ok(client) => return Ok(client),
                // The server may not have created the pipe yet.
                Err(error)
                    if matches!(
                        error.kind(),
                        ErrorKind::NotFound | ErrorKind::WouldBlock | ErrorKind::PermissionDenied
                    ) =>
                {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                Err(error) => return Err(error),
            }
        }
    }

    pub(super) fn base_consoles(opts: &TransportOpts) -> Vec<ConsolePort> {
        let rpc = rpc_pipe(&opts.session);
        let events = events_pipe(&opts.session);
        (0..20u8)
            .map(|hvc| match hvc {
                HVC_KERNEL_LOG => ConsolePort {
                    hvc,
                    path: opts.root.join("hvc0.log"),
                    kind: ConsoleKind::File,
                    console: true,
                },
                HVC_LOGCAT => ConsolePort {
                    hvc,
                    path: opts.root.join("hvc2.log"),
                    kind: ConsoleKind::File,
                    console: false,
                },
                HVC_RPC => ConsolePort {
                    hvc,
                    path: rpc.clone(),
                    kind: ConsoleKind::NamedPipe,
                    console: false,
                },
                HVC_EVENT => ConsolePort {
                    hvc,
                    path: events.clone(),
                    kind: ConsoleKind::NamedPipe,
                    console: false,
                },
                18 if opts.sensors => ConsolePort {
                    hvc,
                    path: PathBuf::from(SENSOR_CONTROL),
                    kind: ConsoleKind::NamedPipe,
                    console: false,
                },
                19 if opts.sensors => ConsolePort {
                    hvc,
                    path: PathBuf::from(SENSOR_DATA),
                    kind: ConsoleKind::NamedPipe,
                    console: false,
                },
                _ => ConsolePort {
                    hvc,
                    path: PathBuf::new(),
                    kind: ConsoleKind::Sink,
                    console: false,
                },
            })
            .collect()
    }

    /// Best-effort removal of the endpoint file a run created.
    pub fn cleanup(opts: &TransportOpts) {
        let _ = std::fs::remove_file(opts.root.join(CONTROL_ENDPOINT_FILE));
    }

    fn accept_clients_windows(listener: TcpListener, token: u64) -> mpsc::Receiver<ClientStream> {
        let (tx, rx) = mpsc::channel(4);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                match authenticate(stream, token).await {
                    Ok(stream) => {
                        if tx.send(stream).await.is_err() {
                            break;
                        }
                    }
                    Err(error) => eprintln!("control client rejected: {error}"),
                }
            }
        });
        rx
    }

    /// Read and check the token that a client must send before its first frame
    /// ([ADR-0014](../../../docs/adr/0014-windows-transport.md)). A mismatch, or no token in
    /// time, drops the connection.
    async fn authenticate(mut stream: TcpStream, token: u64) -> std::io::Result<TcpStream> {
        use std::time::Duration;
        use tokio::io::AsyncReadExt;

        let mut bytes = [0u8; 8];
        match tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut bytes)).await {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => return Err(error),
            Err(_) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "no token before the deadline",
                ));
            }
        }
        if u64::from_le_bytes(bytes) != token {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "the session token did not match",
            ));
        }
        Ok(stream)
    }
}

pub use platform::{Prepared, cleanup, connect, prepare};

#[cfg(test)]
mod tests {
    use super::*;
    use serapis_hypervisor::{HVC_EVENT, HVC_KERNEL_LOG, HVC_LOGCAT, HVC_RPC};

    fn opts(transfer: Option<u8>, sensors: bool) -> TransportOpts {
        TransportOpts {
            root: PathBuf::from("/tmp/run"),
            session: "serapis".to_owned(),
            sensors,
            sensors_host: PathBuf::from("/tmp/sensors.py"),
            token: 1,
            console_input: None,
            transfer_port: transfer,
            transfer_input: transfer.map(|_| PathBuf::from("/tmp/in.fifo")),
        }
    }

    #[test]
    fn a_transfer_on_the_kernel_console_port_is_rejected() {
        // Port 0 is `HVC_KERNEL_LOG`; the guard used to miss it and let a transfer overwrite the
        // `--console-input` FIFO wired on that slot.
        assert!(matches!(
            opts(Some(HVC_KERNEL_LOG), false).check_transfer_port(),
            Err(TransportError::Config(_))
        ));
    }

    #[test]
    fn a_transfer_on_a_wired_channel_is_rejected() {
        for port in [HVC_LOGCAT, HVC_RPC, HVC_EVENT] {
            assert!(matches!(
                opts(Some(port), false).check_transfer_port(),
                Err(TransportError::Config(_))
            ));
        }
    }

    #[test]
    fn a_sensors_port_is_reserved_only_when_sensors_are_on() {
        assert!(opts(Some(18), true).check_transfer_port().is_err());
        assert!(opts(Some(18), false).check_transfer_port().is_ok());
    }

    #[test]
    fn a_free_transfer_port_is_allowed() {
        assert!(opts(Some(5), false).check_transfer_port().is_ok());
    }

    #[test]
    fn a_transfer_port_without_an_input_is_ignored() {
        let mut options = opts(Some(HVC_KERNEL_LOG), false);
        options.transfer_input = None;
        assert!(options.check_transfer_port().is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn windows_sensors_wire_hvc18_and_hvc19_named_pipes() {
        let with_sensors = platform::base_consoles(&opts(None, true));
        assert_eq!(with_sensors[18].kind, ConsoleKind::NamedPipe);
        assert_eq!(
            with_sensors[18].path,
            PathBuf::from(r"\\.\pipe\serapis-sensors-control")
        );
        assert_eq!(with_sensors[19].kind, ConsoleKind::NamedPipe);
        assert_eq!(
            with_sensors[19].path,
            PathBuf::from(r"\\.\pipe\serapis-sensors-data")
        );

        let without_sensors = platform::base_consoles(&opts(None, false));
        assert_eq!(without_sensors[18].kind, ConsoleKind::Sink);
        assert_eq!(without_sensors[19].kind, ConsoleKind::Sink);
    }
}
