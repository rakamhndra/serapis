# Serapis

**Android Compatibility Layer for Windows and Linux**. Technical design

**Date:** 2026-12-01
**Status:** Draft v0.8.1. Sections 1-4 complete; project decisions settled (§9.9, §9.10); control channel and snapshot revised after the prior art research ([ADR-0004](../adr/0004-hvc-control-channel.md), [ADR-0005](../adr/0005-snapshot-as-separate-mode.md)); five technical questions closed (§7.1); M0-M5 execution plans available in [docs/plans/](../plans/) with gates written before the measurements. M0 returned **fail** on boot time, gfxstream fps and Windows, while the Linux direct kernel boot, `boot_completed` and the sensors host service are proven ([M0 verdict](../evidence/2026-12-01-m0-decision.md)); v1 stays Linux first, M1 is Linux x64 only and Windows moves to v1.5 ([ADR-0011](../adr/0011-m1-scope-after-m0.md)). M1 is not accepted yet: the guest control plane (handshake, status, launch, shot, install) is proven, while the shell window, audio, the `session` lifecycle and the acceptance gates wait for the shell wiring and the non-nested GPU host ([M1 acceptance](../evidence/2026-12-01-m1-acceptance.md))
**Chosen approach:** C, one lightweight VM for both operating systems
**Logo:** primary `assets/brand/serapis-symbol-background.svg` · `assets/brand/serapis-lockup-background.svg`; transparent `assets/brand/serapis-symbol.svg` · `assets/brand/serapis-lockup.svg`

---

## 0. Summary

Build a layer that lets Android APKs run as desktop applications on Windows 10/11 x64 and
Linux x64, with minimal overhead and native window integration.

This is not a Wine-style framework reimplementation. The target rules that out: commercial
apps need real Google Play Services, which means real AOSP has to run instead of being
imitated.

### Settled decisions

| # | Decision | Reason |
|---|---|---|
| D1 | Run real AOSP in a VM instead of reimplementing the framework | Play Services cannot be imitated |
| D2 | crosvm as the hypervisor, behind a swappable trait | Apache-2.0, used by ARCVM and the Android Emulator |
| D3 | gfxstream for graphics | proven (ARCVM), Apache-2.0 |
| D4 | v1 = one window; per-app windows in M3 | avoid framework hacking in the first iteration |
| D5 | Networking = user-mode NAT (slirp) | no admin/UAC, no TAP driver; **does not hold on Linux yet**: crosvm's built-in slirp is Windows-only, `--net` needs a TAP (see [flag reference](../reference/crosvm-flags.md) §5) |
| D6 | Play Services outside v1, as an image variant | legal implications differ from the core project |
| D7 | v1 is x86_64 only | proprietary ARM translator |
| D8 | Use prebuilt AOSP images until M5, **for local development only** | building from source = 200 GB, 4-8 hours per cycle; distribution still needs its own build (§9.4) |
| D9 | First user: **developer**, then ordinary users | M1 needs the developer bridge; M2 drops in priority (ADR-0003) |
| D10 | **Free**, no paid tier | no commercial license; image CDN cost is carried by the maintainer |
| D11 | **No BYO-Play in v1**; evaluated after M5 | keeps the critical path free of legal risk (§9.10) |
| D12 | Control channel = fixed-numbered virtio-console `hvc`, not vsock | vsock needs `/dev/vhost-vsock`, which Windows does not have ([ADR-0004](../adr/0004-hvc-control-channel.md)) |
| D13 | Snapshot = separate mode (`guest_swiftshader`, no virtio-fs) | Cuttlefish and crosvm do not support snapshots with accelerated graphics ([ADR-0005](../adr/0005-snapshot-as-separate-mode.md)) |

---

## 1. Architecture and components

Three separate processes joined by a narrow protocol instead of layered FFI. That is what
lets Windows and Linux share most of the code, and keeps a failure in one layer from
bringing down the others.

The design does not start from zero: the source of nine existing Android projects was read,
and the parts that proved useful are reused. The list of what was taken, and what it costs,
is in [prior art research](../research/2026-12-01-prior-art.md).

```
┌─────────────────────────────────────────────────────────────┐
│  HOST (Windows 10/11 / Linux)                               │
│                                                             │
│  ┌──────────────┐   ┌──────────────────────────────────┐    │
│  │  Shell / UI  │──▶│  VM Supervisor (Rust)            │    │
│  │  launcher,   │   │  · hypervisor backend adapter    │    │
│  │  settings,   │◀──│  · image provisioning            │    │
│  │  window mgr  │   │  · lifecycle, doze               │    │
│  └──────┬───────┘   └───────┬──────────────────────────┘    │
│         │                   │                               │
│         │  gfxstream surface│  hvc RPC                      │
│         ▼                   ▼                               │
│  ┌─────────────────────────────────────────────┐            │
│  │  Guest: Android 17 (x86_64) + GKI kernel    │            │
│  │  · SurfaceFlinger (gfxstream → host GPU)    │            │
│  │  · Guest Agent: launch/list/resize/clip     │            │
│  │  · (M3) WindowBridge: 1 task = 1 surface    │            │
│  └─────────────────────────────────────────────┘            │
└─────────────────────────────────────────────────────────────┘
```

### Components

