# M3 Task 1: the guest desktop-mode property gives display 2 `canHostTasks=true` but WMShell's freeform desk crashes SystemUI

| Item | Value |
|---|---|
| date | 2026-12-18 |
| host (build) | GitHub Codespace, Ubuntu 24.04.5, `standardLinux32gb`, deleted after the run |
| host (assembly and run) | Windows 10 Pro 22H2 (build 19045), Intel Core i5-8350U, 7.8 GB, Intel UHD Graphics 620; WHPX |
| driver version | 31.0.101.2141 |
| crosvm | pin `80376d9fc557e3d6a43de84f43a93e49e535d5dd` with `0001` and `0002`, rebuilt locally with `rustc 1.100.0` |
| crosvm.exe | 7,949,824 B, SHA-256 `d74477aeb850ebbb4993ef331dd8ea7a67b305c7c6bb1979fbf2f2c860e865b2` |
| guest image | build `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug` |
| image OS version | Android 17 (`com.android.build.system_ext.os_version = 17`), not AOSP 15 as the 2026-12-17 evidence says |
| JDK / Gradle / build-tools | 17.0.21.1 / 8.14.3 / 35.0.0 (AGP 8.7.3 also pulled 34.0.0) |
| `mkfs.erofs` | 1.9.4, built from source with `--with-selinux` |
| `avbtool` | 1.4.0 |
| agent APK | 2,389,189 B, SHA-256 `2d5e2940f4a794fc82348ba57fbfdb491b1b8d86f42917983b0933f3a2c1ce93` |
| `system_new.img` | 955,084,800 B, SHA-256 `a67f599582dd2a5fd87b5e9a1e785914529393e5b8f28e6df6283d56827ee509` |
| `vbmeta_system.img` | 65,536 B, SHA-256 `c01abc163adc88a2bd130e0ed7a367673008a7f5a7f57ce90bb37e7c4398953b` |
| `gpt-agent.raw` | 12,884,901,888 B, SHA-256 `78660d3ee22b106d0d44142979b41a2b43f4ca2e38e3748b8202e320e89b226d` |
| input `super.img` | 1,806,374,236 B, SHA-256 `f3089d952ac60defec0e51b06fce122b885d143b7f4cc5adc14bcd256cd75280` |

Paths are placeholders: `<crosvm-dir>`, `<repo>`, `<temp-dir>`, `<session-dir>`, `<vendor-dir>`, `<build-dir>`.

## Verdict

The property reaches its target condition: `LogicalDisplay` logs `Set canHostTasks for display 2: true`, `SecondaryDisplayPolicy` no longer logs `Force enable mirroring`, and `serapis app launch com.android.settings --display 2` is accepted by `ActivityTaskManager` and reports `Displayed com.android.settings/.Settings`.

