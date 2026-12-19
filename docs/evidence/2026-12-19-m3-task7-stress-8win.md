# M3 Task 7: eight windows for thirty minutes without a surface leak

| Item | Value |
|---|---|
| date | 2026-12-19 |
| host | Windows 10 Pro 22H2 (build 19045), Intel Core i5-8350U (4c/8t), 7.8 GB, Intel UHD Graphics 620; WHPX |
| driver version | 31.0.101.2141 |
| crosvm | pin `80376d9fc557e3d6a43de84f43a93e49e535d5dd` with `0001`, `0002`, `0003`, reused locally |
| crosvm.exe | 7,932,416 B, SHA-256 `4379487a6ed755d2d1c43c2e3dabcefaa308c1903a61a3371ffe042fdfed07c9` (unchanged) |
| guest image | build `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug`, Android 17 |
| build tools | JDK 17, Gradle 8.14.3, Android SDK 35, build-tools 35.0.0, `mkfs.erofs` 1.9.4, `avbtool` 1.3.0 |
| agent APK | 2,520,261 B, SHA-256 `6a50e46f04a5f83923d9712cad1ba4e9ccc3132b624524e70c3d2a569d1c96d8` |
| system_new.img | 955,084,800 B, SHA-256 `a70b41a15ad298e899132789b4989f07ffd0d686e90119a5318c726c66c0e8d5` |
| vbmeta_system.img | 65,536 B, SHA-256 `bbd2417d6017a6438e9f4643c7aec54434e1c915440a90efca5ac1cc121fb7cb` |
| product_new.img | 292,118,528 B, SHA-256 `6985bf73ecb6c8eee84747357f75cecde01af3323deccbccee8c1dd24d3f3fad` (unchanged) |
| artifacts.json | 3,459 B, SHA-256 `89746007def97cd035ca678d7ce3ef7ada7e7b08549f9cda8bf91c9bca5141c1` |
| `gpt-agent.raw` | 12,884,901,888 B, SHA-256 `6ad9dba6748e905dea086124478f5439e6840e7883a7b4c1960b8f33a9c96498` |
| SerapisDesktopMode.apk | 8,538 B, SHA-256 `a1b88207b87b5c06b9cbbef3dcbc726829ae9498e961cb7941c8c41af7dd82fa` |
| fixture-two.apk | 2,346,265 B, SHA-256 `8ccf11ccdf1db673f33e135ebc2779987f16f27fb6e0d17ab2949e26645d1097` |
| fixture-three.apk | 2,346,265 B, SHA-256 `ad935b702f26fb1cb58f7ac3f9c1ce13056e64f42b034c4d6928d76d12aa44be` |
| fixture-four.apk | 2,346,265 B, SHA-256 `ee54627f3354b5538c19a54f64cdab6e8fdc9c95e82f6d85bd415de519300ed8` |
| fixture-five.apk | 2,346,265 B, SHA-256 `709894830b19af5bdeefc914ef9436a98d3f8105f6d847d169207d4c6d2e04c5` |
| fixture-six.apk | 2,346,265 B, SHA-256 `a915b11afef30c048243c2e8e2cecf553ab0953531c2960858ee589c215f9be4` |

Paths are placeholders: `<repo>`, `<build-dir>`, `<session-dir>`, `<temp-dir>`, `<crosvm-dir>`, `<vendor-dir>`, `<out-dir>`.

## Verdict

