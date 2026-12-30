# M0 plan: feasibility spike

> **Historical status note:** this is the historical Linux/KVM feasibility plan and its dead Linux start steps are not current guidance.
> Later work moved to Windows/WHPX and the current plan is [2026-12-29-v0.6.0-alpha-native-ui.md](2026-12-29-v0.6.0-alpha-native-ui.md).

> **For the person executing this:** work through the tasks in order, tick the boxes, and do not
> skip a task that fails. Every task ends with a commit. If a task fails, record the hypothesis
> and stop that milestone: do not continue to the next task on a foundation that is not
> proven.

**Goal:** prove or kill three assumptions that support the whole architecture:
gfxstream can present in a host window, WHPX can boot Android, and the `hvc` channels really are
five separate devices in the guest.

**Architecture:** crosvm runs the GKI kernel + Android 17 x86_64 image. The host controls the VM
through `crosvm_control` (C-ABI), the guest is controlled through `hvc3`. The `adb` path to the
guest (Task 4 was blocked on 2026-12-01) waited for an ADR on the network mechanism because
`--net slirp` does not exist in pin `80376d9`; [ADR-0008](../../docs/adr/0008-network-mechanism.md)
now accepts the Linux path, and the M0 measurement used vsock. There is no vsock on the product
path ([ADR-0004](../../docs/adr/0004-hvc-control-channel.md)).

**Tech stack:** Rust 1.100 (`rust-toolchain.toml`), crosvm (pinned), Android 17 image
`aosp_cf_x86_64_phone`, `adb` platform-tools, Python 3 for the probe.

**Duration:** 10 working days. Two kill criteria of 5 working days each.

---

## 0. Prerequisites

### 0.1 Linux machine

| Requirement | Check | If it fails |
|---|---|---|
| `/dev/kvm` exists and can be opened | `ls -l /dev/kvm` then `test -r /dev/kvm && test -w /dev/kvm && echo ok` | enable VT-x/AMD-V in the BIOS; add the user to the `kvm` group |
| host RAM ≥ 16 GB | `free -g` | lower the guest `--mem` to 2048 and record it as a limitation |
| disk space ≥ 60 GB | `df -h ~` | move `run/` to another disk |
| `cargo`, `git`, `python3` | `cargo --version`, `python3 --version` | install through `rustup` and the distro packages |
| `adb` | `adb version` | download the Android platform-tools |

Linux may be a physical machine, a VM, or WSL2. WSL2 is valid only when
`nestedVirtualization=true` is set in `.wslconfig` and `/dev/kvm` appears; if it does not appear,
M0 Linux **must** run on a separate machine and that is recorded in the evidence file.

### 0.2 Windows machine

| Requirement | Check | If it fails |
|---|---|---|
| Windows 10 22H2+ or Windows 11 22H2+ | `winver` | update, or use another machine |
| Windows Hypervisor Platform enabled | `Get-WindowsOptionalFeature -Online -FeatureName HypervisorPlatform` | `Enable-WindowsOptionalFeature -Online -FeatureName HypervisorPlatform -All` then reboot |
| Virtualization in the BIOS | Task Manager → Performance → Virtualization: **Enabled** | enable it in the BIOS |
| Visual Studio Build Tools 2022 + C++ workload | `cl.exe` in Developer PowerShell | install the "Desktop development with C++" workload + Windows SDK |
| LLVM (libclang) | `clang --version` | optional for the basic `crosvm.exe` binary (`bindgen` is only present in features such as `media/ffmpeg`, and `crosvm_control` uses `cbindgen`); required only when a feature that pulls in `bindgen` is enabled |
| disk space ≥ 40 GB | `Get-PSDrive C` | move `target/` and `run/` |

### 0.3 Image

Download from <https://ci.android.com>, active branch `aosp-android-latest-release`, target
`aosp_cf_x86_64_only_phone-userdebug` (note: as of 2026-12-01 the `aosp-main` branch on
`ci.android.com` returns `targets: null`, so the artifacts are taken from build
`16968706` on `aosp-android-latest-release`):

| File | Contents |
|---|---|
| `cvd-host_package.tar.gz` | Cuttlefish host binaries, including crosvm and `launch_cvd` |
| `aosp_cf_x86_64_only_phone-img-*.zip` | kernel, `super.img`, `userdata.img`, `vendor_boot.img` |

**Record its build ID.** This image is for local development only and must not enter a
distribution channel (decision D8; the GPL reason is in
[closing the open questions §3](../research/2026-12-01-open-questions.md)).

---

## 1. File map

| File | Task | Contents |
|---|---|---|
| `docs/evidence/2026-12-01-m0-prerequisites.md` | 0 | results of the §0 checks and the verdict on whether to start |
| `docs/plans/2026-12-01-m0-linux-host.md` | 0 | Linux host criteria and how to bootstrap |
| `tools/m0/preflight-linux.sh` | 0 | Linux host checker, does not modify the system |
| `docs/reference/crosvm-flags.md` | 1 | the crosvm flags actually used, copied from `--help` of the pinned binary |
| `docs/evidence/2026-12-01-m0-linux.md` | 2-8, 12 | raw Linux results |
| `docs/evidence/2026-12-01-m0-windows.md` | 9-12 | raw Windows results |
| `docs/evidence/2026-12-01-m0-decision.md` | 13 | gate verdict |
| `tools/m0/crosvm_control_probe.py` | 7 | C-ABI caller through `ctypes` |
| `tools/m0/latency.py` | 12 | processor for `getevent` + `SurfaceFlinger --latency` |
| `run/` | all | raw artifacts, git-ignored |

