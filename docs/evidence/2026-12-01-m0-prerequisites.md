# M0: environment prerequisites

**Date:** 2026-12-01
**Purpose:** decide whether the available machine meets §0 of the M0 plan **before** task 1
runs. This file exists because §0 does not name its output file; without a record, the
prerequisite check becomes a conversation instead of evidence.

Host-specific paths are shown as placeholders; they were elided on 2026-12-14.

## 1. Windows machine identity

| Item | Value | Command |
|---|---|---|
| OS | Microsoft Windows 10 Pro, version 22H2, build 19045.2965 | `Get-CimInstance Win32_OperatingSystem` |
| CPU | Intel Core i5-8350U, 4 cores / 8 threads, 1.70 GHz | `Get-CimInstance Win32_Processor` |
| RAM | 7.8 GB | same |
| GPU | Intel UHD Graphics 620 (integrated) | `Get-CimInstance Win32_VideoController` |
| GPU driver version | 31.0.101.2141, dated 2026-03-30 | same |
| Disk C: | 85.2 GB free of 237.8 GB | `Get-PSDrive C` |
| Display | 1536×864, one monitor | `[System.Windows.Forms.Screen]::AllScreens` |

## 2. §0.2 table: the Windows machine

| Requirement | Measured | Status |
|---|---|---|
| Windows 10 22H2+ or Windows 11 22H2+ | Windows 10 Pro 22H2, build 19045.2965 | Passed: Windows 10 is in scope (ADR-0011) |
| Windows Hypervisor Platform enabled | `HypervisorPresent = False`; service `HvHost` is `Stopped`; `Get-WindowsOptionalFeature` refuses without elevation | **FAILED**: not enabled yet |
| Virtualization enabled in BIOS | `VirtualizationFirmwareEnabled = True`, `VMMonitorModeExtensions = True` | Passed |
| Visual Studio Build Tools 2022 + C++ workload | Visual Studio 2022 Community with the `VC.Tools.x86.x64` component | Passed |
| LLVM (libclang) for `bindgen` | `clang` is not on PATH; not in the three usual install locations; `LIBCLANG_PATH` is empty | **FAILED** |
| Disk space ≥ 40 GB | 85.2 GB free | Passed |

Also measured because later tasks need them:

| Item | Value | Status |
|---|---|---|
| `rustc` / `cargo` | 1.100.0 | Passed |
| `python` | 3.15.2 | Passed |
| `git` | 2.56.0.windows.4 | Passed |
| `adb` | 1.0.41 | Passed |
| Shell privileges | not Administrator | Blocks feature activation and LLVM installation |

## 3. §0.1 table: the Linux machine

At the first check there was no Linux host and no WSL installed. After that, a local Linux VM
`serapis-m0-linux` was prepared in VirtualBox 7.2.22r175245 with nested virtualization
(`--nested-hw-virt on`, `--paravirtprovider kvm`, NAT SSH `127.0.0.1:2222`).

| Requirement | Measured | Status |
|---|---|---|
| OS & kernel | Ubuntu 24.04.5 LTS (`6.8.0-147-generic` `x86_64`) | Passed |
| CPU | Intel Core i5-8350U, 4 vCPU, `vmx` enabled inside the VM | Passed |
| `/dev/kvm` | `crw-rw---- root kvm`; `test -r /dev/kvm && test -w /dev/kvm` -> `ok` | Passed |
| RAM | 3.8 GiB visible (`4096 MB` allocated) + 4.0 GiB `/swapfile` | **Note**: < 16 GB; guest `--mem` lowered to `2048` |
| Disk space | 65 GB free in `/home/serapis/serapis` (VDI 80 GB) | Passed |
| Tools | `git 2.43.0`, `curl 8.5.0`, `python3 3.12.3`, `cargo 1.100.0`, `adb 1.0.41`, `socat`, `xdotool`, `import`, `clang 18` | Passed |
| GPU / Display in the VM | `InnoTek Systemberatung GmbH VirtualBox Graphics Adapter`; only `/dev/dri/card0` (no `renderD128`) | **Limited**: no Vulkan passthrough for Intel UHD 620 for Task 8 |

