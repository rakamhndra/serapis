# M3 Task 2: three apps appear in three shell-hosted windows

| Item | Value |
|---|---|
| date | 2026-12-18 |
| host | Windows 10 Pro 22H2 (build 19045), Intel Core i5-8350U, 7.8 GB, Intel UHD Graphics 620; WHPX |
| driver version | 31.0.101.2141 |
| crosvm | pin `80376d9fc557e3d6a43de84f43a93e49e535d5dd` with `0001` and `0002`, rebuilt locally |
| crosvm.exe | 7,949,824 B, SHA-256 `0161b4be531d31fd9fdc70aa960df8662fe5055bf67ba5f61dc9f58c656017c9` |
| guest image | build `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug`, Android 17 |
| agent APK | 2,389,189 B, SHA-256 `2531724cf3cf7fbf78aab3fce90f6e1fbed7db0615e34d1715ccff59d60edffa` |
| system_new.img | 955,084,800 B, SHA-256 `019626d960024b15e80de71ec9d5521bdde7ad27214bba2db36af6a87985f1b9` |
| vbmeta_system.img | 65,536 B, SHA-256 `413c2c89588c766aa8ace5ffe9026e182f6589d6fc7adb066a1dc8abc332ea14` |
| product_new.img | 292,118,528 B, SHA-256 `6985bf73ecb6c8eee84747357f75cecde01af3323deccbccee8c1dd24d3f3fad` (unchanged from Task 1) |
| `gpt-agent.raw` | 12,884,901,888 B, SHA-256 `1194576d4b8cd5de28805edcae3733b0955c01e570e191a52a60b8434ade5365` |

Paths are placeholders: `<repo>`, `<build-dir>`, `<session-dir>`, `<temp-dir>`, `<crosvm-dir>`, `<vendor-dir>`, `<out-dir>`.
This run kept `product_new.img` unchanged by signing the new `system_new.img` with the existing product descriptor.

## Verdict

Three shell-initiated launches produced three distinct task ids and three distinct shell task windows.
Task 13 is `com.android.settings` on display 0, task 14 is `com.android.deskclock` on display 2, and task 15 is `com.android.gallery3d` on display 3.
The three viewports captured non-black fractions `0.7896`, `0.7633` and `0.6927`, and the images show Settings, DeskClock and Gallery2's empty-album Camera tile respectively.
All three packages reached `Displayed` and the shell log recorded all three reparents into the eframe windows.

## Commands

```text
Command: cargo build --release --no-default-features --features audio,balloon,document-features,gpu,qcow,usb,libvda-stub,virtio_wl,whpx,composite-disk
Command: cargo build --release -p serapis-cli -p serapis-supervisor -p serapis-shell
Command: powershell -File tools/m3/task-windows-probe.ps1 <repo> <build-dir> <session-dir> <crosvm-dir> <out-dir>
GPU argument: displays=[[mode=windowed[720,1280]],[mode=windowed[700,1240]],[mode=windowed[680,1200]]],backend=2d
Packages: com.android.settings, com.android.deskclock, com.android.gallery3d
```

The guest agent was built and unit-tested in a temporary Codespace with `gradle --no-daemon testDebugUnitTest assembleDebug`, signed with the AOSP test platform key, and injected with `tools/m1/build-agent-image.sh` using erofs-utils `1.9.4`.
The temporary Codespace was deleted and `gh codespace list` showed only the unrelated pre-existing Codespace.

## Probe result

| Metric | Value |
|---|---|
| boot ready | 43,120.5 ms |
| guest displays | 0 (720x1080), 2 (696x1080), 3 (680x1080) |
| task launches | 13 Settings display 0, 14 DeskClock display 2, 15 Gallery3d display 3 |
| shell task windows | `Serapis task 13`, `Serapis task 14`, `Serapis task 15`, all 670x1200 client |
| non-black fractions | 0.7896 / 0.7633 / 0.6927 |
| distinct colours | 498 / 207 / 89 |
| display timing | Gallery3d +3s614ms, Settings +4s194ms, DeskClock +4s928ms |
| crosvm private bytes, 3 samples | 153,743,360 / 153,788,416 / 153,825,280 |
| crash lines | 1, `com.android.bluetooth`, pre-existing native `am_crash` |
| SystemUI deaths / crashes | 0 / 0 |
| leftover tracked processes | 0 |
| throwaway session directory removed | yes |
| pristine `gpt-agent.raw` unchanged | yes, SHA-256 `1194576d...` |
| free GB before / after | 16.73 / 16.27 |

Guest log lines:

```text
WINDOWBRIDGE: display id=0 name=Built-in Screen flags=49283 state=2 size=720x1080
WINDOWBRIDGE: display id=2 name=Built-in Screen flags=49283 state=2 size=696x1080
WINDOWBRIDGE: display id=3 name=Built-in Screen flags=49283 state=2 size=680x1080
WINDOWBRIDGE: launched display=0 package=com.android.settings task=13
WINDOWBRIDGE: launched display=2 package=com.android.deskclock task=14
WINDOWBRIDGE: launched display=3 package=com.android.gallery3d task=15
ActivityTaskManager: Displayed com.android.gallery3d/.app.GalleryActivity for user 0: +3s614ms
ActivityTaskManager: Displayed com.android.settings/.Settings for user 0: +4s194ms
ActivityTaskManager: Displayed com.android.deskclock/.DeskClock for user 0: +4s928ms
am_crash: com.android.bluetooth, Native crash, Aborted
```

Shell log lines:

```text
shell launch worker started for com.android.settings on display 0
registered com.android.settings as task 13 on display 0
captured 3 crosvm scanout windows
attached task 13 to host <handle> and guest <handle>
registered com.android.deskclock as task 14 on display 2
attached task 14 to host <handle> and guest <handle>
registered com.android.gallery3d as task 15 on display 3
attached task 15 to host <handle> and guest <handle>
```

## Failures and limits

1. The first probes failed because the shell initially ignored its `--data-dir` when building the control path, then because the probe waited on a stale pre-keyguard `keyguardShowing=false` line and started too early.
2. The probe now waits for the boot keyguard to finish `LOCKSCREEN`, activates the primary window before the swipe, waits for the `LOCKSCREEN -> GONE` transition, and waits for all scanouts to paint before starting shell launches.
3. Two candidate packages (`com.android.calculator2` and initial Contacts/Camera probes) either had no launcher or stopped at permission dialogs, so the accepted run uses Settings, DeskClock and Gallery2.
4. Secondary-display pointer input and focus are not claimed; the multi-touch device remains bound to display 0, as recorded in ADR-0017.
5. External CLI launches are not adopted by the shell in Task 2; only shell-initiated launches are registered.
6. Closing a task window still calls neither `stopApp` nor process kill; that remains Task 5.

## Cleanup

The probe ended with `session stop`, 0 tracked `crosvm` or `serapis-supervisor` processes, the throwaway `<session-dir>` removed, and the pristine `gpt-agent.raw` SHA-256 unchanged at `1194576d4b8cd5de28805edcae3733b0955c01e570e191a52a60b8434ade5365`.
`<crosvm-dir>` was reset to `80376d9` with a clean status and `target/` removed.

## History

| Date | Change |
|---|---|
| 2026-12-18 | First entry: Task 2 three-app/three-window WHPX probe passes with distinct guest display ids 0, 2 and 3, three shell-hosted eframe windows, one pre-existing Bluetooth crash and no SystemUI crash. |
