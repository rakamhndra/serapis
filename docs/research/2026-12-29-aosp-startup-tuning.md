# AOSP startup tuning for v0.6.0-alpha (Spike S4)

Date: 2026-12-29.
Scope: bounded, honest changes to reduce AOSP guest startup work and unnecessary guest services for v0.6.0-alpha on Windows/WHPX with the prebuilt Android 17 image (`CP2A.260605.016`, build `16968706`).
Method: read-only inspection of `<repo>` and primary sources; no VM was booted and no image was located or modified by this spike.
All timings and memory numbers below are copied from existing repo evidence on the reference host (Windows 10 22H2, Intel i5-8350U 4c/8t, 7.84 GiB RAM, Intel UHD 620, WHPX, crosvm pin `80376d9`).
Short answer: the defensible v0.6.0-alpha changes are an honest framework-ready event, the already-measured desktop image profile, a hardened pending-launch path, and keeping the scanout pool at its default one display; per-app service subsets and Windows balloon/doze are not feasible in this slice.
Only this research file was written; no other repo file was changed, committed, or pushed.

## 1. Measured baseline

| Measure | Value | Source |
|---|---:|---|
| Cold boot `session start` to `ready`, 3 runs (2026-12-14) | 38.87 s, 27.50 s, 22.68 s; p50 27.50 s | [ADR-0007 spike](../evidence/2026-12-14-windows-adr-0007-spike.md) |
| Boot to `ready` (2026-12-10 stability) | 46.4 s | [2h stability](../evidence/2026-12-10-windows-2h-stability.md) |
| Boot to `ready` after agent image fix (2026-12-10) | about 65 s | [agent image build](../evidence/2026-12-10-agent-image-build.md) |
| Boot to `ready` (2026-12-19 Task 5 probe) | 46,887.2 ms | [Task 5 close](../evidence/2026-12-19-m3-task5-close-task.md) |
| Boot to `ready` (2026-12-20 live regression) | 39,652.3 ms | [M3 acceptance](../evidence/2026-12-20-m3-acceptance.md) |
| Baseline boot-to-ready median, 5 cold runs (2026-12-21) | 45,433.5 ms | [repack desktop spike](../evidence/2026-12-21-guest-repack-desktop.md) |
| Seven-package debloat median boot-to-ready, 3 cold runs | 39,683.3 ms (-12.65%) | [repack desktop spike](../evidence/2026-12-21-guest-repack-desktop.md) |
| Eight-display boot-to-ready (Task 7) | 50,876.9 to 51,030.9 ms | [8-window soak](../evidence/2026-12-19-m3-task7-stress-8win.md) |
| Guest `sys.boot_completed=1` action timestamp (boot spike) | about 8 s of guest time | [Windows boot spike](../evidence/2026-12-07-windows-boot-spike.md) |
| Guest idle memory available, baseline / debloated | 1,626,364 KiB / 1,688,036 KiB (+3.79%) | [repack desktop spike](../evidence/2026-12-21-guest-repack-desktop.md) |
| Host working set, baseline / debloated | 4,367,626,240 B / 4,367,392,768 B (-0.005%) | [repack desktop spike](../evidence/2026-12-21-guest-repack-desktop.md) |
| Installed packages, baseline / debloated | 153 / 146 | [repack desktop spike](../evidence/2026-12-21-guest-repack-desktop.md) |
| Guest zram swap at boot | about 2.18 GiB (2,281,988 KiB) | [repack desktop spike](../evidence/2026-12-21-guest-repack-desktop.md) |
| `debug.sf.nobootanimation=1` median boot-to-ready | 64,044.6 ms (regression, rejected) | [repack desktop spike](../evidence/2026-12-21-guest-repack-desktop.md) |

The boot numbers vary with host activity and range from about 23 s to about 65 s on one host (see the table above).
The supervisor boot timeout defaults to 90 s in [run.rs](../../crates/serapis-supervisor/src/run.rs) (`RunConfig::new`, line 63) and in [serapis-supervisor.rs](../../crates/serapis-supervisor/src/bin/serapis-supervisor.rs) (line 87).
`serapis session start` returns as soon as `state.json` reports `booting` or `ready` and only waits up to 30 s for the supervisor to spawn, not for the guest to boot ([commands.rs](../../crates/serapis-cli/src/commands.rs), lines 1141-1182).

