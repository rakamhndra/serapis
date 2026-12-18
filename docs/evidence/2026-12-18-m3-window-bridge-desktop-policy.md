# M3 Task 1: a static desktop-mode RRO in `/system/overlay` is not scanned, so the mirror policy still wins

| Item | Value |
|---|---|
| date | 2026-12-18 |
| host (build) | GitHub Codespace, Ubuntu 24.04.5, `standardLinux32gb`, deleted after the run |
| host (assembly and run) | Windows 10 Pro 22H2 (build 19045), Intel Core i5-8350U, 7.8 GB, Intel UHD Graphics 620; WHPX |
| driver version | 31.0.101.2141 |
| crosvm | pin `80376d9fc557e3d6a43de84f43a93e49e535d5dd` with `0001` and `0002`, rebuilt locally with `rustc 1.100.0` |
| crosvm.exe | 7,949,824 B, SHA-256 `e2faa5673beb3bde95b0fa3950f8c2fbb23ba929f8616ee7a3e92daf62cae568` |
| guest image | build `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug`, Android 17 |
| JDK / Gradle / build-tools | 17.0.21.1 / 8.14.3 / 35.0.0 (build-tools 34.0.0 also installed for AGP 8.7.3) |
| `mkfs.erofs` | 1.9.4, built from source with `--with-selinux` |
| `avbtool` | 1.4.0 |
| overlay APK | `SerapisDesktopMode.apk`, 8,538 B, SHA-256 `a1b88207b87b5c06b9cbbef3dcbc726829ae9498e961cb7941c8c41af7dd82fa` |
| agent APK | 2,389,189 B, SHA-256 `51d6b77e40550a12647585c9f41150411346651f2736fd334980cabd0517499a` |
| `system_new.img` | 955,084,800 B, SHA-256 `d61d48d11e6ef2addeb601db9d7076f9e29a3dfe2c86b8f8126f28f27546a65f` |
| `vbmeta_system.img` | 65,536 B, SHA-256 `d227060184112f9081cdfedfb6d6f27ea64ee685b0abdcb2b6444dfb19cd1469` |
| `artifacts.json` | 2,878 B, SHA-256 `b8bdb561794591b14b9d6948303c8fd169380f1fc5fe6964218a655c3d771264` |
| `gpt-agent.raw` | 12,884,901,888 B, SHA-256 `46743a4633e6d9a6c82721604de577ca87c2ad0144bf71c2bed2fa4a1e05c305` |

Paths are placeholders: `<crosvm-dir>`, `<repo>`, `<temp-dir>`, `<session-dir>`, `<vendor-dir>`, `<build-dir>`.

## Verdict

The static RRO did not apply: `SecondaryDisplayPolicy` still logs `Force enable mirroring` at 01:33:04.302, `DisplayManagerService` sets `Update mirrorBuiltInDisplaySetting: true`, and `LogicalDisplay` flips to `Set canHostTasks for display 2: false` 11 seconds after the display-add `true`.

`serapis app launch com.android.settings --display 2` is refused with `ActivityTaskManager: Launch on display check: activity launch is not allowed on a display that cannot host tasks` and `Permission Denial ... launchDisplayId=2`, and the agent reports `cannot launch com.android.settings on display 2`.

The cause is the overlay location, not the overlay contents: `PackagePartitions.SYSTEM_PARTITIONS` (`core/java/android/content/pm/PackagePartitions.java` in `android17-release`) marks `PARTITION_SYSTEM` as `containsOverlay=false`; only the vendor, odm, oem, product and system_ext partitions are scanned for overlays. An APK injected under `/system/overlay` is therefore never seen by PackageManager or `OverlayManagerService`: the boot log shows `OverlayManager: splitting 18 IdmapParams` and no mention of `SerapisDesktopMode`.

The 2026-12-18 property attempt was reverted for the display 0 freeform crash loop, and this RRO attempt fast-fails because the repacked `system_a` partition cannot carry a scanned overlay. Task 1 remains blocked.

## What changed

