# `crosvm` flag reference for the Serapis pin

crosvm commit: `80376d9fc557e3d6a43de84f43a93e49e535d5dd` (2026-11-30)
Measured binaries:
- Windows: `target/debug/crosvm.exe`, built with `cargo +stable build --features whpx` (Rust 1.100.0).
- Linux: `~/src/crosvm/target/release/crosvm`, built on Ubuntu 24.04.5 LTS (Rust 1.100.1) in two stages: `cargo +stable build -j 2 --release` (without gfxstream, to verify flags) and `cargo +stable build -j 2 --release --features gfxstream,gfxstream_display,x` after `minigbm` `18.0.0` + `gfxstream` `0.1.2` were installed into `/usr/local/lib/x86_64-linux-gnu/` (2m 41s, [Linux evidence](../evidence/2026-12-01-m0-linux.md)). The `--features gfxstream` build failed before those libraries were installed (`gfxstream_backend.pc` not found).
Raw artifacts: `run/crosvm-run-help.txt` (Windows, 584 lines), `run/crosvm-linux-run-help.txt` (Linux, 820 lines), `run/crosvm-version.txt`, `run/crosvm-linux-version.txt`

This document is the only permission to use a flag in `LaunchSpec::argv()`. A flag that is not
listed here, or that is listed as absent, must not be added from memory or from old examples.

## 1. How to read the tables

| Column | Meaning |
|---|---|
| Form | the argument as the binary accepts it, verified by running it |
| Source | `help` = `crosvm run --help` text; `parser` = run and parsed successfully; `code` = source file |
| Windows | result on the Windows build above |
| Linux | result on the Linux build in the `serapis-m0-linux` VM |

`crosvm version` returns `crosvm 0.1.0` on both OSes. There is no `--version`; using it
produces `arg parsing failed: Unrecognized argument: --version` (exit code 35) on both Windows
and Linux.

Important correction: the Windows binary does have a `run` subcommand. The `run-mp`,
`run-main`, and `run-slirp` subcommands also exist on Windows but do not appear in the Linux
subcommand list (`balloon`, `balloon_stats`, `balloon_ws`, `battery`, `create_qcow2`,
`device`, `disk`, `gpu`, `snd`, `make_rt`, `resume`, `run`, `stop`, `suspend`, `swap`).

## 2. Flags used by Serapis

| Flag | Accepted form | Source | Windows | Linux |
|---|---|---|---|---|
| kernel | positional, last argument: `run <option> KERNEL` | help, parser | present | present |
| `--initrd` | `--initrd PATH`, `-i` | help, parser | present | present |
| `--block` | `--block path=PATH`, `-b` | help, parser | present | present |
| `--params` | `--params "a b c"`, `-p`, repeatable | help, parser | present | present |
| `--mem` | `--mem size=N` (MiB) | help, parser | present | present |
| `--cpus` | `--cpus num-cores=N` | help, parser | present | present |
| `--serial` | `--serial hardware=virtio-console,num=N,name=TAG,type=file,path=PATH`, repeatable | help, parser | present | present |
| `--socket` | `--socket PATH`, `-s` | help, parser | present | present |
| `--gpu` | `--gpu backend=gfxstream` or `backend=2d` | help, parser | present | present (`backend=2d` and `backend=gfxstream` parse successfully) |
| `--shared-dir` | `--shared-dir DIR:TAG:type=fs` (colon-separated) | help, parser | absent (`Unrecognized argument`) | present (parses successfully) |
| `--virtio-snd` | `--virtio-snd backend=null` (Linux sink) / `backend=file` (Linux playback) | help, parser, code | **must not be sent**: the parser accepts it, then device creation fails; WHPX `Default` relies on crosvm's automatic vhost-user snd and explicit `Null` is rejected before launch ([ADR-0028](../adr/0028-windows-audio-transport.md)) | present (`backend=null` parses; `backend=cras` is rejected with `Backend is not implemented` on the default build) |

Parser evidence:
- Windows: the full argv with all five consoles, an 8250 serial, `--block`, `--mem size=3072`,
  `--cpus num-cores=4`, and `--gpu backend=gfxstream` passes parsing and stops at
  `exiting with error ...: no enabled hypervisor`.
- Linux: the full argv from `LaunchSpec::argv()` passes `cli_conformance` (`1 passed`), and a
  manual test with `--gpu backend=2d`, `--gpu backend=gfxstream`, `--virtio-snd backend=null`,
  and `--shared-dir /tmp:/mnt:type=fs` passes parsing until it fails to open
  `/nonexistent-initrd` (exit code 1). `--audio null` is rejected (exit code 35).