Runtime launch inputs today:
- `SessionConfig` stores `profile`, `memory_mb` 3072, `gpu_mode` guest, and paths ([session.rs](../../crates/serapis-core/src/session.rs), lines 20-32).
- `serapis init` and Setup AOSP write `memory_mb: 3072` and `profile: "phone"` into `session.json` ([image_setup.rs](../../crates/serapis-cli/src/image_setup.rs), lines 772-779 and caller at line 1326).
- `session start` passes `--mem <session.memory_mb>` and `--profile <session.profile>` to the supervisor ([commands.rs](../../crates/serapis-cli/src/commands.rs), lines 1123-1128).
- The supervisor accepts `--mem` and `--profile` but hardcodes `vcpus: 4` in the `LaunchSpec` ([serapis-supervisor.rs](../../crates/serapis-supervisor/src/bin/serapis-supervisor.rs), line 354) and has no `--vcpus` flag.
- `profiles/*.json` has `resources.vcpus` and `resources.memory_mb` (phone: 4 vCPU, 3072 MB; desktop/tablet: 6 vCPU, 4096 MB), but no production code calls `Profile::from_file`; it appears only in tests ([profile.rs](../../crates/serapis-core/src/profile.rs) and the profile tests).
- `--profile` on the CLI selects the boot property string `androidboot.serapis_profile`, not the JSON resources ([cli.rs](../../crates/serapis-cli/src/cli.rs), lines 14-15).
- Display pool: `session start --displays <N>` (default 1, max 16) emits `displays=[[mode=windowed[720,1280]],...],backend=2d` ([commands.rs](../../crates/serapis-cli/src/commands.rs), lines 1396-1434) and `--display-inputs <N>`.
- Kernel cmdline is only `console=hvc0 androidboot.serapis_profile=<p> androidboot.serapis_gpu_mode=<m>` ([serapis-supervisor.rs](../../crates/serapis-supervisor/src/bin/serapis-supervisor.rs), lines 349-352); `earlycon=true` is on the raw serial.
- `--no-usb` and `--no-smt` exist in `LaunchSpec` and the supervisor parser but default to false and are never passed by `session start` ([serapis-supervisor.rs](../../crates/serapis-supervisor/src/bin/serapis-supervisor.rs), lines 79-80 and 117-118).
- `net: NetMode::Slirp` is set in the spec but no `--net` flag is emitted ([lib.rs](../../crates/serapis-hypervisor/src/lib.rs), lines 604-606).
- Supervisor restart budget is `MAX_RESTARTS = 3` with a 1 s pause between attempts, so a failed cold boot can occupy up to roughly 4 minutes before `failed` ([serapis-supervisor.rs](../../crates/serapis-supervisor/src/bin/serapis-supervisor.rs), lines 218 and 255-282).
- `session stop` is graceful only from `Ready`; from `Booting` it terminates the supervisor tree by PID ([commands.rs](../../crates/serapis-cli/src/commands.rs), lines 1197-1217), and on Windows crosvm is always stopped with `taskkill /T /F` ([serapis-supervisor.rs](../../crates/serapis-supervisor/src/bin/serapis-supervisor.rs), lines 454-468).
- Agent startup fixed work is small but visible: two `stty` helper shells held open for raw mode and one touchscreen-bind thread retrying up to 60 times at 1 s intervals ([AgentService.kt](../../guest/agent/src/main/java/dev/serapis/agent/AgentService.kt), lines 18-78).

## 2. Can Serapis run only the services an app needs?