| # | Component | Language | Role | Risk |
|---|---|---|---|---|
| 1 | Shell | Windows WinUI 3 ([ADR-0039](../adr/0039-windows-winui3-shell.md)); Linux relm4/GTK4/libadwaita ([ADR-0040](../adr/0040-linux-relm4-gtk4-ui.md)) | app list, launcher, settings, window management | low |
| 2 | VM Supervisor | Rust | wraps crosvm; `trait Hypervisor { Kvm, Whpx }` | **high** on Windows |
| 3 | Guest Agent | Kotlin (system app) | RPC over `hvc3`: launch, list, resize, clipboard, file-open | medium |
| 4 | AOSP image | Android 17 + GKI kernel 6.12 | guest userspace + virtio drivers | medium |
| 5 | GPU path | gfxstream (GLES/Vulkan) | render the guest to the host GPU | **highest** |
| 6 | I/O bridge | Rust | `virtio-fs` (`--shared-dir`, Linux/Android only), `--virtio-snd`, `virtio-input`, networking (the built-in `slirp` is Windows-only, through the broker; Linux waits on the M0 ADR) | medium |

### Key decisions

- **Hypervisor behind a trait.** Linux uses KVM (mature, "Tested upstream: yes"). Windows
  uses WHPX, which crosvm's documentation marks "Tested upstream: no", so it counts as
  **not proven** and is validated in M0 instead of being assumed equal to KVM.
  Windows fallback = embedded QEMU, without changing the other layers.
- **Windowing in two stages.** M1 = one large window holding the Android freeform desktop
  (the Waydroid approach). M3 = per-app windows through the `WindowBridge` hook. Do not mix
  them.
- **Cold boot is the default path; snapshot is a separate mode.** A snapshot is valid only
  on software graphics and with no file sharing, because crosvm and Cuttlefish do not
  support it on accelerated graphics ([ADR-0005](../adr/0005-snapshot-as-separate-mode.md)).
  Doze (idle 3 minutes → pause the vCPUs, 7 minutes → shut down) is not blocked by this
  limitation.
- **Two control planes, two transports.** VMM control uses `crosvm_control`; guest control
  uses the multiplexed `hvc3`
  ([ADR-0004](../adr/0004-hvc-control-channel.md)). There is no vsock on the required path.
- **The guest memory cap is mandatory**, not optional: memcg (Linux) / job object
  (Windows). Without it a guest OOM swaps the host to death, and that cannot be fixed at
  the test level.

### Assumptions (confirmed by the user)

1. Solo developer, side project.
2. x86_64 only in v1; ARM64 Windows is not supported.
3. Windows 10/11 and Linux x64 both have to work in v1.
4. The product name does not use the word "Android" (trademark).

---

## 2. Roadmap and done criteria

Principle: every milestone produces something visible and measurable, and the riskiest work
comes first. No milestone is "building infrastructure".

| M | Name | Duration | Evidence |
|---|---|---|---|
| M0 | Feasibility spike | 1-2 wks | Android home screen shows in a host window |
| M1 | Single-window MVP | 8-10 wks | APK → install → run → audio → close, on Linux x64; Windows is v1.5 ([ADR-0011](../adr/0011-m1-scope-after-m0.md)) |
| M2 | Google layer (optional) | 2-3 wks | Play Store can install one app |
| M3 | Per-app windows | 6-8 wks | 3 apps = 3 native windows, snappable |
| M4 | Linux container backend | 4 wks | same app, lower CPU overhead |
| M5 | Distribution | 3-4 wks | installer runs on a clean machine |

Total ≈ 5 months (M0-M1-M5) up to 9 months (complete), part-time.

**Execution order:** M0 → M1 → M3 → M4 → M5. Milestone numbers stay the same so references
stay stable, but **M2 is not on the critical path**. Per D9 (developers first), the primary
user does not need Play Services; M2 is worked on only if there is real demand, or after M5.

### M0: feasibility spike

The two most fragile assumptions have to be killed before production code.

1. Boot a GKI kernel and a minimal initramfs on crosvm/KVM → validate the toolchain.
2. Boot the `aosp_x86_64` userdebug AOSP image headless, `adb` into the guest (**blocked
   since 2026-12-01** until the networking ADR is done, because `--net slirp` does not exist
   on crosvm pin `80376d9`), `am start` → validate the guest.
3. `screencap` → prove SurfaceFlinger is alive.
4. Repeat 1-3 on crosvm/WHPX (Windows 10/11) → **the most dangerous point**.
5. gfxstream surface → host window; measure the fps of a GLES app.
6. Validate the two control planes: `hvc3` for agent RPC and `crosvm_control` for
   pause/resume. Both have to live on KVM and WHPX, without vsock.

**Kill criteria:**
- WHPX fails to boot within 5 working days → the Windows backend moves to QEMU. No
  negotiation.
- gfxstream fails to embed on Windows within 5 days → v1 is **Linux-only**, Windows becomes
  v1.5.

### M1: single-window MVP

Scope: Shell (list + APK install), supervisor lifecycle, one host window, mouse/keyboard →
touch mapping, audio with `--virtio-snd`, two-way clipboard, file picker (`virtio-fs` on
Linux; the Windows transfer mechanism moves to v1.5, because `--shared-dir` is Linux/Android
only), device profiles, and the CLI/API contract.

Three contracts are settled **before** any M1 code is written, because all three are
expensive to change:

| Contract | File | Source of the idea |
|---|---|---|
| Boot properties + `hvc` channels | [boot-properties](../reference/boot-properties.md) | redroid, Cuttlefish |
| CLI surface | [cli](../reference/cli.md) | Waydroid |
| Control API vocabulary | [control-api](../reference/control-api.md) | Android Emulator, scrcpy |

Snapshot is **not** part of M1. It depends on the software graphics mode and turns virtio-fs
off, so it cannot live alongside the main M1 features
([ADR-0005](../adr/0005-snapshot-as-separate-mode.md)).