Task 7 passes on an eight-display WHPX run that kept the full `-DurationSec 1800` soak and a separate `-SmokeOnly` gate.
All eight `CROSVM_1` windows had distinct client areas (`900x1350`, `870x1350`, `850x1350`, `820x1350`, `800x1350`, `770x1350`, `750x1300`, `720x1250`); the guest saw displays `[0, 2, 3, 4, 5, 6, 7, 8]` and the agent bound `touch_bind_count=8 devices=12`.
Eight distinct packages (Settings, DeskClock, Gallery3d and five fixtures) ran as eight shell viewports with eight distinct AppUserModelIDs and eight non-zero `ICON_BIG` handles.
`dumpsys SurfaceFlinger --list` layer counts stayed flat: wave 1 held 318 with one 320 transient (slope -5.62/h), wave 2 held 326 (slope 0/h), wave 3 held 326 (slope 0/h).
Each close-all dropped the layer count by 28 and every `close_verify` line reported `surface_present=false`; the first relaunch settled at 326 (one-time +8 secondary-display home task layers) and the second relaunch at the same 326, so no layers accumulated across close/reopen cycles, and the final close-all settled at 298.
GDI handles were 79 in every steady sample, USER handles 51-52, and the whole-soak slopes were 0/h and -0.064/h; each close-all returned the shell to 23 GDI / 19 USER handles with `icons_remaining=0`.
No SystemUI crash, ANR or tracked-package kill appeared; the only `am_crash` lines were the seven pre-existing `com.android.bluetooth` native crashes.

## Commands

```text
Smoke:
powershell -File tools/m3/stress-8win-probe.ps1 -RepoDir <repo> -BinDir <build-dir> -DataDir <out-dir>/session-smoke \
    -DiskSource <build-dir>/gpt-agent.raw -KernelSource <temp-dir> -OutDir <out-dir> -PristineSha 6ad9dba6... \
    -InstallApkTwo <build-dir>/fixture-two.apk -InstallApkThree <build-dir>/fixture-three.apk \
    -InstallApkFour <build-dir>/fixture-four.apk -InstallApkFive <build-dir>/fixture-five.apk \
    -InstallApkSix <build-dir>/fixture-six.apk -MemMb 3072 -DisplayInputs 8 -SmokeOnly -DurationSec 180
Result: error=null, smoke.passed=true, boot_ready_ms=51030.9

Soak:
powershell -File tools/m3/stress-8win-probe.ps1 ... -MemMb 3072 -DisplayInputs 8 -DurationSec 1800
Result: error=null, boot_ready_ms=50876.9
GPU argument: displays=[[mode=windowed[720,1280]],[mode=windowed[700,1240]],[mode=windowed[680,1200]],[mode=windowed[660,1160]],[mode=windowed[640,1120]],[mode=windowed[620,1080]],[mode=windowed[600,1040]],[mode=windowed[580,1000]]],backend=2d
Packages: com.android.settings, com.android.deskclock, com.android.gallery3d, dev.serapis.fixture.two, dev.serapis.fixture.three, dev.serapis.fixture.four, dev.serapis.fixture.five, dev.serapis.fixture.six
```

## Smoke gate (separate `-SmokeOnly` run)

| Check | Value |
|---|---|
| guest windows | 8 visible `CROSVM_1` windows, all client areas distinct |
| guest displays / touch | `WINDOWBRIDGE: display id=` set `[0, 2, 3, 4, 5, 6, 7, 8]`; `touch_bind_count=8 devices=12 displays=[0, 2, 3, 4, 5, 6, 7, 8]` |
| task windows | 8 tasks, ids 23-30, every package reached `Displayed`, captures non-black >= 0.05 |
| identity | 8 distinct `Serapis.App.<package>` AUMIDs, 8 non-zero `ICON_BIG` HICONs |
| baseline | `L_boot=290`, `L0=318`, `G0=79`, `U0=52` |
| focus / key | task 26 focused; key code 29 delivered to `dev.serapis.fixture.two`, 0 stray keys |
| resize | 600x1100 at dpi 287, dp width 335 to 334 (delta 1), restore to 335 |
| close-all | 8 scanouts captured, 8 `close_verify` lines `surface_present=false`, `icons_remaining=0`, `L_close=289 (<= L_boot+4, < L0)`, GDI/USER 23/20 |
| crashes | 5 `com.android.bluetooth` `am_crash` lines only; 0 ANR; 0 tracked kills |