No, not without changing the Android framework itself, which is outside v0.6.0-alpha.
The evidence is in AOSP `system_server` architecture, not a Tunable setting:
- `SystemServer.main` always calls `startBootstrapServices`, `startCoreServices`, and `startOtherServices` in sequence, and these start the service graph unconditionally ([SystemServer.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/java/com/android/server/SystemServer.java), lines 976-978 and 1110-3480).
- `ActivityManagerService` and `PackageManagerService` are bootstrap services started inside that sequence ([SystemServer.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/java/com/android/server/SystemServer.java), lines 1220 and 1313).
- `ActivityManagerService.systemReady` starts persistent direct-boot-aware apps before boot completes, and `finishBooting` sets `sys.boot_completed=1` only after boot animation completion ([ActivityManagerService.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/core/java/com/android/server/am/ActivityManagerService.java), lines 5142-5252, 5321-5331, 8961, 9092-9097).
- Package scanning happens inside `PackageManagerService.main` and `PackageManagerService.systemReady`, both part of `system_server` startup ([SystemServer.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/java/com/android/server/SystemServer.java), lines 1310-1320 and 3068-3069).
- `pm disable-user` and `pm enable`/`default-state` toggle the enabled state of a package or component, not the framework service graph ([PackageManagerShellCommand.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/core/java/com/android/server/pm/PackageManagerShellCommand.java), lines 287-298 and 4892-4903).
- `am force-stop` stops an app and its services ([ActivityManagerShellCommand.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/core/java/com/android/server/am/ActivityManagerShellCommand.java), lines 316 and 780), and the AMS logs `Force stopping` before killing the process ([ActivityManagerService.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/core/java/com/android/server/am/ActivityManagerService.java), lines 4284-4345).

The guest agent has no generic shell or package-control RPC; it only exposes fixed methods such as `launch_app`, `stop_app`, `list_packages`, `install_package`, `get_runtime_stats`, and screenshot/icon calls ([Commands.kt](../../guest/agent/src/main/java/dev/serapis/agent/Commands.kt), lines 26-44).
Adding `pm disable-user` at runtime would therefore require a new control API method, its CLI counterpart, docs, and tests under the project rules, and it is not a v0.6.0-alpha requirement.
The bounded alternative is image-level trimming of verified optional packages through `tools/m1/desktop-profile.json`, which already has a deny-list and measured boot benefit ([ADR-0025](../adr/0025-guest-image-repack-provenance.md)).

## 3. Honest framework readiness: why `boot_completed` fires early

Current sequence:
1. `dev.serapis.agent` is a persistent `android:sharedUserId="android.uid.system"` app with a direct-boot-aware service and receiver ([AndroidManifest.xml](../../guest/agent/src/main/AndroidManifest.xml), lines 2-36).
2. AMS `systemReady` calls `startPersistentApps(PackageManager.MATCH_DIRECT_BOOT_AWARE)` ([ActivityManagerService.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/core/java/com/android/server/am/ActivityManagerService.java), lines 9092-9097), which starts `AgentApplication.onCreate`.
3. `AgentApplication.onCreate` starts `AgentService` ([AgentApplication.kt](../../guest/agent/src/main/java/dev/serapis/agent/AgentApplication.kt), lines 11-15), and `AgentService.onCreate` opens `hvc3`/`hvc4`, puts them in raw mode, and starts the HVC threads ([AgentService.kt](../../guest/agent/src/main/java/dev/serapis/agent/AgentService.kt), lines 12-35).
4. `EventWriter.run` immediately writes the `boot_completed` event on `hvc4` and only then starts one-second heartbeats ([EventWriter.kt](../../guest/agent/src/main/java/dev/serapis/agent/EventWriter.kt), lines 15-23); its own comment says it means the agent is up, not that the framework finished booting ([EventWriter.kt](../../guest/agent/src/main/java/dev/serapis/agent/EventWriter.kt), lines 10-12).
5. The supervisor session loop accepts any event frame whose payload contains `boot_completed` ([session.rs](../../crates/serapis-supervisor/src/session.rs), lines 25 and 43-53), performs the token handshake, then `run.rs` calls `driver.on_boot_completed()` and writes `State::Ready` ([run.rs](../../crates/serapis-supervisor/src/run.rs), lines 112-129).
6. `get_status` also hardcodes `"boot_state": "ready"` regardless of the real framework state ([Commands.kt](../../guest/agent/src/main/java/dev/serapis/agent/Commands.kt), lines 26-33).