**Developer bridge** (a consequence of D9): `adb connect` to the guest over loopback,
`logcat` streaming to the host terminal, fast APK reinstall without rebooting the guest, and
one CLI command for install + launch + screenshot. Without this, developers still have to
close the window, open Android Studio, and use the emulator, which means Serapis goes unused.

**Definition of done (all required):**
- Install an APK from the host file manager → it appears → click → it runs, on Linux x64. The
  Windows 10/11 x64 column moves to v1.5 ([ADR-0011](../adr/0011-m1-scope-after-m0.md)).
- Cold boot to the first screen < 15 seconds; idle RAM < 3 GB.
- One open-source app and one commercial non-Play app (e.g. the Telegram APK from the
  official site) displays correctly and can be interacted with.
- Close the window → doze, not shutdown; reopen in < 1 second (pause vCPUs, not snapshot
  restore).
- `serapis app install --reinstall` + `serapis app shot` work without opening the UI.

### M3: per-app windows

Add `WindowBridge` in the guest (a system app with access to `SurfaceControl` and
`ActivityTaskManager`). One task = one surface = one host window. Host window lifecycle ↔
`onStop/onResume`. Deliberately after M1 stabilizes: otherwise bugs pile up in two layers at
once.

### What is explicitly not built

| Not built | Reason |
|---|---|
| Own hypervisor | crosvm already exists |
| Own GPU driver | gfxstream already exists |
| ARM→x86 translator | libhoudini/libndk are proprietary; v1 is x86_64-only |
| Framework reimplementation | approach B, rejected |
| Redistributing Play Store/GApps | legal problem |
| ARM64 Windows support | waits for M1 to pass |

### Risks in order

1. gfxstream on Windows. Blocks everything. Owned by M0.
2. crosvm/WHPX maturity. Blocks Windows. Owned by M0, QEMU fallback.
3. Image size and build time. Blocks iteration. Owned by M0 (prebuilt).
4. Play Integrity. Blocks banking apps. Accepted, no mitigation.
5. Per-app windowing. Blocks M3 only.

---

## 3. Data flow and state machine

### 3.1 Cold start / resume

```
Shell → Supervisor.start(profile, mode)
  ├─ mode = snapshot? (gpu_mode=guest profile only, virtio-fs off)
  │    ├─ match? (snapshot schema + image hash + kernel hash + config hash)
  │    │     yes → crosvm run(--restore=<dir>) → READY
  │    │     no  → snapshot discarded, falls back to cold boot
  ▼
  cold boot: crosvm run(kernel, image, --gpu backend=gfxstream, hvc0..hvc19)
             → agent handshake on hvc3 (< 2 s, max 3 attempts)
             → wait for the boot_completed event on hvc4
             → READY
```

Snapshot is never the default path; it is used only when the profile and the mode are
compatible. The "3 second resume" figure was removed because it cannot be promised. If it is
used later, its cost has to be measured too: the snapshot directory holds the whole guest
RAM.

### 3.2 Launching an app

```
Shell clicks an icon
  → Supervisor.launch(pkg) → RPC on hvc3 → GuestAgent
  → am start -n pkg/activity
  → task enters the list, surface created
  → surface handle sent back over hvc3
  → host embeds the surface into a window (v1: one large window)
```

### 3.3 Frame path

```
App → Skia → SurfaceFlinger → gfxstream → shared memory → host GPU → window
```

There is no video encode/decode on this path. If there is, it means gfxstream failed and the
system fell back to `screencap` streaming.

### 3.4 Supervisor state machine

```
Unprovisioned ──▶ Provisioning ──▶ Cold ──▶ Booting ──▶ Ready
                       │                                  │  ▲
                       ▼                                  ▼  │
                     Failed ◀── Restarting ◀── Dozing ──────┘
                       │
                       └──▶ ShuttingDown ──▶ Cold
```

Every state has an explicit UI consequence. There must be no "loading" state without
progress and without a way out.

| State | Host UI | Timeout |
|---|---|---|
| Provisioning | byte progress + cancel button | 30 min → Failed |
| Booting | splash + condensed log | 90 s → Restarting |
| Ready | app window | n/a |
| Dozing | window gone, tray stays | 7 min → ShuttingDown |
| Failed | specific message + "Copy diagnostics" | n/a |

---

## 4. Error handling

**Single principle:** the VM must never freeze the host UI. The supervisor runs in a separate
process/thread; every RPC has a timeout; when one passes, the UI shows "Android is not
responding" with a restart button instead of an endless spinner.

| Category | Example | Handling |
|---|---|---|
| Environment | Hyper-V/WHPX off, `/dev/kvm` missing | detected at **install**, not at launch; the message contains the exact command |
| Provisioning | download interrupted, checksum mismatch, disk full | resumable + SHA-256 + retry backoff + disk check before starting |
| Boot failure | kernel panic, system_server dead | serial console + `dmesg`; auto-retry **once**, then Failed + bundle |
| GPU | gfxstream init fails | fallback chain gfxstream → virgl → software + warning banner |
| Stale snapshot | image updated | schema/hash mismatch → snapshot discarded → cold boot; never restore across versions |
| Snapshot requested on an accelerated mode | user enables snapshot with gfxstream | rejected before the VM starts, exit code 5, the message names the compatible mode |
| App crash | app crashes in the guest | Android handles it; the supervisor stays alive |
| Guest hang | system_server hangs | heartbeat watchdog over hvc4; 3 misses → restart the guest |

### Observability

One `trace_id` per launch, crossing host and guest. Structured logs (JSON) over the `hvc3`
channel, the same channel as RPC.

