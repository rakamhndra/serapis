//! The `LaunchSpec` contract against the crosvm CLI that is actually installed.
//!
//! Every flag name here comes from `crosvm run --help` at pin
//! `80376d9` (see `docs/reference/crosvm-flags.md`), not from memory.

use std::path::{Path, PathBuf};

use serapis_hypervisor::{
    AudioMode, Backend, ConsoleKind, ConsolePort, GpuMode, HVC_EVENT, HVC_KERNEL_LOG, HVC_RPC,
    LaunchSpec, MAX_CONSOLE_PORT, NetMode, Violation,
};

fn spec() -> LaunchSpec {
    LaunchSpec::headless_m0(Backend::Kvm, Path::new("/tmp/run"), 3072, "phone")
}

/// The value after each `--serial`, in order.
fn serial_values(argv: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for (index, arg) in argv.iter().enumerate() {
        if arg == "--serial" {
            out.push(argv[index + 1].clone());
        }
    }
    out
}

fn value_after<'a>(argv: &'a [String], flag: &str) -> Option<&'a String> {
    let index = argv.iter().position(|arg| arg == flag)?;
    argv.get(index + 1)
}

fn block_paths(argv: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for (index, arg) in argv.iter().enumerate() {
        if arg == "--block" {
            if let Some(value) = argv.get(index + 1) {
                out.push(value.trim_start_matches("path=").to_owned());
            }
        }
    }
    out
}

#[test]
fn headless_plan_is_valid_and_has_no_vsock() {
    let spec = spec();
    assert!(spec.validate().is_empty(), "{:?}", spec.validate());

    let argv = spec.argv_display();
    assert!(
        !argv.iter().any(|arg| arg.contains("vsock")),
        "vsock must not be on the mandatory path: {argv:?}"
    );
}

#[test]
fn kernel_is_the_trailing_positional_argument() {
    let spec = spec();
    let argv = spec.argv_display();

    assert_eq!(argv[0], "run");
    assert!(!argv.iter().any(|arg| arg == "--kernel"));
    assert_eq!(
        argv.last(),
        Some(&spec.kernel.to_string_lossy().into_owned()),
        "the kernel must be the last positional argument: {argv:?}"
    );
}

#[test]
fn all_five_console_ports_are_emitted_in_number_order() {
    let mut spec = spec();
    spec.consoles.reverse();

    let argv = spec.argv_display();
    let values = serial_values(&argv);
    assert_eq!(
        values.len(),
        6,
        "5 virtio-console + 1 raw serial: {values:?}"
    );

    let consoles: Vec<&String> = values
        .iter()
        .filter(|value| value.contains("hardware=virtio-console"))
        .collect();
    assert_eq!(consoles.len(), 5, "{values:?}");

    // `num` is 1-based in crosvm; the guest sees it as `hvc{num-1}`.
    for (index, value) in consoles.iter().enumerate() {
        let expected = format!("num={},name=hvc{}", index + 1, index);
        assert!(
            value.contains(&expected),
            "{value} does not contain {expected}"
        );
    }
    assert!(consoles[0].contains("type=file"), "{:?}", consoles[0]);
    assert!(consoles[0].contains("path="), "{:?}", consoles[0]);
}

#[test]
fn a_two_way_unix_stream_emits_the_socket_form() {
    let mut spec = spec();
    spec.consoles
        .iter_mut()
        .find(|port| port.hvc == HVC_RPC)
        .expect("hvc3 is present")
        .kind = ConsoleKind::UnixStreamTwoWay;

    let value = serial_values(&spec.argv_display())
        .into_iter()
        .find(|value| value.contains("name=hvc3"))
        .expect("hvc3 serial");

    assert!(value.contains("type=unix-stream"), "{value}");
    assert!(value.contains("input-unix-stream"), "{value}");
}

