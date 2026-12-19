# M3 Task 6: per-app taskbar buttons and high-resolution icons

| Item | Value |
|---|---|
| date | 2026-12-19 |
| host | Windows 10 Pro 22H2 (build 19045), Intel Core i5-8350U, 7.8 GB, Intel UHD Graphics 620; WHPX |
| driver version | 31.0.101.2141 |
| crosvm | pin `80376d9fc557e3d6a43de84f43a93e49e535d5dd` with `0001`, `0002`, `0003`, reused locally |
| crosvm.exe | 7,932,416 B, SHA-256 `4379487a6ed755d2d1c43c2e3dabcefaa308c1903a61a3371ffe042fdfed07c9` (unchanged) |
| guest image | build `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug`, Android 17 |
| build tools | JDK 17, Gradle 8.14.3, Android SDK 35, build-tools 35.0.0, `mkfs.erofs` 1.9.4, `avbtool` 1.3.0 |
| agent APK | 2,430,149 B, SHA-256 `e7fcda19a0ed081533494b6924541a4eb05ab1e2a74260690a970049a793d9ea` |
| system_new.img | 955,084,800 B, SHA-256 `4d678b448ea2993b5d74250b6cb5c8158b860f99c71d06c78afd92ff23f9e8ba` |
| vbmeta_system.img | 65,536 B, SHA-256 `a9f624afb8a8b10215f5078e32ea2194daf4296d98174f113031709913853484` |
| product_new.img | 292,118,528 B, SHA-256 `6985bf73ecb6c8eee84747357f75cecde01af3323deccbccee8c1dd24d3f3fad` (unchanged) |
| artifacts.json | 3,459 B, SHA-256 `d6f7bf4cb03213da489803d49f2e475f234ea6f662920f85267593cc12ddc163` |
| `gpt-agent.raw` | 12,884,901,888 B, SHA-256 `08012e12b298d640c9ccf33a743426b4cc75c64405a42b5cd917f1a251b35d59` |
| SerapisDesktopMode.apk | 8,538 B, SHA-256 `a1b88207b87b5c06b9cbbef3dcbc726829ae9498e961cb7941c8c41af7dd82fa` |
| fixture-two.apk | 2,346,265 B, SHA-256 `8ccf11ccdf1db673f33e135ebc2779987f16f27fb6e0d17ab2949e26645d1097` |
| fixture-three.apk | 2,346,265 B, SHA-256 `ad935b702f26fb1cb58f7ac3f9c1ce13056e64f42b034c4d6928d76d12aa44be` |

Paths are placeholders: `<repo>`, `<build-dir>`, `<session-dir>`, `<temp-dir>`, `<crosvm-dir>`, `<vendor-dir>`, `<out-dir>`.

## Verdict

Task 6 passes on a three-display WHPX run.
Each attached task window carries its own `Serapis.App.<package>` AppUserModelID, read back through `SHGetPropertyStoreForWindow` for tasks 13, 14 and 15, so Windows no longer groups the three apps under the shell's implicit identity.
Each task window has a non-zero `ICON_BIG` and `ICON_SMALL` HICON created by `CreateIconIndirect`; Settings differs from the fixture default icon, and a second wave of Settings, DeskClock and Gallery3d gives three distinct `ICON_BIG` pixel SHA-256 values.
The guest logs `app_icon package=... drawable=AdaptiveIconDrawable size=96x96 bytes=36864` for every package, covering the non-bitmap `AdaptiveIconDrawable` path.
A taskbar capture shows Settings and the two fixtures as three separate taskbar buttons.
GDI and USER handle counts drop after close (`44/32` after launch to `23/20` after closing all three) and every open/close cycle frees its icon (`icons_remaining=2, 1, 0`); no cycle leaks a handle.
The Tasks 1-5 regression checks hold: three non-black windows, focused key delivery with no stray key, a host resize that keeps dp width, and a `WM_CLOSE` close that runs `closeTask`, removes the task surface and keeps siblings and crosvm alive, with 0 SystemUI crashes.

## Commands

```text
Command: powershell -File tools/m3/taskbar-icon-probe.ps1 -RepoDir <repo> -BinDir <build-dir> -DataDir <out-dir>/session-task6 -DiskSource <build-dir>/gpt-agent.raw -KernelSource <temp-dir> -OutDir <out-dir> -PristineSha 08012e12... -InstallApkTwo <build-dir>/fixture-two.apk -InstallApkThree <build-dir>/fixture-three.apk
GPU argument: displays=[[mode=windowed[720,1280]],[mode=windowed[700,1240]],[mode=windowed[680,1200]]],backend=2d
Packages: com.android.settings, dev.serapis.fixture.two, dev.serapis.fixture.three
Result: error=null, boot_ready_ms=48973.2
```

## Gate A: taskbar identity and icons