**Diagnostic bundle** = a zip holding the supervisor log, `logcat`, `dmesg`, host
`eglinfo`/`vulkaninfo`, image version, hypervisor config. Button "Copy diagnostics" on the
Failed screen.

---

## 5. Testing strategy

First rule: the part that cannot be tested automatically has to be made as small as
possible. That is why the narrow protocol in section 1 matters. The schema-checked RPC is
tested on each side separately, so most of the code needs no VM.

**Budget: ~15% of total effort.** If it comes in cheaper, some layer is untested.

### L0: testing the tests (mutation)

`cargo-mutants` on the state machine and input mapping. Target **mutation score ≥ 85%**.
Without it, "80 unit tests pass" means nothing.

### L1: unit and property-based (no VM, < 2 minutes)

| Target | Technique | Invariant |
|---|---|---|
| State machine | `proptest` over event sequences | never `Ready` without `boot_completed`; never leaves `Failed` without an explicit restart; no illegal transitions |
| Input mapping | `proptest` | pointer id stable during a drag; coordinates in range; scroll not NaN/negative |
| Watchdog | `tokio::time::pause` | 3 missed heartbeats → exactly 1 restart |
| RPC codec | `cargo-fuzz` | corrupt frames do not panic, allocation ≤ limit |
| Snapshot validation | schema/hash/mode matrix | a snapshot from another image is always rejected; snapshot rejected when `gpu_mode=host` |

### L2: contract tests (RPC, no Android)

- **Mock guest** → tests the host: replay recorded traces.
- **Mock host** → tests the Guest Agent in JUnit with fake `am`/`dumpsys`.
- **Golden fixture**: record a real trace once, keep it, replay it in CI.
- **Compatibility**: Agent v2 has to pass every host v1 test.

### L3: integration and fault injection (Linux KVM, per PR)

| Test | Threshold |
|---|---|
| Cold boot gate | `boot_completed` within 15 s, p95 of 20 boots on the target machine |
| Doze gate | doze→ready p95 < 1 s from 50 cycles (pause vCPUs, not restore) |
| Leak gate | RSS grows < 10% after 100 launch/close cycles |
| Crash recovery | `kill -9 system_server` → exactly one restart; a second failure → Failed |
| Fault injection | corrupt snapshot (snapshot profile) → cold boot; truncated image → checksum failure → re-provision; crosvm killed → UI Failed, not hang |
| Guest hang | freeze the guest → watchdog restart < 10 s |

### L4: application-level regression (golden + semantic)

A fixed corpus of 8 APKs, pinned by SHA-256, covering different code paths: pure Compose,
heavy RecyclerView, WebView, video, background service, notifications, font-heavy (i18n),
an app with Play Services.

- **Screenshot:** perceptual hash with per-region masks, explicit tolerance; on failure the
  before/after images are attached.
- **Semantics:** `uiautomator dump`: `EditText` contents, list item count, button text.
- **Interaction:** scroll → content changes; tap → the next activity is `Displayed` in
  logcat.
- **Audio:** play a clip, assert non-zero frames arrive at the host sink.
- **Input latency:** synthetic timestamps vs frame stats.

### L5: performance and soak

- Reference GLES load → fps p50/p95 + jank (`dumpsys SurfaceFlinger --latency`).
- JSON baseline in the repo; CI fails on a regression > 5%.
- 24 hour soak of launch/close/rotate → memory leaks, fds, guest OOM.

### L6: hardware matrix (self-hosted, weekly)

Windows+NVIDIA, Windows+Intel iGPU, Linux+AMD, Linux+Intel. Weekly cron, not per PR.
Includes the GPU fallback test: force the software renderer → the app still displays **and**
the banner appears.

### CI topology

| Trigger | Contents | Time |
|---|---|---|
| Every PR | L1 + L2 + lint | < 15 min |
| Nightly | L3 + L4 + L5 (Linux KVM) | ~2 hours |
| Weekly | L6 + 24 hour soak | n/a |
| Release | everything + install on a clean machine | n/a |

**Honest note:** GitHub-hosted Ubuntu runners have `/dev/kvm` access; Windows runners do not
give reliable nested virtualization. So L3 to L6 on Windows **must be self-hosted**, and the
machine has to exist from M0, not M5.

### 5.1 GPU probe ladder

| Probe | Tests | Failure signature |
|---|---|---|
| P0 | host: `vulkaninfo`, `eglinfo`, DRM node, key extensions (`VK_KHR_external_memory_win32`, `_external_semaphore_win32`, `VK_EXT_external_memory_dma_buf`, `VK_KHR_swapchain`) | host driver does not qualify |
| P1 | gfxstream encoder/decoder roundtrip, no VM | transport broken |
| P2 | guest allocates 4 textures, fixed color clear, present; host reads back | wrong format/color |
| P3 | `glReadPixels`/`vkCmdCopyImageToBuffer` in the guest | allocator/gralloc broken |
| P4 | guest `screencap` vs host window capture, must be identical | separates "guest renders wrong" from "present is wrong" |
| P5 | fps p50/p95 + jank | performance regression |

**P4 is the most valuable probe.** Without it, color bugs and transport bugs look the same.

**Architecture decision:** provide a **debug present mode** that writes frames to disk
straight from the present path instead of through an OS screenshot. Tests then do not depend
on `PrintWindow`/`wlr-screencopy`, are unaffected by DPI, and run headless in CI.

#### Deterministic render corpus (12 scenes + reference PNGs)

checkerboard + gradient ramp · small text (hinting) · stacked alpha blending · YUV video ·
HDR (RGBA1010102/PQ) · 8K texture · 2000 draw calls · heavy shader · 100× resize cycle ·
rotation mid-render · offscreen render · transparent background + blur.

