//! The supervisor binary: spawn crosvm, connect the transport, run the loop.
//!
//! The host transport is OS-specific ([`serapis_supervisor::transport`]): Unix binds the
//! `hvc3`/`hvc4` sockets before crosvm starts, Windows connects the named pipes after it does.
//! This file is platform-agnostic; it builds the [`LaunchSpec`], spawns crosvm, and runs the
//! loop.
//!
//! The guest agent that answers the handshake is Task 7. Until it exists, a real run ends with
//! `BootTimeout`, which still proves the process and the transport are wired.

use std::path::PathBuf;
use std::process::ExitCode;

use serapis_core::session::SessionRecord;
use serapis_core::state::State;
use serapis_hypervisor::{AudioMode, Backend, GpuMode, LaunchSpec, NetMode};
use serapis_supervisor::process;
use serapis_supervisor::run::{Outcome, RunConfig, run_with_states};
use serapis_supervisor::token;
use serapis_supervisor::transport::{self, TransportOpts};
use serapis_vmm_control::{ControlError, VmmControl};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// The binary never receives an idle or wake request yet, so the guest control is unused.
struct NoopControl;

impl VmmControl for NoopControl {
    fn pause(&self) -> Result<(), ControlError> {
        Ok(())
    }

    fn resume(&self) -> Result<(), ControlError> {
        Ok(())
    }

    fn inflate(&self, _bytes: u64) -> Result<(), ControlError> {
        Ok(())
    }
}

struct Args {
    crosvm: PathBuf,
    root: PathBuf,
    kernel: PathBuf,
    initrd: PathBuf,
    blocks: Vec<PathBuf>,
    vsock_cid: Option<u32>,
    no_usb: bool,
    no_smt: bool,
    memory_mb: u32,
    profile: String,
    session: String,
    token: Option<u64>,
    handshake_timeout: u64,
    handshake_attempts: u32,
    boot_timeout: u64,
    gpu_argument: Option<String>,
    display_inputs: u32,
    x_display: Option<String>,
    disable_sandbox: bool,
    sensors: bool,
    sensors_host: PathBuf,
    console_input: Option<PathBuf>,
    transfer_port: Option<u8>,
    transfer_input: Option<PathBuf>,
    shared_dir: Option<PathBuf>,
    audio: Option<AudioMode>,
    print_argv: bool,
}