### 2.1 Flags and forms added in M1

These are emitted by `LaunchSpec::argv()` and were accepted by the pinned binary during the M1
supervisor boots (a parse failure would have stopped crosvm before `boot_completed`). They
belong here so the "only permission" rule above stays true.

| Flag or form | Emitted as | Note |
|---|---|---|
| `--no-usb` | `--no-usb` | the image needs no USB controller |
| `--no-smt` | `--no-smt` | the image runs per core |
| `--vsock` | `--vsock cid=N` | only when `vsock_cid` is set; debug only, not the control path ([ADR-0004](../adr/0004-hvc-control-channel.md)) |
| `--serial` two-way | `...,type=unix-stream,path=PATH,input-unix-stream` | hvc3, the RPC channel |
| `--serial` stream | `...,type=unix-stream,path=PATH` | hvc4, the event channel |
| `--serial` sink | `...,type=sink` | holds a port number without a path |
| raw serial `earlycon` | `hardware=serial,type=file,path=PATH,earlycon=true` | early kernel output |
| virtio-console `console` | `...,console=true` | marks hvc0 as the kernel console |
| `--display-window-keyboard` | `--display-window-keyboard` | captures the keyboard from crosvm's display window (Windows display input) |
| `--display-window-mouse` | `--display-window-mouse` | captures mouse drags from crosvm's display window; they reach the guest as touch events only with a multi-touch device |
| `--input` multi-touch | repeated `--input multi-touch[path=display]` | adds one `Crosvm Virtio Multitouch Touchscreen N` per display; patch `0003` derives each device's axis size from its scanout display, and the agent associates each device with its display ([ADR-0018](../adr/0018-m3-focus-and-display-input.md)) |

## 3. Flags that must not be used

| Old flag | Why | Evidence |
|---|---|---|
| `--kernel PATH` | the kernel is positional; `--kernel` is unknown | `cmdline.rs:1378`; the parser rejects unknown arguments |
| `--disk PATH`, `--rwdisk`, `--rwroot` | marked `(DEPRECATED): Use --block.` | `run --help` lines 151, 409, 390 |
| `--virtio-console PATH` | no such flag exists at all | `run --help` (0 occurrences); `cmdline.rs:1876` |
| `--gpu gfxstream` | a bare value is not `key=value`; the parser requires `backend=` | `run --help` line 219 |
| `--net slirp` | `--net` accepts only `tap-name`, `tap-fd`, or the `host-ip`/`netmask`/`mac` triplet; and this flag is `cfg(unix)` | `cmdline.rs:1528`; 0 occurrences in Windows `run --help` |
| `--shared-dir` | `cfg(any(target_os = "android", target_os = "linux"))`; the Windows binary rejects it | `cmdline.rs:1883`, `1967`; parser: `Unrecognized argument: --shared-dir` |
| `--audio null` | there is no `--audio` flag; use `--virtio-snd backend=null` | parser: `Unrecognized argument: --audio` |
| `--version` | does not exist; the version comes from the `version` subcommand | parser, exit code 35 |

## 4. The five `hvc0`-`hvc4` channels

`--serial` is the only path. Each channel becomes one pair:

```text
--serial hardware=virtio-console,num=<N>,name=hvc<N-1>,type=file,path=<PATH>
```

| Claim | Evidence | Status |
|---|---|---|
| `num` is 1-based; the guest uses `hvc{num-1}` | `arch/src/serial.rs:214` (`format!("hvc{}", num - 1)`) | verified in the guest 2026-12-02: `num=19` carried the sensors `list-sensors` frame into `/dev/hvc18` |
| `num=5` is accepted | parser: an argv with `num=5` stops at "no enabled hypervisor", not at the argument | measured on Windows |
| `num=9` is accepted too | the parser does not restrict it; the help text `num=(1,2,3,4)` is documentation only | measured on Windows |
| `type=file` + `path=` works across OSes | `devices/src/serial_device.rs:273` (`open_file_or_duplicate`) | code |
| `type=file,input=` gives a two-way channel | crosvm opens `path` for guest output and `input` for host input | measured 2026-12-02 with a FIFO pair and a guest writer |

