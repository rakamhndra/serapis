# M3 acceptance: per-app windows on Windows/WHPX

| Item | Value |
|---|---|
| date | 2026-12-20 |
| repo commit under test | `efd91962eb12d3b4e27ee688b0b46e1eecea84ac` (`origin/main`, PR #35 merge) |
| host | Windows 10 Pro 22H2 (build 19045), Intel Core i5-8350U (4c/8t), 7.8 GB, Intel UHD Graphics 620; WHPX |
| driver version | 31.0.101.2141 |
| crosvm | pin `80376d9fc557e3d6a43de84f43a93e49e535d5dd` with patches `0001`, `0002`, `0003`, reused locally |
| crosvm.exe | 7,932,416 B, SHA-256 `4379487a6ed755d2d1c43c2e3dabcefaa308c1903a61a3371ffe042fdfed07c9` (unchanged) |
| guest image | build `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug`, Android 17 |
| kernel | `6.12.74-android16-6-g3ec022196c4e-ab15076761` |
| build tools | JDK 17, Gradle 8.14.3, Android SDK 35, build-tools 35.0.0, `mkfs.erofs` 1.9.4, `avbtool` 1.3.0 |
| agent APK | 2,520,261 B, SHA-256 `6a50e46f04a5f83923d9712cad1ba4e9ccc3132b624524e70c3d2a569d1c96d8` |
| system_new.img | 955,084,800 B, SHA-256 `a70b41a15ad298e899132789b4989f07ffd0d686e90119a5318c726c66c0e8d5` |
| vbmeta_system.img | 65,536 B, SHA-256 `bbd2417d6017a6438e9f4643c7aec54434e1c915440a90efca5ac1cc121fb7cb` |
| product_new.img | 292,118,528 B, SHA-256 `6985bf73ecb6c8eee84747357f75cecde01af3323deccbccee8c1dd24d3f3fad` (unchanged) |
| artifacts.json | 3,459 B, SHA-256 `89746007def97cd035ca678d7ce3ef7ada7e7b08549f9cda8bf91c9bca5141c1` |
| `gpt-agent.raw` | 12,884,901,888 B, SHA-256 `6ad9dba6748e905dea086124478f5439e6840e7883a7b4c1960b8f33a9c96498` |
| SerapisDesktopMode.apk | 8,538 B, SHA-256 `a1b88207b87b5c06b9cbbef3dcbc726829ae9498e961cb7941c8c41af7dd82fa` |

Paths are placeholders: `<repo>`, `<build-dir>`, `<session-dir>`, `<temp-dir>`, `<crosvm-dir>`, `<vendor-dir>`, `<out-dir>`.

## Verdict

M3 closes for Windows/WHPX with every §4 exit gate satisfied on `origin/main` at `efd9196`.
The acceptance audit maps each gate to the Task 1-7 evidence and PRs #29-#35 below.
The live single-window M1 regression ran on `efd9196` with the existing `gpt-agent.raw` `6ad9dba6...` and `crosvm.exe` `4379487a...`, without a guest, image or crosvm rebuild and without a Codespace.
Gate 1 and Gate 2 carry two explicit wording calibrations: snapping was driven on task 14 with task 15 isolation rather than on all three windows individually, and close uses the guest `am force-stop` path rather than a literal `Activity.onStop()` callback ([ADR-0020](../adr/0020-m3-close-task.md)).

## Exit-gate matrix

| Gate | Result | Evidence | PR and merge commit | Measured |
|---|---|---|---|---|
| Three windows | pass | [Task 2](2026-12-18-m3-task-registry-windows.md), [Task 4](2026-12-19-m3-task4-resize-dpi.md) | #30 `c3ce3a08`, #32 `f04199cb` | Displays `[0,2,3]`, tasks 13/14/15 for Settings, DeskClock and Gallery3d, three 670x1200 windows, non-black `0.7896/0.7633/0.6927`; two real Win32 `Win+Left` snaps on task 14 at 958x1041, dpi 458, dp width 335; restore to 670x1200@320; task 15 unchanged; 0 SystemUI crashes. |
| Lifecycle | pass as scoped | [Task 5](2026-12-19-m3-task5-close-task.md), [ADR-0020](../adr/0020-m3-close-task.md) | #33 `051ec2e5` | Host `WM_CLOSE` and `app close` call `closeTask` -> `clearResize` -> `Shell.forceStop` (`am force-stop`); tasks 15/14/16 leave active activity list and SurfaceFlinger (`task_present=false surface_present=false queries_ok=true`, attempts 2/3/3); packages stay installed and relaunch on display 3; 4/4 crosvm PIDs survive; sibling windows intact; focus hands to task 13; 0 SystemUI crashes. |
| Focus | pass | [Task 3](2026-12-19-m3-task3-focus-input.md), [Task 7](2026-12-19-m3-task7-stress-8win.md) | #31 `1f391fa7`, #35 `efd91962` | Host focus synchronized to tasks 13/14/15; key 29 delivered only to `fixture.two` (count 1), key 30 only to `fixture.three` (count 1), 0 stray keys; touch delivered only on matching displays; touch devices bound to `[0,2,3]`; Task 7 ran 8 focus rotations and 6 key checks with 0 stray keys. |
| Stability | pass | [Task 7](2026-12-19-m3-task7-stress-8win.md), [ADR-0022](../adr/0022-m3-runtime-stats.md) | #35 `efd91962` | 1800 s soak with 8 windows/tasks 23-30, displays `[0,2,3,4,5,6,7,8]`, `touch_bind_count=8 devices=12`; `L_boot=290`, `L0=318`, wave 1 318 (one 320 transient) slope `-5.62/h`; waves 2 and 3 326 flat; churn drops 28 each (`290`, `298`); final close 298; 24 `close_verify` checks report `surface_present=false`; GDI 79 flat (`0/h`), USER 51-52 (`-0.064/h`), `icons_remaining=0`, stable memory, 0 SystemUI crashes. |
| No regressions | pass | [Windows alpha acceptance](2026-12-07-windows-alpha-acceptance.md), [clean package](2026-12-15-windows-clean-package.md), [2-hour stability](2026-12-10-windows-2h-stability.md), live run below | baseline evidence plus live run on `efd9196` | Live single-window M1 regression: preflight exit 0 with 13 PASS, 0 FAIL, 0 WARN and `preflight OK`; `session start` exit 0; `ready` in 39,652.3 ms; `app list` 153 packages including `dev.serapis.agent` and `com.android.settings`; `app launch com.android.settings` exit 0; `app shot` 650,514 B at 720x1080; `session stop` exit 0; 0 processes after stop; status `stopped`. |

### Gate wording notes

- Gate 1 was accepted on Task 4 evidence: the real Win32 snap path ran twice on task 14, restore returned to baseline, task 15 stayed isolated and the same per-task resize code path serves every attached window ([Task 4](2026-12-19-m3-task4-resize-dpi.md)).
- Tasks 13 and 15 were not individually snap-driven in the recorded runs, so this acceptance does not claim a separate per-window snap measurement for them.
- Gate 2 stops the app through Android `am force-stop` in the `stopApp` path; it does not claim a graceful `Activity.onStop()` callback ([ADR-0020](../adr/0020-m3-close-task.md)).
- Task 5 verifies `app close` for a relaunched external task; a shell-hosted task closes through the shell host window path (`WM_CLOSE`) because external CLI launches are not adopted by the shell ([ADR-0017](../adr/0017-m3-host-task-windows.md)).

## Live M1 single-window regression

The live run used the real `serapis.exe` CLI and `serapis-supervisor.exe` from `<repo>/target/release`, the verified `crosvm.exe` from `<build-dir>/m3-task3/crosvm.exe`, the throwaway disk copy from `<build-dir>/m3-task7/gpt-agent.raw`, and the existing kernel files from `<temp-dir>`.
No guest agent or image build ran, no crosvm rebuild ran, and no Codespace was created.

### Commands

```text
Command: cargo build --release -p serapis-cli -p serapis-supervisor -p serapis-shell
Output: Finished `release` profile [optimized] target(s) in 16.96s

Command: Copy-Item <temp-dir>\kernel.bin <session-dir>\; Copy-Item <temp-dir>\initramfs.img <session-dir>\; Copy-Item <temp-dir>\bootconfig.txt <session-dir>\
Command: Copy-Item <build-dir>\m3-task7\gpt-agent.raw <session-dir>\gpt.raw
Output: SHA-256 6ad9dba6748e905dea086124478f5439e6840e7883a7b4c1960b8f33a9c96498

Command: write <session-dir>\session.json with profile phone, memory_mb 3072, gpu_mode guest, session serapis, image_dir <session-dir>, disk <session-dir>\gpt.raw
Command: $env:SERAPIS_CROSVM = '<build-dir>\m3-task3\crosvm.exe'

Command: powershell -ExecutionPolicy Bypass -File tools/windows/preflight-windows.ps1 -DataDir <session-dir>
Output: 13 PASS, 0 FAIL, 0 WARN, preflight OK; exit 0

Command: <repo>\target\release\serapis.exe --data-dir <session-dir> session start --json
Output: {"pid":3796,"state":"booting"}; exit 0

Command: poll <repo>\target\release\serapis.exe --data-dir <session-dir> status --json every 2 s until ready
Output: {"agent":{"agent_version":"0.1.0","boot_state":"ready"},"pid":3796,"state":"ready","updated_ms":1797708907047}
Output: boot ready in 39,652.3 ms

Command: <repo>\target\release\serapis.exe --data-dir <session-dir> app list --json
Output: exit 0; 153 packages; contains dev.serapis.agent and com.android.settings

Command: <repo>\target\release\serapis.exe --data-dir <session-dir> app launch com.android.settings --json
Output: {"package":"com.android.settings","status":"launched"}; exit 0

Command: <repo>\target\release\serapis.exe --data-dir <session-dir> app shot com.android.settings --output <out-dir>\m1-single-window.png --json
Output: {"bytes":650514}; exit 0; PNG 720x1080, 650,514 B

Command: <repo>\target\release\serapis.exe --data-dir <session-dir> session stop --json
Output: {"state":"stopping"}; exit 0; 0 crosvm/serapis-supervisor/serapis-shell/serapis processes after stop
Command: <repo>\target\release\serapis.exe --data-dir <session-dir> status --json
Output: {"state":"stopped"}
```

### Results

| Check | Result |
|---|---|
| preflight | exit 0; 13 PASS, 0 FAIL, 0 WARN; `preflight OK` |
| session start | exit 0; `{"pid":3796,"state":"booting"}` |
| boot to ready | 39,652.3 ms; agent `0.1.0` and `boot_state: ready` |
| app list | 153 packages; includes `dev.serapis.agent` and `com.android.settings` |
| app launch | `com.android.settings` returned `launched` |
| app shot | 650,514 B, 720x1080 PNG |
| session stop | `stopping`, then `stopped`; 0 tracked processes |
| scope not re-run | `init --channel`, portable-zip clean install, recovery power-off, 1-hour stability, release/tag, and audio remain on prior evidence |

## Known limitations and calibrations

1. The M3 evidence is Windows/WHPX only; Linux/KVM remains paused under [ADR-0011](../adr/0011-m1-scope-after-m0.md) and the M1 Linux acceptance table stays open.
2. The measured guest is Android 17 (`CP2A.260605.016`, build `16968706`); older documents still contain stale "AOSP 15" wording, which is recorded here without rewriting historical M0-M2 records.
3. Lifecycle close uses `closeTask` -> `clearResize` -> `am force-stop` (`stopApp` path); it is not a literal `Activity.onStop()` callback.
4. External CLI launches are not adopted by the shell, and `app close` on a shell-hosted task stops the guest task without removing the shell window ([ADR-0017](../adr/0017-m3-host-task-windows.md), [ADR-0020](../adr/0020-m3-close-task.md)).
5. Single-monitor and no-IME remain accepted [ADR-0007](../adr/0007-window-ownership.md) limits; the keyboard is one global crosvm keyboard routed by Android focus ([ADR-0018](../adr/0018-m3-focus-and-display-input.md)).
6. The scanout pool is fixed at VM start with no display hot-add, and host resize clamps to 160..4096 px and 120..640 dpi ([ADR-0017](../adr/0017-m3-host-task-windows.md), [ADR-0019](../adr/0019-m3-resize-and-per-window-dpi.md)).
7. The `com.android.bluetooth` native `am_crash` is pre-existing guest-image noise and appears in M3 runs (1-7 lines per run) without SystemUI crashes.
8. Windows audio remains unsupported and deferred under [ADR-0015](../adr/0015-windows-audio.md); no host audio device exists and the guest card state is not fully established.
9. M3 does not measure frame rate or GPU latency, single-monitor multi-window layout, or the crosvm input pipe-error storm that inflated `supervisor.err.log` during Task 7.
10. Task 7 calibrations remain as recorded: one transient `close_verify surface_present=true` within 1 s while the task was gone and total layers fell 28; first relaunch adds up to +8 secondary-launcher home layers; soak sets `smoke.passed=false` by design; whole-soak handle slopes with a per-wave +8 envelope; free-physical guard 128 MB; the final passing soak followed probe threshold and harness fixes.
11. `ocr_review` history: PR #31 has no recorded result in PR metadata or evidence; PR #32 ran three rounds with provider timeout warnings and the last round completed; PR #33 timed out after 600 s and again after 180 s; PR #34 failed all 11 file reviews after 10m16s; PR #35 failed 2 of 9 items with an invalid `git grep` regex and returned no comments.
12. Task 8 records its own `ocr_review` outcome in the PR body rather than claiming a clean review without a returned result.

## Cleanup

The run ended with `session stop`, 0 tracked `crosvm`, `serapis-supervisor`, `serapis-shell` and `serapis` processes, and the throwaway `<session-dir>` removed with its copied `gpt.raw` and temp logs.
The pristine `gpt-agent.raw` SHA-256 stayed `6ad9dba6748e905dea086124478f5439e6840e7883a7b4c1960b8f33a9c96498`, and only one 12.88 GB `gpt-agent.raw` remains.
The `crosvm.exe` hash stayed `4379487a6ed755d2d1c43c2e3dabcefaa308c1903a61a3371ffe042fdfed07c9`, `product_new.img` stayed `6985bf73ecb6c8eee84747357f75cecde01af3323deccbccee8c1dd24d3f3fad`, and `<crosvm-dir>/target/` is absent.
Disk free moved from 40.34 GB before to 40.34 GB after, and no Codespace was created.

## Revision history

| Date | Change | Reason |
|---|---|---|
| 2026-12-20 | Initial M3 acceptance | audited Task 1-7 evidence and live single-window M1 regression on `efd9196` with `gpt-agent.raw` `6ad9dba6...` |