impl Args {
    fn parse() -> Result<Self, String> {
        let mut crosvm = None;
        let mut root = None;
        let mut kernel = None;
        let mut initrd = None;
        let mut blocks: Vec<PathBuf> = Vec::new();
        let mut vsock_cid = None;
        let mut no_usb = false;
        let mut no_smt = false;
        let mut memory_mb = 2048;
        let mut profile = "phone".to_owned();
        let mut session = "serapis".to_owned();
        let mut token = None;
        let mut handshake_timeout: u64 = 2;
        let mut handshake_attempts: u32 = 3;
        let mut boot_timeout: u64 = 90;
        let mut gpu_argument = None;
        let mut display_inputs = u32::from(cfg!(windows));
        let mut x_display = None;
        let mut disable_sandbox = false;
        let mut sensors = false;
        let mut sensors_host = PathBuf::from("tools/m0/sensors_host.py");
        let mut console_input = None;
        let mut transfer_port: Option<u8> = None;
        let mut transfer_input = None;
        let mut shared_dir = None;
        let mut audio = None;
        let mut print_argv = false;

        let mut args = std::env::args().skip(1);
        while let Some(flag) = args.next() {
            let mut value = || args.next().ok_or_else(|| format!("{flag} needs a value"));
            match flag.as_str() {
                "--crosvm" => crosvm = Some(PathBuf::from(value()?)),
                "--root" => root = Some(PathBuf::from(value()?)),
                "--kernel" => kernel = Some(PathBuf::from(value()?)),
                "--initrd" => initrd = Some(PathBuf::from(value()?)),
                "--block" => blocks.push(PathBuf::from(value()?)),
                "--vsock-cid" => {
                    vsock_cid = Some(
                        value()?
                            .parse()
                            .map_err(|_| "--vsock-cid needs a number".to_owned())?,
                    );
                }
                "--no-usb" => no_usb = true,
                "--no-smt" => no_smt = true,
                "--handshake-timeout" => {
                    handshake_timeout = value()?
                        .parse()
                        .map_err(|_| "--handshake-timeout needs seconds".to_owned())?;
                }
                "--handshake-attempts" => {
                    handshake_attempts = value()?
                        .parse()
                        .map_err(|_| "--handshake-attempts needs a number".to_owned())?;
                }
                "--boot-timeout" => {
                    boot_timeout = value()?
                        .parse()
                        .map_err(|_| "--boot-timeout needs seconds".to_owned())?;
                }
                "--gpu-argument" => gpu_argument = Some(value()?),
                "--display-inputs" => {
                    display_inputs = value()?
                        .parse()
                        .map_err(|_| "--display-inputs needs a number".to_owned())?;
                }
                "--x-display" => x_display = Some(value()?),
                "--disable-sandbox" => disable_sandbox = true,
                "--sensors" => sensors = true,
                "--sensors-host" => sensors_host = PathBuf::from(value()?),
                "--console-input" => console_input = Some(PathBuf::from(value()?)),
                "--transfer-port" => {
                    transfer_port = Some(
                        value()?
                            .parse()
                            .map_err(|_| "--transfer-port needs a number".to_owned())?,
                    );
                }
                "--transfer-input" => transfer_input = Some(PathBuf::from(value()?)),
                "--shared-dir" => shared_dir = Some(PathBuf::from(value()?)),
                "--audio" => {
                    audio = match value()?.as_str() {
                        "none" => None,
                        "null" => Some(AudioMode::Null),
                        "default" => Some(AudioMode::Default),
                        other => return Err(format!("unknown --audio value: {other}")),
                    }
                }
                "--print-argv" => print_argv = true,
                "--mem" => {
                    memory_mb = value()?
                        .parse()
                        .map_err(|_| "--mem needs a number".to_owned())?;
                }
                "--profile" => profile = value()?,
                "--session" => session = value()?,
                "--token" => {
                    token = Some(
                        value()?
                            .parse()
                            .map_err(|_| "--token needs a number".to_owned())?,
                    );
                }
                other => return Err(format!("unknown option: {other}")),
            }
        }

        Ok(Self {
            crosvm: crosvm.ok_or("--crosvm is required")?,
            root: root.ok_or("--root is required")?,
            kernel: kernel.ok_or("--kernel is required")?,
            initrd: initrd.ok_or("--initrd is required")?,
            blocks: if blocks.is_empty() {
                return Err("at least one --block is required".to_owned());
            } else {
                blocks
            },
            vsock_cid,
            no_usb,
            no_smt,
            memory_mb,
            profile,
            session,
            token,
            handshake_timeout,
            handshake_attempts,
            boot_timeout,
            gpu_argument,
            display_inputs,
            x_display,
            disable_sandbox,
            sensors,
            sensors_host,
            console_input,
            transfer_port,
            transfer_input,
            shared_dir,
            audio,
            print_argv,
        })
    }
}

/// How many times the supervisor re-spawns the guest before it gives up and reports `failed`.
const MAX_RESTARTS: u32 = 3;

#[tokio::main]
async fn main() -> ExitCode {
    match serve().await {
        Ok(Outcome::Shutdown) => ExitCode::SUCCESS,
        Ok(Outcome::Restart) => {
            eprintln!("serapis-supervisor: watchdog requested a restart; run the supervisor again");
            ExitCode::from(1)
        }
        Err(error) => {
            eprintln!("serapis-supervisor: {error}");
            ExitCode::from(1)
        }
    }
}

