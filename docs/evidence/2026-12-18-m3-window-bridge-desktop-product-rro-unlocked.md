# M3 Task 1: the product_a desktop-mode RRO with host-side swipe unlock shows Settings in window #1 and launcher home in window #0

| Item | Value |
|---|---|
| date | 2026-12-18 |
| host (assembly and run) | Windows 10 Pro 22H2 (build 19045), Intel Core i5-8350U, 7.8 GB, Intel UHD Graphics 620; WHPX |
| driver version | 31.0.101.2141 |
| crosvm | pin `80376d9fc557e3d6a43de84f43a93e49e535d5dd` with `0001` and `0002`, rebuilt locally with `rustc 1.100.0` |
| crosvm.exe | 7,949,824 B, SHA-256 `a96619cf98a5e723722f0e20a59f01f0bc97605b8d89a36da4a6947479892188` |
| guest image | build `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug`, Android 17 |
| host binaries | `serapis.exe` and `serapis-supervisor.exe` rebuilt in release mode with the `--input multi-touch[path=display]` argv; no Codespace, no agent APK or image rebuild |
| `gpt-agent.raw` | 12,884,901,888 B, SHA-256 `3c5261debd625c41eff51a5e4098839fa081f9ef685d6275d0e58cb69b05db16` |
| image artifacts | unchanged from [the product_a RRO run](2026-12-18-m3-window-bridge-desktop-product-rro.md): `SerapisDesktopMode.apk` `a1b88207...`, `system_new.img` `64822cf1...`, `product_new.img` `6985bf73...`, `vbmeta_system.img` `967214a7...` |

Paths are placeholders: `<crosvm-dir>`, `<repo>`, `<temp-dir>`, `<session-dir>`, `<vendor-dir>`, `<build-dir>`.

## Verdict

The vertical slice passes on this run: after the swipe unlock, window #1 (guest display 2, 536x960) visibly shows the **Settings** main page and window #0 (guest display 0, 720x1080) visibly shows the **Android launcher home** (wallpaper, Gallery icon and the hotseat), with no keyguard on either display.

All policy, overlay and launch checks pass: `Set canHostTasks for display 2: true` appears once with no later `false`, `Force enable mirroring` and `Update mirrorBuiltInDisplaySetting` are absent, `createDesk`/`createDeskRoot`/`Can't create root task` are absent, `com.android.systemui` has 0 deaths, display 0 never switches to freeform (`isDefaultDisplayDesktopEligible=false`), and `ActivityTaskManager` logs `Displayed com.android.settings/.Settings` without a later pause or stop.

One `am_crash` line is present, for `com.android.bluetooth` (native crash, Aborted), not SystemUI; the same crash appeared in the 05:42 run before the multi-touch change, so it is pre-existing guest-image noise rather than a desktop-mode regression.

## What changed

| Layer | Change |
|---|---|
| `tools/m3/window-bridge-probe.ps1` | adds `SendSwipe(handle, x1, y1, x2, y2)` that posts `WM_LBUTTONDOWN`, 12 `WM_MOUSEMOVE` steps with `MK_LBUTTON` and a final `WM_LBUTTONUP` to window #0, and an `-UnlockAttempts` loop (default 1) that swipes from 90% to 15% of the client height before launching the package; the probe result records `unlock_attempts` |
| `crates/serapis-hypervisor/src/lib.rs` | when `display_input` is set, also passes `--input multi-touch[path=display]` to crosvm after `--display-window-keyboard` and `--display-window-mouse` |
| `crates/serapis-hypervisor/tests/spec.rs` | `display_input_emits_the_window_capture_flags` asserts the `--input` `multi-touch[path=display]` pair (red first, then green) |
| `docs/reference/crosvm-flags.md` | lists `--display-window-keyboard`, `--display-window-mouse` and `--input multi-touch[path=display]` under the flags Serapis emits, keeping the flag-permission reference true |

Before this change the guest booted only `Crosvm Virtio Keyboard 0` and had no touchscreen device, because crosvm's Windows backend creates the display touchscreen only for a `multi-touch` `virtio_input` entry; mouse drags on the display window were dropped. With `--input multi-touch[path=display]`, crosvm creates `Crosvm Virtio Multitouch Touchscreen 0` at the GPU display size, which Android binds to display 0 at 720x1080, so the probe's swipe reaches the keyguard.

## Commands