| Layer | Change |
|---|---|
| `tools/m1/desktop-mode-overlay/` | new static RRO source: `AndroidManifest.xml` (`targetPackage="android"`, `isStatic="true"`, `priority="1"`, `hasCode="false"`) and `res/values/bools.xml` (`config_isDesktopModeSupported=true`) |
| `tools/m1/build-agent-image.sh` | new optional `--overlay-apk APK` installing it as `/system/overlay/SerapisDesktopMode/SerapisDesktopMode.apk` with pinned modes (`0755` directory, `0644` file) |
| `tools/m1/write_manifest.py` | records the overlay APK as `agent_payload.desktop_mode_overlay` when `--overlay-apk` is given |
| `guest/agent/.../WindowBridge.kt` | new `WINDOWBRIDGE` log line with the `getprop` value of `persist.wm.debug.desktop_mode_enforce_device_restrictions` |
| `tools/m1/test_desktop_mode_overlay.py`, `test_build_agent_image.py`, `test_write_manifest.py` | tests for the overlay source, injection modes and manifest entry |

The `tools/m1/serapis-hvc.rc` file stays at its stock content (no `setprop`).

## Build

```text
Command: aapt2 compile --dir tools/m1/desktop-mode-overlay/res -o /tmp/overlay/compiled.zip
Command: aapt2 link -o /tmp/overlay/unsigned.apk \
             -I <sdk>/platforms/android-35/android.jar \
             --manifest tools/m1/desktop-mode-overlay/AndroidManifest.xml \
             -R /tmp/overlay/compiled.zip --auto-add-overlay \
             --min-sdk-version 35 --target-sdk-version 35
Command: apksigner sign --key <key-dir>/platform.pk8 --cert <key-dir>/platform.x509.pem \
             --out /tmp/SerapisDesktopMode.apk /tmp/overlay/unsigned.apk
Output: resource 0x7f010000 bool/config_isDesktopModeSupported
          () true
        Signer #1 certificate SHA-256 digest: c8a2e9bccf597c2fb6dc66bee293fc13f2fc47ec77bc6b2b0d52c11f51192ab8

Command: gradle --no-daemon testDebugUnitTest; gradle --no-daemon assembleDebug
Output: BUILD SUCCESSFUL (unit tests), BUILD SUCCESSFUL

Command: build-agent-image.sh ... --apk /tmp/serapis-agent-platform.apk \
             --overlay-apk /tmp/SerapisDesktopMode.apk --keep-work --build-id 16968706 \
             --kernel-version "Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761"
Output: Processing system/overlay/SerapisDesktopMode ...
        Processing system/overlay/SerapisDesktopMode/SerapisDesktopMode.apk ...
        system_new.img is 732770304 bytes, partition holds 955084800
        error: avbtool verify_image rejected the new vbmeta_system.img
```

`avbtool verify_image` failed in the script only because the sibling images are not in `--out`, the same failure recorded on 2026-12-15. With `system.img`, `system_ext.img` and `product.img` staged in `--out`:

```text
Command: avbtool verify_image --image /tmp/out/vbmeta_system.img
Output: vbmeta: Successfully verified SHA256_RSA4096 vbmeta struct in /tmp/out/vbmeta_system.img
        product: Successfully verified sha256 hashtree of /tmp/out/product.img for image of 286564352 bytes
        system: Successfully verified sha256 hashtree of /tmp/out/system.img for image of 732770304 bytes
        system_ext: Successfully verified blake2b-256 hashtree of /tmp/out/system_ext.img for image of 261111808 bytes
        VERIFY_EXIT=0
```

`write_manifest.py` then ran with `--overlay-apk /tmp/SerapisDesktopMode.apk` and wrote `artifacts.json`.

## Disk assembly

```text
Command: python tools/m1/assemble_agent_disk.py --artifacts <build-dir>/artifacts \
             --vendor <vendor-dir> --work <build-dir>/work --out <build-dir>/gpt-agent.raw
Output: verified system_new.img (955084800 bytes)
        verified vbmeta_system.img (65536 bytes)
        WARNING: using vendor super.raw; the manifest records no hash for it, so this image set cannot be tied to the Linux build
        WARNING: super.raw is not the recorded input, so it cannot be hash-checked; only the offset and artifact size cross-checks apply
        system_a: offset 293601280 (sector 573440), size 955084800
        wrote system_new.img into super.raw at 293601280
        wrote <build-dir>/gpt-agent.raw (12884901888 bytes, 25165824 sectors), 19 partitions
        sha256 46743a4633e6d9a6c82721604de577ca87c2ad0144bf71c2bed2fa4a1e05c305
```

`--vendor` held the `super.raw` carved from the pristine M1 disk (SHA-256 `8a2730b7f1ca34484071dd7ed95b30c84e59458219a4e0d2f4b8ea1f122d7c3b`) plus the boot, init_boot, vendor_boot and vbmeta images from build `16968706`, reused from the 2026-12-18 run.

