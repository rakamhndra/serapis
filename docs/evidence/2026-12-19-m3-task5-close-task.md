# M3 Task 5: closing a window stops the task and releases its window

| Item | Value |
|---|---|
| date | 2026-12-19 |
| host | Windows 10 Pro 22H2 (build 19045), Intel Core i5-8350U, 7.8 GB, Intel UHD Graphics 620; WHPX |
| driver version | 31.0.101.2141 |
| crosvm | pin `80376d9fc557e3d6a43de84f43a93e49e535d5dd` with `0001`, `0002`, `0003`, reused locally |
| crosvm.exe | 7,932,416 B, SHA-256 `4379487a6ed755d2d1c43c2e3dabcefaa308c1903a61a3371ffe042fdfed07c9` (unchanged) |
| guest image | build `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug`, Android 17 |
| build tools | JDK 17, Gradle 8.14.3, Android SDK 35, build-tools 35.0.0, `mkfs.erofs` 1.9.4, `avbtool` 1.3.0 |
| agent APK | 2,426,053 B, SHA-256 `099c8e3643b90faefb51d49a1975eae1db1810888d143de182fef02a95ce3d25` |
| system_new.img | 955,084,800 B, SHA-256 `0068e1c98e9adf3b07656a533aa8f55cad9a7f70144d6765a1070a165743060a` |
| vbmeta_system.img | 65,536 B, SHA-256 `55221483480497d5e93526427442816963848923a31ed5d6ea329b44f37be571` |
| product_new.img | 292,118,528 B, SHA-256 `6985bf73ecb6c8eee84747357f75cecde01af3323deccbccee8c1dd24d3f3fad` (unchanged) |
| artifacts.json | 3,459 B, SHA-256 `fb2ab4351e92843e8013e040b4fdcf71b4c5e09317fad1dbfa01da94f7bce0b9` |
| `gpt-agent.raw` | 12,884,901,888 B, SHA-256 `c132939cc22875db6117de85ce7697d8a10b9856de8fc9c17266052b43391484` |
| fixture-two.apk | 2,346,265 B, SHA-256 `8ccf11ccdf1db673f33e135ebc2779987f16f27fb6e0d17ab2949e26645d1097` |
| fixture-three.apk | 2,346,265 B, SHA-256 `ad935b702f26fb1cb58f7ac3f9c1ce13056e64f42b034c4d6928d76d12aa44be` |

Paths are placeholders: `<repo>`, `<build-dir>`, `<session-dir>`, `<temp-dir>`, `<crosvm-dir>`, `<vendor-dir>`, `<out-dir>`.

## Verdict

Task 5 passes on a three-display WHPX run.
Closing a host window calls `closeTask` in the guest, which clears forced display size and density and then runs the `am force-stop` path of `stopApp`.
The closed tasks leave the active `dumpsys activity activities` task and activity-record list and their package surface is gone from `dumpsys SurfaceFlinger --list`.
The packages stay installed in `app list --json` and the closed app relaunches into its freed display slot with a new task id.
`crosvm.exe` stays alive, the closed crosvm child window remains as a hidden window, sibling windows and their captures are unchanged, and closing the focused window hands focus to the surviving Settings window.
Only the pre-existing `com.android.bluetooth` native `am_crash` lines remain.

## Commands

```text
Command: powershell -File tools/m3/close-window-probe.ps1 -RepoDir <repo> -BinDir <build-dir> -DataDir <session-dir> -DiskSource <build-dir>/gpt-agent.raw -KernelSource <temp-dir> -OutDir <out-dir> -PristineSha c132939c... -InstallApkTwo <build-dir>/fixture-two.apk -InstallApkThree <build-dir>/fixture-three.apk
GPU argument: displays=[[mode=windowed[720,1280]],[mode=windowed[700,1240]],[mode=windowed[680,1200]]],backend=2d
Packages: com.android.settings, dev.serapis.fixture.two, dev.serapis.fixture.three
Tasks: Settings 13 (display 0), fixture.two 14 (display 2), fixture.three 15 (display 3)
Baseline resize: 670x1200 @ 320 dpi for tasks 13, 14 and 15
```

## Gate A: close a non-focused resized task through the host window

Task 15 was resized to `600x1100` at `300` dpi before the close.
The probe posted `WM_CLOSE` to the host window for task 15 while task 14 held focus.