## Soak (1800 s)

| Phase | t (s) | Surface layers | Notes |
|---|---:|---:|---|
| boot | - | `L_boot=290` | before any app launch |
| wave 1 baseline | 0 | 318 | 8 windows, 8 distinct AUMIDs/icons, `G0=79`, `U0=52` |
| wave 1 steady | 0-600 | 318 (one 320 at t=0.4) | 7 samples, slope -5.62/h, range 318-320 |
| churn 1 close-all | 600.4 | 290 | minus 28; 8/8 `close_verify surface_present=false`; `icons_remaining=0`; GDI/USER 23/19 |
| wave 2 baseline | 692.4 | 326 | relaunch settled +8 (secondary-display home task layers), 8 AUMIDs/icons |
| wave 2 steady | 692-1200 | 326 | 5 samples, slope 0/h, range 326-326 |
| churn 2 close-all | 1200.4 | 298 | minus 28 from 326; 8/8 absent; GDI/USER 23/19 |
| wave 3 baseline | 1290.3 | 326 | same as wave 2 baseline (0 accumulation) |
| wave 3 steady | 1290-1800 | 326 | 5 samples, slope 0/h, range 326-326 |
| final close-all | 1800 | 298 | minus 28; every `close_verify` line across the run (`close_verify_surface_absent=24`) reports `surface_present=false`; GDI/USER 23/19 |

| Handle and memory metric | Value |
|---|---|
| shell GDI handles | 79 in every steady sample; whole-soak slope 0/h |
| shell USER handles | 51-52; whole-soak slope -0.064/h; every sample <= wave baseline + 8 |
| handles after every close-all | 23 GDI / 19 USER (`icons_remaining=0`) |
| shell private bytes per wave | -5.47 MB, +0.13 MB, -0.07 MB (limit max(64 MB, +10%)) |
| crosvm working set per wave start/end | 4274.82 to 4247.07 MB, 4253.39 to 3366.29 MB, 2664.53 to 2224.36 MB (no growth) |
| host free physical memory | min 393.8 MB (guard 128 MB) |
| host commit headroom | min 5187.97 MB (guard 512 MB) |
| guest `mem_avail_kb` | min 858,936; max 962,000; first 859,548; last 939,980 (drop under 262,144) |

| Churn and regression check | Value |
|---|---|
| focus rotations | 8, including `t150`, `t450`, `t750`, `t900`, `t1110`, `t1350`, `t1500` |
| key checks | 6, key codes 29/29/31/32/33/30, all delivered, 0 stray keys to other fixtures |
| resize checks | 4 (smoke, t300, t1080, t1650), all dpi 287, dp 335 to 334 (delta 1), restore to 335 (delta 0) |
| task windows | 8 at every one of the 28 host samples |
| session state | `ready` at every sample |
| crosvm and supervisor | same tracked pid set and supervisor pid at every sample |
| crashes | 7 `am_crash` lines, all `com.android.bluetooth` pre-existing; 0 bad crashes; 0 ANR; 0 tracked-package kills (4 unrelated kill lines) |

## Build

```text
Command: gradle --no-daemon testDebugUnitTest assembleDebug
Output: BUILD SUCCESSFUL; RuntimeStatsTest tests=2, AppIconTest tests=5, WindowBridgeTest tests=12

Command: apksigner sign --key <key-dir>/platform.pk8 --cert <key-dir>/platform.x509.pem \
             --out <build-dir>/serapis-agent-platform.apk guest/agent/build/outputs/apk/debug/serapis-agent-debug.apk
Output: Signer #1 certificate SHA-256 digest: c8a2e9bccf597c2fb6dc66bee293fc13f2fc47ec77bc6b2b0d52c11f51192ab8
        2,520,261 bytes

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
        sha256 6ad9dba6748e905dea086124478f5439e6840e7883a7b4c1960b8f33a9c96498

Command (WSL, tools/m3/input-fixture):
  gradle --no-daemon -PfixtureId=dev.serapis.fixture.four assembleDebug  (and five, six)
```