## Probe

```text
Command: tools/m3/window-bridge-probe.ps1 \
             -RepoDir <repo> -BinDir <crosvm-dir>/target/release \
             -DataDir <build-dir>/out/session-rro -DiskSource <build-dir>/gpt-agent.raw \
             -KernelSource <session-dir> -OutDir <build-dir>/out \
             -DisplayId 2 -LaunchPackage com.android.settings \
             -PristineSha 46743a4633e6d9a6c82721604de577ca87c2ad0144bf71c2bed2fa4a1e05c305
GPU argument: displays=[[mode=windowed[720,1280]],[mode=windowed[540,960]]],backend=2d
```

| Metric | Before launch | After launch |
|---|---|---|
| window #0 client size | 900x1350 | not captured (launch threw) |
| window #0 non-black / colours | 0.5112 / 2930 | not captured |
| window #1 client size | 670x1200 | not captured (launch threw) |
| window #1 non-black / colours | 0.5211 / 2710 | not captured |

Both `before` captures show the guest lock screen UI: independent, non-black frames with no SystemUI crash loop and no desktop-first switch.

| Metric | Value |
|---|---|
| boot ready | 51,236.7 ms |
| disk copy SHA-256 | `46743a4633e6d9a6c82721604de577ca87c2ad0144bf71c2bed2fa4a1e05c305` |
| `crosvm` private bytes, 3 samples | 146,087,936 / 146,100,224 / 146,100,224 |
| probe error | `cannot launch com.android.settings on display 2` |
| leftover tracked processes after stop | 0 |
| session directory after cleanup | removed |
| free GB before / after | 29.71 / 29.67 |

## Guest logcat

Line numbers refer to `<build-dir>/out/hvc2.log`.

```text
4144: 12-18 01:32:47.494   897   971 I LogicalDisplay: Set canHostTasks for display 2: true
9745: 12-18 01:33:04.302   897   897 D SecondaryDisplayPolicy: Force enable mirroring
9771: 12-18 01:33:04.305   897   971 I DisplayManagerService: Update mirrorBuiltInDisplaySetting: true, shouldSendDisplayChangeEvent: true
9772: 12-18 01:33:04.306   897   971 I LogicalDisplay: Set canHostTasks for display 2: false
25142: 12-18 01:33:23.205  3503  3638 I WINDOWBRIDGE: mirror_setting key=mirror_built_in_display secure_value=1
25143: 12-18 01:33:23.224  3503  3638 I WINDOWBRIDGE: prop key=persist.wm.debug.desktop_mode_enforce_device_restrictions exit=0 value=<unset>
25144: 12-18 01:33:23.226  3503  3638 I WINDOWBRIDGE: display id=0 name=Built-in Screen flags=49283 state=2 size=720x1080
25145: 12-18 01:33:23.226  3503  3638 I WINDOWBRIDGE: display id=2 name=Built-in Screen flags=49283 state=2 size=536x960
25146: 12-18 01:33:23.229  3503  3638 I WINDOWBRIDGE: launch display=2 package=com.android.settings existing_task=none
25148: 12-18 01:33:23.231   897  2877 W ActivityTaskManager: Launch on display check: activity launch is not allowed on a display that cannot host tasks
25149: 12-18 01:33:23.231   897  2877 W ActivityTaskManager: Permission Denial: starting Intent { act=android.intent.action.MAIN cat=[android.intent.category.LAUNCHER] flg=0x10000000 xflg=0x4 pkg=com.android.settings cmp=com.android.settings/.Settings } from ProcessRecord{f5e8e30 3503:dev.serapis.agent/1000} (pid=3503, uid=1000) with launchDisplayId=2
25151: 12-18 01:33:23.234  3503  3638 I WINDOWBRIDGE: launch_error display=2 SecurityException: Permission Denial: starting Intent { act=android.intent.action.MAIN cat=[android.intent.category.LAUNCHER] flg=0x10000000 xflg=0x4 pkg=com.android.settings cmp=com.android.settings/.Settings } from ProcessRecord{f5e8e30 3503:dev.serapis.agent/1000} (pid=3503, uid=1000) with launchDisplayId=2
25155: 12-18 01:33:23.262  3503  3638 I WINDOWBRIDGE: am_start_launch display=2 exit=255 output=Starting: Intent { cmp=com.android.settings/.Settings }
```