#[test]
fn a_two_way_file_console_emits_input_after_path() {
    let mut spec = spec();
    let input = PathBuf::from("/tmp/run/hvc3.in");
    spec.consoles
        .iter_mut()
        .find(|port| port.hvc == HVC_RPC)
        .expect("hvc3 is present")
        .kind = ConsoleKind::FileTwoWay {
        input: input.clone(),
    };

    let port = spec
        .consoles
        .iter()
        .find(|port| port.hvc == HVC_RPC)
        .expect("hvc3 is present");
    let value = serial_values(&spec.argv_display())
        .into_iter()
        .find(|value| value.contains("name=hvc3"))
        .expect("hvc3 serial");

    assert!(
        value.contains(&format!("path={}", port.path.display())),
        "{value}"
    );
    assert!(
        value.contains(&format!("input={}", input.display())),
        "{value}"
    );
}

#[test]
fn twenty_console_ports_are_valid() {
    let mut spec = spec();
    for hvc in HVC_EVENT + 1..=MAX_CONSOLE_PORT {
        spec.consoles.push(ConsolePort {
            hvc,
            path: PathBuf::new(),
            kind: ConsoleKind::Sink,
            console: false,
        });
    }

    assert_eq!(spec.validate(), Vec::new());
}

#[test]
fn a_console_port_and_earlycon_emit_their_flags() {
    let mut spec = spec();
    spec.consoles
        .iter_mut()
        .find(|port| port.hvc == HVC_KERNEL_LOG)
        .expect("hvc0 is present")
        .console = true;
    spec.earlycon = true;

    let argv = spec.argv_display();
    let console = serial_values(&argv)
        .into_iter()
        .find(|value| value.contains("name=hvc0"))
        .expect("hvc0 serial");

    assert!(console.contains("console=true"), "{console}");
    assert!(
        argv.iter().any(|arg| arg.contains("earlycon=true")),
        "{argv:?}"
    );
}

#[test]
fn a_sink_port_emits_type_sink_without_a_path() {
    let mut spec = spec();
    spec.consoles
        .iter_mut()
        .find(|port| port.hvc == HVC_EVENT)
        .expect("hvc4 is present")
        .kind = ConsoleKind::Sink;

    let value = serial_values(&spec.argv_display())
        .into_iter()
        .find(|value| value.contains("num=5"))
        .expect("hvc4 serial");
    assert_eq!(value, "hardware=virtio-console,num=5,type=sink");
}

#[test]
fn raw_serial_log_uses_the_8250_backend() {
    let spec = spec();
    let argv = spec.argv_display();

    let raw = serial_values(&argv)
        .into_iter()
        .find(|value| value.contains("hardware=serial"))
        .expect("there is one raw serial");
    assert!(raw.contains("type=file"), "{raw}");
    assert!(
        raw.contains(&spec.serial.to_string_lossy().into_owned()),
        "{raw}"
    );
}

#[test]
fn block_device_uses_block_not_the_deprecated_disk_flag() {
    let spec = spec();
    let argv = spec.argv_display();

    assert!(!argv.iter().any(|arg| arg == "--disk"));
    assert!(!argv.iter().any(|arg| arg == "--rwdisk"));
    let block = value_after(&argv, "--block").expect("--block is present");
    assert_eq!(block, &format!("path={}", spec.blocks[0].display()));
}

#[test]
fn a_composite_boot_emits_two_blocks_vsock_and_no_usb() {
    let mut spec = spec();
    spec.blocks = vec![
        PathBuf::from("/tmp/run/overlay.img"),
        PathBuf::from("/tmp/run/persistent.img"),
    ];
    spec.vsock_cid = Some(3);
    spec.no_usb = true;
    spec.no_smt = true;

    let argv = spec.argv_display();

    assert_eq!(
        block_paths(&argv),
        vec!["/tmp/run/overlay.img", "/tmp/run/persistent.img"]
    );
    assert_eq!(
        value_after(&argv, "--vsock").map(String::as_str),
        Some("cid=3")
    );
    assert!(argv.iter().any(|arg| arg == "--no-usb"), "{argv:?}");
    assert!(argv.iter().any(|arg| arg == "--no-smt"), "{argv:?}");
}