Compare **bytes per channel** with an explicit tolerance. SSIM alone lets color bugs through.

#### GPU matrix

| Dimension | Required cases | Why |
|---|---|---|
| Hybrid graphics | iGPU + dGPU, render node selection | classic bug |
| Context loss | Windows TDR (command > 2 s), GPU reset | app recovers/reports; VM stays alive |
| VRAM exhaustion | allocate until failure | graceful degradation |
| Driver update during a live session | snapshot and context invalidated | cold boot, not a black screen |
| Per-monitor DPI | move between monitors with different scale | blurry rendering |
| HDR monitor | on/off | washed out colors |
| Linux: NVIDIA proprietary vs Mesa | two different paths | largest divergence |
| Linux: Wayland vs X11 | different embed paths | n/a |
| Software fallback | llvmpipe/lavapipe | same corpus, loose goldens, prove it is used |

### 5.2 Fault injection: six categories

The mechanism is built into the binary behind the `--inject <fault>` flag rather than as
external chaos tooling, which is too coarse and non-deterministic.

**1. Host processes.** `kill -9` crosvm/supervisor · supervisor frozen (the UI has to stay
responsive) · disk full while writing a snapshot · `/dev/kvm` inaccessible · `hvc3` channel
closed mid-RPC.

**2. Guest.** `kill system_server` · `kill zygote` · `kill SurfaceFlinger` · kernel panic
via sysrq · memory pressure until LMK kicks in · clock jump after suspend · one byte of the
image flipped (the checksum has to catch it at boot).

**3. Protocol.** corrupt frame · very large frame (DoS) · duplicate launch request
(idempotency) · out of order responses · mismatched agent version · agent completely silent.

**4. Resources.** 200 APKs · 50 tasks · guest storage 100% · 4K + 3 windows · 50 GB file
over virtio-fs (must be sparse).

**5. Environment.** close the laptop lid and resume · WiFi→Ethernet · unplug a monitor /
change the resolution / change the DPI while running · Hyper-V/WSL2 enabled mid-session ·
antivirus blocking the VM process · VT-x disabled in the BIOS.

**6. Security boundaries.** virtio-fs path traversal (`../../..`) · symlink escaping the
folder · guest flooding `hvc3` · malicious APK calling the host bridge · **fuzz the path
resolver and the RPC codec**.

#### Recovery matrix (each row is one test)

| Expected outcome | Fault example |
|---|---|
| Transparent retry | RPC response lost once |
| Visible error + retry button | provisioning fails, disk full |
| One automatic restart, then Failed | system_server dies twice |
| Fatal + diagnostics | kernel panic |
| Must stay responsive | supervisor freeze, guest hang |

#### Convergence test

2 hour nightly: random faults at random intervals. Single assertion: **the system returns to
a known state within < 30 seconds**.

### 5.3 Other subsystems

#### Audio

| Observation | How to measure | Threshold |
|---|---|---|
| Bit-exact loopback | sine sweep WAV; capture at the host sink; compare against the source | catches channel swap, truncation, wrong sample rate |
| Drift | 440 Hz tone for 10 minutes; samples in vs out | xrun = 0, drift < 1 ms/minute |
| Latency | guest write timestamp vs host capture | gaming p95 < 100 ms |
| Format | 44.1k/48k/96k, mono/stereo/5.1, s16/float, **guest 48k → device 44.1k** | all pass |
| Device change | unplug headphones during playback | no crash, follows the change |
| Suspend | resume while a BT headset is active | reconnects |

Required fault: a host **with no sound card** → `--virtio-snd backend=null` (`--audio null`
does not exist in crosvm `80376d9`), still boots with a visible status. On Windows,
`--virtio-snd backend=winaudio` is accepted by the parser
(`device_virtio_snd/src/sys/windows.rs:72`) even though the help text only lists
`null,file,[cras]`.

Per-OS backends already exist in crosvm and do not need to be written: Linux uses CRAS or
ALSA/PulseAudio, Windows uses the `win_audio` crate, which talks directly to Windows Core
Audio (`IAudioClient`, `IAudioRenderClient`, `IAudioCaptureClient`) inside the crosvm process.
There is no separate audio daemon. Details are in
[open question closure §4](../research/2026-12-01-open-questions.md).

#### Input and IME

The hardest part is not the mouse but the **IME**: the Android keyboard lives in the guest,
and the physical host keyboard has its own layout.

Golden input trace · p95 latency · **non-ASCII (`é`, `中文`, emoji, dead keys)** · layout
mismatch, host AZERTY vs guest `KeyCharacterMap` · formatted and image paste · touch mapping
(drag = scroll vs selection, two fingers = pinch, pen pressure, right click = back) ·
long-press, double-tap timing, drag outside the window.

Faults: focus lost during a drag · DPI changes during a drag · keyboard unplugged · guest does
not ack.

#### Storage (virtio-fs)

> **Limitation note (2026-12-01):** on crosvm pin `80376d9`, `--shared-dir` exists only under
> `cfg(any(target_os = "android", target_os = "linux"))` and the Windows parser rejects it
> (`Unrecognized argument: --shared-dir`). The Windows behavior target below is still a
> product requirement, but implementing it on Windows needs another file sharing mechanism
> (or a separate hypervisor/virtio-fs backend) and does not come automatically from the
> crosvm flag.

Both directions · Unicode names (NFC/NFD, emoji, RTL) · **case collision `A.txt`/`a.txt` on
Windows** (behavior has to be defined + tested) · 50 GB sparse file (host disk delta < 100 MB)
· mmap read/write · inotify (supported or not, both are valid as long as it is tested) ·
throughput > 50% of the host baseline · guest 100% full → fails with a clear message.

