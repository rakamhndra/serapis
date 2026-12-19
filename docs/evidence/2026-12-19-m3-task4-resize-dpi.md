# M3 Task 4: live host resize and per-window DPI keep the guest layout stable

| Item | Value |
|---|---|
| date | 2026-12-19 |
| host | Windows 10 Pro 22H2 (build 19045), Intel Core i5-8350U, 7.8 GB, Intel UHD Graphics 620; WHPX |
| driver version | 31.0.101.2141 |
| crosvm | pin `80376d9fc557e3d6a43de84f43a93e49e535d5dd` with `0001`, `0002`, `0003`, reused locally |
| crosvm.exe | 7,932,416 B, SHA-256 `4379487a6ed755d2d1c43c2e3dabcefaa308c1903a61a3371ffe042fdfed07c9` (unchanged) |
| guest image | build `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug`, Android 17 |
| build tools | JDK 17.0.21.1, Gradle 8.14.3, build-tools 35.0.0, `mkfs.erofs` 1.9.4, `avbtool` 1.3.0 |
| agent APK | 2,413,765 B, SHA-256 `b169d968d1b0600c8de088456f2a7e58cc4bfd8f15772368e28d29d9b6d39b6a` |
| system_new.img | 955,084,800 B, SHA-256 `9e87a6ba72251bab7f1a0b2567de383268a95ec0caacf8dfdb2772b986d01b9b` |
| vbmeta_system.img | 65,536 B, SHA-256 `fc994de24f44667b97bd9e99069bbd49b7412de05e555cf1aee932ba5756cd16` |
| product_new.img | 292,118,528 B, SHA-256 `6985bf73ecb6c8eee84747357f75cecde01af3323deccbccee8c1dd24d3f3fad` (unchanged) |
| artifacts.json | 3,292 B, SHA-256 `25b46619c51b6ddfb3956e3bbab14b81ccf1e8479c4872aebfea7458f3a7fbb3` |
| `gpt-agent.raw` | 12,884,901,888 B, SHA-256 `7d8941470d896d8067f9fa3c6d3925d59317f44aec9f6c2ac7a31edc7de31e79` |
| fixture-two.apk | 2,346,265 B, SHA-256 `8ccf11ccdf1db673f33e135ebc2779987f16f27fb6e0d17ab2949e26645d1097` |
| fixture-three.apk | 2,346,265 B, SHA-256 `ad935b702f26fb1cb58f7ac3f9c1ce13056e64f42b034c4d6928d76d12aa44be` |

Paths are placeholders: `<repo>`, `<build-dir>`, `<session-dir>`, `<temp-dir>`, `<crosvm-dir>`, `<vendor-dir>`, `<out-dir>`.

## Verdict

Task 4 passes on a three-display WHPX run.
Gate 1 shows `WRITE_SECURE_SETTINGS` granted, `IWindowManager.setForcedDisplaySize` and `setForcedDisplayDensityForUser` succeeding for tasks 13, 14 and 15, fixture `onConfigurationChanged` delivery, and 0 SystemUI crashes or deaths.
Gate 2 exercises real Win32 snap cycles on task 14: both cycles use `Win+Left` at 958x1041 with density 458, and the deterministic `MoveWindow` fallback remains available whenever a snap does not change the client area and is used for restore.
In both cycles the host client and crosvm child follow the same rectangle, the guest logs the matching `resize_task` line, fixture.two keeps `screenWidthDp=335`, and each capture is non-black with full edge coverage.
Restore returns task 14 to 670x1200 at 320 dpi, task 15 on display 3 stays unchanged throughout, and the Task 3 focus, keyboard, touch and `[0, 2, 3]` association invariants all still hold.
Only the pre-existing `com.android.bluetooth` `am_crash` lines remain.

## Gate 1: resize API viability

The agent declared `WRITE_SECURE_SETTINGS`, and the system image installs `tools/m1/privapp-permissions-serapis.xml` so the privileged permission is allowlisted instead of aborting `system_server` at boot.
The shell normalized each attached task to its 670x1200 host client at the pinned base density 320:

```text
WINDOWBRIDGE: resize_permission task=13 write_secure_settings=true
WINDOWBRIDGE: resize_permission task=14 write_secure_settings=true
WINDOWBRIDGE: resize_permission task=15 write_secure_settings=true
WINDOWBRIDGE: resize_task task=13 display=0 width=670 height=1200 dpi=320
WINDOWBRIDGE: resize_task task=14 display=2 width=670 height=1200 dpi=320
WINDOWBRIDGE: resize_task task=15 display=3 width=670 height=1200 dpi=320
```