| Check | Value |
|---|---|
| task 13 / `com.android.settings` AUMID | `Serapis.App.com.android.settings` (readback matches) |
| task 14 / `dev.serapis.fixture.two` AUMID | `Serapis.App.dev.serapis.fixture.two` (readback matches) |
| task 15 / `dev.serapis.fixture.three` AUMID | `Serapis.App.dev.serapis.fixture.three` (readback matches) |
| distinct AUMIDs | 3 of 3 |
| `ICON_BIG` handles | task 13 `16712739`, task 14 `6619725`, task 15 `4129959` (all non-zero, all distinct) |
| `ICON_SMALL` handles | equal to the `ICON_BIG` handle on each window |
| `ICON_BIG` pixel SHA-256 | Settings `8c14843dc7dd57ac0110ae226dec20cafd1f9cd9c9c73136bc3c5ca1a0c789cf`; fixture.two and fixture.three `3fd56396969609fd7d155079e0445e4572fe5fedfc469a1e05a539cb2b7c2611` |
| taskbar capture | `taskbar.png` captured, three separate taskbar buttons (Settings gear and two Android default icons) |
| shell identity log | `task 13 uses taskbar identity Serapis.App.com.android.settings` and the matching lines for tasks 14 and 15 |

The two fixture APKs have no launcher icon resource and resolve to the same framework default `AdaptiveIconDrawable`, so their pixel hashes match by construction.
The three-distinct-pixel-hash check therefore runs on a second wave of system apps in Gate B.

## Gate B: distinct system-app icons

| Window | AUMID | `ICON_BIG` | `ICON_BIG` pixel SHA-256 |
|---|---|---|---|
| task 16 `com.android.settings` | `Serapis.App.com.android.settings` | `3081331` | `8c14843dc7dd57ac0110ae226dec20cafd1f9cd9c9c73136bc3c5ca1a0c789cf` |
| task 17 `com.android.deskclock` | `Serapis.App.com.android.deskclock` | `8586383` | `315e7bff995a0dac644c59630cab7d157dd10d9439c719bc78f1eb926da1fbf5` |
| task 18 `com.android.gallery3d` | `Serapis.App.com.android.gallery3d` | `13305031` | `7d53e83388fa202168b0a47714f940cf988987fd5acd0dac29400680a75a8674` |

## Guest icon extraction

```text
WINDOWBRIDGE: app_icon package=com.android.settings drawable=AdaptiveIconDrawable size=96x96 bytes=36864
WINDOWBRIDGE: app_icon package=dev.serapis.fixture.two drawable=AdaptiveIconDrawable size=96x96 bytes=36864
WINDOWBRIDGE: app_icon package=dev.serapis.fixture.three drawable=AdaptiveIconDrawable size=96x96 bytes=36864
```

All three packages render through the `AdaptiveIconDrawable` path of `Canvas.draw`; the payload is 36,864 bytes of BGRA (49,152 base64 characters), well inside the 1 MiB frame.
A 96x96 PNG frame would have been smaller, but the BGRA payload needs no host decoder crate.

## Handle ownership

| Stage | GDI | USER |
|---|---|---|
| shell start, before any window | 0 | 0 |
| wave 1, three tasks with icons | 44 | 32 |
| wave 1, after closing all three | 23 | 20 |
| wave 2, three system apps with icons | 44 | 32 |
| wave 2, after closing all three | 23 | 20 |
| cycle 1 before / after close | 30 / 23 | 23 / 20 |
| cycle 2 before / after close | 30 / 23 | 23 / 20 |
| cycle 3 before / after close | 30 / 23 | 24 / 19 |

Shell log: `task 15 icon released; icons_remaining=2`, `task 13 ... icons_remaining=1`, `task 14 ... icons_remaining=0`; every cycle also logs `icons_remaining=0`.
`GetGuiResources` reads `GR_GDIOBJECTS` and `GR_USEROBJECTS` on the shell process; the counts drop when the task icons are cleared and never rise after a close.

## Tasks 1-5 regression

| Check | Value |
|---|---|
| three task windows | 670x1200 client, non-black fractions 0.6561, 0.8433, 0.8433 |
| focus | task 14 `WINDOWBRIDGE: focused task=14 display=2` |
| keyboard | `INPUT_FIXTURE: pkg=dev.serapis.fixture.two key=29 count=1` delivered; 0 stray keys to fixture.three |
| host resize | 600x1100 at dpi 287 (proportional), width dp 335 to 334, delta 1 |
| `WM_CLOSE` on task 15 | `close_task task=15 display=3 ... cleared=true stopped=true installed=true`; `close_verify ... task_present=false surface_present=false queries_ok=true` |
| sibling task 14 | handle unchanged, 600x1100, non-black 0.9199 before and after |
| crosvm processes | 4 tracked pids before and alive after the close |
| SystemUI crashes | 0 |
| `am_crash` lines | four pre-existing `com.android.bluetooth` lines; no other package |
| shell failure lines | 0 (`close failed`, `closeTask failed`, `keeps the default icon`, `icon clear failed`, `window cleanup warnings`) |

## Build