#[test]
fn memory_and_cpu_count_use_key_value_form() {
    let spec = spec();
    let argv = spec.argv_display();

    assert_eq!(
        value_after(&argv, "--mem").map(String::as_str),
        Some("size=3072")
    );
    assert_eq!(
        value_after(&argv, "--cpus").map(String::as_str),
        Some("num-cores=4")
    );
}

#[test]
fn gpu_host_asks_for_gfxstream_and_none_asks_for_nothing() {
    let mut accel = spec();
    accel.gpu = GpuMode::Host;
    let argv = accel.argv_display();
    assert_eq!(
        value_after(&argv, "--gpu").map(String::as_str),
        Some("backend=gfxstream"),
        "crosvm rejects a bare value: {argv:?}"
    );

    let mut guest = spec();
    guest.gpu = GpuMode::Guest;
    assert_eq!(
        value_after(&guest.argv_display(), "--gpu").map(String::as_str),
        Some("backend=2d")
    );

    let headless = spec();
    assert!(!headless.argv_display().iter().any(|arg| arg == "--gpu"));
}

#[test]
fn host_gpu_is_refused_on_whpx_and_allowed_on_kvm() {
    let mut kvm = spec();
    kvm.gpu = GpuMode::Host;
    assert!(kvm.validate().is_empty(), "{:?}", kvm.validate());

    let mut whpx = LaunchSpec::headless_m0(Backend::Whpx, Path::new(r"C:\run"), 3072, "phone");
    whpx.gpu = GpuMode::Host;
    assert!(
        whpx.validate().contains(&Violation::GpuHostNeedsPresenter),
        "{:?}",
        whpx.validate()
    );

    for mode in [GpuMode::Guest, GpuMode::None] {
        let mut whpx = LaunchSpec::headless_m0(Backend::Whpx, Path::new(r"C:\run"), 3072, "phone");
        whpx.gpu = mode;
        assert!(
            !whpx.validate().contains(&Violation::GpuHostNeedsPresenter),
            "{mode:?} must keep working on WHPX"
        );
    }
}

#[test]
fn the_gpu_argument_wins_over_the_mode_in_validation() {
    for backend in ["backend=gfxstream", "backend=3d", "backend=virglrenderer"] {
        let mut whpx = LaunchSpec::headless_m0(Backend::Whpx, Path::new(r"C:\run"), 3072, "phone");
        whpx.gpu = GpuMode::None;
        whpx.gpu_argument = Some(format!("displays=[[mode=windowed[720,1280]]],{backend}"));
        assert!(
            whpx.validate().contains(&Violation::GpuHostNeedsPresenter),
            "{backend} is what crosvm receives: {:?}",
            whpx.validate()
        );
    }

    let mut whpx = LaunchSpec::headless_m0(Backend::Whpx, Path::new(r"C:\run"), 3072, "phone");
    whpx.gpu = GpuMode::Host;
    whpx.gpu_argument = Some("displays=[[mode=windowed[720,1280]]],backend=2d".to_owned());
    assert!(
        !whpx.validate().contains(&Violation::GpuHostNeedsPresenter),
        "the raw argument overrides the mode: {:?}",
        whpx.validate()
    );
}

#[test]
fn the_host_gpu_violation_explains_the_windows_limit() {
    let message = Violation::GpuHostNeedsPresenter.to_string();
    for needle in ["Windows", "WHPX", "backend=2d", "presenter", "ADR-0007"] {
        assert!(message.contains(needle), "{message}");
    }
}

#[test]
fn a_two_display_2d_gpu_argument_validates_and_is_emitted_verbatim() {
    let mut whpx = LaunchSpec::headless_m0(Backend::Whpx, Path::new(r"C:\run"), 3072, "phone");
    whpx.gpu = GpuMode::Guest;
    whpx.gpu_argument =
        Some("displays=[[mode=windowed[720,1280]],[mode=windowed[540,960]]],backend=2d".to_owned());
    assert!(
        whpx.validate().is_empty(),
        "a two-display 2d argument is allowed on WHPX: {:?}",
        whpx.validate()
    );

    let argv = whpx.argv_display();
    assert_eq!(
        value_after(&argv, "--gpu").map(String::as_str),
        Some("displays=[[mode=windowed[720,1280]],[mode=windowed[540,960]]],backend=2d")
    );
}