Consequence for ADR-0004: the five-channel mechanism is still possible, but the guest device number
follows the **port order**, not `num` on its own. crosvm advertises one virtio-console port per
`--serial hardware=virtio-console` entry, and the kernel numbers them `hvc0`, `hvc1`, ... in that
order. A port exists at `/dev/hvc13` only if at least thirteen other virtio-console ports are
advertised before it. Measured 2026-12-02: with five console ports the guest only had `hvc0` to
`hvc4`; with twenty ports the sensors HAL found `/dev/hvc18`. Task 6 must create every port up to
the highest number it needs before it relies on a `/dev/hvcN` name.

Another limit: `name=` is only a tag; do not rely on it as a device name.

### 4.1 Windows serial types

On the Windows build the two-way console type is `type=namedpipe` (`SerialType::SystemSerialType`),
not `type=unix-stream`, which is `#[cfg(unix)]`. crosvm creates a named-pipe **server** (single
instance, `PIPE_REJECT_REMOTE_CLIENTS`) whose name must be `\\.\pipe\<name>`, and the host connects
as a client. The start order is therefore the reverse of Linux: on Linux the host binds and crosvm
connects; on Windows crosvm serves the pipe and the host connects
([ADR-0014](../adr/0014-windows-transport.md)). `type=file` is append-only and is not a live stream.

## 5. Findings that change design assumptions

| Assumption | Reality on this pin | Impact |
|---|---|---|
| `--net slirp` gives NAT | `--net` needs a TAP device that already exists (root/`CAP_NET_ADMIN`), and there is none on Windows; built-in slirp is Windows only and runs as a `run-slirp` process by the broker | The "slirp NAT" policy has to be decided in the supervisor layer. `LaunchSpec` deliberately does not send `--net`. |
| `--sound` enables virtio-snd | `--sound PATH` is a VioS server socket; built-in virtio-snd uses `--virtio-snd` (`backend=null` and `backend=file` are accepted; `backend=cras` needs a CRAS-enabled build) | Use `--virtio-snd` for Linux audio, never `--sound` and never `--audio`. On Windows Serapis never sends `--virtio-snd`: WHPX `Default` uses crosvm's automatic vhost-user snd path and explicit `Null` is rejected before launch ([ADR-0028](../adr/0028-windows-audio-transport.md)) |
| an audio flag makes Windows audio usable | `--virtio-snd backend=winaudio` is accepted by the parser but `device_virtio_snd/src/lib.rs:73-77` answers `snd device not supported on Windows`, and `run-mp` exits with `0xe0000097` before the kernel starts. With no audio flag the broker logs `[Card 0] vhost-user snd device ready` and the guest registers 16 `virtio-snd` cards; a probe `AudioTrack` played 240,000 frames of 48 kHz stereo S16 and host `win_audio` initialized WASAPI on Realtek in 1,055 ms with 0 host underruns ([evidence](../evidence/2026-12-21-windows-audio-default-path.md)) | Windows playback-only audio works through the automatic vhost-user snd + `win_audio` path; human-audible confirmation was not observed in the automated spike, and `audio-device-mode=one-global` playback remains a follow-up ([ADR-0028](../adr/0028-windows-audio-transport.md)) |
| `--shared-dir` exists on every OS | `cfg(android, linux)` only | Without virtio-fs on Windows, folder sharing to the guest has to use another mechanism, or Windows waits for another backend. `validate()` rejects this combination explicitly. |
| Windows uses `run-mp` | `run` is available, but `run --block` panics on Windows (`src/sys/windows.rs:435`: a block device needs the broker) | `run-mp` is the Windows runner; `LaunchSpec::argv()` emits it for `Backend::Whpx`. M0 used `run` only because it booted without a block device at first. |
| `--gpu backend=gfxstream` or `backend=3d` gives host graphics on Windows | The parser accepts both values, but the pinned binary exits at device creation with `failed to build rutabaga invalid rutabaga build parameters` / `failed to initialize gpu frontend`. Only `backend=2d` initializes. The PE import table has no `gfxstream_backend`, `vulkan-1`, `d3d11`, or `dxgi` ([evidence](../evidence/2026-12-14-windows-crosvm-presenter.md)) | Windows host GPU graphics are unavailable on this pin; the 2D CPU/GDI presenter does show a visible guest window in `guest` mode ([follow-up evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter-followup.md)), while `GpuMode::Host` cannot work until crosvm is rebuilt with a working gfxstream/Vulkan presenter and `serapis-hypervisor` refuses it on WHPX before launch ([ADR-0007](../adr/0007-window-ownership.md)) |
| `--socket PATH` takes a file path on every OS | on Windows it must be a named pipe (`\\.\pipe\...`); a file path fails with `failed to create control server ... os error 123` | the supervisor passes a pipe name on Windows and a file path on Unix. |
| `--initrd vendor_boot.img` boots the Android guest | Cuttlefish x86_64 uses `--bios=bootloader.crosvm` (U-Boot 2024.04) and no kernel or initrd flag | A direct kernel boot path has to be built and measured before Task 8 can pass. |
| a composite disk is a disk image | it is a 965 byte protobuf descriptor naming other files; crosvm reads it only when built with `composite-disk`, which is not a default feature | The pinned build must enable the feature, or crosvm treats the descriptor as a 965 byte raw disk. |
| AVB lock state is local to the guest | U-Boot asks a host service on virtio-console 11 and blocks for an 8 byte reply; Cuttlefish answers with a TPM backed `secure_env` | The U-Boot path imports Cuttlefish host services and is not a shipping dependency. |