async fn serve() -> Result<Outcome, Box<dyn std::error::Error>> {
    let args = Args::parse().map_err(std::io::Error::other)?;
    std::fs::create_dir_all(&args.root)?;

    let token = match args.token {
        Some(token) => token,
        None => token::mint()?,
    };

    // The state file lets the CLI and the shell report the VM lifecycle without the guest agent.
    // An unbounded channel, not a `watch`: every transition must be written, and a `watch` would
    // coalesce a fast restart into no visible change.
    let (state_tx, state_rx) = unbounded_channel();
    let _ = state_tx.send(State::Cold);
    let writer = tokio::spawn(write_states(
        state_rx,
        args.root.join("state.json"),
        std::process::id(),
    ));

    // spawn -> run, restarting on a watchdog restart or a link death (design W3 section 5), up to
    // `MAX_RESTARTS` times so a persistent failure ends as `failed` instead of a loop.
    let mut restarts = 0u32;
    let outcome: Result<Outcome, Box<dyn std::error::Error>> = loop {
        let result = run_once(&args, token, &state_tx).await;
        match result {
            Ok(Outcome::Shutdown) => break Ok(Outcome::Shutdown),
            Ok(Outcome::Restart) => {
                if restarts >= MAX_RESTARTS {
                    // The restart budget is spent. `run_with_states` already emitted
                    // `restarting`, so leave the state file in a terminal `failed` rather than a
                    // live-looking `restarting` while the process exits.
                    let _ = state_tx.send(State::Failed);
                    break Ok(Outcome::Restart);
                }
            }
            Err(error) => {
                if restarts >= MAX_RESTARTS {
                    let _ = state_tx.send(State::Failed);
                    break Err(error);
                }
            }
        }
        restarts += 1;
        let _ = state_tx.send(State::Restarting);
        eprintln!("serapis-supervisor: restarting the guest ({restarts}/{MAX_RESTARTS})");
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    };

    // `write_states` runs on a spawned task and only consumes the channel when it is polled.
    // Dropping the last sender makes `recv` return `None` and the task drain and finish, and
    // awaiting it guarantees the final state (including `failed`) reaches disk before the runtime
    // is dropped; otherwise `status` could report a stale live-looking state after exit.
    drop(state_tx);
    let _ = writer.await;
    outcome
}