#[test]
fn a_2d_gpu_argument_emits_the_display_flags() {
    let mut spec = spec();
    spec.gpu_argument = Some("displays=[[mode=windowed[720,1280]]],backend=2d".to_owned());
    spec.x_display = Some(":99".to_owned());
    spec.disable_sandbox = true;

    let argv = spec.argv_display();

    assert_eq!(
        value_after(&argv, "--gpu").map(String::as_str),
        Some("displays=[[mode=windowed[720,1280]]],backend=2d")
    );
    assert_eq!(
        value_after(&argv, "--x-display").map(String::as_str),
        Some(":99")
    );
    assert!(
        argv.iter().any(|arg| arg == "--disable-sandbox"),
        "{argv:?}"
    );
}

#[test]
fn argv_never_emits_net_because_crosvm_needs_a_tap() {
    // `crosvm run --net` only accepts tap-name/tap-fd/host-ip. `slirp` is not a
    // valid value and the flag does not exist in Windows builds.
    for mode in [NetMode::Slirp, NetMode::None] {
        let mut spec = spec();
        spec.net = mode;
        assert!(
            !spec.argv_display().iter().any(|arg| arg == "--net"),
            "mode {mode:?} must not force a network flag: {:?}",
            spec.argv_display()
        );
    }
}

#[test]
fn shared_dir_is_emitted_on_kvm_and_rejected_on_whpx() {
    let mut kvm = spec();
    kvm.shared_dir = Some(PathBuf::from("/tmp/run/emulated/0"));
    assert!(kvm.validate().is_empty(), "{:?}", kvm.validate());
    assert_eq!(
        value_after(&kvm.argv_display(), "--shared-dir").map(String::as_str),
        Some("/tmp/run/emulated/0:shared:type=fs")
    );

    let mut whpx = LaunchSpec::headless_m0(Backend::Whpx, Path::new(r"C:\run"), 3072, "phone");
    whpx.shared_dir = Some(PathBuf::from(r"C:\run\emulated"));
    assert!(
        whpx.validate().contains(&Violation::SharedDirNeedsUnix),
        "{:?}",
        whpx.validate()
    );
    assert!(
        !whpx.argv_display().iter().any(|arg| arg == "--shared-dir"),
        "do not send a flag the Windows binary does not know"
    );
}

#[test]
fn a_null_sink_emits_virtio_snd_null() {
    let argv = spec().audio(AudioMode::Null).argv_display();
    assert_eq!(
        value_after(&argv, "--virtio-snd").map(String::as_str),
        Some("backend=null")
    );
}

#[test]
fn the_default_audio_emits_the_linux_backend() {
    let argv = spec().audio(AudioMode::Default).argv_display();
    assert_eq!(
        value_after(&argv, "--virtio-snd").map(String::as_str),
        Some("backend=file")
    );
}

#[test]
fn no_audio_flag_without_an_audio_mode() {
    assert!(
        !spec()
            .argv_display()
            .iter()
            .any(|arg| arg == "--virtio-snd"),
        "audio is opt-in"
    );
}

#[test]
fn whpx_default_audio_uses_auto_snd_without_flag() {
    let whpx = LaunchSpec::headless_m0(Backend::Whpx, Path::new(r"C:\run"), 3072, "phone")
        .audio(AudioMode::Default);
    let argv = whpx.argv_display();
    assert!(
        !argv.iter().any(|arg| arg == "--virtio-snd"),
        "WHPX Default relies on crosvm's automatic sound device: {argv:?}"
    );
    assert!(
        !whpx.validate().contains(&Violation::AudioNeedsUnix),
        "WHPX Default must not produce the explicit-backend violation: {:?}",
        whpx.validate()
    );
}

#[test]
fn whpx_null_audio_is_rejected_before_launch() {
    let whpx = LaunchSpec::headless_m0(Backend::Whpx, Path::new(r"C:\run"), 3072, "phone")
        .audio(AudioMode::Null);
    assert!(
        whpx.validate().contains(&Violation::AudioNeedsUnix),
        "explicit Null must be refused before crosvm starts: {:?}",
        whpx.validate()
    );
    assert!(
        !whpx.argv_display().iter().any(|arg| arg == "--virtio-snd"),
        "no --virtio-snd flag may be emitted on WHPX"
    );
}