The vertical slice is still **not met**: with desktop mode eligible on the internal display, WMShell's `DesksController.createDesk` asks `TaskOrganizer` for a freeform desk root task (`windowingMode=5`) on display 0, which the phone image does not support, so `Task$Builder.validateRootTask` throws `IllegalArgumentException: Can't create root task for unsupported windowingMode=5` and `com.android.systemui` crash-loops from unlock onward.

Window #0 therefore shows the boot animation frame and window #1 shows only a thin white bar, not Settings, at capture time.

This is a fast-fail at the layer above `canHostTasks`: the guest desktop-mode restriction is lifted, but the image has no freeform window management for the desk that desktop mode tries to create.

## What changed

| Layer | Change |
|---|---|
| `tools/m1/serapis-hvc.rc` | new `on post-fs-data` action: `setprop persist.wm.debug.desktop_mode_enforce_device_restrictions 0`, before zygote starts and after `/data` is mounted |
| `tools/m1/test_serapis_hvc_rc.py` | pure-text test that the property is set once, to 0, in a pre-zygote action, and that no other `setprop` was added |
| `guest/agent/.../WindowBridge.kt` | `Settings.Secure.getInt(...)` instead of the hidden `getIntForUser(..., UserHandle.USER_ALL)`, so the agent compiles against SDK 35 |

The Kotlin change was required to build the merged PR #26 source at `a03a03e`; the review fix in `334f1d6` called hidden APIs (`getIntForUser` and `UserHandle.USER_ALL`) that are not in the public SDK stubs. No other agent behaviour changed, and `WindowBridgeTest` passes.

## Why the property is the mechanism

`DesktopModeHelper.ENFORCE_DEVICE_RESTRICTIONS` is a `static final` read from `persist.wm.debug.desktop_mode_enforce_device_restrictions` when the class loads in `system_server` (`android17-release`, `services/core/java/com/android/server/wm/DesktopModeHelper.java`).

With it false, `shouldEnforceDeviceRestrictions()` returns false, so `isDesktopModeSupportedOnInternalDisplay` and `isDeviceEligibleForDesktopMode` both return true. `DisplayManagerService` constructs `SecondaryDisplayPolicy` with `canEnterDesktopMode`, which then returns true because `enable_desktop_windowing_mode` is enabled on this trunk-staging-style image, so the policy stops forcing `Settings.Secure.mirror_built_in_display` to 1. `DisplayManagerService.updateMirrorBuiltInDisplaySettingLocked` then keeps `mMirrorBuiltInDisplay=false`, and `updateCanHostTasksIfNeededLocked` sets `canHostTasks = !mMirrorBuiltInDisplay = true`.

The `on post-fs-data` action runs before `zygote-start`, so the property is in memory before `system_server` loads the class; it also runs after `/data` is mounted, so the `persist.` write sticks.

| Alternative | Result |
|---|---|
| runtime `Settings.Secure` `mirror_built_in_display=0` | reverted to 1 by `DisplayManagerService.SettingsObserver.onChange`, which re-runs `forceEnableMirrorBuiltInDisplaySettingIfNeeded()` while desktop mode is unsupported |
| runtime `Settings.Global` write | never reaches the `Settings.Secure` reader |
| RRO on `config_isDesktopModeSupported` or `config_canInternalDisplayHostDesktops` | no overlayable declaration for these booleans in `android17-release` `core/res/res/values`; not attempted |
| `VirtualDisplay` | rejected in ADR-0016: no separate virtio-gpu scanout, so no second host window |

## Build

```text
Command: gradle --no-daemon testDebugUnitTest
Output: BUILD SUCCESSFUL in 24s

Command: gradle --no-daemon assembleDebug
Output: BUILD SUCCESSFUL in 14s

Command: apksigner sign --key <key-dir>/platform.pk8 --cert <key-dir>/platform.x509.pem \
             --out <build-dir>/serapis-agent-platform.apk \
             guest/agent/build/outputs/apk/debug/serapis-agent-debug.apk
Output: 2389189 bytes
        Signer #1 certificate SHA-256 digest: c8a2e9bccf597c2fb6dc66bee293fc13f2fc47ec77bc6b2b0d52c11f51192ab8

Command: build-agent-image.sh --vendor <vendor-dir> --apk <build-dir>/serapis-agent-platform.apk \
             --key <avb-test-key> --salt 9c6ea506890385c86e3210c4e24a55b03915f741a5b4f5cf113eca2917620ab6 \
             --rollback 1780617600 --out /tmp/out --work /tmp/work --keep-work \
             --build-id 16968706 \
             --kernel-version "Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761"
Output: == 1/6 expand super.img to raw
        expanded super.img -> super.raw (8589934592 bytes)
        == 2/6 locate the partitions the build needs
        system_a 955084800 attr=0x1 extents=1 first=(type=0, sector=573440, sectors=1865400)
        == 4/6 inject the agent and its device rule
        == 5/6 build a deterministic erofs image
        system_new.img is 732762112 bytes, partition holds 955084800
        == 6/6 add the AVB hashtree and re-sign vbmeta_system
        error: avbtool verify_image rejected the new vbmeta_system.img
