//! The boundary between the supervisor and the hypervisor.
//!
//! This module does not run a VM. It builds the launch description and translates it into
//! crosvm arguments, so the parts that are most expensive to change (the `hvc` channel
//! numbers, the graphics mode, the memory limit) can be tested without a hypervisor, without
//! an image, and without Windows.
//!
//! The crosvm argument names here are a **hypothesis validated in M0** against `crosvm run
//! --help` from the binary that is actually used. What must not change is the invariant, not
//! the spelling of the flag: see [`LaunchSpec::validate`].

pub mod gpt;
pub mod image;
pub mod probe;

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

/// Host-to-guest RPC channel. The number is a contract (ADR-0004, R15).
pub const HVC_KERNEL_LOG: u8 = 0;
pub const HVC_CONSOLE: u8 = 1;
pub const HVC_LOGCAT: u8 = 2;
pub const HVC_RPC: u8 = 3;
pub const HVC_EVENT: u8 = 4;

/// The highest virtio-console port. ADR-0010 fixes twenty ports: the five logical channels plus
/// sinks, with `hvc18` and `hvc19` carrying the sensors.
pub const MAX_CONSOLE_PORT: u8 = 19;

/// Every channel that must exist in acceleration mode.
pub const REQUIRED_CHANNELS: [u8; 5] =
    [HVC_KERNEL_LOG, HVC_CONSOLE, HVC_LOGCAT, HVC_RPC, HVC_EVENT];

/// The minimum guest RAM that can still run Android 15 with a UI.
pub const MIN_MEMORY_MB: u32 = 1024;

/// The highest vCPU count the alpha accepts.
pub const MAX_VCPUS: u8 = 32;

/// The hard upper limit the supervisor accepts for guest memory.
pub const MEMORY_MAX_MB: u32 = 8192;

/// The hypervisors that can be used. QEMU is the Windows fallback (design document §1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Backend {
    Kvm,
    Whpx,
    Qemu,
}

impl Backend {
    pub const ALL: [Backend; 3] = [Backend::Kvm, Backend::Whpx, Backend::Qemu];

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "kvm" => Some(Backend::Kvm),
            "whpx" => Some(Backend::Whpx),
            "qemu" => Some(Backend::Qemu),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Backend::Kvm => "kvm",
            Backend::Whpx => "whpx",
            Backend::Qemu => "qemu",
        }
    }

    /// The crosvm documentation marks WHPX "Tested upstream: no".
    /// This value decides whether a failure may be called an environment bug
    /// or has to be reported as a project risk.
    pub fn upstream_tested(self) -> bool {
        matches!(self, Backend::Kvm)
    }

    /// Only crosvm has a `trait Hypervisor` here; QEMU is a separate backend
    /// that does not use the same argument path.
    pub fn is_crosvm(self) -> bool {
        !matches!(self, Backend::Qemu)
    }
}

impl fmt::Display for Backend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Raw `--gpu` backends that the pinned Windows binary cannot initialize. Keep this next to
/// [`GpuMode`] so the validation gate and the mode mapping cannot drift apart silently.
const WINDOWS_UNINITIALIZABLE_BACKENDS: [&str; 3] = ["gfxstream", "3d", "virglrenderer"];

/// Graphics mode. The mapping to crosvm flags follows Cuttlefish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuMode {
    /// gfxstream to the host GPU. The default path; the only one that needs an M0 measurement.
    Host,
    /// SwiftShader inside the guest. The only mode the snapshot may use.
    Guest,
    /// No GPU device. Used for the headless boot step in M0.
    None,
}

impl GpuMode {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "host" => Some(GpuMode::Host),
            "guest" => Some(GpuMode::Guest),
            "none" => Some(GpuMode::None),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            GpuMode::Host => "host",
            GpuMode::Guest => "guest",
            GpuMode::None => "none",
        }
    }

    /// crosvm `--gpu`; `None` means the flag is not sent at all.
    pub fn crosvm_backend(self) -> Option<&'static str> {
        match self {
            GpuMode::Host => Some("gfxstream"),
            GpuMode::Guest => Some("2d"),
            GpuMode::None => None,
        }
    }
}