```text
WINDOWBRIDGE: resize_task task=15 display=3 width=600 height=1100 dpi=300
shell close worker started for task 15 (dev.serapis.fixture.three)
WINDOWBRIDGE: resize_clear display=3 size_cleared=true density_cleared=true cleared=true
WINDOWBRIDGE: close_task task=15 display=3 package=dev.serapis.fixture.three cleared=true stopped=true installed=true
WINDOWBRIDGE: close_verify task=15 package=dev.serapis.fixture.three task_present=false surface_present=false queries_ok=true activity_exit=0 surface_exit=0 attempts=2 task_match=
shell closed task 15
```

| Gate A check | Value |
|---|---|
| host window before close | handle `3146620`, `Serapis task 15`, 670x1200 client |
| crosvm child before close | handle `852748` |
| child after close | alive `true`, hidden `true` |
| crosvm processes before / after | 4 / 4, same pids `9908, 9968, 4696, 7548` |
| task 14 sibling | handle `1442880` unchanged, 670x1200, non-black `0.6833` before and after |
| Settings sibling | handle `2556700` unchanged, 670x1200, non-black `0.7096` before and after |
| package list after close | contains `dev.serapis.fixture.three` |
| host window for task 15 | gone |

## Gate B: close the focused resized task and hand off focus

Task 14 was resized to `600x1100` at `300` dpi and focused before its host window received `WM_CLOSE`.

```text
WINDOWBRIDGE: resize_task task=14 display=2 width=600 height=1100 dpi=300
shell close worker started for task 14 (dev.serapis.fixture.two)
WINDOWBRIDGE: resize_clear display=2 size_cleared=true density_cleared=true cleared=true
WINDOWBRIDGE: close_task task=14 display=2 package=dev.serapis.fixture.two cleared=true stopped=true installed=true
WINDOWBRIDGE: close_verify task=14 package=dev.serapis.fixture.two task_present=false surface_present=false queries_ok=true activity_exit=0 surface_exit=0 attempts=3 task_match=
WINDOWBRIDGE: focused task=13 display=0
```

| Gate B check | Value |
|---|---|
| host window before close | handle `1442880`, `Serapis task 14`, 670x1200 client |
| crosvm child before close | handle `852752` |
| child after close | alive `true`, hidden `true` |
| crosvm processes before / after | 4 / 4, same pids `9908, 9968, 4696, 7548` |
| surviving Settings window | handle `2556700` unchanged, 670x1200, non-black `0.7096` before and after |
| guest focus after close | `{"task_id":13,"display_id":0}` |
| host foreground matches Settings window | `true` |
| stray keys to closed fixtures | `false` |
| package list after close | contains `dev.serapis.fixture.two` |
| host window for task 14 | gone |

## Gate C: relaunch the closed package into the freed display slot

The closed package was launched through the CLI on the freed display 3, then the new task was closed through `serapis app close`.

```text
WINDOWBRIDGE: launched display=3 package=dev.serapis.fixture.three task=16
WINDOWBRIDGE: resize_clear display=3 size_cleared=true density_cleared=true cleared=true
WINDOWBRIDGE: close_task task=16 display=3 package=dev.serapis.fixture.three cleared=true stopped=true installed=true
WINDOWBRIDGE: close_verify task=16 package=dev.serapis.fixture.three task_present=false surface_present=false queries_ok=true activity_exit=0 surface_exit=0 attempts=3 task_match=
```

| Gate C check | Value |
|---|---|
| relaunch task id | 16, distinct from the closed task 15 |
| relaunch display | 3 |
| `Displayed` reached | yes |
| `app close 16 --json` | `cleared=true`, `stopped=true`, `display_id=3` |
| package list after relaunch and close | contains `dev.serapis.fixture.three` |

## Baseline and probe result

| Metric | Value |
|---|---|
| boot ready | 46,887.2 ms |
| guest displays | 0 (720x1080), 2 (696x1080), 3 (680x1080) |
| shell task windows | `Serapis task 13`, `Serapis task 14`, `Serapis task 15`, all 670x1200 client |
| non-black baseline fractions | 0.7114 / 0.6833 / 0.6567 |
| focus checks | 3 / 3 focused |
| key checks | 2 / 2 delivered, 0 stray |
| unlock attempts | 1 |
| crosvm snapshots before | 4 processes, pids `9908, 9968, 4696, 7548` |
| `resize_task` / `resize_clear` / `close_task` / `close_verify` lines | 5 / 3 / 3 / 3 |
| crash lines | 3 pre-existing `com.android.bluetooth` native `am_crash` lines |
| SystemUI crash or death lines | 0 |
| leftover tracked processes | 0 |
| throwaway session directory removed | yes |
| free GB before / after | 33.11 / 33.11 |
| probe error | null |

`close_verify` reported `task_present=false`, `surface_present=false` and `queries_ok=true` for tasks 15, 14 and 16.
The guest display reports were `0`, `2` and `3`.