```

`avbtool verify_image` in the script fails because the sibling images (`system.img`, `system_ext.img`, `product.img`) are not in the output directory, the same failure recorded on 2026-12-15. Re-running it with the siblings present verifies cleanly:

```text
Command: avbtool verify_image --image /tmp/out/vbmeta_system.img
Output: vbmeta: Successfully verified SHA256_RSA4096 vbmeta struct in /tmp/out/vbmeta_system.img
        product: Successfully verified sha256 hashtree of /tmp/out/product.img for image of 286564352 bytes
        system: Successfully verified sha256 hashtree of /tmp/out/system.img for image of 732762112 bytes
        system_ext: Successfully verified blake2b-256 hashtree of /tmp/out/system_ext.img for image of 261111808 bytes
        VERIFY_EXIT=0

Command: avbtool info_image --image /tmp/out/vbmeta_system.img
Output: Public key (sha1):        2597c218aae470a130f61162feaae70afd97f011
        Algorithm:                SHA256_RSA4096
        Rollback Index:           1780617600
        Partition Name:           system
        Image Size:               732762112 bytes
        Root Digest:              d95d5f7fe166f1cbab8f9f3299556b27c56e81a4c2daafd6a8ae10f844892f2b
        Salt:                     9c6ea506890385c86e3210c4e24a55b03915f741a5b4f5cf113eca2917620ab6
```

`write_manifest.py` was then run with the same arguments (`--salt`, `--rollback`, `--partition-size 955084800`, `--partition-offset 573440`, `--label system`, `--block-size 4096`, `--compression lz4hc,9`, `--apk`, `--file-contexts`, `--mtime 0`, `--uuid 00000000-0000-0000-0000-000000000000`, `--build-id 16968706`, `--kernel-version`) and wrote `artifacts.json` (SHA-256 `28db0f39eb01defed90248b3721c1363e3c6ea6c03f43e7194d23884a8853e60`).

## Disk assembly

```text
Command: python tools/m1/assemble_agent_disk.py --artifacts <build-dir>/artifacts \
             --vendor <build-dir>/cf-img --work <build-dir>/work --out <build-dir>/gpt-agent.raw
Output: verified system_new.img (955084800 bytes)
        verified vbmeta_system.img (65536 bytes)
        WARNING: using vendor super.raw; the manifest records no hash for it, so this image set cannot be tied to the Linux build
        WARNING: super.raw is not the recorded input, so it cannot be hash-checked; only the offset and artifact size cross-checks apply
        system_a: offset 293601280 (sector 573440), size 955084800
        wrote system_new.img into super.raw at 293601280
        overlay ready at <build-dir>/work/overlay
        overlay vbmeta_system.img replaced (65536 bytes)
        wrote <build-dir>/gpt-agent.raw (12884901888 bytes, 25165824 sectors), 19 partitions
        sha256 78660d3ee22b106d0d44142979b41a2b43f4ca2e38e3748b8202e320e89b226d
```

`--vendor` held `super.raw` (8,589,934,592 B, SHA-256 `8a2730b7f1ca34484071dd7ed95b30c84e59458219a4e0d2f4b8ea1f122d7c3b`) carved from the `super` GPT partition of the pristine M1 `gpt-agent.raw`, plus the boot, init_boot, vendor_boot and vbmeta images and `android-info.txt` from the same build `16968706`. The 1.8 GB `super.img` could not be moved to the Windows host over the slow link, so the manifest's `super.img` hash check was skipped; the LP offset matched the manifest's recorded sector 573440 before the write proceeded.

## Probe

```text
Command: tools/m3/window-bridge-probe.ps1 \
             -RepoDir <repo> -BinDir <crosvm-dir>/target/release \
             -DataDir <build-dir>/out/session-m3 -DiskSource <build-dir>/gpt-agent.raw \
             -KernelSource <session-dir> -OutDir <build-dir>/out \
             -DisplayId 2 -LaunchPackage com.android.settings \
             -PristineSha 78660d3ee22b106d0d44142979b41a2b43f4ca2e38e3748b8202e320e89b226d