#[test]
fn kvm_audio_modes_keep_virtio_snd() {
    for (mode, expected) in [
        (AudioMode::Default, "backend=file"),
        (AudioMode::Null, "backend=null"),
    ] {
        let spec = spec().audio(mode);
        assert!(spec.validate().is_empty(), "{:?}", spec.validate());
        let argv = spec.argv_display();
        assert_eq!(
            value_after(&argv, "--virtio-snd").map(String::as_str),
            Some(expected),
            "{mode:?} must keep the Linux backend"
        );
    }
}

#[test]
fn whpx_is_not_the_upstream_tested_backend() {
    assert!(Backend::Kvm.upstream_tested());
    assert!(!Backend::Whpx.upstream_tested());
    assert_eq!(Backend::from_name("whpx"), Some(Backend::Whpx));
    assert_eq!(Backend::from_name("hyperv"), None);
}

#[test]
fn a_path_that_cannot_be_embedded_in_a_key_value_list_is_rejected() {
    let mut spec = spec();
    let port = spec
        .consoles
        .iter_mut()
        .find(|port| port.hvc == HVC_KERNEL_LOG)
        .expect("channel 0 is present");
    port.path = PathBuf::from("/tmp/run/hvc,0.log");

    assert_eq!(spec.validate(), vec![Violation::PathNotEncodable]);
}

#[test]
fn duplicate_channel_is_reported() {
    let mut spec = spec();
    spec.consoles.push(spec.consoles[0].clone());

    assert!(
        spec.validate()
            .contains(&Violation::DuplicateChannel(HVC_KERNEL_LOG))
    );
}

#[test]
fn every_required_channel_must_be_present() {
    let mut spec = spec();
    spec.consoles.retain(|port| port.hvc != HVC_EVENT);

    assert!(
        spec.validate()
            .contains(&Violation::MissingChannel(HVC_EVENT)),
        "{:?}",
        spec.validate()
    );
}

#[test]
fn memory_below_android_minimum_is_rejected() {
    let mut spec = spec();
    spec.memory_mb = 512;

    assert_eq!(spec.validate(), vec![Violation::MemoryTooLow(512)]);
}

#[test]
fn kernel_cmdline_carries_the_profile_contract() {
    let spec = spec();
    let cmdline = &spec.kernel_cmdline;

    assert!(cmdline.contains(&format!("console=hvc{HVC_KERNEL_LOG}")));
    assert!(cmdline.contains("androidboot.serapis_profile=phone"));
    assert!(cmdline.contains("androidboot.serapis_gpu_mode=none"));
}

#[test]
fn switching_gpu_mode_rewrites_the_boot_property() {
    let spec = spec().with_gpu(GpuMode::Host);

    assert_eq!(spec.gpu, GpuMode::Host);
    assert!(
        spec.kernel_cmdline
            .contains("androidboot.serapis_gpu_mode=host")
    );
    assert!(!spec.kernel_cmdline.contains("gpu_mode=none"));
    assert_eq!(spec.validate(), Vec::new());
}

#[test]
fn whpx_uses_the_multiprocess_runner() {
    // `run --block` panics on Windows (the block device needs the broker), so the Windows
    // spec must ask for `run-mp`; Linux keeps the single-process runner.
    let whpx = LaunchSpec::headless_m0(Backend::Whpx, Path::new(r"C:\run"), 3072, "phone");
    assert_eq!(whpx.argv_display()[0], "run-mp");

    assert_eq!(spec().argv_display()[0], "run");
}