impl fmt::Display for GpuMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The audio device the guest sees. `Null` is the CI sink on Linux; `Default` is the Linux
/// backend and, on WHPX, selects crosvm's automatic vhost-user `virtio-snd` path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioMode {
    Default,
    Null,
}

impl AudioMode {
    /// The crosvm `--virtio-snd backend=` value. `cras` is rejected on a default build
    /// (`docs/reference/crosvm-flags.md` §2), so `Default` uses `file`. WHPX `Default` does not
    /// emit this flag; it uses crosvm's automatic vhost-user sound device (ADR-0028).
    pub fn backend(self) -> &'static str {
        match self {
            AudioMode::Default => "file",
            AudioMode::Null => "null",
        }
    }
}

/// How a virtio-console port is wired on the host side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsoleKind {
    /// The guest writes to `path`; the host reads it.
    File,
    /// The guest writes to `path` and the host writes to `input` (a FIFO pair).
    FileTwoWay { input: PathBuf },
    /// The host listens on a Unix stream socket at `path`; the guest writes to it.
    UnixStream,
    /// The host listens at `path`; crosvm uses the same socket for input as well.
    UnixStreamTwoWay,
    /// A Windows named pipe. `path` is the pipe name (`\\.\pipe\<name>`); crosvm is the
    /// server and the host connects as a client, so the start order is the reverse of
    /// [`ConsoleKind::UnixStream`] ([ADR-0014](../../../docs/adr/0014-windows-transport.md)).
    /// It is a two-way byte stream, so one pipe serves both directions.
    NamedPipe,
    /// The port exists but carries nothing. The guest still numbers it, which keeps the
    /// virtio-console port order, and the sensor HAL's `hvc18`/`hvc19`, stable.
    Sink,
}

/// One virtio-console port. `hvc` is the number the guest sees as `/dev/hvcN`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsolePort {
    pub hvc: u8,
    pub path: PathBuf,
    pub kind: ConsoleKind,
    /// Mark this port as the kernel console (`console=true`). Ignored by [`ConsoleKind::Sink`].
    pub console: bool,
}

/// Network mode. No mode listens on a host interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetMode {
    Slirp,
    None,
}

impl NetMode {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "slirp" => Some(NetMode::Slirp),
            "none" => Some(NetMode::None),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            NetMode::Slirp => "slirp",
            NetMode::None => "none",
        }
    }
}