| a rebuild of the pin with `vulkan_display` or `gfxstream_display` presents the guest window | `vulkan_display` compiles (503 s) but crosvm never constructs `VulkanCreateParams` and never calls `GuiWindow::show()`, so the window stays hidden and the presenter is never entered; `gfxstream_display` does not link without `gfxstream_backend.lib`, and `gfxstream` fails in the `rutabaga_gfx` build script ([evidence](../evidence/2026-12-15-windows-crosvm-presenter-build-spike.md)) | A Vulkan/gfxstream Windows presenter still needs a crosvm source change or a gfxstream plus aemu build, not just a feature flag; ADR-0007 accepted the 2D CPU/GDI presenter for Windows/WHPX ([ADR-0007](../adr/0007-window-ownership.md)) |

### 5.1 Composite disks (measured 2026-12-02)

`--block` also accepts a composite descriptor. The format is the magic `composite_disk\x1d`
followed by a protobuf `CompositeDisk` (`version`, repeated `ComponentDisk`, `length`), where each
component names a file and its guest offset. `tools/m0/composite_disk.py` reads and writes it and
reproduces the Cuttlefish descriptor byte for byte from the AOSP GPT header.

Build with the feature explicitly, because `default` does not include it:

```bash
cargo build --release --features gfxstream,gfxstream_display,x,composite-disk
```

The tell for a build without it is a log line that reports the descriptor size, not the virtual
size:

```text
disk: disk size 965
device_virtio_block: Disk size 965 is not a multiple of block size 512; ...
```

## 6. Reproduction commands

```powershell
$exe = '<crosvm-build>\target\debug\crosvm.exe'
& $exe version
& $exe run --help  > run\crosvm-run-help.txt
& $exe run-mp --help > run\crosvm-run-mp-help.txt
```

Parser test without a hypervisor (expected failure: `no enabled hypervisor`):

```powershell
& $exe run --initrd initramfs.img --block path=super.img `
  --params 'console=hvc0' --mem size=3072 --cpus num-cores=4 `
  --serial hardware=virtio-console,num=1,name=hvc0,type=file,path=hvc0.log `
  --serial hardware=serial,type=file,path=serial.log `
  --socket crosvm.sock kernel
```

On the Linux host (`serapis-m0-linux`), two binaries have been verified: the base build
(`cargo +stable build --release`, `820` lines of `run --help`, `crosvm version` =
`crosvm 0.1.0`) and the gfxstream build (`--features gfxstream,gfxstream_display,x`). The
gfxstream build fails on `gfxstream_backend.pc` until `gfxstream`/`minigbm` are installed; see
`docs/evidence/2026-12-01-m0-linux.md`.

The following six flags are only meaningful on the Linux build and must not be assumed to
exist on Windows. The ones that matter for the window: `--x-display` binds the X11 backend,
and `--gpu-render-server` is required when the GPU runs inside a sandbox.

| Flag | Accepted form | Source | Measured note |
|---|---|---|---|
| `--x-display` | `--x-display :99` | help | X11 display name. Without the flag, crosvm still tries `$DISPLAY` and then falls back to `DisplayBackend::Stub` (`src/crosvm/sys/linux/gpu.rs:127-130`), with no window and no error message |
| `--gpu-render-server` | `--gpu-render-server path=PATH` | help, code | "Implicit launch is not allowed when sandboxed" (`gpu.rs:122-125`); this build does not produce a separate render server binary |
| `--disable-sandbox` | `--disable-sandbox` | help | Without a jail, gfxstream loads the host GLES directly |
| `--gpu` `displays=` | `--gpu "displays=[[mode=windowed[720,1280]]],backend=2d"` | help | Host window size. The `GpuDisplayParameters` default is `1280x1024` (`vm_control/src/gpu.rs:19-20`) |
| `--net` `tap-fd` | `--net tap-fd=N` | help, parser | Tested for ADR-0008 (see the ADR), not for M0 |
| `--shared-dir` | see the §2 table | help | Linux only |