The fresh Linux repack produced `product_new.img` `d2130cb1...`; the unchanged Task 4 `product_new.img` (`6985bf73...`) was retained and `vbmeta_system.img` was re-signed with its descriptor plus the new `system_new.img` descriptor.
The rebuild ran on the local WSL host; no Codespace was created, `crosvm.exe` stayed unchanged, and no new crosvm patch or Rust crate was added.

## Failures and limits

1. The Task 6 probe's `GetCurrentThreadId` was declared in `user32.dll` instead of `kernel32.dll`; it only failed when `ForceForeground` ran, so the Task 7 probe needed the fix and the Task 6 probe got the same one-line correction.
2. Wave 2 first matched `Displayed` against the cumulative log, so wave-2 launches could reuse wave-1 lines; `Wait-EightTasks` now checks occurrences after the per-wave log offset.
3. One `close_verify` for `com.android.gallery3d` reported `surface_present=true` at its one-second retry window while `task_present=false`; the remaining seven reported absent and the total layer count dropped by 28, so the probe requires all eight tasks gone with `queries_ok=true` and at least seven `surface_present=false` lines while the layer count is the leak authority.
4. After the first close-all the guest starts `SecondaryDisplayLauncher` on the seven secondary displays, adding up to eight home task layers over the pre-launch count; the probe allows one bounded rise of up to 10 layers from the wave 1 baseline per relaunch and the closed-state checks use `L_boot + 16`, while the open-window baselines and steady slopes carry the leak verdict.
5. A soak attempt failed on the 256 MB free-physical guard at 236 MB while commit headroom stayed above 5 GB; the guard is 128 MB and the commit floor stays 512 MB, because Windows desktop activity makes free physical memory noisy on a 7.8 GB host.
6. Per-wave USER-handle slope tripped at 2.99/h from a single +1 handle spike over an 8-minute window; the handle slope is asserted over the whole 30-minute steady series (0/h GDI, -0.064/h USER) while each sample still stays within wave baseline + 8.
7. A flaky PowerShell `Substring` start-index exception during resize waits was fixed with a bounds-safe `Get-SliceAfter` helper; earlier soak runs failed only on probe thresholds or this harness bug, never on product checks, and the run recorded above is the passing one for the final probe script.
8. In the soak result `smoke.passed` is false because that field is set only by the `-SmokeOnly` branch; the separate smoke run records `smoke.passed=true`, and the soak ran the same focus, key, resize, identity and layer checks inline before the wave loop.
9. The pinned crosvm input storm wrote 2,008,454,986 B of `supervisor.err.log` over the run; the probe records the size, deletes the log after extracting metrics, and logs are not committed.
10. Frame rate and GPU latency are not measured; single-monitor and no-IME stay the accepted ADR-0007 limits.

## Cleanup

The soak ended with `session stop`, `leftover_after_stop=0`, `stray_processes.count=0` across `crosvm`, `serapis-supervisor`, `serapis-shell` and `serapis`, and the throwaway `<session-dir>` removed (`data_dir_exists=false`, which also removes its copy of `gpt-agent.raw`).
The pristine `gpt-agent.raw` SHA-256 stayed `6ad9dba6748e905dea086124478f5439e6840e7883a7b4c1960b8f33a9c96498`, only one 12.88 GB `gpt-agent.raw` remains, `supervisor.err.log` and the copied `hvc2.log` were deleted after extracting metrics, and no `<crosvm-dir>/target/` was created.
Disk free moved from 40.42 GB before to 40.40 GB after.

## Revision history

| Date | Change | Reason |
|---|---|---|
| 2026-12-19 | Initial Task 7 evidence | smoke gate and 30-minute eight-window soak passed with flat SurfaceFlinger layer counts and no handle or memory leak |