Faults: host folder deleted while mounted · permissions change · file locked · host disk full
· the share is a network drive.

#### Networking

| Observation | Why it matters |
|---|---|
| Captive portal | Android `NetworkMonitor` calls `connectivitycheck.gstatic.com` and needs **204**; anything else → the guest thinks it is offline |
| MTU | mismatch → *hang* on large packets instead of an error ("download stuck at 90%") |
| Matrix | DNS, TCP, UDP, **QUIC**, IPv6 |
| Push/FCM | needs a long lived TCP connection + keepalive; test for 30 minutes |
| Clock | NTP blocked by NAT → set the time from the host at boot; test DST |
| Throughput | > 70% of host |

Faults: no network (offline **must not** block boot) · DNS hijack · IPv6-only host · network
change during a download.

Documented as **not supported**: VPN apps (need TUN), inbound servers.

#### Security

Threat model: `untrusted APK → guest kernel → virtio → host supervisor → host files`.

| Test | Vulnerability class |
|---|---|
| Fuzz the virtio-fs path resolver | path traversal / symlink escape |
| Fuzz the RPC codec + frame size limits | DoS, panic |
| TOCTOU on shared files | race during path validation |
| Guest flooding `hvc3` | host resource starvation |
| **APK triggers `ACTION_VIEW` on the host** | the most dangerous vector; explicit confirmation required |
| Update integrity | signed images and kernels; reject unsigned |
| Supply chain | crosvm/gfxstream pinned by hash, vendored |

### 5.4 Diagnostic metric summary

| Subsystem | Single most diagnostic metric |
|---|---|
| Graphics | bytes-per-channel delta, P4 (guest vs host) |
| Audio | xrun count + drift ppm |
| Input | p95 latency + characters produced by the IME |
| Storage | disk delta for a 50 GB file |
| Networking | captive portal probe result |
| Resilience | convergence time after random faults |

---

## 6. Derived requirements

They come out of the design and the tests rather than being requested features:

| # | Requirement | Origin |
|---|---|---|
| R1 | Hard memory limit for the guest (memcg / job object) | memory pressure test |
| R2 | Debug present mode: frames written from the present path | P4 probe and headless CI |
| R3 | `null` audio sink that does not fail the boot | CI without a sound card |
| R4 | `--inject <fault>` flag in the binary | deterministic fault injection |
| R5 | Image checksums and signatures | corrupt image fault |
| R6 | Snapshot only on compatible profiles, bound to schema + image+kernel+config hash | stale snapshot, snapshot on an accelerated mode |
| R14 | No vsock on the required path; control through `hvc3` and `crosvm_control` | M0 has to pass on KVM and WHPX |
| R15 | `hvc` channel numbers are a contract that does not change between releases | channel contract test |
| R16 | Cold boot < 15 s becomes a measured figure, not an assumption | L3 gate |
| R17 | `serapis app shot` and `--json` are required in M1 | CI without a UI |
| R7 | Every fault classified into one of the 5 recovery outcomes | recovery matrix |
| R8 | Explicit confirmation for guest → host intents | `ACTION_VIEW` vector |
| R9 | `cargo xtask gpu-probe` | GPU diagnosis |

---

## 7. Open items

Not designed yet. Section 4:

1. **License and compliance**: crosvm/gfxstream/AOSP (Apache-2.0), kernel (GPLv2), source
   publication obligations, NOTICE/attribution.
2. **Google layer**: MindTheGapps/OpenGApps as redistribution of proprietary APKs; a lawful
   route for Play Services; the registration route for uncertified devices.
3. **The "Android" trademark** + CDD/CTS.
4. **Distribution model**: Windows installer, Flatpak/AppImage, image download on first run.
5. **Business model / open source posture**: GPLv3 on components that may be reused (e.g.
   Waydroid) and the copyleft implications.
6. **Update policy**: image channels, rollback, snapshot compatibility.

### 7.1 Technical questions: closure status

The five questions from [prior art research §6](../research/2026-12-01-prior-art.md) have
been reviewed. The full answers, with the quality of the evidence, are in
[open question closure](../research/2026-12-01-open-questions.md).

| # | Question | Status | What is left |
|---|---|---|---|
| 1 | Does gfxstream work on crosvm + WHPX? | **No evidence in either direction** | M0 has to report which failure hypothesis occurred (A to D) instead of "it does not work" |
| 2 | What does a snapshot of an Android 17 image cost? | **Derived**: RAM dump ≈ RAM size; 4-10 GB total is an estimate | measure in M4 if crosvm supports accelerated graphics |
| 3 | May AOSP CI artifacts be redistributed? | **Closed**: no. The basis is the GPL obligation on the kernel, not an unproven ToS | build our own for M5 |
| 4 | Does crosvm audio have a Windows backend? | **Closed**: yes, `win_audio` + Windows Core Audio, inside the crosvm process; capture exists too | audit the r8brain license before M5 |
| 5 | What is the input-to-frame latency on Windows? | **Not measured**: 25-60 ms is a hypothesis | measure p50/p95/max in M0 with the emulator as a comparison |

---

## 8. History

| Date | Change |
|---|---|
| 2026-12-01 | Initial draft, sections 1-3 |
| 2026-12-01 | Section 3 expanded: 6-layer test strategy + fault injection |
| 2026-12-01 | Sections 3.5-3.11: GPU probe ladder, GPU matrix, audio/input/storage/networking/security |
---

## 9. Section 4: licensing, compliance, distribution

> Replaces the "Open items" list in §7. Every item in §7 is answered here.

### 9.1 Component license matrix