Automated conformance test (running the binary, not guessing):

```bash
SERAPIS_CROSVM_BIN=~/src/crosvm/target/release/crosvm \
  cargo test -p serapis-hypervisor --test cli_conformance -- --ignored
```

This test has a negative control on Windows: `--shared-dir` must be rejected by the parser, so
the test cannot pass just by checking nothing.

## 7. History

| Date | Change |
|---|---|
| 2026-12-01 | Created from Windows `run --help`, `run --version` (absent), and the parser test without a hypervisor |
| 2026-12-01 | Linux column filled from measurements of the `~/src/crosvm/target/release/crosvm` binary in an Ubuntu 24.04 VM (`serapis-m0-linux`) |
| 2026-12-01 | The `--features gfxstream,gfxstream_display,x` build succeeded after `minigbm`+`gfxstream` were installed; the Linux-only flag table (`--x-display`, `--gpu-render-server`, `--disable-sandbox`) was added |
| 2026-12-05 | Added the M1 flags and console forms the code emits (section 2.1) so the "only permission" rule holds ([ADR-0012](../adr/0012-rpc-wire-format.md)) |
| 2026-12-07 | Windows release build recorded: crosvm 0.1.0 from pin `80376d9`, built with VS 2022 Community and the local cmake/ninja/protoc, `--no-default-features --features "audio,balloon,document-features,gpu,qcow,usb,libvda-stub,virtio_wl,whpx,composite-disk"` (net and slirp excluded per the M0 crash); `run --help` captured to `run/crosvm-win-run-help.txt`; section 4.1 records that Windows two-way consoles are `type=namedpipe` | Windows plan P0.2 ([ADR-0013](../adr/0013-windows-first-v0.1.0-alpha.md)) |
| 2026-12-09 | `--virtio-snd` measured on Windows: parses, then `failed to create virtio device / snd device not supported on Windows` (`0xe0000097`). Without the flag the broker creates the device; the guest's card state was recorded as no card. Section 2 and 5 corrected ([evidence](../evidence/2026-12-09-windows-audio.md), [ADR-0015](../adr/0015-windows-audio.md)). The card state is now **not established**: the `No soundcards found` line predates `vendor_dlkm`, where `virtio_snd.ko` loads ([diagnosis](../evidence/2026-12-14-windows-audio-diagnosis.md)) | audio gate G2 |
| 2026-12-14 | Windows display backends measured: the parser accepts `2d`/`3d`/`gfxstream`, but only `2d` initializes; `3d` and `gfxstream` exit at rutabaga init, and the PE imports have no gfxstream/Vulkan/D3D/DXGI runtime ([evidence](../evidence/2026-12-14-windows-crosvm-presenter.md)); the reproduction command now uses a `<crosvm-build>` placeholder instead of a host-specific path | ADR-0007 binary-capability audit |
| 2026-12-15 | Windows build capability measured from source: `vulkan_display` compiles in 503 s but is inert at the pin, and `gfxstream`/`gfxstream_display` fail in the `rutabaga_gfx` build script and at `LNK1181` for `gfxstream_backend.lib` ([evidence](../evidence/2026-12-15-windows-crosvm-presenter-build-spike.md)) | ADR-0007 rebuild evaluation |
| 2026-12-16 | 2D CPU/GDI presenter measured on the patched Windows crosvm: visible 720x1080 guest window, idle p95 4.1-5.5 ms in three clean runs, non-black resize 3/3, keyboard counter 1-4; ADR-0007 accepted Path A with the 2D presenter for Windows/WHPX ([evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter-followup.md)) | ADR-0007 verdict |
| 2026-12-21 | Windows audio spike: default vhost-user snd + `win_audio` path registers 16 `virtio-snd` cards and initializes WASAPI without an audio flag; `--virtio-snd` still must not be sent, WHPX `Default` emits no audio flag, and explicit `Null` is rejected before launch ([evidence](../evidence/2026-12-21-windows-audio-default-path.md), [ADR-0028](../adr/0028-windows-audio-transport.md)) | ADR-0028 Build change |
