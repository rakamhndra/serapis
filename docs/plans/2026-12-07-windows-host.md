# Windows host guide (v0.1.0-alpha)

**Status:** superseded (2026-12-14). This is the M0 build guide; use the alpha quickstart for
current instructions. The Windows sensors responder is built into `serapis-supervisor.exe`, so
`tools/m0/sensors_host_win.py` is historical.

Machine requirements and bootstrap steps for the Windows host that builds and runs the first
alpha ([ADR-0013](../adr/0013-windows-first-v0.1.0-alpha.md),
[Windows plan](2026-12-07-windows-v0.1.0-alpha.md)).

Run `tools/windows/preflight-windows.ps1` at any point; it changes nothing and prints PASS/FAIL.

## 1. Requirements

| Item | Value |
|---|---|
| OS | Windows 10 22H2 (build 19045) or Windows 11, x64 |
| CPU | hardware virtualization, exposed by firmware |
| Hypervisor | Windows Hypervisor Platform **and** Virtual Machine Platform enabled |
| RAM | 8 GB minimum; 16 GB recommended (the guest gets 2-4 GB) |
| Disk | 20 GB free; the pinned super image alone is several GB |
| GPU | any DirectX 11 GPU; the alpha uses the 2D/software backend, so no Vulkan passthrough is needed |

## 2. Enable the hypervisor features

`dism` and the optional-feature cmdlets need an elevated prompt:

```powershell
dism /online /enable-feature /featurename:HypervisorPlatform   /all /norestart
dism /online /enable-feature /featurename:VirtualMachinePlatform /all /norestart
# reboot, then check:
(Get-CimInstance Win32_ComputerSystem).HypervisorPresent   # True
```

VirtualBox cannot own VT-x while WHPX is active, so the old nested VM path stays retired
([ADR-0013](../adr/0013-windows-first-v0.1.0-alpha.md)).

## 3. Toolchain

Rust and git are already present on the reference machine. Install the rest (adjust the package
IDs to the local package manager; the names below are the common ones):

| Tool | Why | Example |
|---|---|---|
| MSVC C++ build tools | crosvm and its dependencies compile C/C++ | Visual Studio Build Tools, "Desktop development with C++" |
| `cmake` | crosvm build | `winget install Kitware.CMake` |
| `ninja` | crosvm build | `winget install Ninja-build.Ninja` |
| `protoc` | the composite-disk feature generates protobuf (M0 finding) | the `protobuf` release archive |
| Android SDK | build-tools 35.0.0 and platform 35, for the mini APK | Android Studio or the command-line tools |
| Python 3 | the sensors host and the doc checkers | `winget install Python.Python.3.12` |

Set `ANDROID_HOME` to the SDK root and add `build-tools/35.0.0` and `platform-tools` to `PATH`.

## 4. crosvm for Windows

```powershell
git clone https://github.com/google/crosvm  $HOME\src\crosvm
cd $HOME\src\crosvm
git checkout 80376d9fc557e3d6a43de84f43a93e49e535d5dd

# The default features include net and slirp, which crash on this pin (M0 Windows evidence).
# Keep the default set minus net/slirp, then add whpx and composite-disk.
cargo build --release --no-default-features --features "audio,balloon,document-features,gpu,qcow,usb,libvda-stub,virtio_wl,whpx,composite-disk"

# Confirm the binary and record its help for docs/reference/crosvm-flags.md.
$exe = "$HOME\src\crosvm\target\release\crosvm.exe"
& $exe version
& $exe run --help | Out-File run\crosvm-win-run-help.txt
```

A gfxstream build is the stretch goal, not a gate ([ADR-0013](../adr/0013-windows-first-v0.1.0-alpha.md));
attempt it separately and record the outcome.

## 5. Build the boot disk and boot the guest

Cuttlefish's `assemble_cvd` refuses to run without KVM, so on Windows the GPT disk is built from
the extracted images by the standard-library tool `tools/m0/build_gpt_disk.py` (no WSL and no
`sgdisk`). Prepare the two raw inputs and build the disk:

```powershell
# super.raw: 8 GiB raw (serapis-m0 image build writes it, or `simg2img super.img super.raw`)
python tools\m0\build_gpt_disk.py --images cf-img --super super.raw --out gpt.raw
```

The tool writes all 19 by-name partitions, including `frp`, which `PersistentDataBlockService`
opens at boot. `userdata` and `metadata` are left blank on purpose; the guest formats them on the
first boot. Then boot with `run-mp` (the single-process `run --block` panics on Windows), an
`initrd`, the M0 `--params`, port 19 named-pipe wired to `tools/m0/sensors_host_win.py`, and
`--gpu backend=2d`. The guest reaches `sys.boot_completed=1`.

## 6. Where the guest agent is built

The Kotlin guest agent and the image tooling need Linux tooling and `mkfs.erofs`. The Windows
host runs no Linux build; name a Linux build host (a WSL2 distribution is not enough for KVM, but
it is enough for the APK and the image). Record that host in this file when it is chosen.

## 7. Troubleshooting

| Symptom | Cause | Fix |
|---|---|---|
| `preflight` fails `hypervisor (WHPX)` | the features are enabled but the machine has not rebooted | reboot, then re-run the script |
| `preflight` fails `cpu virtualization` | virtualization is off in firmware | enable VT-x in the UEFI settings |
| crosvm stops at `no enabled hypervisor` | WHPX is not running for this process | confirm `HypervisorPresent=True` and run from a normal (non-sandboxed) shell |
| `protoc` not found during the crosvm build | the composite-disk feature needs it (M0 finding) | install `protoc` and add it to `PATH` |
| `system_server` is killed and zygote crash-loops, `Service PersistentDataBlockService init timeout` | the GPT has no `frp` partition, which the service opens at boot | build the disk with `tools/m0/build_gpt_disk.py`, which includes `frp` |
| `vdc cryptfs init_user0` fails and the guest reboots into recovery, `init_user0_failed` | `userdata` was filled with the shipped `userdata.img`, an Android sparse image, not a filesystem | leave `userdata` blank; the guest formats it on first boot |
| `run --block` panics at `src/sys/windows.rs:435` | the block device needs the broker on Windows | use `run-mp` |