/// A validation failure. Every variant has to map to one user-facing message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Violation {
    DuplicateChannel(u8),
    MissingChannel(u8),
    UnknownChannel(u8),
    MemoryTooLow(u32),
    MemoryAboveBudget(u32),
    NoCpu,
    TooManyCpus(u8),
    VsockOnMandatoryPath,
    /// `--shared-dir` is not in `crosvm run --help` on Windows (cfg android/linux).
    SharedDirNeedsUnix,
    /// `GpuMode::Host` asks for `backend=gfxstream`; the pinned Windows binary fails at rutabaga
    /// init and has no display presenter
    /// ([ADR-0007](../../../docs/adr/0007-window-ownership.md)).
    GpuHostNeedsPresenter,
    /// Explicit audio backend selection is Unix-only: WHPX `Default` uses crosvm's automatic
    /// vhost-user `virtio-snd` path, while explicit `Null` cannot be selected on Windows
    /// ([ADR-0028](../../../docs/adr/0028-windows-audio-transport.md)).
    AudioNeedsUnix,
    /// `--x-display` is Linux-only (`crosvm-flags.md` section 6).
    XDisplayNeedsUnix,
    /// `--disable-sandbox` is Linux-only (`crosvm-flags.md` section 6).
    SandboxNeedsUnix,
    /// The path cannot be embedded in a comma-separated `key=value` list, either because it is
    /// not valid UTF-8 or because it contains a comma.
    PathNotEncodable,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Violation::DuplicateChannel(hvc) => {
                write!(f, "console channel hvc{hvc} is declared more than once")
            }
            Violation::MissingChannel(hvc) => {
                write!(f, "required console channel hvc{hvc} is missing")
            }
            Violation::UnknownChannel(hvc) => write!(
                f,
                "console channel hvc{hvc} is outside the supported range hvc0-hvc{MAX_CONSOLE_PORT}"
            ),
            Violation::MemoryTooLow(memory) => write!(
                f,
                "guest memory {memory} MB is below the {MIN_MEMORY_MB} MB minimum"
            ),
            Violation::MemoryAboveBudget(memory) => write!(
                f,
                "guest memory {memory} MB is above the {MEMORY_MAX_MB} MB budget"
            ),
            Violation::NoCpu => f.write_str("the guest needs at least one vCPU"),
            Violation::TooManyCpus(vcpus) => write!(
                f,
                "the guest asks for {vcpus} vCPUs; at most {MAX_VCPUS} are supported"
            ),
            Violation::VsockOnMandatoryPath => f.write_str(
                "vsock does not belong on the mandatory boot path; use the hvc channels",
            ),
            Violation::SharedDirNeedsUnix => f.write_str(
                "--shared-dir exists only in Linux/Android crosvm builds; run this spec on a Unix host",
            ),
            Violation::GpuHostNeedsPresenter => f.write_str(
                "GPU host mode cannot start on Windows/WHPX: the pinned crosvm initializes only \
                 backend=2d and has no display presenter; use guest or none, or a crosvm built \
                 with a presenter (ADR-0007)",
            ),
            Violation::AudioNeedsUnix => f.write_str(
                "explicit audio backends cannot be selected on Windows/WHPX: Default uses \
                 crosvm's automatic vhost-user virtio-snd path, and Null is unsupported \
                 (ADR-0028)",
            ),
            Violation::XDisplayNeedsUnix => f.write_str(
                "--x-display exists only in Linux/Android crosvm builds; run this spec on a Unix host",
            ),
            Violation::SandboxNeedsUnix => f.write_str(
                "--disable-sandbox exists only in Linux/Android crosvm builds; run this spec on a \
                 Unix host",
            ),
            Violation::PathNotEncodable => f.write_str(
                "a path is not valid UTF-8 or contains a comma, so it cannot be placed in crosvm's \
                 comma-separated key=value lists",
            ),
        }
    }
}

/// The description of one VM launch. The values do not depend on the OS, except for the paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    pub backend: Backend,
    pub kernel: PathBuf,
    pub initrd: PathBuf,
    /// One `--block` per entry, in order. A direct boot passes one raw disk; a composite boot
    /// passes the OS overlay and the persistent composite.
    pub blocks: Vec<PathBuf>,
    /// `--vsock cid=N` when set. Only debug and adb need it.
    pub vsock_cid: Option<u32>,
    /// `--no-usb`, as the M0 image needs no USB controller.
    pub no_usb: bool,
    /// `--no-smt`, as the M0 image runs per-core.
    pub no_smt: bool,
    /// `earlycon=true` on the raw serial, so early kernel output has a destination.
    pub earlycon: bool,
    /// The control socket read by `crosvm_control` (ADR-0004).
    pub control_socket: PathBuf,
    /// The raw serial log. The only evidence left when the kernel panics before
    /// virtio-console is up.
    pub serial: PathBuf,
    pub consoles: Vec<ConsolePort>,
    pub kernel_cmdline: String,
    pub memory_mb: u32,
    pub vcpus: u8,
    pub gpu: GpuMode,
    /// Full `--gpu` value, when the caller needs more than [`GpuMode`] maps, such as the 2D
    /// display form. It wins over `gpu`.
    pub gpu_argument: Option<String>,
    /// `--x-display`, which the 2D backend needs.
    pub x_display: Option<String>,
    /// `--disable-sandbox`, which the 2D backend needs for the X connection.
    pub disable_sandbox: bool,
    pub shared_dir: Option<PathBuf>,
    pub net: NetMode,
    /// `--virtio-snd` when set on Unix. `Null` is the CI sink; `Default` is the Linux backend.
    /// On WHPX `Default` uses crosvm's automatic vhost-user sound device and emits no flag;
    /// explicit `Null` is rejected.
    pub audio: Option<AudioMode>,
    /// Capture the keyboard and the mouse from crosvm's display window
    /// (`--display-window-keyboard`, `--display-window-mouse`), plus one multi-touch device per
    /// guest scanout. Windows uses this for the guest windows, so the shell needs no host-side
    /// input path.
    pub display_inputs: u32,
}