This is why `state=ready` and the shell's Ready phase only prove the agent can answer RPCs, and why launching an app immediately after Ready can race with framework/package readiness.
AOSP sets `sys.boot_completed=1` in `ActivityManagerService.finishBooting()` after `PHASE_BOOT_COMPLETED`, and `finishBooting()` itself waits for boot animation completion ([ActivityManagerService.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/core/java/com/android/server/am/ActivityManagerService.java), lines 5142-5151, 5198-5224, 5321-5331); SystemUI is started in `startOtherServices` before this ([SystemServer.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/java/com/android/server/SystemServer.java), line 3474).
The minimal honest change:
- In `EventWriter.run`, before writing `boot_completed`, poll `getprop sys.boot_completed` through the agent's existing `Shell.run` helper until it returns `1`, for example every 250-500 ms; this avoids hidden-API compile issues because `SystemProperties` is not in the public SDK 35 stubs ([Shell.kt](../../guest/agent/src/main/java/dev/serapis/agent/Shell.kt), lines 12-16; [guest/agent/AGENTS.md](../../guest/agent/AGENTS.md)).
- Keep the wire payload `boot_completed` unchanged so `serapis-agent-protocol`, `session.rs`, and the existing fake-guest tests keep working; only redefine the timing in the guest and update [boot-properties.md](../reference/boot-properties.md) section 4 and the `EventWriter` comment.
- Change `Commands.get_status` to report `boot_state` from the same `sys.boot_completed` check instead of a constant.
- Keep the supervisor's 90 s `boot_timeout` bounded but consider raising the defaults in `run.rs:63` and `serapis-supervisor.rs:87` (for example to 120-180 s) after measuring the delta, because the honest event will arrive later and the known measured range already reaches about 65 s.
- Do not emit a second event or change the RPC protocol in this slice; that would need an ADR and protocol tests.
- Measurement: log the guest `getprop sys.boot_completed` timestamp and the event timestamp on cold boots, compare old vs new boot-to-ready over at least 3-5 runs, and launch an app immediately after Ready to verify PackageManager and ActivityManager accept it.
- Approval: the guest APK and image must be rebuilt on a Linux host; changing the documented boot sequence in `boot-properties.md` is a contract wording change, and raising a default timeout is a supervisor argument change, so both need owner approval.

Exact P0 touch points:
- `guest/agent/src/main/java/dev/serapis/agent/EventWriter.kt` `run()`: wait for `getprop sys.boot_completed` before writing the frame; keep the existing heartbeat loop after it.
- `guest/agent/src/main/java/dev/serapis/agent/Commands.kt` `get_status`: derive `boot_state` from the same property check.
- `docs/reference/boot-properties.md` section 4: state that `boot_completed` means the framework has set `sys.boot_completed=1`, not merely that the agent opened its channels.
- `crates/serapis-supervisor/src/run.rs` `RunConfig::new` and `crates/serapis-supervisor/src/bin/serapis-supervisor.rs` `--boot-timeout` default: optional bound increase only after measuring the new event delay.
- The supervisor handshake path and `serapis-agent-protocol` need no format change, and the existing tests using a `boot_completed` payload keep their wire contract.

## 4. Resource tuning (what can change, what needs approval)

- Memory: session memory is already passed to crosvm as `--mem size=3072`; profiles' `memory_mb` is not read at runtime, so "session/profile memory not passed" is only true for the profile JSON resources, not for `session.json`.
- vCPUs: the supervisor hardcodes 4 vCPUs; wiring profile resources or adding a `--vcpus` flag touches supervisor arguments and `LaunchSpec`/profile consumption and needs approval, and no repo measurement shows that fewer vCPUs speeds up Android boot.
- Displays: `--displays` creates a fixed scanout pool at VM start, default 1, and there is no hot-add at crosvm pin `80376d9` (ADR-0017); every extra scanout costs host memory (about 4.1 MB private bytes per extra display in the 2026-12-17 two-window measurement) and adds guest display/task surfaces ([ADR-0017](../adr/0017-m3-host-task-windows.md), [window bridge evidence](../evidence/2026-12-17-m3-window-bridge.md)).
  Keeping the default 1 is the only bounded startup-cost choice, and the shell must fail cleanly when a second simultaneous app has no slot ([window.rs](../../crates/serapis-shell/src/window.rs), lines 1671-1681).
  Lazy scanout allocation would require a crosvm presenter/control change and an ADR change, so it is out of scope for v0.6.0-alpha.