---

## 2. Measurement rules

1. Every number comes with the command that produced it and the crosvm commit used.
2. Every measurement is run **three times**; report p50, p95, and max, not a single number.
3. Record the machine identity: CPU, RAM, GPU, driver version.
4. Numbers from another machine must not be written as project numbers.
5. GPU failures are classified as **A/B/C/D** before any conclusion is drawn
   ([§1 closing the open questions](../research/2026-12-01-open-questions.md)).
6. No number is written after the gate is decided without marking it as a revision.

---

## 3. Task list

| # | Task | Days | Pass criteria |
|---|---|---|---|
| 1 | Freeze crosvm and record the flags | 0.5 | `docs/reference/crosvm-flags.md` contains the version + flags |
| 2 | Linux baseline with Cuttlefish | 1 | `launch_cvd` reaches the home screen |
| 3 | Replay the crosvm argv by hand | 1 | headless boot without Cuttlefish |
| 4 | `adb` from the host (**blocked**: `--net slirp` does not exist) | 1 | `adb shell getprop sys.boot_completed` = `1` |
| 5 | `screencap` | 0.5 | PNG is not empty |
| 6 | Five `hvc` channels | 0.5 | `/dev/hvc0`-`/dev/hvc4` exist and can be written |
| 7 | `crosvm_control` pause/resume | 0.5 | the C-ABI RPC is answered |
| 8 | gfxstream to a window, fps | 2 | GLES app is visible, fps ≥ 15 |
| 9 | Build crosvm for Windows | 1 | `crosvm.exe` is produced |
| 10 | Headless boot on WHPX | 1 | `boot_completed` = `1` on Windows |
| 11 | gfxstream on WHPX | 2 | hypothesis A/B/C/D is proven, not a guess |
| 12 | Input to frame latency | 0.5 | p50/p95/max recorded for both OSes |
| 13 | Gate verdict | 0.5 | decision file written |

If task 10 fails within 5 working days, the Windows backend moves to QEMU and task 11 is repeated
on QEMU. If task 11 fails within 5 working days, v1 becomes Linux-only.

---

### Task 1: Freeze crosvm and record the flags

**Files:**
- Create: `docs/reference/crosvm-flags.md`
- Create: `run/crosvm-sha.txt` (not tracked by git)

- [x] **Step 1: Clone crosvm and record the commit**

```bash
git clone https://chromium.googlesource.com/crosvm/crosvm ~/src/crosvm
cd ~/src/crosvm
git rev-parse HEAD | tee ~/serapis/run/crosvm-sha.txt
```

Record the SHA that comes out. That SHA goes into `docs/reference/crosvm-flags.md` and into the
evidence file.