The probe then exercised the CLI contract directly and restored the baseline:

```text
Command: serapis --data-dir <session-dir> app resize 14 --width 600 --height 1100 --dpi 300 --json
Output: {"display_id":2,"dpi":300,"height":1100,"task_id":14,"width":600}
Command: serapis --data-dir <session-dir> app resize 14 --width 670 --height 1200 --dpi 320 --json
Output: {"display_id":2,"dpi":320,"height":1200,"task_id":14,"width":670}
```

Fixture configuration changes were logged after those resizes, and the probe verified the resulting layout values:

```text
INPUT_FIXTURE: onConfigurationChanged pkg=dev.serapis.fixture.two
INPUT_FIXTURE: config pkg=dev.serapis.fixture.two event=layout screenWidthDp=320 screenHeightDp=587 densityDpi=300 viewWidth=600 viewHeight=1100
INPUT_FIXTURE: config pkg=dev.serapis.fixture.two event=layout screenWidthDp=335 screenHeightDp=600 densityDpi=320 viewWidth=670 viewHeight=1200
```

| Gate 1 check | Result |
|---|---|
| `WRITE_SECURE_SETTINGS` granted | true for tasks 13, 14, 15 |
| `setForcedDisplaySize` / `setForcedDisplayDensityForUser` | succeeded on displays 0, 2, 3 and via CLI resize (exact `resize_task` line and fixture layout verified) |
| fixture configuration observed | fixture.two and fixture.three config lines present |
| `onConfigurationChanged` logged | true (5 lines in the Gate 1 cycle; 13 across the run) |
| allowlist or permission errors | 0 |
| shell resize errors | 0 |
| SystemUI crashes / deaths | 0 / 0 |

## Gate 2: snap, restore, isolation and Task 3 invariants

```text
GPU argument: displays=[[mode=windowed[720,1280]],[mode=windowed[700,1240]],[mode=windowed[680,1200]]],backend=2d
Packages: com.android.settings, dev.serapis.fixture.two, dev.serapis.fixture.three
```

The three shell task windows were `Serapis task 13`, `Serapis task 14` and `Serapis task 15`, all 670x1200 client, with non-black fractions `0.7898 / 0.7633 / 0.7367` and edge non-black fractions `0.6875 / 0.6703 / 0.6530`.

| Snap cycle | Method | Host client | Child client | Guest `resize_task` | Fixture layout | dp width delta | Capture non-black / edge | Distinct colours |
|---|---|---|---|---|---|---|---|---|
| 1 | `win32_snap_left` | 958x1041 | 958x1041 | `width=958 height=1041 dpi=458` | `screenWidthDp=335 screenHeightDp=364 densityDpi=458 viewWidth=958 viewHeight=1041` | 0 | 1.0 / 1.0 | 895 |
| 2 | `win32_snap_left` | 958x1041 | 958x1041 | `width=958 height=1041 dpi=458` | `screenWidthDp=335 screenHeightDp=364 densityDpi=458 viewWidth=958 viewHeight=1041` | 0 | 1.0 / 1.0 | 882 |

Restore used the deterministic `MoveWindow` resize back to the attached baseline:

| Restore check | Value |
|---|---|
| host client | 670x1200 |
| child matches host | true |
| guest `resize_task` | `task=14 display=2 width=670 height=1200 dpi=320` |
| capture non-black / edge | 0.8700 / 0.7392 |
| distinct colours | 656 |

Task 15 on display 3 was compared before and after both cycles:

| Isolation check | Before | After |
|---|---|---|
| host client / child client | 670x1200 / 670x1200 | 670x1200 / 670x1200 |
| `resize_task` count for task 15 | 1 | 1 |
| fixture.three configuration | `screenWidthDp=335 screenHeightDp=600 densityDpi=320` | unchanged |
| fixture.three `onConfigurationChanged` count | 1 | 1 |

Task 3 invariants were re-verified after the resize cycles:

| Invariant | Result |
|---|---|
| focus sync | task 13 (`com.android.settings`), task 14 (`fixture.two`) and task 15 (`fixture.three`) all `focused=true` |
| keyboard delivery | fixture.two key 29 delivered, fixture.three key 30 delivered; 0 stray keys |
| touch delivery | fixture.two action 0 at (220,360), fixture.three action 0 at (260,420); both delivered |
| touchscreen association | `WINDOWBRIDGE: touch_bind_count=3 devices=7 displays=[0, 2, 3]`; InputReader bound touchscreens to display id 2 and 3 |

## Probe result

| Metric | Value |
|---|---|
| boot ready | 47,149.3 ms |
| guest displays | 0 (720x1080), 2 (696x1080), 3 (680x1080) |
| `resize_task` lines | 9 |
| `onConfigurationChanged` lines | 13 |
| snap cycles | 2, both `win32_snap_left` |
| restore | 670x1200 @ 320 dpi via `MoveWindow` |
| task 15 isolation | passed |
| focus checks | 3 / 3 focused |
| key checks | 2 / 2 delivered, 0 stray |
| touch checks | 2 / 2 delivered |
| touch association | passed, displays `[0, 2, 3]` |
| crash lines | 3 pre-existing `com.android.bluetooth` native `am_crash` lines |
| SystemUI deaths / crashes | 0 / 0 |
| unlock attempts | 1 of 3 retries; first swipe dismissed the keyguard |
| leftover tracked processes | 0 |
| throwaway session directory removed | yes |
| pristine `gpt-agent.raw` unchanged | yes, SHA-256 `7d894147...` |
| free GB before / after | 33.84 / 33.71 |
| probe error | null |

## Failures and limits

1. Earlier development runs hit a keyguard timing race when the unlock swipe was sent immediately after the `LOCKSCREEN` transition; the probe now settles 2 s and retries up to 3 times, and the accepted run unlocked on attempt 1.
2. The shell baseline resize can run before a fixture activity is created, so that fixture logs its initial configuration without an `onConfigurationChanged` callback; Gate 1 therefore exercises an explicit `serapis app resize` 600x1100@300 and restore to 670x1200@320 to observe the callback deterministically.
3. Both accepted snap cycles used the real Win32 `Win+Left` snap at 958x1041 and verified the proportional 458 dpi policy on the actual client width; the deterministic `MoveWindow` 335x1200 fallback remains available when a snap does not change the client area and is exercised for restore.
4. Adding `WRITE_SECURE_SETTINGS` to a privileged app requires a `privapp-permissions` allowlist entry; `tools/m1/build-agent-image.sh` now installs `tools/m1/privapp-permissions-serapis.xml`, the manifest records the allowlist hash in `agent_payload`, the boot reached `ready` with no allowlist error, and `tools/m1/test_privapp_permissions.py` checks the allowlist, manifest, application id, installer path and manifest argument.
5. A fresh `build-agent-image.sh` run produced a `product_new.img` whose hash differed from the required unchanged `6985bf73...` value; the unchanged product image was retained and `vbmeta_system.img` was re-signed with its descriptor, then `avbtool verify_image` passed for product, system and system_ext.
6. The first disk assembly attempt hit `ENOSPC` on `C:` with the 8.59 GiB scratch `super.raw` plus the 12.88 GiB output alongside older build disks; after removing obsolete earlier `<build-dir>` raw copies, assembly completed, the new raw hash was verified, and only then was the previous raw replaced.
7. The guest enforces the same `160..=4096` px and `120..=640` dpi bounds as the shell, resolves the current user with a reflection fallback to system user 0, echoes the accepted target after both WindowManager calls succeed (configuration applies asynchronously), and restores its previous applied target or clears rolled-back state; task-close `clearResize` cleanup remains deferred to Task 5.
8. The crosvm child geometry still uses the existing synchronous `MoveWindow` contract on the size-change path; host sizes below 160 or above 4096 clamp the guest display while the child still follows the host rect, and display hot-add and IME remain outside this task.

## Cleanup

The probe ended with `session stop`, 0 tracked `crosvm` or `serapis-supervisor` processes, the throwaway `<session-dir>` removed, and the pristine `gpt-agent.raw` SHA-256 unchanged at `7d8941470d896d8067f9fa3c6d3925d59317f44aec9f6c2ac7a31edc7de31e79`.
The temporary Codespace used for the first build was deleted, and `gh codespace list` showed only the unrelated pre-existing Codespace; the final rebuild ran in local WSL without a Codespace.
The `<work-dir>` was removed immediately after assembly; `<crosvm-dir>` was not touched and the reused `crosvm.exe` hash stayed `4379487a...`.