- `--no-usb`: the existing `LaunchSpec` supports it and the M0 image needs no USB controller ([lib.rs](../../crates/serapis-hypervisor/src/lib.rs), lines 314-317); passing it from `session start` only changes supervisor arguments using existing fields and can be measured as a low-risk P2 experiment, but no benefit is measured yet.
- `--no-smt`: also supported and currently false; it changes vCPU topology and needs a live boot comparison before adoption, not an assumption.
- Audio/network: Windows audio uses crosvm's automatic vhost-user sound device and sends no `--virtio-snd` flag ([ADR-0028](../adr/0028-windows-audio-transport.md)); network is not passed by `LaunchSpec`. There is no measured startup win to take here without new work.
- Kernel cmdline: adding boot properties beyond the documented `androidboot.serapis_*` contract requires a boot-property contract ADR ([boot-properties.md](../reference/boot-properties.md)); no kernel cmdline option in repo evidence has a measured startup benefit, so do not add one speculatively.
- Balloon/doze: the supervisor uses `NoopControl` on all platforms ([serapis-supervisor.rs](../../crates/serapis-supervisor/src/bin/serapis-supervisor.rs), lines 24-39), the binary never sends idle/wake requests, and the FFI `VmmControl` implementation is behind the `crosvm-control` feature and links `libcrosvm_control`, which the repo says is built from crosvm source on the Linux host ([lib.rs](../../crates/serapis-vmm-control/src/lib.rs), lines 39-46, 160-231). Freeing guest host RAM via balloon or pause/doze on Windows needs new control-plane work and is not a v0.6.0-alpha one-liner.
- `debug.sf.nobootanimation=1` must not be used; it regressed boot-to-ready from a 45,433.5 ms median to 64,044.6 ms in five runs, and ADR-0025 keeps the tuning property list empty ([ADR-0025](../adr/0025-guest-image-repack-provenance.md), [evidence](../evidence/2026-12-21-guest-repack-desktop.md)).

- Any extra boot property, profile-resource wiring, or kernel cmdline change is a contract change and stays out of scope without a new ADR.
- ADR-0011 (Linux-first deferral), ADR-0013 (Windows/2D alpha), ADR-0017 (fixed scanout pool and unchanged `LaunchSpec`/profiles), ADR-0019 (only runtime display override exception), and ADR-0020 (close path) remain intact under the P0/P1 changes above; only P2 items touch them and each names the approval it needs.

## 5. Guest trimming options

Existing capability: `tools/m1/build-agent-image.sh --profile tools/m1/desktop-profile.json` applies a declarative allow-list before `mkfs.erofs` and records the report in `artifacts.json` ([build-agent-image.sh](../../tools/m1/build-agent-image.sh), lines 404-434; [image_profile.py](../../tools/m1/image_profile.py), lines 239-317).
The verified profile removes exactly seven packages: `com.android.dreams.basic`, `com.android.dreams.phototable`, `com.android.printspooler`, `com.android.printservice.recommendation`, `com.android.wallpaperbackup`, `com.android.bips`, and `com.android.wallpaper.livepicker` ([desktop-profile.json](../../tools/m1/desktop-profile.json), lines 28-57).
It protects the agent, desktop overlay, Settings, SystemUI, WebView, PackageInstaller, PermissionController, launcher fallbacks, core telephony/input packages, and Bluetooth through the deny-list ([image_profile.py](../../tools/m1/image_profile.py), lines 28-52).
The measured effect is a 12.65% lower median boot-to-ready (45.43 s to 39.68 s) and +3.79% guest available memory, with Settings, Gallery3d, and DeskClock launches and screenshots unchanged ([repack desktop spike](../evidence/2026-12-21-guest-repack-desktop.md)).
The profile is opt-in since ADR-0025, and the repo does not prove whether the currently shipped channel image was built with `--profile`; verify the image `artifacts.json` before claiming the win in v0.6.0-alpha.
No additional package removal is defensible from repo evidence alone because the full 153-package list and exact partition paths are not recorded here; the method for adding a candidate is to pull the live `serapis app list --json`, verify the package-to-path mapping with `aapt2 dump packagename` on the extracted M3 tree, add the verified pair only after reviewing the deny-list, and re-run the five-run boot/screenshot/crash protocol.
For runtime toggling, `pm disable-user` is reversible with `pm enable` or `pm default-state` ([PackageManagerShellCommand.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/core/java/com/android/server/pm/PackageManagerShellCommand.java), lines 287-298 and 4892-4903), but the agent has no generic shell RPC and adding one expands the control API; do not add it in v0.6.0-alpha.
Candidate classes that would need device verification before any profile change are optional AOSP apps that are not in the deny-list (dreams/printing/wallpaper backup are already removed; anything else must be discovered on the live image, not guessed here).
Risks to check for any removal: launcher/SystemUI availability, keyboard/input, audio routing, Settings access, and the boot crash log (baseline already has 3 `com.android.bluetooth` `am_crash` lines, not caused by the profile) ([evidence](../evidence/2026-12-21-guest-repack-desktop.md), lines 114-123).