> **Do not use `chromium.googlesource.com/chromiumos/platform/crosvm`.** That repository still
> exists, but its `refs/heads/main` froze on 2022-07-14 (commit `ed7d455`, "Switch
> main crosvm repo") and `HEAD` points at `refs/heads/chromeos`. A clone from the old URL produces
> a 2022 tree without `gfxstream` or `whpx`. The correct URL is
> `https://chromium.googlesource.com/crosvm/crosvm` (a mirror of `github.com/google/crosvm`).
> Evidence: [§6 of the prerequisites file](../evidence/2026-12-01-m0-prerequisites.md).

- [x] **Step 2: Build crosvm for Linux**

```bash
cd ~/src/crosvm
cargo build --release --features gfxstream
./target/release/crosvm version
```

Expected: `crosvm 0.1.0`. **There is no `--version`**; the parser rejects that flag
(`arg parsing failed: Unrecognized argument: --version`, exit code 35). If
`--features gfxstream` fails because the gfxstream library is not found, record the error message
exactly, then repeat with `cargo build --release` and write in the evidence file that gfxstream
could not be built. That is a finding, not an administrative failure.

- [x] **Step 3: Record the full help output**

```bash
./target/release/crosvm run --help > ~/serapis/run/crosvm-run-help.txt
wc -l ~/serapis/run/crosvm-run-help.txt
```

- [x] **Step 4: Write `docs/reference/crosvm-flags.md`**

That file contains only the flags the code uses, not the whole help output. Format:

```markdown
# crosvm flags in use

**crosvm commit:** <SHA from step 1>
**Recorded:** 2026-12-01
**Source:** `crosvm run --help`

| Flag | Value | Used for | Note |
|---|---|---|---|
| `KERNEL` (positional) | path | GKI kernel | last argument, not `--kernel` |
| `--initrd` | path | initramfs | |
| `--block` | `path=<path>` | `super.img` | `--disk`/`--rwdisk` are deprecated |
| `--params` | string | kernel cmdline | contains `console=hvc0` |
| `--mem` | `size=MB` | guest RAM limit | |
| `--cpus` | `num-cores=N` | vCPU | |
| `--serial` | `hardware=virtio-console,num=N,name=hvc<N-1>,type=file,path=<path>` | one `hvc` channel per flag | `num` is 1-based; the `/dev/hvcN` mapping is **verified in Task 6** |
| `--serial` | `hardware=serial,type=file,path=<path>` | early kernel log | |
| `--socket` | path | `crosvm_control` socket | |
| `--gpu` | `backend=gfxstream` \| `backend=2d` | graphics mode | bare values are rejected |
| `--shared-dir` | path | virtio-fs | Linux/Android only; not present on Windows |
| `--net` | - | **not sent** | crosvm only accepts TAP/host-ip; network policy lives in the supervisor |

The form above has been measured on the Windows binary from the pinned commit; see
`docs/reference/crosvm-flags.md`.
```

- [x] **Step 5: Match the code against the help output**

```bash
cd ~/serapis
cargo test -p serapis-hypervisor
SERAPIS_CROSVM_BIN=~/src/crosvm/target/release/crosvm \
  cargo test -p serapis-hypervisor --test cli_conformance -- --ignored
```

The second test runs the binary and checks that the parser accepts the argv. If there is a flag in
`crates/serapis-hypervisor/src/lib.rs` that is not in the help output, fix `argv()` **and** its
test. Do not add flags that are not in the help output.

- [x] **Step 6: Commit**

```bash
git add docs/reference/crosvm-flags.md
git commit -m "docs: pin the crosvm flags M0 relies on"
```

---

### Task 2: Linux baseline with Cuttlefish

The goal is not to use Cuttlefish. It is to prove that this machine can actually run Android, and
to obtain a **proven crosvm argv** as a reference.

**Files:**
- Create: `docs/evidence/2026-12-01-m0-linux.md`

- [x] **Step 1: Prepare the host package**

```bash
mkdir -p ~/cf && cd ~/cf
tar xf ~/Downloads/cvd-host_package.tar.gz
unzip -o ~/Downloads/aosp_cf_x86_64_phone-img-*.zip
ls boot.img super.img userdata.img vendor_boot.img
```

- [x] **Step 2: Run Cuttlefish**

```bash
cd ~/cf
HOME=$PWD ./bin/launch_cvd --daemon --report_anonymous_usage_stats=n \
  --cpus=4 --memory_mb=3072 --verbosity=debug 2>&1 | tee ~/serapis/run/cf-launch.log
```

- [x] **Step 3: Wait for boot to finish**

```bash
adb devices
adb -s 127.0.0.1:6520 wait-for-device
adb -s 127.0.0.1:6520 shell getprop sys.boot_completed
```

Expected: `1` within < 90 seconds after `launch_cvd` finishes.

- [x] **Step 4: Save the reference crosvm argv**

```bash
grep -o 'crosvm[^"]*run[^"]*' ~/serapis/run/cf-launch.log | head -1 \
  | tee ~/serapis/run/cf-crosvm-argv.txt
```

If the line is not found, look in `~/cf/cuttlefish/instances/*/logs/` and state the path used in
the evidence file. What matters: one complete argv line that is proven to boot.

- [x] **Step 5: Stop it and record**

```bash
cd ~/cf && HOME=$PWD ./bin/stop_cvd
```

Write in `docs/evidence/2026-12-01-m0-linux.md`:

```markdown
## Task 2: Cuttlefish baseline

| Item | Value |
|---|---|
| date | 2026-12-01 |
| image build ID | <fill in> |
| crosvm commit | <fill in from Task 1> |
| CPU / RAM / GPU | <fill in> |
| time to `boot_completed` | <fill in> seconds |
| reference argv file | `run/cf-crosvm-argv.txt` |
```

---

### Task 3: Replay the crosvm argv by hand

**Files:**
- Modify: `docs/evidence/2026-12-01-m0-linux.md`

- [x] **Step 1: Produce a launch plan**

```bash
cd ~/serapis
cargo run -p serapis-hypervisor --bin serapis-m0 -- \
  plan --backend kvm --root ~/serapis/run/m0 --mem 3072 --profile phone
```

Expected: one `crosvm run ...` line printed, and `run/m0/plan.json` written.
If `violation:` is printed, stop and fix `LaunchSpec` first.

- [x] **Step 2: Run without a GPU**

```bash
cd ~/src/crosvm
timeout 180 ./target/release/crosvm \
  run --initrd ~/serapis/run/m0/initramfs.img \
  --block path=~/serapis/run/m0/super.img --params "console=hvc0" \
  --mem size=3072 --cpus num-cores=4 \
  --serial hardware=serial,type=file,path=~/serapis/run/m0/serial.log \
  --serial hardware=virtio-console,num=1,name=hvc0,type=file,path=~/serapis/run/m0/hvc0.log \
  --socket ~/serapis/run/m0/crosvm.sock \
  ~/serapis/run/m0/kernel
```

Run exactly the arguments printed by `serapis-m0 plan`, not the copy above; the line above only
shows the shape. If they differ, `plan.json` is the correct one.

Expected: `serial.log` grows and contains kernel messages. A full boot is not a pass condition at
this step; what is tested is that the kernel accepts the device description.

- [x] **Step 3: Compare against the Cuttlefish argv**

```bash
diff <(tr ' ' '\n' < ~/serapis/run/cf-crosvm-argv.txt | sort) \
     <(tr ' ' '\n' < ~/serapis/run/m0/argv.txt | sort)
```

Write the meaningful differences in the evidence file: which devices Cuttlefish sends that our
plan does not, and the other way round. These differences are the work list for Tasks 4-6.

- [x] **Step 4: Commit**

```bash
git add docs/evidence/2026-12-01-m0-linux.md
git commit -m "docs(m0): record the Linux baseline and argv diff"
```

---

### Task 4: `adb` from the host (measured over vsock; product path in ADR-0008)

This is a gate that was not in the original plan: without `adb` reachable from the host, the M1
developer bridge (ADR-0003) cannot be built. Better to fail here.

**Status: closed for M0 by the vsock measurement; the product path is accepted in ADR-0008 for
Linux and deferred for Windows in ADR-0011.** The old plan assumed `--net slirp`, and that
assumption is wrong on pin `80376d9`:

| Finding | Evidence |
|---|---|
| `--net` only accepts `tap-name`, `tap-fd`, or the `host-ip`/`netmask`/`mac` triplet | `run --help`; `src/crosvm/cmdline.rs:1528` |
| `--net` is not present in the Windows build (`cfg(all(unix, feature = "net"))`) | 0 occurrences in the Windows `run --help` |
| crosvm's built-in slirp is **Windows only** | `net_util/src/slirp/sys.rs:8`: `compile_error!("Unsupported platform (slirp supported only on Windows)")` |
| on Windows, slirp is a separate process run by the broker | the `run-slirp --bootstrap` subcommand |

As a result, `adb` port forwarding cannot be written as a single flag. The options are:

1. **Linux:** TAP + host NAT. Requires `CAP_NET_ADMIN`/root, which conflicts with D5
   (no admin). Only viable if installed as a one-shot helper during installation.
2. **Linux:** an external user-mode NAT (passt or slirp4netns) connected as a
   `vhost-user-net` backend. Needs evidence that crosvm at this pin can use
   `tap-fd` or that backend.
3. **Windows:** the `run-mp` broker path that runs `run-slirp`; port forwarding must be
   configured on the slirp side, not in the `run` CLI.

This decision must not be made by guessing. The order is: Task 2 records how Cuttlefish provides
networking, then a new ADR is written for the v1 network mechanism. Until that ADR exists, Task 4
stays blocked and `LaunchSpec` deliberately does not send `--net`
(locked by the test `argv_never_emits_net_because_crosvm_needs_a_tap`).

Files that will change after the decision: `crates/serapis-hypervisor/src/lib.rs`,
`tests/spec.rs`, `src/bin/serapis_m0.rs`, `docs/evidence/2026-12-01-m0-linux.md`.

- [ ] **Step 1: Measure the Cuttlefish network path** (Task 2)
- [ ] **Step 2: Write the ADR for the v1 network mechanism**
- [ ] **Step 3: Implement according to the ADR, tests first**
- [ ] **Step 4: Prove `adb connect` from the host, record it in the evidence file**

---

### Task 5: `screencap`

**Files:**
- Modify: `docs/evidence/2026-12-01-m0-linux.md`

- [x] **Step 1: Take a screenshot** *(measured on the Cuttlefish baseline `0.0.0.0:6520` because Task 4 is blocked)*

```bash
adb -s 127.0.0.1:6520 exec-out screencap -p > ~/serapis/run/m0/shot.png
python3 - <<'PY'
from pathlib import Path
data = Path.home().joinpath("serapis/run/m0/shot.png").read_bytes()
assert data[:8] == b"\x89PNG\r\n\x1a\n", "not a PNG"
print("size:", len(data), "bytes")
PY
```

Expected: a valid PNG, size > 100 KB for a 1080×2400 screen.

- [x] **Step 2: Prove SurfaceFlinger is alive** *(measured on the Cuttlefish baseline `0.0.0.0:6520`)*

```bash
adb -s 127.0.0.1:6520 shell dumpsys SurfaceFlinger --list | head -20
adb -s 127.0.0.1:6520 shell service check SurfaceFlinger
```

Expected: `found` and a non-empty layer list.

- [x] **Step 3: Record it in the evidence file**

Write the PNG size, the layer count, and the `service check` result in the Task 5 table.

- [x] **Step 4: Commit**

```bash
git add docs/evidence/2026-12-01-m0-linux.md
git commit -m "docs(m0): record the headless boot and screencap evidence"
```

---

### Task 6: Five `hvc` channels

**Files:**
- Modify: `docs/evidence/2026-12-01-m0-linux.md`
- Modify: `docs/reference/boot-properties.md` if the channel map changes

- [x] **Step 1: Look at the devices in the guest** *(verified in the Cuttlefish guest and directly on `crosvm 80376d9` + GKI `6.12.74` via an initramfs probe)*

```bash
adb -s 127.0.0.1:6520 shell 'ls -l /dev/hvc*'
```

Expected: `hvc0`-`hvc4`. If only `hvc0` appears, continue to Step 4.

- [x] **Step 2: Prove the guest to host direction**

```bash
adb -s 127.0.0.1:6520 shell 'echo selftest-hvc3 > /dev/hvc3'
head -c 200 ~/serapis/run/m0/hvc3.log
```

The `--serial` form has been measured: `hardware=virtio-console,num=N,type=file,path=...`
writes to a regular file, so `socat` is not needed. The test is whether a **string written in the
guest appears on the host side of channel 3**.

- [x] **Step 3: Record the result**

Write in the evidence file: how many `/dev/hvc*` devices are visible and whether `selftest-hvc3`
appears on the host side. Those two lines determine whether ADR-0004 stands as written.

- [ ] **Step 4: If only one channel is created** *(not applicable: five channels were created 1:1)*

Do not change the ADR quietly. Write the finding and the proposal in the evidence file:

```markdown
## Finding: one channel, not five

crosvm 80376d9 creates only /dev/hvc0 from five --serial virtio-console flags.
Consequence: the ADR-0004 channel map fails. Proposal: one channel with a 1-byte stream id
(0=kernel log, 1=logcat, 2=RPC, 3=event), framed by serapis-agent-protocol.
```

Open an issue labelled `adr`, then continue M0; this failure does not block Tasks 7-12.

- [x] **Step 5: Commit**

```bash
git add docs/evidence/2026-12-01-m0-linux.md docs/reference/
git commit -m "docs(m0): verify the hvc channel map in the guest"
```

---

### Task 7: `crosvm_control` pause/resume

**Files:**
- Create: `tools/m0/crosvm_control_probe.py`
- Modify: `docs/reference/control-api.md` (VMM transport)

- [x] **Step 1: Record the correct symbols from the source**

```bash
grep -n 'pub extern "C" fn' ~/src/crosvm/crosvm_control/src/lib.rs
```

Copy the function names and signatures into `docs/reference/control-api.md`. Do not guess names.

- [x] **Step 2: Write the probe**

Create `tools/m0/crosvm_control_probe.py`:

```python
"""Call a single crosvm_control symbol through ctypes.

Used by M0 to prove the VMM control path (ADR-0004) without writing Rust FFI
first. The symbol name is always given through --call, because that name has to
be read from the crosvm source, not guessed.
"""

from __future__ import annotations

import argparse
import ctypes
import sys


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--lib", required=True, help="libcrosvm_control.so / .dll")
    parser.add_argument("--socket", required=True, help="crosvm --socket path")
    parser.add_argument("--call", required=True, help="e.g. crosvm_pause_vm")
    parser.add_argument("--restype", default="bool", choices=["bool", "int"])
    args = parser.parse_args()

    lib = ctypes.CDLL(args.lib)
    function = getattr(lib, args.call, None)
    if function is None:
        print(f"symbol {args.call} not found in {args.lib}", file=sys.stderr)
        return 2

    function.argtypes = [ctypes.c_char_p]
    function.restype = ctypes.c_bool if args.restype == "bool" else ctypes.c_int

    result = function(args.socket.encode())
    print(f"{args.call}({args.socket}) -> {result}")
    return 0 if result else 1


if __name__ == "__main__":
    raise SystemExit(main())
```

- [x] **Step 3: Test pause and resume**

```bash
cd ~/src/crosvm && cargo build --release -p crosvm_control
python3 ~/serapis/tools/m0/crosvm_control_probe.py \
  --lib target/release/libcrosvm_control.so \
  --socket ~/serapis/run/m0/crosvm.sock --call crosvm_pause_vm
python3 ~/serapis/tools/m0/crosvm_control_probe.py \
  --lib target/release/libcrosvm_control.so \
  --socket ~/serapis/run/m0/crosvm.sock --call crosvm_resume_vm
```

Expected: `-> True` twice, and `adb shell` hangs during the pause and then recovers. The hang is
**evidence**, not a bug: the vCPU really stops.

- [x] **Step 4: Commit**

```bash
git add tools/m0/crosvm_control_probe.py docs/reference/control-api.md
git commit -m "feat(m0): probe the crosvm control ABI from the host"
```

---

### Task 8: gfxstream to a window, and fps

The most important task in M0. All its numbers become the reference for Windows.

> **Blocked on the guest boot path (2026-12-02).** The argv from Step 1 boots a kernel, but these
> images do not boot from `--initrd` plus `--block super.img`. The Cuttlefish x86_64 guest uses
> `--bios=bootloader.crosvm` (U-Boot 2024.04) and two composite disks, and U-Boot stops before the
> kernel until a host service answers an 8 byte oemlock request on virtio-console 11. Serapis has
> neither the bootloader nor that service. The unblocking work is a direct kernel boot path: the
> `boot.img` kernel, the normal `vendor_boot` v4 ramdisk fragments, a bootconfig blob, and the
> `androidboot.*` parameters. Steps 2 to 4 cannot produce a window or an fps number before it runs.
> Evidence: [M0 Linux evidence](../evidence/2026-12-01-m0-linux.md) §8.8.
>
> **Update (2026-12-02): the direct kernel path boots to `sys.boot_completed`.** §8.9 removes the
> U-Boot dependency, mounts `system`, `vendor` and the dlkm partitions with dm-verity, and reaches
> `sys.boot_completed=1` at 292.98 s. The Cuttlefish sensors HAL needed a host responder, now
> `tools/m0/sensors_host.py` on virtio-console 19 and 20
> ([ADR-0009](../adr/0009-host-sensors-service.md)). Steps 2 to 4 are unblocked. Section 8.10
> records the gfxstream attempt: with Xvfb GLX and `LIBGL_ALWAYS_SOFTWARE=1` the renderer
> initialises and the window shows the boot animation, but the frame never changes, so Step 3 (two
> different hashes) fails. Step 4 was measured anyway through adb over vsock: 7.4 fps (67 HWUI
> frames in 9 s, p95 1550 ms), below the 15 fps gate. A host with a real GPU is needed for a visible
> frame rate.

**Files:**
- Modify: `docs/evidence/2026-12-01-m0-linux.md`

- [ ] **Step 1: Produce a plan with the host GPU**

```bash
cd ~/serapis
cargo run -p serapis-hypervisor --bin serapis-m0 -- \
  plan --backend kvm --gpu host \
  --root ~/serapis/run/m0-gpu --mem 3072 --profile phone
```

- [ ] **Step 2: Run it and look at the window**

Run the printed arguments. Expected: the crosvm window shows the Android home screen, not a black
box.

- [ ] **Step 3: Prove the window has content, not black**

```bash
sudo apt install -y xdotool imagemagick
WID=$(xdotool search --name crosvm | head -1)
import -window "$WID" ~/serapis/run/m0-gpu/window-1.png
sleep 2
import -window "$WID" ~/serapis/run/m0-gpu/window-2.png
sha256sum ~/serapis/run/m0-gpu/window-*.png
```

Expected: two different hashes. Two identical images mean the window is frozen.

- [ ] **Step 4: Measure fps in the guest**

```bash
adb -s 127.0.0.1:6520 shell 'dumpsys SurfaceFlinger --list'
adb -s 127.0.0.1:6520 shell 'dumpsys SurfaceFlinger --latency "<layer>"' \
  > ~/serapis/run/m0-gpu/latency.txt
python3 - <<'PY'
from pathlib import Path
rows = [l.split() for l in Path.home().joinpath("serapis/run/m0-gpu/latency.txt").read_text().splitlines()]
stamps = [int(r[1]) for r in rows if len(r) == 3 and r[1].isdigit() and int(r[1]) > 0]
if len(stamps) < 2:
    raise SystemExit("no frames measured")
span = (stamps[-1] - stamps[0]) / 1e9
print(f"{len(stamps)} frames in {span:.2f} s = {len(stamps)/span:.1f} fps")
PY
```

Replace `<layer>` with the test app layer. Test app: a simple GLES APK, installed
with `adb install` before this step.

- [ ] **Step 5: Classify the result**

```bash
cargo run -p serapis-hypervisor --bin serapis-m0 -- assess \
  --log ~/serapis/run/m0-gpu/crosvm.log --booted --screencap \
  --frames 1 --fps <number from step 4>
```

Expected on KVM: `hypothesis: pass`. If not, record the hypothesis that comes out together
with its evidence line; do not draw your own conclusion.

- [ ] **Step 6: Commit**

```bash
git add docs/evidence/2026-12-01-m0-linux.md
git commit -m "docs(m0): measure gfxstream on KVM"
```

---

### Task 9: Build crosvm for Windows

**Files:**
- Modify: `docs/evidence/2026-12-01-m0-windows.md`

- [ ] **Step 1: Build in Developer PowerShell**

```powershell
git clone https://chromium.googlesource.com/crosvm/crosvm $HOME\src\crosvm
cd $HOME\src\crosvm
git submodule update --init --depth 1 third_party/minijail
git rev-parse HEAD
cargo build --release --features whpx
```

> **Build the base first.** `gfxstream` pulls in `rutabaga_gfx/gfxstream`, which needs a
> separately built gfxstream library; `cargo build --release --features whpx` proves the Windows
> toolchain and produces a binary for recording `run --help`. Add `gfxstream` only after
> the library exists ([Task 11](2026-12-01-m0-feasibility.md)).

Two traps that have already been measured, do not repeat them:

| Symptom | Cause | Action |
|---|---|---|
| `patch location ...\third_party\minijail\... does not contain packages matching 'minijail'` | submodule not initialised | `git submodule update --init --depth 1 third_party/minijail` |
| panic `deps("...\target\debug\build\deps") directory not found` | `prebuilts` walks up three levels from `OUT_DIR` | create `target\<profile>\build\deps` before the build |

Expected: `target\release\crosvm.exe` exists.

- [ ] **Step 2: Record the first failure, not the whole log**

If the build fails, copy **only the first error line** into the evidence file, then add the
missing prerequisite to the §0.2 table. A Windows build failure is almost always a missing
prerequisite, not a code bug.

- [ ] **Step 3: Verify the binary**

```powershell
.\target\release\crosvm.exe version
.\target\release\crosvm.exe run --help | Select-String -Pattern "whpx|gfxstream|block|serial"
```

Expected: `crosvm 0.1.0` and the keywords appear in the help output. `--version` does not exist;
`--virtio-console` does not exist either (channels use `--serial hardware=virtio-console`).

- [ ] **Step 4: Commit**

```bash
git add docs/evidence/2026-12-01-m0-windows.md
git commit -m "docs(m0): record the Windows crosvm build"
```

---

### Task 10: Headless boot on WHPX

**Files:**
- Modify: `docs/evidence/2026-12-01-m0-windows.md`

- [ ] **Step 1: Produce the Windows plan**

```powershell
cd $HOME\Dokumen\Projects\Serapis
cargo run -p serapis-hypervisor --bin serapis-m0 -- `
  plan --backend whpx --root $HOME\Dokumen\Projects\Serapis\run\m0-whpx --mem 3072 --profile phone
```

- [ ] **Step 2: Run crosvm**

```powershell
$argv = Get-Content $HOME\Dokumen\Projects\Serapis\run\m0-whpx\argv.txt
& $HOME\src\crosvm\target\release\crosvm.exe @argv 2>&1 |
  Tee-Object -FilePath $HOME\Dokumen\Projects\Serapis\run\m0-whpx\crosvm.log
```

- [ ] **Step 3: Check boot** (blocked until the network mechanism in Task 4 exists)

```powershell
adb connect 127.0.0.1:6520
adb -s 127.0.0.1:6520 shell getprop sys.boot_completed
```

Expected: `1` within < 90 seconds. While Task 4 is blocked, boot evidence is taken from
`hvc0.log`/`serial.log`, not from `adb`.

- [ ] **Step 4: If it fails, start the 5-day clock**

Record the start time in the evidence file. Within 5 working days, WHPX must get past
`boot_completed`. If it does not, the Windows backend moves to QEMU (design document §2) and that
decision is written in `docs/evidence/2026-12-01-m0-decision.md`, not in code comments.

- [ ] **Step 5: Commit**

```bash
git add docs/evidence/2026-12-01-m0-windows.md
git commit -m "docs(m0): boot Android on WHPX"
```

---

### Task 11: gfxstream on WHPX

**Files:**
- Modify: `docs/evidence/2026-12-01-m0-windows.md`
- Modify: `docs/evidence/2026-12-01-m0-decision.md` if the gate is decided

- [ ] **Step 1: Run with the host GPU**

```powershell
cargo run -p serapis-hypervisor --bin serapis-m0 -- `
  plan --backend whpx --gpu host --root $HOME\Dokumen\Projects\Serapis\run\m0-whpx-gpu --mem 3072
```

Run the arguments that are produced, and save the full output to `crosvm.log`.

- [ ] **Step 2: Determine the evidence values, do not guess** (needs the `adb` path from Task 4 to check `sys.boot_completed` / `screencap` / `dumpsys`; while Task 4 is blocked, boot and graphics output are read from `hvc0.log`/`serial.log` and the host window)

Fill in this table in the evidence file before judging:

| Question | How to know |
|---|---|
| Guest booted? | `adb shell getprop sys.boot_completed` = `1` |
| Guest screen has content? | `adb exec-out screencap -p` then size > 100 KB |
| Host window receives frames? | the window visibly changes within 10 seconds of observation; if black, `--frames 0` |
| fps? | `dumpsys SurfaceFlinger --latency` as in Task 8 |

- [ ] **Step 3: Classify**

```powershell
cargo run -p serapis-hypervisor --bin serapis-m0 -- assess `
  --log $HOME\Dokumen\Projects\Serapis\run\m0-whpx-gpu\crosvm.log `
  --booted --screencap --frames <0 or 1> --fps <number>
```

Expected: `hypothesis:` contains **A**, **B**, **C**, or **D**, not a guess. The
`evidence:` line that is printed is copied as-is into the evidence file.

- [ ] **Step 4: Apply the kill criteria**

| Result | Action |
|---|---|
| `pass` | Windows stays the v1 target; continue to Task 12 |
| `C-present` or `D-performance` | the guest is already correct; fix the present path or lower the fps target, record it as a risk |
| `A-context` or `B-shared-memory` | run the 5-day clock for gfxstream; if it runs out, v1 is Linux-only and Windows becomes v1.5 |

- [ ] **Step 5: Commit**

```bash
git add docs/evidence/2026-12-01-m0-windows.md
git commit -m "docs(m0): classify the WHPX gfxstream result"
```

---

### Task 12: Input to frame latency

What is measured here is the **guest side**: the time from an input event being received by the
kernel to the next frame being presented by SurfaceFlinger. The host round trip (the `sendTouch`
RPC to the guest) cannot be measured yet because the RPC path only exists in M1; writing a
combined number now would be guessing. That limitation is recorded, not hidden.

**Files:**
- Create: `tools/m0/latency.py`
- Modify: `docs/evidence/2026-12-01-m0-linux.md`
- Modify: `docs/evidence/2026-12-01-m0-windows.md`

- [ ] **Step 1: Write the processor**

Create `tools/m0/latency.py`:

```python
"""Compute input->frame latency from two Android outputs.

getevent -lt prints kernel timestamps in seconds since boot.
SurfaceFlinger --latency prints present timestamps in nanoseconds since boot.
Both use the same monotonic clock, so the difference is meaningful.

Limit: guest side only. Host latency (window, OS compositor) is not included.
"""

from __future__ import annotations

import argparse
import re
from pathlib import Path

# [   12345.678901] /dev/input/event2: EV_KEY  BTN_TOUCH  DOWN
EVENT_RE = re.compile(r"^\[\s*(\d+)\.(\d+)\].*EV_KEY\s+BTN_TOUCH\s+DOWN")
# Latency row: three numbers; the second column is the present time.
FRAME_RE = re.compile(r"^\s*(\d+)\s+(\d+)\s+(\d+)\s*$")


def press_times_ns(path: Path) -> list[int]:
    stamps = []
    for line in path.read_text(errors="replace").splitlines():
        match = EVENT_RE.match(line)
        if match:
            seconds, fraction = match.groups()
            stamps.append(int(seconds) * 10**9 + int(fraction.ljust(9, "0")[:9]))
    return stamps


def frame_times_ns(path: Path) -> list[int]:
    stamps = []
    for line in path.read_text(errors="replace").splitlines():
        match = FRAME_RE.match(line)
        if match:
            present = int(match.group(2))
            if present > 0:
                stamps.append(present)
    return sorted(stamps)


def percentile(values: list[int], fraction: float) -> int:
    index = min(len(values) - 1, int(round(fraction * (len(values) - 1))))
    return values[index]


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--events", type=Path, required=True)
    parser.add_argument("--frames", type=Path, required=True)
    args = parser.parse_args()

    presses = press_times_ns(args.events)
    frames = frame_times_ns(args.frames)
    if not presses or not frames:
        print("empty data: need at least one tap and one frame")
        return 1

    deltas = []
    for press in presses:
        later = [frame for frame in frames if frame >= press]
        if later:
            deltas.append((later[0] - press) // 10**6)

    if not deltas:
        print("no frame after the tap: make sure the tap happens while the screen is on")
        return 1

    deltas.sort()
    print(f"n={len(deltas)} p50={percentile(deltas, 0.50)} ms "
          f"p95={percentile(deltas, 0.95)} ms max={deltas[-1]} ms")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
```

- [ ] **Step 2: Collect data on Linux**

```bash
adb -s 127.0.0.1:6520 shell 'getevent -lt' > ~/serapis/run/m0/events.txt &
adb -s 127.0.0.1:6520 shell \
  'for i in $(seq 1 100); do input tap 540 1200; sleep 0.5; done'
adb -s 127.0.0.1:6520 shell 'dumpsys SurfaceFlinger --latency "<layer>"' > ~/serapis/run/m0/frames.txt
kill %1
python3 tools/m0/latency.py --events ~/serapis/run/m0/events.txt --frames ~/serapis/run/m0/frames.txt
```

- [ ] **Step 3: Repeat on Windows with the same files**

Run the same adb commands from PowerShell; the same script processes the results.

- [ ] **Step 4: Record, including the limitations**

Write in both evidence files: p50, p95, max, and one sentence: "measured on the guest side; host
latency is not included and is measured in M1". The 25-60 ms figure from the research stays a
hypothesis until this line is filled in. The M0 gate uses the threshold **p95 ≤ 100 ms on KVM**
(verdict table in Task 13); if the result is above the threshold, write it as it is and let the
gate decide.

- [ ] **Step 5: Commit**

```bash
git add tools/m0/latency.py docs/evidence/
git commit -m "feat(m0): measure guest-side input latency"
```

---

### Task 13: Gate verdict

**Files:**
- Create: `docs/evidence/2026-12-01-m0-decision.md`
- Modify: `docs/design/2026-12-01-serapis-design.md` (status and §2)
- Modify: `docs/plans/README.md` (M0 status)

- [x] **Step 1: Fill in the verdict table**

```markdown
# M0 verdict

| Gate | Requirement | Linux result | Windows result | Verdict |
|---|---|---|---|---|
| Boot Android | `boot_completed` < 90 s | | | |
| `hvc` channels | 5 separate devices | | | |
| VMM control | pause/resume answered | | | |
| gfxstream | window has content, fps ≥ 15 | | | |
| Guest latency | p95 ≤ 100 ms on KVM (guest side) | | | |
| Windows v1 | boot + gfxstream within 5 working days | - | | |
```

- [x] **Step 2: Write the consequences in sentences**

Every "fails" row must have one sentence that states what changes in the design document.
Example shape: "Windows does not pass gfxstream, so v1 is Linux-only; §1 and §2 change; a new ADR
is written."

- [x] **Step 3: Update the design document**

Change the **Status** line to v0.7 with a sentence that states the M0 result. Do not change the
gate numbers in §2 after the measurements; if a number changes, write the reason in the verdict
file.

- [x] **Step 4: Update the plan index**

Change the M0 status in `docs/plans/README.md` to **Done** or **Failed: <summary>**, and change
the M1 status to **Detailed, may start** if the gate passes.

- [x] **Step 5: Run the checks and commit**

```bash
cargo xtask ci
git add docs/
git commit -m "docs(m0): record the feasibility verdict"
```

---

## 4. Plan revision history

| Date | Change | Reason |
|---|---|---|
| 2026-12-01 | Initial version | written together with the workspace scaffold |
| 2026-12-01 | §0 gets its own evidence file; the `run/` path on Windows is corrected to be inside the repo | §0 had no output, so the prerequisite checks could not be reviewed; `$HOME\serapis` does not point at the repository |
| 2026-12-01 | Added a Linux host checker and a bootstrap guide | §0 listed requirements without a way to check them, and no Linux host existed yet |
| 2026-12-01 | Task 1 uses the Windows `run --help` output; Task 4 is marked blocked; the flag spelling in §3 Step 2 is corrected | `--kernel`, `--disk`, `--virtio-console`, `--net slirp`, and `--gpu gfxstream` do not exist or are rejected; crosvm's built-in slirp is Windows only |
| 2026-12-01 | `--adb-port` removed from Tasks 8/11; the Windows LLVM requirement is marked optional for the basic binary; note on the Task 4 dependency | `--adb-port` is not implemented while Task 4 is blocked; `crosvm.exe` already builds without LLVM |
| 2026-12-01 | §0.3 artifact source updated to the `aosp-android-latest-release` branch (`aosp_cf_x86_64_only_phone-userdebug`); note on `--memory_mb=2048` / `--mem 2048` for the 4 GB VM | `ci.android.com` returns `targets: null` on `aosp-main` as of 2026-12-01; the `serapis-m0-linux` VM has 3.8 GiB of RAM |
| 2026-12-03 | Closeout points to ADR-0010 (twenty console ports) and ADR-0011 (M1 is Linux only, Windows is v1.5); the Windows task results stay `fail` | the 2026-12-03 Windows boots and the twenty-port sensors requirement changed the entry conditions for M1 without changing a gate number |
| 2026-12-03 | `assess` result values updated to the English the tool now prints (`pass`, `A-context`, `B-shared-memory`, `C-present`, `D-performance`, `hypothesis:`, `evidence:`, `violation:`) | the CLI and the probe were translated to English; the tokens are the same states, only renamed |

This plan changes only for the reasons written in the table above. A gate change requires an ADR,
not a revision of the table.