## Build

```text
Command: gradle --no-daemon testDebugUnitTest assembleDebug
Output: BUILD SUCCESSFUL
        WindowBridgeTest tests=12 skipped=0 failures=0 errors=0

Command: apksigner sign --key <key-dir>/platform.pk8 --cert <key-dir>/platform.x509.pem \
             --out <build-dir>/serapis-agent-platform.apk guest/agent/build/outputs/apk/debug/serapis-agent-debug.apk
Output: Signer #1 certificate SHA-256 digest: c8a2e9bccf597c2fb6dc66bee293fc13f2fc47ec77bc6b2b0d52c11f51192ab8
        2,426,053 bytes

Command: tools/m1/build-agent-image.sh --vendor <vendor-dir> --apk <build-dir>/serapis-agent-platform.apk \
             --overlay-apk <build-dir>/SerapisDesktopMode.apk --key <avb-test-key> \
             --salt 9c6ea506890385c86e3210c4e24a55b03915f741a5b4f5cf113eca2917620ab6 \
             --rollback 1780617600 --out <build-dir>/artifacts --work <temp-dir> \
             --build-id 16968706 --kernel-version "Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761"
Output: system_new.img 955,084,800 bytes
        vbmeta_system.img verifies (rollback 1780617600)

Command: python tools/m1/assemble_agent_disk.py --artifacts <build-dir>/artifacts \
             --vendor <vendor-dir> --work <build-dir>/work --out <build-dir>/gpt-agent.raw
Output: verified system_new.img (955084800 bytes)
        verified vbmeta_system.img (65536 bytes)
        verified product_new.img (292118528 bytes)
        wrote <build-dir>/gpt-agent.raw (12884901888 bytes, 25165824 sectors), 19 partitions
        sha256 c132939cc22875db6117de85ce7697d8a10b9856de8fc9c17266052b43391484
```

The fresh Linux build produced `product_new.img` with a different hash; the unchanged Task 4 `product_new.img` (`6985bf73...`) was retained and `vbmeta_system.img` was re-signed with its descriptor plus the new `system_new.img` descriptor.
`avbtool verify_image` verified product, system and system_ext descriptors with exit 0.

A temporary Codespace was created for the first agent build pass and deleted after its APK was copied; `gh codespace list` then held only the unrelated pre-existing Codespace.
The final agent rebuild and image repack ran in the local WSL host with the existing Android SDK 35, JDK 17, Gradle 8.14.3, `erofs-utils` 1.9.4 and `avbtool` 1.3.0 because the temporary Codespace did not hold the 1.8 GB vendor `super.img`.
`product_new.img` stayed unchanged, crosvm stayed on patches `0001`, `0002` and `0003`, and no new crosvm patch or Rust crate was added.

## Failures and limits

1. The first guest close path resolved the task package from `TaskInfo.topActivity`, but inherited fields were not found with `getDeclaredField` on the subclass alone; the lookup now walks the class hierarchy, and a test verifies the result.
2. `dumpsys activity activities` retains a stale `mLastFocusedRootTask=Task{...#15...}` scalar on the emptied display after `am force-stop`; `close_verify` therefore checks active `* Task{` entries and `* Hist` activity records, not arbitrary `Task{` substrings.
3. Hiding the crosvm child before `Attachment::detach` made it visible again because detach restored the original `WS_VISIBLE` style; the shell detaches first, then hides the child, while attach shows the child again for slot reuse.
4. Closing the focused window left guest focus on an unregistered launcher task on that display; the shell now sends one `focusTask` to a surviving attached task so focus and the host foreground move to Settings.
5. The probe initially parsed a relaunch task line by byte offset across a growing log; it now compares match counts and parses the new match.
6. `serapis app close` on a shell-hosted task stops the guest task and clears its display, but the shell only removes a host window through its own close path; CLI close is verified on a relaunched external task, consistent with the existing external-launch limit.
7. The `ocr_review` plugin tool timed out after 600 seconds on the working diff and again after 180 seconds on the final diff; the review result is recorded honestly as not returned.

## Cleanup

The probe ended with `session stop`, 0 tracked `crosvm` or `serapis-supervisor` processes, the throwaway `<session-dir>` removed, and the pristine `gpt-agent.raw` SHA-256 unchanged at `c132939cc22875db6117de85ce7697d8a10b9856de8fc9c17266052b43391484`.
The temporary Codespace was deleted and `gh codespace list` held only the unrelated pre-existing `LearnAnythink` Codespace.
The `<work-dir>` was removed immediately after assembly; `<crosvm-dir>` was not touched and the reused `crosvm.exe` hash stayed `4379487a...`.