```text
Command: git -C <crosvm-dir> rev-parse --short HEAD  (80376d9 + 0001 + 0002)
Command: cargo build --release --no-default-features --features audio,balloon,document-features,gpu,qcow,usb,libvda-stub,virtio_wl,whpx,composite-disk
Command: cargo build --release -p serapis-cli -p serapis-supervisor
Output: Finished `release` profile [optimized] target(s) in 34.01s

Command: powershell -File <temp-dir>/run_probe_product.ps1 -PristineSha 3c5261debd625c41eff51a5e4098839fa081f9ef685d6275d0e58cb69b05db16
  -> tools/m3/window-bridge-probe.ps1 \
       -RepoDir <repo> -BinDir <crosvm-dir>/target/release \
       -DataDir <build-dir>/out/session-product -DiskSource <build-dir>/gpt-agent.raw \
       -KernelSource <session-dir> -OutDir <build-dir>/out \
       -DisplayId 2 -LaunchPackage com.android.settings -PostLaunchWaitSec 6 -PristineSha ...
GPU argument: displays=[[mode=windowed[720,1280]],[mode=windowed[540,960]]],backend=2d
```

## Probe result and captures

| Metric | Before launch | After launch |
|---|---|---|
| window #0 client size | 900x1350 | 900x1350 |
| window #0 non-black / colours | 0.5112 / 3581 | 0.5112 / 3961 |
| window #1 client size | 670x1200 | 670x1200 |
| window #1 non-black / colours | 0 / 1 (black) | 0.5739 / 363 |

The before captures show the lock screen on window #0 and a black window #1; the after captures (`after-4236-11144594-900x1350.png` and `after-4236-7081102-670x1200.png`) show the launcher home on window #0 and the Settings main page on window #1.

| Metric | Value |
|---|---|
| boot ready | 49,104.5 ms |
| disk copy SHA-256 | `3c5261debd625c41eff51a5e4098839fa081f9ef685d6275d0e58cb69b05db16` |
| unlock attempt | 1, handle 11144594, swipe from (450, 1215) to (450, 202), sent |
| probe `launch` | `{"package":"com.android.settings","status":"launched"}` |
| `crosvm` private bytes, 3 samples | 145,735,680 / 145,862,656 / 145,776,640 |
| probe error | none |
| leftover tracked processes after stop | 0 |
| session directory after cleanup | removed |
| free GB before / after | 31.71 / 31.71 |

## Guest logcat

Line numbers are from `<build-dir>/out/hvc2.log`; long lines are shortened with `...` where marked.

```text
4518:  06:25:27.754  913  950 I LogicalDisplay: Set canHostTasks for display 2: true
5347:  06:25:42.847  913  913 I PackageManager: /product/overlay/SerapisDesktopMode changed; collecting certs
5938:  06:25:46.107  913  913 D OverlayManager: splitting 18 IdmapParams using max size of 65536
6738:  06:25:47.291  913 2487 I EventHub: New device: id=1, fd=230, path='/dev/input/event2', name='Crosvm Virtio Multitouch Touchscreen 0', classes=TOUCH | TOUCH_MT, ...
6794:  06:25:47.343  913 2487 I InputReader: Device added: id=5, eventHubId=1, name='Crosvm Virtio Multitouch Touchscreen 0', descriptor='...', sources=TOUCHSCREEN
9104:  06:26:06.020  913 2487 I InputReader: Device reconfigured: id=5, name='Crosvm Virtio Multitouch Touchscreen 0', size 720x1080, orientation Rotation0, mode DIRECT, display id 0
23896: 06:26:35.198 2803 2803 I KeyguardTransitionRepository: STARTED transition: TransitionStep(from=OFF, to=LOCKSCREEN, value=0.0, ... ownerName=KeyguardTransitionRepository(boot))
25639: 06:26:40.498 2803 2803 I KeyguardTransitionRepository: FINISHED transition: TransitionStep(from=OFF, to=LOCKSCREEN, value=1.0, ... ownerName=KeyguardTransitionRepository(boot))
25758: 06:26:40.994 2803 2803 I KeyguardTransitionRepository: STARTED transition: TransitionStep(from=LOCKSCREEN, to=GONE, value=0.0, ... ownerName=FromLockscreenTransitionInteractor(keyguard interactor says keyguard is going away))
26680: 06:26:43.170 2803 2803 I KeyguardTransitionRepository: FINISHED transition: TransitionStep(from=LOCKSCREEN, to=GONE, value=1.0, ... ownerName=FromLockscreenTransitionInteractor(keyguard interactor says keyguard is going away))
26859: 06:26:43.762 3396 3481 I WINDOWBRIDGE: launch display=2 package=com.android.settings existing_task=none
26913: 06:26:43.990  913  941 I ActivityTaskManager: START u0 {act=android.intent.action.MAIN cat=[android.intent.category.LAUNCHER] flg=0x10000000 xflg=0x4 pkg=com.android.settings cmp=com.android.settings/.Settings} with LAUNCH_MULTIPLE from uid 1000 (dev.serapis.agent) (BAL_ALLOW_ALLOWLISTED_UID) result code=0
26915: 06:26:43.990 3396 3481 I WINDOWBRIDGE: launched display=2 package=com.android.settings
27435: 06:26:45.631 3160 3160 I wm_on_resume_called: [255327488,com.android.launcher3.uioverrides.QuickstepLauncher,RESUME_ACTIVITY,0]
27493: 06:26:45.799 2803 3122 D Bubbles : handleKeyguardOrDreamChange isUnlockedShade=true keyguardShowing=false dreamingOrInPreview=false
27530: 06:26:45.871 3015 3015 I wm_on_resume_called: [112227842,com.android.settings.Settings,RESUME_ACTIVITY,0]
27911: 06:26:48.143  913 4323 I am_crash: [913,0,com.android.bluetooth,550092357,Native crash,Aborted,unknown,0,0]
28857: 06:26:51.035  913  947 I ActivityTaskManager: Displayed com.android.settings/.Settings for user 0: +7s212ms
28879: 06:26:51.043  913  947 I ActivityTaskManager: Fully drawn com.android.settings/.Settings: +7s212ms
```