impl LaunchSpec {
    /// M0 launch step 2: headless boot, no GPU, no shared folder.
    pub fn headless_m0(backend: Backend, root: &Path, memory_mb: u32, profile: &str) -> Self {
        Self {
            backend,
            kernel: root.join("kernel.bin"),
            initrd: root.join("initramfs.img"),
            blocks: vec![root.join("super.raw")],
            vsock_cid: None,
            no_usb: false,
            no_smt: false,
            earlycon: false,
            control_socket: root.join("crosvm.sock"),
            serial: root.join("serial.log"),
            consoles: REQUIRED_CHANNELS
                .iter()
                .map(|&hvc| ConsolePort {
                    hvc,
                    path: root.join(format!("hvc{hvc}.log")),
                    kind: ConsoleKind::File,
                    console: false,
                })
                .collect(),
            kernel_cmdline: format!(
                "console=hvc{HVC_KERNEL_LOG} androidboot.serapis_profile={profile} \
                 androidboot.serapis_gpu_mode=none"
            ),
            memory_mb,
            vcpus: 4,
            gpu: GpuMode::None,
            gpu_argument: None,
            x_display: None,
            disable_sandbox: false,
            shared_dir: None,
            net: NetMode::Slirp,
            audio: None,
            display_inputs: 0,
        }
    }

    /// Replaces the graphics mode and updates the boot property the guest sees.
    /// Without this, the guest reports `gpu_mode=none` in the gfxstream attempt, and
    /// the M0 report is a lie.
    pub fn with_gpu(mut self, gpu: GpuMode) -> Self {
        self.gpu = gpu;
        self.kernel_cmdline = self.kernel_cmdline.replace(
            "androidboot.serapis_gpu_mode=none",
            &format!("androidboot.serapis_gpu_mode={gpu}"),
        );
        self
    }

    /// Select audio. `Null` is the Linux CI sink; `Default` is the Linux backend and the WHPX
    /// automatic virtual sound path.
    pub fn audio(mut self, mode: AudioMode) -> Self {
        self.audio = Some(mode);
        self
    }

    /// Violating an invariant means the VM must not be started at all.
    pub fn validate(&self) -> Vec<Violation> {
        let mut out = Vec::new();

        let mut seen = Vec::with_capacity(self.consoles.len());
        for port in &self.consoles {
            if port.hvc > MAX_CONSOLE_PORT {
                out.push(Violation::UnknownChannel(port.hvc));
            }
            if seen.contains(&port.hvc) {
                out.push(Violation::DuplicateChannel(port.hvc));
            }
            seen.push(port.hvc);
        }
        for required in REQUIRED_CHANNELS {
            if !seen.contains(&required) {
                out.push(Violation::MissingChannel(required));
            }
        }

        if self.memory_mb < MIN_MEMORY_MB {
            out.push(Violation::MemoryTooLow(self.memory_mb));
        }
        if self.memory_mb > MEMORY_MAX_MB {
            out.push(Violation::MemoryAboveBudget(self.memory_mb));
        }
        if self.vcpus == 0 {
            out.push(Violation::NoCpu);
        }
        if self.vcpus > MAX_VCPUS {
            out.push(Violation::TooManyCpus(self.vcpus));
        }
        // vsock is not part of the mandatory path; its appearance here means someone
        // copied an old configuration into new code.
        if self.kernel_cmdline.to_ascii_lowercase().contains("vsock") {
            out.push(Violation::VsockOnMandatoryPath);
        }

        // `crosvm run --help` on Windows does not list `--shared-dir`; its source is
        // `#[cfg(any(target_os = "android", target_os = "linux"))]`.
        if self.backend == Backend::Whpx && self.shared_dir.is_some() {
            out.push(Violation::SharedDirNeedsUnix);
        }

        // `gpu_argument` wins over `gpu` in `argv()`, so validate the value that is actually sent.
        // Host mode maps to `backend=gfxstream`, which the pinned Windows binary cannot initialize;
        // it also has no presenter (ADR-0007). Refuse it before crosvm starts.
        //
        // A raw argument with no `backend=` key keeps crosvm's default, which is 2d
        // (`devices/src/virtio/gpu/mod.rs`, `GpuMode::Mode2D` is `#[default]`); only explicit
        // non-2d backends are refused here.
        let host_gpu = match &self.gpu_argument {
            Some(argument) => {
                let argument = argument.to_ascii_lowercase();
                WINDOWS_UNINITIALIZABLE_BACKENDS
                    .iter()
                    .any(|backend| argument.contains(&format!("backend={backend}")))
            }
            None => self.gpu == GpuMode::Host,
        };
        if self.backend == Backend::Whpx && host_gpu {
            out.push(Violation::GpuHostNeedsPresenter);
        }

        // WHPX Default relies on crosvm's automatic vhost-user sound device; explicit `--virtio-snd`
        // backends are not selectable there, so reject Null before crosvm aborts (ADR-0028).
        if self.backend == Backend::Whpx && self.audio == Some(AudioMode::Null) {
            out.push(Violation::AudioNeedsUnix);
        }

        // `--x-display` and `--disable-sandbox` are Linux-only (`crosvm-flags.md` section 6);
        // passing them on WHPX produces an argv the Windows parser rejects.
        if self.backend == Backend::Whpx && self.x_display.is_some() {
            out.push(Violation::XDisplayNeedsUnix);
        }
        if self.backend == Backend::Whpx && self.disable_sandbox {
            out.push(Violation::SandboxNeedsUnix);
        }

        // `--block` and `--serial` embed the path inside a comma-separated list.
        let embedded = self
            .blocks
            .iter()
            .chain(std::iter::once(&self.serial))
            .chain(
                self.consoles
                    .iter()
                    .filter(|port| port.kind != ConsoleKind::Sink)
                    .map(|port| &port.path),
            )
            .chain(self.consoles.iter().filter_map(|port| match &port.kind {
                ConsoleKind::FileTwoWay { input } => Some(input),
                _ => None,
            }));
        if embedded.into_iter().any(|path| !embeddable(path)) {
            out.push(Violation::PathNotEncodable);
        }

        out
    }