## 6. Lazy VM and background launch

Where the state machines live:
- Supervisor session lifecycle and state file: `run.rs` / `session.rs` and `serapis-core::state::State`; `serapis-core::session::SessionRecord` writes `state.json` on every transition.
- CLI start/stop: `run_session_start` and `run_session_stop` in [commands.rs](../../crates/serapis-cli/src/commands.rs), lines 1069-1260; start clears a stale state file, spawns the supervisor, and reports `booting` or `ready`.
- Shell launcher phases: `LauncherPhase` maps `state.json` to `Stopped`/`Booting`/`Ready`/`Error` ([launcher.rs](../../crates/serapis-shell/src/launcher.rs), lines 119-149), refreshed from disk in `App::refresh` ([window.rs](../../crates/serapis-shell/src/window.rs), lines 1606-1629); Start/Stop spawn the CLI commands ([window.rs](../../crates/serapis-shell/src/window.rs), lines 2649-2675).
- Existing pending launch: `--launch-app` is parsed in [launcher.rs](../../crates/serapis-shell/src/launcher.rs), lines 48-60, shortcuts pass `--backend <mode> --launch-app <pkg>` ([shortcuts.rs](../../crates/serapis-shell/src/shortcuts.rs), line 377), and `PendingLaunchApp` starts the session on `Stopped`/`Error`, waits for `Ready`, then calls `launch` ([window.rs](../../crates/serapis-shell/src/window.rs), lines 157-161, 370-374, 821-892).

What is missing for a clean cold-boot background launch:
- The CustomAosp branch has no timeout or terminal failure cleanup for `PendingLaunchApp`; only MyPhone uses the 60 s `PENDING_PHONE_LAUNCH_TIMEOUT` ([window.rs](../../crates/serapis-shell/src/window.rs), lines 93 and 853), and `LauncherPhase::Error` unconditionally calls `start_session` again ([window.rs](../../crates/serapis-shell/src/window.rs), lines 839-844), which risks a restart loop after supervisor retries are exhausted.
- Single-instance forwarding is bypassed for launch arguments ([main.rs](../../crates/serapis-shell/src/main.rs), lines 32-75) and `IpcCommand` only carries Focus, Setup, and InstallApk, so clicking a shortcut while the shell is running does not queue the pending launch on the existing instance.
- If lazy VM means "do not boot until the first app is launched", the shell currently has no auto-start path; adding one is a product decision, while the existing explicit Start and `--launch-app` path can stay lazy with the timeout and IPC fixes above.

## 7. Force-stop on close

Existing behavior is already the right guest-side cleanup.
Closing a task viewport sends `closeTask` on a worker, `WindowBridge.close` clears the task display's forced size/density and calls `Shell.forceStop` (`am force-stop`), verifies the package stays installed, and `close_verify` checks the task and SurfaceFlinger surface are gone ([WindowBridge.kt](../../guest/agent/src/main/java/dev/serapis/agent/WindowBridge.kt), lines 545-577; [window.rs](../../crates/serapis-shell/src/window.rs), lines 1796-1873).
A failed `closeTask` falls back to `stopApp` for the registered package ([window.rs](../../crates/serapis-shell/src/window.rs), lines 1834-1863), and ADR-0020 fixes the contract ([ADR-0020](../adr/0020-m3-close-task.md)).
Task 5 and Task 7 evidence show `close_verify` reports `task_present=false` and `surface_present=false`, layers drop by 28 per eight-task close-all, and packages remain installed ([Task 5](../evidence/2026-12-19-m3-task5-close-task.md), [8-window soak](../evidence/2026-12-19-m3-task7-stress-8win.md)).
AOSP force-stop kills all processes of the package and marks it stopped until explicitly launched ([ActivityManagerService.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/core/java/com/android/server/am/ActivityManagerService.java), lines 4284-4345; [ActivityManagerShellCommand.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/core/java/com/android/server/am/ActivityManagerShellCommand.java), lines 316 and 780).
That frees guest app memory inside the 3072 MB guest, but it does not return host physical memory because Windows has no balloon/doze wiring (`NoopControl`); use `serapis dev stats --json` before and after close to measure guest `mem_avail_kb`, and measure host process working set separately to see that it stays flat.
No additional force-stop code is needed for v0.6.0-alpha; the remaining host-memory win requires balloon or stopping the VM.