| Check | Result |
|---|---|
| `Set canHostTasks for display 2: true` | 1 line; 0 `false` lines |
| `Force enable mirroring` / `Update mirrorBuiltInDisplaySetting` | 0 / 0 lines |
| overlay scan proof | `PackageManager: /product/overlay/SerapisDesktopMode changed; collecting certs`; `splitting 18 IdmapParams` |
| touchscreen device | `Crosvm Virtio Multitouch Touchscreen 0`, sources `TOUCHSCREEN`, 720x1080, `mode DIRECT`, display id 0 |
| keyguard after swipe | `LOCKSCREEN -> GONE` finished at 06:26:43.170; `keyguardShowing=false` at 06:26:45.799 |
| `createDesk` / `createDeskRoot` / `Can't create root task` | 0 / 0 / 0 lines |
| `com.android.systemui` deaths | 0 |
| `am_crash` | 1 line, `com.android.bluetooth`, native crash Aborted at 06:26:48.143 (not SystemUI; also present in the 05:42 pre-touch run) |
| `Permission Denial` / launch refusal lines | 0 |
| display 0 freeform switch / `desktop-first` | 0 / 0 lines |
| `ActivityTaskManager: Displayed com.android.settings/.Settings` | present at 06:26:51.035, `+7s212ms`, `Fully drawn`; no `wm_on_paused_called` or `wm_on_stop_called` for Settings after resume |
| Settings visible in window #1 | yes, Settings main page in the after capture |
| launcher home visible in window #0 | yes, launcher home in the after capture, QuickstepLauncher resumed at 06:26:45.631 |

The after capture was taken 6 s after the launch command, 1 s before the `+7s212ms` `Displayed` line, and already shows Settings fully drawn; the `Displayed` line then fires with no pause or stop after resume.

## Failures and limits

1. One `am_crash` line for `com.android.bluetooth` (native crash, Aborted) appears at 06:26:48.143; the same crash appears at 05:42:28.052 in the pre-touch MENU run, so it is pre-existing guest-image noise and not a SystemUI or desktop-mode failure.
2. The multi-touch device is bound to display 0 (`display id 0`); the swipe unlocks the default display, and pointer input routed to window #1 (display 2) is not verified by this run.
3. The probe's after capture precedes the `Displayed` log line by about 1 s; the capture itself shows the rendered Settings page.
4. The pre-existing `devices::virtio::input` pipe-error storm in `supervisor.err.log` remains, as recorded in [2026-12-14-windows-input-storm.md](2026-12-14-windows-input-storm.md).
5. Only host binaries changed for the unlock path; the guest image, agent APK and `product_new.img` artifacts are unchanged from the product_a RRO run.

## Cleanup

The probe ended with `session stop`, 0 tracked `crosvm` or `serapis-supervisor` processes, the throwaway `<session-dir>` removed, and the pristine `gpt-agent.raw` SHA-256 unchanged at `3c5261debd625c41eff51a5e4098839fa081f9ef685d6275d0e58cb69b05db16`.

The `<crosvm-dir>` tree was reset to `80376d9` with a clean status and its `target/` removed after the probe. No Codespace was created; `gh codespace list` held only the unrelated pre-existing `LearnAnythink` Codespace.

## History

| Date | Change |
|---|---|
| 2026-12-18 | First entry. Adds the probe's swipe unlock and crosvm's `--input multi-touch[path=display]`; the guest keyguard transitions `LOCKSCREEN -> GONE`, Settings launches on display 2 and displays, and the host captures show Settings in window #1 and launcher home in window #0; 0 SystemUI deaths, 1 pre-existing `com.android.bluetooth` `am_crash` line. |