    /// The crosvm arguments, without the program name. Deterministic order so it can be
    /// snapshotted.
    ///
    /// The spelling of every flag comes from `crosvm run --help` at pin `80376d9`
    /// (see `docs/reference/crosvm-flags.md`).
    pub fn argv(&self) -> Vec<OsString> {
        // Windows uses the multiprocess runner: `run --block` panics on the WHPX path because a
        // block device needs the broker there (the Windows boot spike), so the supervisor must
        // ask for `run-mp`. Linux and the M0 direct boot use the single-process runner.
        let subcommand = if self.backend == Backend::Whpx {
            "run-mp"
        } else {
            "run"
        };
        let mut args: Vec<OsString> = vec![subcommand.into()];

        push(&mut args, "--initrd", &self.initrd);
        for block in &self.blocks {
            args.push("--block".into());
            args.push(format!("path={}", block.display()).into());
        }
        args.push("--params".into());
        args.push(self.kernel_cmdline.clone().into());
        args.push("--mem".into());
        args.push(format!("size={}", self.memory_mb).into());
        args.push("--cpus".into());
        args.push(format!("num-cores={}", self.vcpus).into());
        if self.no_smt {
            args.push("--no-smt".into());
        }
        if self.no_usb {
            args.push("--no-usb".into());
        }
        if let Some(cid) = self.vsock_cid {
            args.push("--vsock".into());
            args.push(format!("cid={cid}").into());
        }

        let mut consoles = self.consoles.clone();
        consoles.sort_by_key(|port| port.hvc);
        for port in &consoles {
            args.push("--serial".into());
            args.push(console_serial(port).into());
        }

        args.push("--serial".into());
        let mut raw_serial = format!("hardware=serial,type=file,path={}", self.serial.display());
        if self.earlycon {
            raw_serial.push_str(",earlycon=true");
        }
        args.push(raw_serial.into());

        push(&mut args, "--socket", &self.control_socket);

        if let Some(argument) = &self.gpu_argument {
            args.push("--gpu".into());
            args.push(argument.clone().into());
        } else if let Some(backend) = self.gpu.crosvm_backend() {
            args.push("--gpu".into());
            args.push(format!("backend={backend}").into());
        }
        if let Some(display) = &self.x_display {
            args.push("--x-display".into());
            args.push(display.clone().into());
        }
        if self.disable_sandbox {
            args.push("--disable-sandbox".into());
        }
        // The display window captures the keyboard and mouse itself, so the alpha needs no
        // host-side input path. The multi-touch device is what the window's mouse drags reach;
        // without it crosvm drops touch events.
        if self.display_inputs > 0 {
            args.push("--display-window-keyboard".into());
            args.push("--display-window-mouse".into());
            for _ in 0..self.display_inputs {
                args.push("--input".into());
                args.push("multi-touch[path=display]".into());
            }
        }
        if let Some(mode) = self.audio {
            // WHPX already has crosvm's automatic vhost-user sound device; never send the
            // unsupported in-process `--virtio-snd` flag there (ADR-0028).
            if self.backend != Backend::Whpx {
                args.push("--virtio-snd".into());
                args.push(format!("backend={}", mode.backend()).into());
            }
        }
        // `--shared-dir` only exists in Linux/Android builds.
        if self.backend == Backend::Kvm {
            if let Some(dir) = &self.shared_dir {
                args.push("--shared-dir".into());
                args.push(format!("{}:shared:type=fs", dir.display()).into());
            }
        }
        // `--net` is deliberately not sent: crosvm only accepts TAP/host-ip, and the
        // flag does not exist in Windows builds. The network policy is decided in the
        // supervisor layer, not here.

        args.push(self.kernel.as_os_str().to_owned());

        args
    }