Evidence: `bash ./tools/m0/preflight-linux.sh` exits `0` ("The host is ready for M0 Task 1", the
script's own wording) and `cargo xtask ci` exits `0` inside the VM `serapis-m0-linux`.

## 4. Prerequisite verdict

| Column | Verdict | Basis |
|---|---|---|
| Linux | **Conditional pass (Tasks 1-7 ready; Task 8 limited)** | the VM `serapis-m0-linux` meets `/dev/kvm`, disk, and tools; RAM is capped at `--mem 2048` and there is no GPU passthrough for Vulkan `gfxstream` |
| Windows | **Cannot start (WHPX execution)** | the base `crosvm.exe` build exists, but WHPX is not enabled and the shell has no right to enable it |

M0 Linux has started through the `serapis-m0-linux` VM. These requirements remain open for
Windows WHPX execution (Tasks 10-11) and a full Linux host GPU measurement (Task 8):

1. **Enable Windows Hypervisor Platform.** Needs an Administrator shell and one reboot.
   The command is `Enable-WindowsOptionalFeature -Online -FeatureName HypervisorPlatform -All`.
2. **Install LLVM** if a crate with `bindgen` is ever built on Windows (`LIBCLANG_PATH` to its `bin` folder).
3. **A Linux host with a Vulkan GPU (for a full Task 8)** if the VirtualBox VM does not pass
   host GPU acceleration through to `/dev/dri/renderD128`.

## 5. Note on Windows 10

The §0.2 plan now accepts Windows 10 22H2+ or Windows 11 22H2+. This machine is Windows 10
22H2, so it satisfies the prerequisite. The remaining differences:

| Aspect | Impact on M0 |
|---|---|
| Windows Hypervisor Platform | the API exists in Windows 10 1803+ and this machine is 22H2, build 19045 |
| Graphics driver model | the Intel UHD 620 driver for Windows 10 no longer receives new features |
| Release target | the design document targets Windows 10/11; numbers from Windows 10 build 19045 apply to Windows 10 |

So if M0 Windows runs on this machine, the result is recorded as **"measured on Windows 10,
build 19045"**. It is evidence for the Windows 10 part of the target. It is not evidence for
Windows 11, which still needs its own run in v1.5.

## 6. crosvm clone: dead URL, mirror, and pin

### 6.1 First failure

```text
error: 24048 bytes of body are still expected
fetch-pack: unexpected disconnect while reading sideband packet
fatal: early EOF
fatal: fetch-pack: invalid index-pack output
```

Git removed the destination directory after the failure. The connection dropped at the end of
the download; configuration played no part in it.

### 6.2 The URL in the plan points to a mirror that is already dead

Checking the remote refs explains why the next clone produced the wrong tree:

| Ref in `chromium.googlesource.com/chromiumos/platform/crosvm` | Value | Note |
|---|---|---|
| `HEAD` (symref) | `refs/heads/chromeos` | not `main` |
| `refs/heads/chromeos` | `01cfef9141d94c35d2d529386242ab2f5638cccf` | still updated |
| `refs/heads/main` | `ed7d455a4364671d8dfaf2d3e65d25128861f650` | **frozen 2022-07-14**, "Switch main crosvm repo" |

`git clone --branch main` from that URL therefore produces a 2022 tree without `gfxstream` or
`whpx`. The correct URL is `chromium.googlesource.com/crosvm/crosvm`, whose `HEAD` points at
`refs/heads/main` and matches `github.com/google/crosvm`.

### 6.3 The clone that worked

| Item | Value |
|---|---|
| Command | `git -c http.version=HTTP/1.1 clone --depth 1 --single-branch --branch main https://github.com/google/crosvm <crosvm-tree>` |
| Commit | `80376d9fc557e3d6a43de84f43a93e49e535d5dd` |
| Commit date | 2026-11-30 18:25:39 -0800 |
| Size | 19.4 MB (shallow) |
| `rust-toolchain` | 1.88.0 |
| Pin status | **working pin**: valid once the binary builds from this tree |

Three changes from the first attempt: the correct URL, `--depth 1` to keep the download
short, and `http.version=HTTP/1.1` to avoid HTTP/2 trouble on this link.

### 6.4 The crosvm binary does not need LLVM

An earlier prerequisites note named LLVM for `bindgen`. Checking the tree shows:

| Evidence | Meaning |
|---|---|
| `crosvm_control/build.rs` uses `cbindgen`, not `bindgen` | that crate does not need libclang |
| `bindgen` appears only in `crosvm_control/Cargo.toml` and `media/ffmpeg/Cargo.toml` | neither is a dependency of the `crosvm` binary |
| `crosvm_control` is in `[workspace.dependencies]` and unused by `src/` | `cargo build --bin crosvm` does not pull it in |

So `--features whpx` can be tried without LLVM. If `crosvm_control` is built later, libclang
is available without Administrator through `pip install --user libclang`
(`...\site-packages\clang\native\libclang.dll`), then set `LIBCLANG_PATH` to that folder.

### 6.5 Consequence for Task 2

AOSP images are several gigabytes. A download that cannot survive a drop fails the same way
as the first clone. Use a tool that can resume (`curl -C -` or `wget -c`), and record the
build ID only after the download finishes whole.

## 7. History

| Date | Change |
|---|---|
| 2026-12-01 | First check; three prerequisites fail, M0 has not started |
| 2026-12-01 | crosvm clone dropped; candidate SHA recorded via `git ls-remote`, pin waits for the Linux host |
| 2026-12-01 | old URL proven a dead mirror; re-clone from `crosvm/crosvm` succeeded at `80376d9`; LLVM not needed for the crosvm binary |
| 2026-12-03 | Windows support widened to Windows 10 22H2+ or Windows 11 (ADR-0011); the measured Windows 10 machine now passes the OS prerequisite |
| 2026-12-03 | Nested KVM works again in `serapis-m0-linux` after Hyper-V was turned off on the host; `/dev/kvm` is writable and the control probe passes ([VMM control evidence](2026-12-01-m1-vmm-control.md)) |