| Check | Result |
|---|---|
| `Set canHostTasks for display 2: true` | 1 line at display add, later flipped to `false` |
| `Force enable mirroring` | 1 line |
| `createDesk` / `createDeskRoot` / `Can't create root task` | 0 lines |
| `com.android.systemui` deaths / `am_crash` | 0 / 0 |
| `Changing display#0's windowing mode from fullscreen to freeform` | 0 lines |
| `OverlayManager: splitting ... IdmapParams` | 18, no `SerapisDesktopMode` line |
| `WINDOWBRIDGE` property line | `value=<unset>` |
| `ActivityTaskManager: START` / `Displayed` for Settings on display 2 | refused with `Permission Denial`, 0 lines |
| `WINDOWBRIDGE: am_start_launch` fallback | exit 255, `Permission Denial` |

## Why the overlay was not applied

`frameworks/base/core/java/android/content/pm/PackagePartitions.java` builds the scannable partitions in `SYSTEM_PARTITIONS` (android17-release):

```text
new SystemPartition(Environment.getRootDirectory(), PARTITION_SYSTEM, Partition.PARTITION_NAME_SYSTEM,
        true /* containsPrivApp */, false /* containsOverlay */),
new SystemPartition(Environment.getVendorDirectory(), PARTITION_VENDOR, ... true /* containsOverlay */),
new SystemPartition(Environment.getOdmDirectory(), PARTITION_ODM, ... true /* containsOverlay */),
new SystemPartition(Environment.getOemDirectory(), PARTITION_OEM, ... true /* containsOverlay */),
new SystemPartition(Environment.getProductDirectory(), PARTITION_PRODUCT, ... true /* containsOverlay */),
new SystemPartition(Environment.getSystemExtDirectory(), PARTITION_SYSTEM_EXT, ... true /* containsOverlay */),
```

The repack tooling only replaces `system_a`, so the overlay can only land in `/system/overlay`, which has `containsOverlay=false` and is never scanned. The `IdmapParams` count stays at 18 (the stock overlays in `/product/overlay` and `/vendor/overlay`).

Because `config_isDesktopModeSupported` stays false, `DesktopModeHelper.isDeviceEligibleForDesktopMode` is false, `canEnterDesktopMode` is false, and `SecondaryDisplayPolicy` forces `mirror_built_in_display=1`, which drives `DisplayManagerService.updateCanHostTasksIfNeededLocked` to `canHostTasks=false`.

Reaching a scanned overlay folder would require repacking `product_a` or `system_ext_a` in addition to `system_a`, with matching AVB descriptors and super assembly, which is outside the narrow change attempted here.

## Failures and limits

1. Fast-fail: `Force enable mirroring` fired and `canHostTasks` ended `false`, so the launch is refused and the vertical slice is not met.
2. The overlay APK compiled, was signed with the platform key, and is present in `system_new.img`, but `/system/overlay` is not scanned on Android 17 (`PackagePartitions.SYSTEM_PARTITIONS`), so the RRO has no effect.
3. `build-agent-image.sh` exited at its `avbtool verify_image` step because the sibling images are absent from `--out`; the vbmeta verified separately with exit 0 and `write_manifest.py` ran separately.
4. The vendor `super.raw` was carved from the pristine M1 disk, not the CI `super.img`, so `assemble_agent_disk.py` skipped the input hash check and matched the LP offset (`573440`) instead.
5. The `getprop` diagnostic is useful and logged `value=<unset>`; it ran only because `WindowBridge.launch` reached the mirror and display logging before the refused launch.

## Cleanup

The temporary Codespace was deleted after the artifacts were copied; `gh codespace list` held only the unrelated pre-existing `LearnAnythink` Codespace.

The probe ended with `session stop`, 0 tracked `crosvm` or `serapis-supervisor` processes, the throwaway `<session-dir>` removed, and the pristine `gpt-agent.raw` hash unchanged.

The `<crosvm-dir>` tree was reset to `80376d9` with a clean status and its `target/` removed after the probe.

## History

| Date | Change |
|---|---|
| 2026-12-18 | First entry. Static RRO source and `--overlay-apk` injection added; overlay embedded in `system_new.img`; probe shows `Force enable mirroring` and `canHostTasks=false` because `/system/overlay` is not scanned (`PackagePartitions` `containsOverlay=false`); fast-fail recorded, Task 1 stays blocked. |