    /// The arguments as text, for logs and reports only. Do not use for `exec`.
    pub fn argv_display(&self) -> Vec<String> {
        self.argv()
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }
}

fn push(args: &mut Vec<OsString>, flag: &str, value: &Path) {
    args.push(flag.into());
    args.push(value.as_os_str().to_owned());
}

/// One `--serial` for virtio-console.
///
/// `num` is 1-based and the guest maps it to `/dev/hvc{num-1}` (`arch/src/serial.rs`).
fn console_serial(port: &ConsolePort) -> String {
    let mut value = match &port.kind {
        ConsoleKind::Sink => {
            return format!("hardware=virtio-console,num={},type=sink", port.hvc + 1);
        }
        ConsoleKind::File => format!(
            "hardware=virtio-console,num={},name=hvc{},type=file,path={}",
            port.hvc + 1,
            port.hvc,
            port.path.display()
        ),
        ConsoleKind::FileTwoWay { input } => format!(
            "hardware=virtio-console,num={},name=hvc{},type=file,path={},input={}",
            port.hvc + 1,
            port.hvc,
            port.path.display(),
            input.display()
        ),
        ConsoleKind::UnixStream => format!(
            "hardware=virtio-console,num={},name=hvc{},type=unix-stream,path={}",
            port.hvc + 1,
            port.hvc,
            port.path.display()
        ),
        ConsoleKind::UnixStreamTwoWay => format!(
            "hardware=virtio-console,num={},name=hvc{},type=unix-stream,path={},input-unix-stream",
            port.hvc + 1,
            port.hvc,
            port.path.display()
        ),
        // crosvm creates the named-pipe server (`SerialType::SystemSerialType`) and the host
        // connects as a client; the name must be `\\.\pipe\<name>` (`crosvm-flags.md` §4.1).
        ConsoleKind::NamedPipe => format!(
            "hardware=virtio-console,num={},name=hvc{},type=namedpipe,path={}",
            port.hvc + 1,
            port.hvc,
            port.path.display()
        ),
    };
    if port.console {
        value.push_str(",console=true");
    }
    value
}

/// `key=value` is comma-separated, so a comma inside a path breaks the list; a path that is not
/// valid UTF-8 cannot be written into the argv at all.
fn embeddable(path: &Path) -> bool {
    path.to_str().is_some_and(|text| !text.contains(','))
}

#[cfg(test)]
mod gpu_mode_tests {
    use super::*;

    #[test]
    fn the_host_backend_is_in_the_uninitializable_list() {
        let backend = GpuMode::Host
            .crosvm_backend()
            .expect("host mode has a crosvm backend");
        assert!(WINDOWS_UNINITIALIZABLE_BACKENDS.contains(&backend));
    }
}