| Component | License | Obligation | Risk |
|---|---|---|---|
| AOSP (framework, ART, bionic, init, SurfaceFlinger) | **not uniform**: mostly Apache-2.0, some BSD/MIT, a little GPL | keep NOTICE + per-file attribution; may be modified and distributed | low |
| GKI kernel | GPL-2.0-**only** | publish source + config + patches; provide a build script | medium |
| crosvm | BSD-3-Clause | attribution | low |
| gfxstream | Apache-2.0 | NOTICE | low |
| Mesa / venus | MIT | attribution | low |
| QEMU (Windows fallback) | GPL-2.0 | source + written offer; **avoid in-process linkage** | **high** if integrated wrongly |
| Waydroid (M4) | GPL-3.0 | full copyleft on derivatives | **high** if code is copied |
| Rust crates | MIT/Apache-2.0 dual | attribution | low |
| r8brain (audio resampler DLL, Windows) | **MIT** (audited 2026-12-15: tag `version-6.5`, commit `3c930bf`) | copyright and permission notice in [NOTICE](../../NOTICE); the DLL ships in the release package | low |
| Prebuilt AOSP image | per-file licenses apply | same as AOSP | low |
| Serapis logo (Bugdroid head) | CC BY 3.0 | attribution + license link + change marking (see `ATTRIBUTION.md`) | low |
| **GApps (MindTheGapps/OpenGApps)** | **no license grants redistribution rights** | none | **forbidden** |
| **Play Store** | proprietary + ToS | n/a | **forbidden** for redistribution |
| **Widevine** | proprietary, per-device license | n/a | cannot be included |
| **libhoudini / libndk_translation** | proprietary | n/a | cannot be included |

Important note: **AOSP is not one license.** Each file carries its own header. The practical
rule: judge compliance per file, not per repo. That is what makes "AOSP is Apache-2.0" a
dangerous simplification.

### 9.2 Three risk zones

| Zone | Contents | Rule |
|---|---|---|
| **Safe** | AOSP, crosvm, gfxstream, Mesa, Rust crates | free to distribute; attribution and NOTICE are enough |
| **Must comply** | GPL-2.0 kernel, GPL-2.0 QEMU, GPL-3.0 Waydroid | source must be available; **separate process, not linkage** |
| **Forbidden to distribute** | GApps, Play Store, Widevine, ARM translators | never go into a download package |

The GPL-2.0 on the kernel does not "infect" ART/bionic because both are separate userspace
processes, the same boundary that makes Android itself lawful. But **modifying the kernel and
then hiding the patches is a violation**, and that is the one part of this project with real
risk.

### 9.3 Legal decisions (L1-L8)

| # | Decision | Consequence |
|---|---|---|
| L1 | **Never distribute GApps.** The core image is Google-free. The "BYO-Play" variant is built **by the user** with a provided script | removes the biggest copyright risk |
| L2 | Kernel source + config + patches published in the same repo, with a reproducible build script | satisfies GPL-2.0 |
| L3 | QEMU and Waydroid run as **separate processes** over IPC, not linked | avoids derivative work questions |
| L4 | The product does not use the word "Android" in its name; descriptions use the nominative form ("runs Android apps") | Google trademark |
| L5 | Images, kernel, and installer are signed; unsigned builds are rejected | update integrity |
| L6 | Unsupported features (banking/Integrity, VPN, Widevine L1) are stated explicitly in the UI and the FAQ | reduces claims and complaints |
| L7 | No telemetry. Play Services are active only if the user picks the BYO variant | privacy |
| L8 | Patches to crosvm/gfxstream go upstream | reduces maintenance load rather than being a courtesy |

L8 is operational rather than legal: a long lived fork of an active project means carrying
the divergence forever. Upstreaming is cheaper.

### 9.4 Distribution

**Windows**

| Decision | Choice | Reason |
|---|---|---|
| Format | MSI or a custom installer | MSIX makes installing VM components and driver-less config hard |
| Signing | code signing certificate (OV is enough, EV clears faster) | SmartScreen blocks unsigned binaries |
| Privilege | UAC **only when enabling the Windows Hypervisor Platform feature**; user-level after that | install experience |
| Size | installer < 50 MB, image downloaded on first run | avoid a 3 GB download up front |

The prerequisite check belongs up front, not at launch: Hyper-V/WHPX enabled, VT-x in the
BIOS, virtualization not disabled by antivirus.

**Linux**

| Format | v1? | Notes |
|---|---|---|
| .deb / .rpm | ✅ | direct `/dev/kvm` access; least friction |
| AppImage | ✅ | no installation, good for trying it out |
| Flatpak | ⏳ deferred | the sandbox blocks `/dev/kvm`; it needs `--device=all`, which weakens the sandbox |

**Image delivery**

- 1.5-3 GB. Resumable download, SHA-256 verification **and** an ed25519 signature.
- Delta updates (bsdiff/zstd) so a monthly update does not mean another 3 GB.
- Expectations set in the UI: "download once, ±2 GB".

### 9.5 Updates and maintenance: the cost most often ignored

Android ships a **monthly security bulletin**. Owning a compatibility layer means owning the
patch responsibility: every month the image has to be rebuilt, tested, and released. With
prebuilt images that is **±1 working day per month**. It is not optional; without it the
product becomes an aging attack surface.

| Channel | Contents | Rollback |
|---|---|---|
| stable | fully tested, weekly | keep 1 previous image |
| beta | nightly | n/a |

The **supervisor ↔ kernel ↔ image** compatibility matrix has to be explicit and tested (R6).
An image update that changes the kernel ABI has to reject the old supervisor, not crash.