#[test]
fn linux_only_display_flags_are_rejected_on_whpx() {
    // `--x-display` and `--disable-sandbox` are Linux-only; on WHPX they would produce an argv
    // the Windows parser rejects, so validate must catch them like shared-dir and default audio.
    let mut whpx = LaunchSpec::headless_m0(Backend::Whpx, Path::new(r"C:\run"), 3072, "phone");
    whpx.x_display = Some(":99".to_owned());
    whpx.disable_sandbox = true;

    let violations = whpx.validate();
    assert!(
        violations.contains(&Violation::XDisplayNeedsUnix),
        "{violations:?}"
    );
    assert!(
        violations.contains(&Violation::SandboxNeedsUnix),
        "{violations:?}"
    );
}

#[test]
fn display_input_emits_the_window_capture_flags() {
    let mut spec = LaunchSpec::headless_m0(Backend::Whpx, Path::new(r"C:\run"), 3072, "phone");
    assert!(
        !spec
            .argv_display()
            .iter()
            .any(|arg| arg.starts_with("--display-window")),
        "capture is opt-in"
    );

    spec.display_inputs = 3;
    let argv = spec.argv_display();
    assert!(
        argv.iter().any(|arg| arg == "--display-window-keyboard"),
        "{argv:?}"
    );
    assert!(
        argv.iter().any(|arg| arg == "--display-window-mouse"),
        "{argv:?}"
    );
    let inputs: Vec<&str> = argv
        .windows(2)
        .filter(|pair| pair[0] == "--input")
        .map(|pair| pair[1].as_str())
        .collect();
    assert_eq!(
        inputs,
        vec![
            "multi-touch[path=display]",
            "multi-touch[path=display]",
            "multi-touch[path=display]"
        ],
        "{argv:?}"
    );
}

#[test]
fn a_named_pipe_console_emits_the_namedpipe_form() {
    let mut whpx = LaunchSpec::headless_m0(Backend::Whpx, Path::new(r"C:\run"), 3072, "phone");
    for (hvc, name) in [(HVC_RPC, "serapis-hvc3"), (HVC_EVENT, "serapis-hvc4")] {
        let port = whpx
            .consoles
            .iter_mut()
            .find(|port| port.hvc == hvc)
            .expect("the channel is present");
        port.kind = ConsoleKind::NamedPipe;
        port.path = PathBuf::from(format!(r"\\.\pipe\{name}"));
    }

    assert_eq!(whpx.validate(), Vec::new(), "{:?}", whpx.validate());

    let values = serial_values(&whpx.argv_display());
    let rpc = values
        .into_iter()
        .find(|value| value.contains("name=hvc3"))
        .expect("hvc3 serial");
    assert!(rpc.contains("type=namedpipe"), "{rpc}");
    assert!(rpc.contains(r"\\.\pipe\serapis-hvc3"), "{rpc}");
    assert!(
        !rpc.contains("unix-stream"),
        "a named pipe is not a unix stream: {rpc}"
    );
}

#[test]
fn every_violation_renders_a_user_message() {
    let all = [
        Violation::DuplicateChannel(HVC_KERNEL_LOG),
        Violation::MissingChannel(HVC_EVENT),
        Violation::UnknownChannel(MAX_CONSOLE_PORT + 1),
        Violation::MemoryTooLow(512),
        Violation::MemoryAboveBudget(16384),
        Violation::NoCpu,
        Violation::TooManyCpus(64),
        Violation::VsockOnMandatoryPath,
        Violation::SharedDirNeedsUnix,
        Violation::GpuHostNeedsPresenter,
        Violation::AudioNeedsUnix,
        Violation::XDisplayNeedsUnix,
        Violation::SandboxNeedsUnix,
        Violation::PathNotEncodable,
    ];

    for violation in all {
        let message = violation.to_string();
        assert!(!message.is_empty(), "{violation:?} has no message");
        assert!(
            !message.contains("Violation"),
            "the message must not leak the enum type: {message}"
        );
        assert!(
            !message.contains('_'),
            "the message must be prose, not the variant name: {message}"
        );
    }
}

#[test]
fn the_audio_violation_explains_the_windows_refusal() {
    let message = Violation::AudioNeedsUnix.to_string();
    for needle in ["Windows", "automatic", "Null", "unsupported", "ADR-0028"] {
        assert!(message.contains(needle), "{message}");
    }
}