GPU argument: displays=[[mode=windowed[720,1280]],[mode=windowed[540,960]]],backend=2d
```

| Metric | Before launch | After launch |
|---|---|---|
| window #0 client size | 900x1350 | 900x1350 |
| window #0 non-black / colours | 0.0136 / 436 | 0.0136 / 449 |
| window #1 client size | 670x1200 | 670x1200 |
| window #1 non-black / colours | 0 / 1 | 0.0106 / 4 |

The client areas are 1.25 times the guest sizes (`720x1080` and `536x960`) because the host display is at 125% scaling; the probe reports the `CROSVM_1` client rectangle.

| Metric | Value |
|---|---|
| boot ready | 43,229.1 ms |
| disk copy SHA-256 | `78660d3ee22b106d0d44142979b41a2b43f4ca2e38e3748b8202e320e89b226d` |
| `crosvm` private bytes, 3 samples | 145,887,232 / 145,887,232 / 146,059,264 |
| leftover tracked processes after stop | 0 |
| session directory after cleanup | removed |
| free GB before / after | 51.72 / 51.68 |

The `before` PNGs are the Android boot animation on window #0 and black on window #1; the `after` PNGs are the same boot animation on window #0 and a thin white bar on window #1. Neither shows the launcher or Settings.

## Guest logcat

The probe copies the guest `hvc2.log` to `<build-dir>/out/hvc2.log`; line numbers below refer to that file.

```text
4111: 12-17 18:52:25.746   908   979 I LogicalDisplay: Set canHostTasks for display 2: true
29715: 12-17 18:52:55.866  3530  3696 I WINDOWBRIDGE: mirror_setting key=mirror_built_in_display secure_value=-1
29719: 12-17 18:52:55.870  3530  3696 I WINDOWBRIDGE: display id=0 name=Built-in Screen flags=49283 state=2 size=720x1080
29720: 12-17 18:52:55.870  3530  3696 I WINDOWBRIDGE: display id=2 name=Built-in Screen flags=49283 state=2 size=536x960
29725: 12-17 18:52:55.873  3530  3696 I WINDOWBRIDGE: launch display=2 package=com.android.settings existing_task=none
29757: 12-17 18:52:55.906   908  2920 I ActivityTaskManager: START u0 {act=android.intent.action.MAIN cat=[android.intent.category.LAUNCHER] flg=0x10000000 xflg=0x4 pkg=com.android.settings cmp=com.android.settings/.Settings} with LAUNCH_MULTIPLE from uid 1000 (dev.serapis.agent) (BAL_ALLOW_ALLOWLISTED_UID) result code=0
29758: 12-17 18:52:55.907  3530  3696 I WINDOWBRIDGE: launched display=2 package=com.android.settings
32071: 12-17 18:52:58.134   908   976 I ActivityTaskManager: Displayed com.android.settings/.Settings for user 0: +2s254ms
```

| Check | Result |
|---|---|
| `Force enable mirroring` lines | 0 |
| `Set canHostTasks for display 2` lines | 1, value `true` |
| `mirror_built_in_display` value read by the agent | `-1` (unset, so treated as 0) |
| `Permission Denial` or `cannot host tasks` lines | 0 |
| `ActivityTaskManager: START` for Settings on display 2 | present, `result code=0` |
| `ActivityTaskManager: Displayed com.android.settings/.Settings` | present, `+2s254ms` |

The probe has no guest shell, so the literal `getprop persist.wm.debug.desktop_mode_enforce_device_restrictions` value was not captured; the absence of `Force enable mirroring` and the `canHostTasks=true` transition are the observed effects of the `on post-fs-data` `setprop`, because the policy's only other input is the aconfig desktop-windowing flag and the two device resources that stock defaults leave false.

## The failure: freeform desk root task crashes SystemUI

From unlock onward, before the launch, `com.android.systemui` dies and restarts repeatedly with the same exception. The first cycle starts at 18:52:46.166:

```text
17680: 12-17 18:52:46.166  2828  2948 V ShellDesktopMode: DesksController: createDesk displayId=0, userId=0 enforceDeskLimit=false
17681: 12-17 18:52:46.167  2828  2948 V ShellDesktopMode: RootTaskDesksOrganizer: createDesk in displayId=0 userId=0
17683: 12-17 18:52:46.168  2828  2948 V ShellDesktopMode: RootTaskDesksOrganizer: createDeskRoot in display: 0 for user: 0
17686: 12-17 18:52:46.176   908  2477 W ActivityTaskManager: java.lang.IllegalArgumentException: Can't create root task for unsupported windowingMode=5
17715: 12-17 18:52:46.223  2828  2948 E AndroidRuntime: java.lang.IllegalArgumentException: Can't create root task for unsupported windowingMode=5
17723: 12-17 18:52:46.223  2828  2948 E AndroidRuntime:     at com.android.wm.shell.desktopmode.multidesks.RootTaskDesksOrganizer.createDeskRoot(...)
```

`windowingMode=5` is `WINDOWING_MODE_FREEFORM`; `Task$Builder.validateRootTask` throws when `TaskDisplayArea.isWindowingModeSupported` rejects it (`android17-release`, `services/core/java/com/android/server/wm/Task.java` line 7237). The phone image does not report freeform window management, so the desk root task desktop mode tries to create on display 0 cannot exist.

| Crash metric | Value |
|---|---|
| `am_crash` lines for `com.android.systemui` | 42 (exception stack frames) |
| `com.android.systemui` process deaths | 6, between 18:52:46.262 and 18:52:59.589 |
| `has crashed too many times, killing!` | 5 |
| `RootTaskDesksOrganizer.createDeskRoot` failures | repeated for display 0 from 18:52:46.166 onward |

Because SystemUI is the desktop-mode shell host, the launcher and status bars never stabilise after unlock: the host captures show the boot animation on window #0 and a white bar on window #1 even though `ActivityTaskManager` recorded Settings as displayed.

## Failures and limits

1. The vertical slice is not met: `canHostTasks=true` and the launch succeeds, but the app is not visibly rendered in window #1 and window #0 is not on the Android home screen.
2. Enabling desktop mode eligibility on the internal display makes WMShell create a freeform desk on display 0, which crashes SystemUI in a loop; this also breaks display 0, so the property is a regression for display 0 without a freeform-capable configuration.
3. The property value itself was not read with `getprop` because the probe has no guest shell; the effect is inferred from the `canHostTasks` and `SecondaryDisplayPolicy` log lines.
4. `build-agent-image.sh` exited at its `avbtool verify_image` step because the sibling images are absent from `--out`; the vbmeta was verified separately with exit 0 and `write_manifest.py` was run separately.
5. The guest agent at `a03a03e` did not compile before this run (`WindowBridge.kt`: unresolved `getIntForUser` and `UserHandle.USER_ALL`); the public-SDK replacement is part of this change.
6. `crosvm.exe` was rebuilt with `rustc 1.100.0` because the tree's pinned `1.88.0` binary was not kept; the SHA-256 differs from the `905b4b57...` recorded on 2026-12-17 and the size matches at 7,949,824 B.
7. The host window client areas are 900x1350 and 670x1200 rather than 720x1080 and 536x960 because the host display is at 125% scaling; the guest still reports 720x1080 and 536x960.

## Cleanup

The temporary Codespace was deleted after the artifacts were copied; `gh codespace list` then held only the unrelated pre-existing `LearnAnythink` Codespace.

Each probe run ended with `session stop`, 0 tracked `crosvm` or `serapis-supervisor` processes, the throwaway `<session-dir>` removed, and the pristine `gpt-agent.raw` hash unchanged.

The `<crosvm-dir>` tree was reset to `80376d9` with a clean status and its `target/` removed after the probe.

## History

| Date | Change |
|---|---|
| 2026-12-18 | First entry. `on post-fs-data` sets `persist.wm.debug.desktop_mode_enforce_device_restrictions=0`; display 2 gets `canHostTasks=true` and Settings launches on display 2, but WMShell's freeform desk creation on display 0 crashes SystemUI in a loop and the windows do not show Settings or home; fast-fail at the next layer. |
| 2026-12-18 | The property block was reverted from `tools/m1/serapis-hvc.rc`; the property remains a rejected mechanism because of the display 0 crash loop. |