### 9.6 Privacy

- No telemetry. No analytics SDK.
- User data (files, clipboard, accounts) stays local. Two-way clipboard is documented as a
  feature that can be turned off.
- If the user picks the BYO-Play variant, data flows to Google by their choice, stated in the
  UI instead of hidden.
- A short privacy policy is required before a public release, because this application sees
  personal files.

### 9.7 Take these to a lawyer (do not decide alone)

1. **GApps**: even a "user builds it themselves" script has nuances in some jurisdictions.
2. **Codec patents**: H.264/HEVC have patent pools separate from the code license. This is
   the reason for R10 below.
3. **Trademarks**: the limits of "nominative fair use" differ between countries.
4. **Distribution in the European Union**: consumer obligations and GDPR if there are
   accounts or telemetry.

### 9.8 Additional derived requirements

| # | Requirement | Origin |
|---|---|---|
| R10 | Offload video decoding to the host hardware codec (virtio-video) instead of AOSP software codecs | patents + performance |
| R11 | Google-free core image; users build the BYO-Play variant with a script | L1 |
| R12 | Kernel source + config + build script published | L2 |
| R13 | Supervisor/kernel/image compatibility matrix enforced at startup | 9.5 |

R10 is worth the effort because it settles three problems at once: CPU load, video quality,
and exposure to software codec patents.

### 9.9 Project decisions (settled 2026-12-01)

| Decision | Value | Consequence |
|---|---|---|
| Project license | **Apache-2.0** | see [ADR-0002](../adr/0002-license-apache-2.0.md) |
| Monetization | **Free** | no commercial license and no paid tier; image CDN cost is carried by the maintainer |
| First target user | **Developer**, then ordinary users | see [ADR-0003](../adr/0003-developer-first.md); M1 gets the developer bridge, M2 drops in priority |
| BYO-Play route | **A for v1**, fully Google-free; option B is evaluated after M5 | see §9.10 |

### 9.10 Decision: the BYO-Play route

**Definition.** BYO-Play (*Bring Your Own Play*) means the project never distributes Google
components. The downloaded image is pure AOSP. Users who want commercial apps add Play
Services themselves, on their own machine, using a script the project provides.

**Why this is a decision and not a detail.** Play Services and the Play Store belong to
Google and no license grants redistribution rights. Bundling them in the installer is
copyright infringement (see §9.1). Without Play Services, commercial apps do not run, so this
choice decides who can use Serapis.

| Option | What the user downloads | Commercial apps | Legal risk |
|---|---|---|---|
| **A. Pure Google-free** | clean AOSP | no | none |
| **B. BYO-Play script** | clean AOSP + script; the user runs it | yes, after extra steps | low to medium |
| **C. GApps in the installer** | AOSP + Google | yes | **infringement, rejected by L1** |

**Decision (2026-12-01): A for v1**, with B reviewed after M5. The reasoning follows D9:
developers test their own APKs and do not need the Play Store. Deferring B keeps the critical
path free of legal risk during the least certain phase. B can be added later as a separate
script without changing the architecture.

Accepted consequence: during v1, apps that depend on Play Services (WhatsApp, Instagram,
marketplace apps) **will not run**. This is stated in the UI and the FAQ per L6, so users do
not discover it on their own. If B is adopted later it arrives as a separate image variant
rather than as part of the core image, and never as a file downloaded from the project
server.

---

## 10. History (continued)

| Date | Change |
|---|---|
| 2026-12-01 | Section 4: license matrix, risk zones, L1-L8, distribution, update policy, privacy, R10-R13 |
| 2026-12-01 | **v0.3:** §9.9 settled (Apache-2.0, free, developers first); §9.10 opens the BYO-Play question; execution order M0→M1→M3→M4→M5; M1 gets the developer bridge |
| 2026-12-01 | **v0.4:** §9.10 settled: v1 is fully Google-free, the BYO-Play option is reviewed after M5. No project decisions remain open |
| 2026-12-01 | **v0.5:** prior art research on nine projects; control channel moves to `hvc` (ADR-0004); snapshot becomes a separate mode (ADR-0005); cli/API/boot property/profile contracts settled; R14-R17 |
| 2026-12-01 | **v0.6:** §7.1 closed: Windows audio verified (`win_audio`, Core Audio, capture present), redistribution of AOSP CI artifacts declared forbidden on the basis of the kernel GPL, snapshot size derived rather than quoted, latency still a hypothesis; r8brain added to the license matrix §9.1 |
| 2026-12-01 | **v0.7:** M0-M5 execution plans written in `docs/plans/` (M0/M1 detailed, M2-M5 outline); the shell uses egui ([ADR-0006](../adr/0006-shell-egui.md)); guest window ownership decided in M1 ([ADR-0007](../adr/0007-window-ownership.md)); workspace skeleton and basic CI added |
| 2026-12-03 | **v0.8:** M0 returned fail on boot time, gfxstream fps and Windows. M1 is Linux x64 only and Windows is v1.5 ([ADR-0011](../adr/0011-m1-scope-after-m0.md)); the console layout is twenty ports ([ADR-0010](../adr/0010-console-port-layout.md)) |
| 2026-12-03 | **v0.8.1:** Windows support includes Windows 10 22H2+ as well as Windows 11, matching the measured host; the shipped profile descriptions are in English |
| 2026-12-15 | §9.1: the r8brain audit is closed. The library is MIT (`version-6.5`, commit `3c930bf`), the shipped `r8Brain.dll` is rebuilt with the Release CRT, and the obligation is recorded in `NOTICE` ([evidence](../evidence/2026-12-15-windows-r8brain-release-crt.md)) |