```text
Command: gradle --no-daemon testDebugUnitTest assembleDebug
Output: BUILD SUCCESSFUL; AppIconTest tests=5, WindowBridgeTest tests=12

Command: apksigner sign --key <key-dir>/platform.pk8 --cert <key-dir>/platform.x509.pem \
             --out <build-dir>/serapis-agent-platform.apk guest/agent/build/outputs/apk/debug/serapis-agent-debug.apk
Output: Signer #1 certificate SHA-256 digest: c8a2e9bccf597c2fb6dc66bee293fc13f2fc47ec77bc6b2b0d52c11f51192ab8
        2,430,149 bytes

Command: tools/m1/build-agent-image.sh --vendor <vendor-dir> --apk <build-dir>/serapis-agent-platform.apk \
             --overlay-apk <build-dir>/SerapisDesktopMode.apk --key <avb-test-key> \
             --salt 9c6ea506890385c86e3210c4e24a55b03915f741a5b4f5cf113eca2917620ab6 \
             --rollback 1780617600 --out <build-dir>/artifacts --work <temp-dir> \
             --build-id 16968706 --kernel-version "Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761"
Output: system_new.img 955,084,800 bytes; vbmeta_system.img verifies (rollback 1780617600)

Command: avbtool make_vbmeta_image (retained product_new.img) + avbtool verify_image
Output: vbmeta, product, system and system_ext descriptors verified; vbmeta_system.img 65,536 bytes

Command: python tools/m1/assemble_agent_disk.py --artifacts <build-dir>/artifacts \
             --vendor <vendor-dir> --work <build-dir>/work --out <build-dir>/gpt-agent.raw
Output: verified system_new.img, vbmeta_system.img and product_new.img
        wrote <build-dir>/gpt-agent.raw (12884901888 bytes, 25165824 sectors), 19 partitions
        sha256 08012e12b298d640c9ccf33a743426b4cc75c64405a42b5cd917f1a251b35d59
```

The fresh Linux repack produced a different `product_new.img` (`d2130cb1...`); the unchanged Task 4 `product_new.img` (`6985bf73...`) was retained and `vbmeta_system.img` was re-signed with its descriptor plus the new `system_new.img` descriptor.
`artifacts.json` records the retained product hash and the new vbmeta hash, and `assemble_agent_disk.py` verified every artifact before writing the disk.
The rebuild ran on the local WSL host with JDK 17, Gradle 8.14.3, Android SDK 35, `erofs-utils` 1.9.4 and `avbtool` 1.3.0; no temporary Codespace was created.
`product_new.img` and `crosvm.exe` stayed unchanged and no new crosvm patch or Rust crate was added.

## Failures and limits

1. The two fixture APKs have no launcher icon resource, so they share the framework default `AdaptiveIconDrawable` and their `ICON_BIG` pixel hashes are identical by construction; Gate B adds Settings, DeskClock and Gallery3d to prove three distinct icon pixel hashes, while Gate A still proves three distinct AUMIDs and three distinct HICON handles.
2. After a host-window close the shell hides the crosvm scanout window; a later shell process counts only visible CROSVM windows and finds none, so the probe restores the detached scanout windows with `ShowWindow(SW_SHOWNA)` between waves, the same exposure `attach_window` gives a reused slot.
   Restarting the shell after closing every task remains a Task 2-5 limitation and is unchanged by Task 6.
3. `WM_SETICON` has no failure return, so `set_window_icon` confirms both icon slots with `WM_GETICON` readback and treats a missing handle as an error.
4. Probe bugs fixed during development, with no product changes: `GetIconInfo` is exported by `user32.dll` not `gdi32.dll`; the resize wait sampled the configuration-change count after the resize; the first distinct-pixel assertion ignored the identical fixture icons; and one attempt revealed every hidden CROSVM window instead of the three detached scanouts, which tripped the duplicate-client-area guard.
5. One run failed to foreground a task window (`cannot focus task 14`); the probe now also attaches to the foreground thread's input queue before retrying `SetForegroundWindow`.
6. The `ocr_review` plugin tool ran on `origin/main..HEAD` and its configured provider (`Token Router` `deepseek/deepseek-v4.1-flash-1214-free`) failed all 11 file reviews after 10m16s with no findings returned, so the review is recorded as not returned rather than clean.

## Cleanup

The probe ended with `session stop`, `leftover_after_stop=0`, `stray_processes.count=0` across `crosvm`, `serapis-supervisor`, `serapis-shell` and `serapis`, and the throwaway `<session-dir>` removed (`data_dir_exists=false`, which also removes its copy of `gpt-agent.raw`).
The pristine `gpt-agent.raw` SHA-256 stayed `08012e12b298d640c9ccf33a743426b4cc75c64405a42b5cd917f1a251b35d59`, and only one 12.88 GB `gpt-agent.raw` remains.
Disk free moved from 42.96 GB before to 42.93 GB after.

## Revision history

| Date | Change | Reason |
|---|---|---|
| 2026-12-19 | Initial Task 6 evidence | Task 6 probe passed on three taskbar identities, distinct icons and clean icon handle release |