async fn run_once(
    args: &Args,
    token: u64,
    state_tx: &UnboundedSender<State>,
) -> Result<Outcome, Box<dyn std::error::Error>> {
    let opts = TransportOpts {
        root: args.root.clone(),
        session: args.session.clone(),
        sensors: args.sensors,
        sensors_host: args.sensors_host.clone(),
        token,
        console_input: args.console_input.clone(),
        transfer_port: args.transfer_port,
        transfer_input: args.transfer_input.clone(),
    };

    let prepared = transport::prepare(&opts).await?;
    let consoles = prepared.consoles.clone();

    // The runner is a platform property: Windows has no single-process block path
    // (`run --block` panics), so it uses WHPX and `run-mp`.
    let backend = if cfg!(windows) {
        Backend::Whpx
    } else {
        Backend::Kvm
    };

    // crosvm accepts `backend=2d` in any case, so match the argument case-insensitively.
    let gpu_argument = args.gpu_argument.as_deref().map(str::to_ascii_lowercase);
    let gpu_mode = match gpu_argument.as_deref() {
        Some(argument) if argument.contains("backend=gfxstream") => GpuMode::Host,
        Some(argument) if argument.contains("backend=2d") => GpuMode::Guest,
        _ => GpuMode::None,
    };

    // crosvm's own control socket is a filesystem path on Unix but a named pipe on Windows,
    // where a path fails with `failed to create control server ... os error 123`. The
    // supervisor does not use it yet (NoopControl), but the flag is always emitted.
    let control_socket = if cfg!(windows) {
        PathBuf::from(format!(r"\\.\pipe\{}-crosvm", args.session))
    } else {
        args.root.join("crosvm.sock")
    };

    let spec = LaunchSpec {
        backend,
        kernel: args.kernel.clone(),
        initrd: args.initrd.clone(),
        blocks: args.blocks.clone(),
        vsock_cid: args.vsock_cid,
        no_usb: args.no_usb,
        no_smt: args.no_smt,
        earlycon: true,
        control_socket,
        serial: args.root.join("serial.log"),
        consoles,
        kernel_cmdline: format!(
            "console=hvc0 androidboot.serapis_profile={} androidboot.serapis_gpu_mode={gpu_mode}",
            args.profile
        ),
        memory_mb: args.memory_mb,
        vcpus: 4,
        gpu: gpu_mode,
        gpu_argument: args.gpu_argument.clone(),
        x_display: args.x_display.clone(),
        disable_sandbox: args.disable_sandbox,
        shared_dir: args.shared_dir.clone(),
        net: NetMode::Slirp,
        audio: args.audio,
        // crosvm's Windows display window captures the keyboard and mouse, and each guest scanout
        // gets its own touchscreen so pointer events reach the matching display.
        display_inputs: args.display_inputs,
    };

    if args.print_argv {
        for arg in spec.argv_display() {
            println!("{arg}");
        }
    }

    let violations = spec.validate();
    if !violations.is_empty() {
        transport::cleanup(&opts);
        let reasons = violations
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        return Err(std::io::Error::other(format!("invalid launch spec: {reasons}")).into());
    }

    let log_path = args.root.join("crosvm.err.log");
    let (child, stderr_thread) = process::spawn_with_bounded_stderr(
        process::command(&spec, &args.crosvm),
        &log_path,
        process::DEFAULT_STDERR_LOG_CAP,
    )?;
    println!("crosvm pid {}", child.id());

    let wired = match transport::connect(prepared).await {
        Ok(wired) => wired,
        Err(error) => {
            stop_crosvm(child);
            transport::cleanup(&opts);
            join_stderr(stderr_thread).await;
            return Err(Box::new(error));
        }
    };
    let transport::Wired {
        mut rpc,
        events,
        mut clients,
        keepalive,
    } = wired;

    let mut config = RunConfig::new(token);
    config.handshake_timeout = std::time::Duration::from_secs(args.handshake_timeout);
    config.handshake_attempts = args.handshake_attempts;
    config.boot_timeout = std::time::Duration::from_secs(args.boot_timeout);
    let outcome = run_with_states(
        &mut rpc,
        events,
        NoopControl,
        &mut clients,
        config,
        Some(state_tx.clone()),
    )
    .await;

    // The clean stop is the `session.stop` control method or the shell.
    stop_crosvm(child);
    // Stop the sensors responder (and any Unix helper child) cleanly before returning.
    keepalive.shutdown().await;
    transport::cleanup(&opts);
    join_stderr(stderr_thread).await;

    match outcome {
        Ok(outcome) => {
            println!("outcome: {outcome:?}");
            Ok(outcome)
        }
        Err(error) => Err(Box::new(error)),
    }
}

async fn join_stderr(drain: Option<process::StderrDrain>) {
    let Some(drain) = drain else {
        return;
    };
    if !drain.wait_for_exit(std::time::Duration::from_secs(2)).await {
        // Detaching is the last resort; the drain thread stops on its next read.
        eprintln!("serapis-supervisor: crosvm stderr drain did not finish; detaching");
    }
}

/// Stop crosvm and everything it spawned.
///
/// On Windows `crosvm run-mp` is multiprocess: the primary process forks a broker and device
/// workers, so `Child::kill` (TerminateProcess) leaves them running. `taskkill /T /F` kills the
/// whole tree, which `session stop` (acceptance row 9) requires. The Unix single-process runner
/// has no workers, so a plain kill is enough.
fn stop_crosvm(mut child: std::process::Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut command = std::process::Command::new("taskkill");
        command
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        command.creation_flags(CREATE_NO_WINDOW);
        let _ = command.status();
    }
    #[cfg(unix)]
    {
        let _ = child.kill();
    }
    let _ = child.wait();
}

/// Writes the session state file on every transition, so a reader sees the lifecycle, including a
/// restart, without a coalesced gap.
async fn write_states(mut rx: UnboundedReceiver<State>, path: PathBuf, pid: u32) {
    while let Some(state) = rx.recv().await {
        let _ = SessionRecord::now(state, pid).write(&path);
    }
}