## 8. Prioritized backlog

| Priority | Change | Files and functions | Expected benefit | Measurement | Approval |
|---|---|---|---|---|---|
| P0 | Gate guest `boot_completed` on `sys.boot_completed=1`, make `get_status` report real state, update boot-sequence doc | [EventWriter.kt](../../guest/agent/src/main/java/dev/serapis/agent/EventWriter.kt), [Commands.kt](../../guest/agent/src/main/java/dev/serapis/agent/Commands.kt), [boot-properties.md](../reference/boot-properties.md) | `ready` honestly means framework ready; eliminates early-launch races | guest property/event timestamps, 3-5 cold boots, immediate app launch after Ready | guest APK/image rebuild on Linux host; contract wording approval |
| P0 | Raise default `boot_timeout` only if measured framework-ready delta approaches 90 s | [run.rs](../../crates/serapis-supervisor/src/run.rs) line 63, [serapis-supervisor.rs](../../crates/serapis-supervisor/src/bin/serapis-supervisor.rs) line 87 | avoids false `BootTimeout` restarts on slow hosts | cold boot distribution after P0 | supervisor argument default approval |
| P1 | Apply the verified desktop profile in the v0.6 image build and record it in artifacts | [build-agent-image.sh](../../tools/m1/build-agent-image.sh), [desktop-profile.json](../../tools/m1/desktop-profile.json), [ADR-0025](../adr/0025-guest-image-repack-provenance.md) | measured -12.65% median boot-to-ready, +3.79% guest memory | same five-run protocol plus app list/screenshot/crash checks | ADR-0025 opt-in decision and release image approval |
| P1 | Harden `PendingLaunchApp` timeout/error cleanup and forward launch requests over single-instance IPC | [window.rs](../../crates/serapis-shell/src/window.rs) `drive_pending_launch_app`, [launcher.rs](../../crates/serapis-shell/src/launcher.rs), [main.rs](../../crates/serapis-shell/src/main.rs), [single_instance.rs](../../crates/serapis-shell/src/single_instance.rs) | reliable shortcut cold-boot launch without restart loops | shell unit tests and one live cold-boot shortcut run | application code/test approval |
| P2 | Measure `--no-usb` (and only if measured, `--no-smt`) by passing existing flags from `session start` | [commands.rs](../../crates/serapis-cli/src/commands.rs) `run_session_start`, supervisor args | unknown; small device-probe reduction is possible | 3-5 cold boots with and without each flag, plus input/desktop checks | supervisor argument change; no `LaunchSpec` struct change |
| P2 | Keep default `--displays 1` for cold start and state scanout limits in UI/docs; do not hot-add | [commands.rs](../../crates/serapis-cli/src/commands.rs) `gpu_argument`, [ADR-0017](../adr/0017-m3-host-task-windows.md) | avoids eager scanout memory and surface work | host private bytes per extra display, multi-app launch failures | docs/UI only; crosvm change would need new ADR |
| P2 | Wire profile resources or a `--vcpus` flag only after a vCPU-count experiment | [profile.rs](../../crates/serapis-core/src/profile.rs), [image_setup.rs](../../crates/serapis-cli/src/image_setup.rs), supervisor `vcpus` | removes dead profile config; possible boot-time effect unknown | same cold-boot protocol at 2 vs 4 vCPU | `LaunchSpec`/profile contract approval |
| P2 | Balloon/doze on Windows or stop-VM-on-idle | `VmmControl`, `NoopControl`, Windows crosvm control endpoint | host RAM reclaim or lower idle CPU, not boot time | host working set and idle CPU; doze→ready latency | new control-plane implementation and ADR review |
| P2 | Additional package removals or runtime `pm disable-user` | [image_profile.py](../../tools/m1/image_profile.py), new guest control API if runtime | additive boot/memory gain, unmeasured | live app list + `aapt2` path check + five-run boot/crash protocol | profile expansion approval; control API change needs CLI/docs/ADR |

## 9. Measurement protocol for the next slice

- Use a throwaway `<session-dir>` and at least three fresh cold boots per variant, because recorded boot-to-ready varies from 22.68 s to 65 s on the same host.
- Poll `serapis --data-dir <session-dir> status --json` until `state=ready`, and record guest `getprop sys.boot_completed` and the `hvc4` `boot_completed` timestamp together.
- Immediately run `serapis --data-dir <session-dir> app launch com.android.settings --json` after Ready, then `app shot` to prove framework and SurfaceFlinger readiness.
- Record `serapis dev stats --json` before and after close for guest `mem_avail_kb` and SurfaceFlinger layers, and sample crosvm/supervisor host working set separately for host memory claims.
- Check `hvc2` log for `am_crash`/SystemUI deaths and confirm `session stop` leaves zero crosvm/supervisor processes.
- Run the same protocol for baseline vs profile image and for any `--no-usb`/`--no-smt` experiment before changing defaults.

## 10. Limits and blockers

This spike could not run a guest, locate the image or `<data-dir>`, or validate package paths on device, so all runtime gains beyond the copied 2026-12-21 measurements remain unmeasured hypotheses.
The pinned guest image is an Android 17 build (`CP2A.260605.016`) while the AOSP source citations use `refs/heads/main`; line numbers and exact implementation details should be confirmed against the pinned image's logs/properties before changing the guest.
Rebuilding the guest agent APK or `system_a` requires the Linux host toolchain and is explicitly outside a Windows-only change; the guest AGENTS file also warns that JDK 17 and public SDK 35 stubs are required.
The repo does not record the full 153-package baseline list or verify whether the shipped channel image already includes the desktop profile, so both need a live `serapis app list --json` and an `artifacts.json` check.
No additional package names are claimed as safe removals here; any future candidate must come from the live image and pass the creator deny-list review.
Balloon, doze, Windows crosvm control, and per-app service subsets are ruled out for v0.6.0-alpha within this bounded scope, rather than being presented as quick fixes.

## Sources

- [SystemServer.java (AOSP main)](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/java/com/android/server/SystemServer.java)
- [ActivityManagerService.java (AOSP main)](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/core/java/com/android/server/am/ActivityManagerService.java)
- [ActivityManagerShellCommand.java (AOSP main)](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/core/java/com/android/server/am/ActivityManagerShellCommand.java)
- [PackageManagerShellCommand.java (AOSP main)](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/core/java/com/android/server/pm/PackageManagerShellCommand.java)
- [Android OS core topics](https://source.android.com/docs/core/architecture)
- [Windows boot spike](../evidence/2026-12-07-windows-boot-spike.md)
- [ADR-0007 spike](../evidence/2026-12-14-windows-adr-0007-spike.md)
- [Two-hour stability](../evidence/2026-12-10-windows-2h-stability.md)
- [Agent image build](../evidence/2026-12-10-agent-image-build.md)
- [Task 5 close](../evidence/2026-12-19-m3-task5-close-task.md)
- [M3 acceptance](../evidence/2026-12-20-m3-acceptance.md)
- [Guest repack desktop spike](../evidence/2026-12-21-guest-repack-desktop.md)
- [8-window soak](../evidence/2026-12-19-m3-task7-stress-8win.md)
- [ADR-0011](../adr/0011-m1-scope-after-m0.md), [ADR-0013](../adr/0013-windows-first-v0.1.0-alpha.md), [ADR-0017](../adr/0017-m3-host-task-windows.md), [ADR-0019](../adr/0019-m3-resize-and-per-window-dpi.md), [ADR-0020](../adr/0020-m3-close-task.md), [ADR-0025](../adr/0025-guest-image-repack-provenance.md), [ADR-0028](../adr/0028-windows-audio-transport.md)
- [boot-properties.md](../reference/boot-properties.md)
- [crosvm-flags.md](../reference/crosvm-flags.md)
