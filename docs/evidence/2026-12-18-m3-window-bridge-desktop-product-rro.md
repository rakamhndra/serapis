# M3 Task 1: the product_a desktop-mode RRO lifts the mirror policy and its launch is displayed, but the guest keyguard covers both windows

| Item | Value |
|---|---|
| date | 2026-12-18 |
| host (build) | GitHub Codespace, Ubuntu 24.04.5, `standardLinux32gb`, deleted after the run |
| host (assembly and run) | Windows 10 Pro 22H2 (build 19045), Intel Core i5-8350U, 7.8 GB, Intel UHD Graphics 620; WHPX |
| driver version | 31.0.101.2141 |
| crosvm | pin `80376d9fc557e3d6a43de84f43a93e49e535d5dd` with `0001` and `0002`, rebuilt locally with `rustc 1.100.0` |
| crosvm.exe | 7,949,824 B, SHA-256 `57e46fb45921043d0b734dd90c24875768deb9843e71a78845837bb50b4211a2` |
| guest image | build `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug`, Android 17 |
| JDK / Gradle / build-tools | 17.0.21.1 / 8.14.3 / 35.0.0 (build-tools 34.0.0 also installed for AGP 8.7.3) |
| `mkfs.erofs` | 1.9.4, built from source with `--with-selinux` |
| `avbtool` | 1.4.0 |
| overlay APK | `SerapisDesktopMode.apk`, 8,538 B, SHA-256 `a1b88207b87b5c06b9cbbef3dcbc726829ae9498e961cb7941c8c41af7dd82fa` |
| agent APK | 2,389,189 B, SHA-256 `38f5e3288fea96b5f3b3cbbf45c5b1378bd43c13ee1905613f4a3deb0019f0d4` |
| `system_new.img` | 955,084,800 B, SHA-256 `64822cf13b3f348763124aad9ae55f5cdd27eaf6c268dc311a7cb1cffd128c0c` |
| `product_new.img` | 292,118,528 B, SHA-256 `6985bf73ecb6c8eee84747357f75cecde01af3323deccbccee8c1dd24d3f3fad` |
| `vbmeta_system.img` | 65,536 B, SHA-256 `967214a7b295c7c29fc0b530df558ee37df87886062c8804271025223a6f4e1b` |
| `artifacts.json` | 3,106 B, SHA-256 `2cbe4dbed734afa25bffd3fd9bbbde3767698a0e535cd0346569d9736baecdb2` |
| `gpt-agent.raw` | 12,884,901,888 B, SHA-256 `3c5261debd625c41eff51a5e4098839fa081f9ef685d6275d0e58cb69b05db16` |
| input `super.img` | 1,806,374,236 B, SHA-256 `f3089d952ac60defec0e51b06fce122b885d143b7f4cc5adc14bcd256cd75280` |

Paths are placeholders: `<crosvm-dir>`, `<repo>`, `<temp-dir>`, `<session-dir>`, `<vendor-dir>`, `<build-dir>`.

## Verdict

The overlay is now scanned from the repacked `product_a` partition and the policy objectives all pass: `LogicalDisplay` logs `Set canHostTasks for display 2: true` once with no later `false`, `SecondaryDisplayPolicy` never logs `Force enable mirroring`, `ShellDesktopMode` skips desk creation for both displays as `desktop ineligible`, there are 0 `createDesk`/`createDeskRoot`/`Can't create root task` lines, 0 `com.android.systemui` deaths or `am_crash` lines, and display 0 never switches to freeform.

`serapis app launch com.android.settings --display 2` reports `{"package":"com.android.settings","status":"launched"}`, and `ActivityTaskManager` logs `START` and `Displayed com.android.settings/.Settings for user 0: +1s363ms`.

The visual acceptance still fails: `SystemUI` started a boot keyguard transition `OFF -> LOCKSCREEN` at 04:29:52.821, two seconds after the keyguard-hide callback, and finished it at 04:29:54.485. The Settings activity is paused 30 ms after resume (04:30:02.677) and stopped at 04:30:03.699, and both host captures after launch show the lock screen (clock 04:30), not Settings or the launcher home.

This is a fast-fail on the probe's visual criterion: the overlay and policy work, the guest keyguard occluded the launch.

## What changed

| Layer | Change |
|---|---|
| `tools/m1/desktop-mode-overlay/` | static RRO source unchanged except the comment now names `/product/overlay`; same `bool/config_isDesktopModeSupported=true` |
| `tools/m1/build-agent-image.sh` | extracts `product_a`, copies its tree, installs the overlay at `/product/overlay/SerapisDesktopMode/SerapisDesktopMode.apk` with pinned modes, repacks `product_new.img` with `product_file_contexts` (no `-L`), adds its hashtree footer, includes its descriptor in `vbmeta_system.img`, stages a verify dir for `avbtool verify_image`, and passes product geometry to the manifest |
| `tools/m1/write_manifest.py` | records `product_new.img` under `artifacts` and product geometry under `determinism.product` (`size_bytes`, `offset_sector`) when `--product-image` is given |
| `tools/m1/assemble_agent_disk.py` | `partition_extent` helper, verifies the optional `product_new.img`, checks its recorded offset and writes it into the `product_a` extent of `super.raw` |
| `tools/m1/README.md` | documents `--overlay-apk`, the `product_a` repack and why `/system/overlay` cannot carry an overlay |

## Build

```text
Command: aapt2 compile --dir tools/m1/desktop-mode-overlay/res -o /tmp/overlay/compiled.zip
Command: aapt2 link -o /tmp/overlay/unsigned.apk -I <sdk>/platforms/android-35/android.jar \
             --manifest tools/m1/desktop-mode-overlay/AndroidManifest.xml \
             -R /tmp/overlay/compiled.zip --auto-add-overlay --min-sdk-version 35 --target-sdk-version 35
Command: apksigner sign --key <key-dir>/platform.pk8 --cert <key-dir>/platform.x509.pem \
             --out /tmp/SerapisDesktopMode.apk /tmp/overlay/unsigned.apk
Output: SerapisDesktopMode.apk 8,538 B, SHA-256 a1b88207b87b5c06b9cbbef3dcbc726829ae9498e961cb7941c8c41af7dd82fa

Command: gradle --no-daemon testDebugUnitTest; gradle --no-daemon assembleDebug
Output: BUILD SUCCESSFUL (unit tests), BUILD SUCCESSFUL

Command: build-agent-image.sh ... --apk /tmp/serapis-agent-platform.apk \
             --overlay-apk /tmp/SerapisDesktopMode.apk --keep-work --build-id 16968706 \
             --kernel-version "Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761"
Output: Processing overlay/SerapisDesktopMode ...
        Processing overlay/SerapisDesktopMode/SerapisDesktopMode.apk ...
        system_new.img is 732762112 bytes, partition holds 955084800
        product_new.img is 286564352 bytes, partition holds 292118528
        vbmeta_system.img verifies (rollback 1780617600)
        BUILD_SCRIPT_EXIT=0
```

The `product_new.img` erofs file is 286,564,352 bytes and is padded by the AVB footer to the 292,118,528-byte partition; its content hash differs from stock (`Root Digest 241d88fe730dc38e742bcfa2243970d758d3747565169a2dd0f928121fef3773` versus `b3929443...`), while the `system` (`b2edaf1f...`) and `system_ext` (`0620b54b...`) descriptors validate against the rebuilt images.

`avbtool verify_image` passed inside the script via the staged `$WORK/verify` directory; `avbtool info_image` reports `Public key (sha1) 2597c218...`, `Rollback Index 1780617600`, and hashtree descriptors for `product`, `system` and `system_ext`.

## Disk assembly

```text
Command: python tools/m1/assemble_agent_disk.py --artifacts <build-dir>/artifacts \
             --vendor <vendor-dir> --work <build-dir>/work --out <build-dir>/gpt-agent.raw
Output: verified system_new.img (955084800 bytes)
        verified vbmeta_system.img (65536 bytes)
        verified product_new.img (292118528 bytes)
        WARNING: using vendor super.raw; the manifest records no hash for it, so this image set cannot be tied to the Linux build
        WARNING: super.raw is not the recorded input, so it cannot be hash-checked; only the offset and artifact size cross-checks apply
        system_a: offset 293601280 (sector 573440), size 955084800
        wrote system_new.img into super.raw at 293601280
        product_a: offset 1048576 (sector 2048), size 292118528
        wrote product_new.img into super.raw at 1048576
        wrote <build-dir>/gpt-agent.raw (12884901888 bytes, 25165824 sectors), 19 partitions
        sha256 3c5261debd625c41eff51a5e4098839fa081f9ef685d6275d0e58cb69b05db16
```

## Probe

```text
Command: tools/m3/window-bridge-probe.ps1 \
             -RepoDir <repo> -BinDir <crosvm-dir>/target/release \
             -DataDir <build-dir>/out/session-product -DiskSource <build-dir>/gpt-agent.raw \
             -KernelSource <session-dir> -OutDir <build-dir>/out \
             -DisplayId 2 -LaunchPackage com.android.settings \
             -PristineSha 3c5261debd625c41eff51a5e4098839fa081f9ef685d6275d0e58cb69b05db16
GPU argument: displays=[[mode=windowed[720,1280]],[mode=windowed[540,960]]],backend=2d
```

| Metric | Before launch | After launch |
|---|---|---|
| window #0 client size | 900x1350 | 900x1350 |
| window #0 non-black / colours | 0.5112 / 2776 | 0.5112 / 3149 |
| window #1 client size | 670x1200 | 670x1200 |
| window #1 non-black / colours | 0.5743 / 3086 | 0.5743 / 3094 |

Both `before` and `after` captures show the guest lock screen (clock 04:30) on both windows; the after captures are not Settings and not the launcher home.

| Metric | Value |
|---|---|
| boot ready | 51,368.5 ms |
| disk copy SHA-256 | `3c5261debd625c41eff51a5e4098839fa081f9ef685d6275d0e58cb69b05db16` |
| probe `launch` | `{"package":"com.android.settings","status":"launched"}` |
| `crosvm` private bytes, 3 samples | 145,301,504 / 145,379,328 / 145,379,328 |
| probe error | none |
| leftover tracked processes after stop | 0 |
| session directory after cleanup | removed |
| free GB before / after | 32.64 / 32.47 |

## Guest logcat

Line numbers refer to `<build-dir>/out/hvc2.log`.

```text
4434:  12-18 04:29:26.215   899   966 I LogicalDisplay: Set canHostTasks for display 2: true
5222:  12-18 04:29:33.397   899   899 I PackageManager: /product/overlay/SerapisDesktopMode changed; collecting certs
5777:  12-18 04:29:34.877   899   899 D OverlayManager: splitting 18 IdmapParams using max size of 65536
14542: 12-18 04:29:46.955  2811  2932 V ShellDesktopMode: DesktopDisplayModeController: canDesktopFirstModeBeEnabledOnDefaultDisplay: isDefaultDisplayDesktopEligible=false
17711: 12-18 04:29:50.780  2811  2932 V ShellDesktopMode: DesktopDisplayEventHandler: shouldCreateOrWarmUpDesk skipping displayId=0 reason: desktop ineligible
17712: 12-18 04:29:50.780  2811  2932 V ShellDesktopMode: DesktopDisplayEventHandler: shouldCreateOrWarmUpDesk skipping displayId=2 reason: desktop ineligible
26081: 12-18 04:30:02.311  3477  3596 I WINDOWBRIDGE: mirror_setting key=mirror_built_in_display secure_value=-1
26086: 12-18 04:30:02.327  3477  3596 I WINDOWBRIDGE: prop key=persist.wm.debug.desktop_mode_enforce_device_restrictions exit=0 value=<unset>
26087: 12-18 04:30:02.331  3477  3596 I WINDOWBRIDGE: display id=0 name=Built-in Screen flags=49283 state=2 size=720x1080
26088: 12-18 04:30:02.331  3477  3596 I WINDOWBRIDGE: display id=2 name=Built-in Screen flags=49283 state=2 size=536x960
26108: 12-18 04:30:02.368   899   955 I ActivityTaskManager: START u0 {act=android.intent.action.MAIN cat=[android.intent.category.LAUNCHER] flg=0x10000000 xflg=0x4 pkg=com.android.settings cmp=com.android.settings/.Settings} with LAUNCH_MULTIPLE from uid 1000 (dev.serapis.agent) result code=0
26382: 12-18 04:30:03.698   899   963 I ActivityTaskManager: Displayed com.android.settings/.Settings for user 0: +1s363ms
```

| Check | Result |
|---|---|
| `Set canHostTasks for display 2: true` | 1 line; 0 `false` lines |
| `Force enable mirroring` / `Update mirrorBuiltInDisplaySetting` | 0 / 0 lines |
| overlay scan proof | `PackageManager: /product/overlay/SerapisDesktopMode changed; collecting certs`; `splitting 18 IdmapParams` count unchanged from the system-overlay run |
| `createDesk` / `createDeskRoot` / `Can't create root task` | 0 / 0 / 0 lines |
| `com.android.systemui` deaths / `am_crash` | 0 / 0 lines |
| `Changing display#0's windowing mode from fullscreen to freeform` / `desktop-first` | 0 / 0 lines |
| `Permission Denial` / launch refusal lines | 0 |
| `WINDOWBRIDGE` property line | `value=<unset>` |
| `ActivityTaskManager: START` for Settings on display 2 | present, `result code=0` |
| `ActivityTaskManager: Displayed com.android.settings/.Settings` | present, `+1s363ms`, `Fully drawn` |

The 18 `IdmapParams` count did not rise because static overlays are not counted as separate idmap params in that log line; the policy change itself proves the resource overlay applied: `canHostTasks` stays true, `Force enable mirroring` is absent, and `DesktopDisplayModeController` reports `isDefaultDisplayDesktopEligible=false`.

## The fast-fail: the guest keyguard re-shows and hides the launch

`SystemUI` started a boot keyguard transition after the keyguard-hide callback:

```text
17713: 12-18 04:29:50.781  2811  2811 D KeyguardWakeDirectlyToGoneInteractor: can not ignore auth and return to gone - because of waking
19934: 12-18 04:29:52.159  2811  2811 D KeyguardViewMediator: onSimStateChanged(subId=-1, slotId=0,state=UNKNOWN), keyguardShowing: true
20480: 12-18 04:29:52.821  2811  2811 I KeyguardTransitionRepository: STARTED transition: TransitionStep(from=OFF, to=LOCKSCREEN, value=0.0, transitionState=STARTED, ownerName=KeyguardTransitionRepository(boot))
21885: 12-18 04:29:54.485  2811  2811 I KeyguardTransitionRepository: FINISHED transition: TransitionStep(from=OFF, to=LOCKSCREEN, value=1.0, transitionState=FINISHED, ownerName=KeyguardTransitionRepository(boot))
26258: 12-18 04:30:02.647  3057  3057 I wm_on_resume_called: [128251214,com.android.settings.Settings,RESUME_ACTIVITY,1]
26273: 12-18 04:30:02.677  3057  3057 I wm_on_paused_called: [128251214,com.android.settings.Settings,performPause,3]
26383: 12-18 04:30:03.699  3057  3057 I wm_on_stop_called: [128251214,com.android.settings.Settings,STOP_ACTIVITY_ITEM,2]
```

Settings is resumed and paused 30 ms apart because the keyguard owns focus, and the text after `Displayed` is followed by `wm_on_stop_called` in the same millisecond. The `before` and `after` captures both show the lock screen; the launcher `QuickstepLauncher` likewise resumes at 04:29:59.268 and pauses at 04:29:59.280. The probe's visual criteria (window #1 shows Settings and window #0 shows Launcher home) are therefore not met, and the run stops here as a fast-fail.

## Failures and limits

1. Fast-fail on the visual criteria: the guest keyguard covered both displays during and after the capture window, so Settings is displayed per `ActivityTaskManager` but not visible in the host window and window #0 is not on launcher home.
2. Observable SELinux context: `/product/overlay/SerapisDesktopMode/SerapisDesktopMode.apk` logs `tcontext=u:object_r:unlabeled:s0` under the permissive boot, like the stock `/product/app/DeskClock/DeskClock.apk`; access is allowed because `androidboot.selinux=permissive`.
3. The vendor `super.raw` was carved from the pristine M1 disk, not the CI `super.img`, so `assemble_agent_disk.py` skipped the input hash check and matched the LP offsets (`573440` and `2048`) instead.
4. `artifacts.json` records `avbtool` as `null` because the tool rejects `--version`; the build used `avbtool 1.4.0`.
5. The crosvm binary hash changed from the previous rebuild (`57e46fb4...` versus `e2faa567...`), with the same size and toolchain, which is consistent with a non-deterministic PE build.

## Cleanup

The temporary Codespace was deleted after the artifacts were copied; `gh codespace list` held only the unrelated pre-existing `LearnAnythink` Codespace.

The probe ended with `session stop`, 0 tracked `crosvm` or `serapis-supervisor` processes, the throwaway `<session-dir>` removed, and the pristine `gpt-agent.raw` hash unchanged.

The `<crosvm-dir>` tree was reset to `80376d9` with a clean status and its `target/` removed after the probe.

## History

| Date | Change |
|---|---|
| 2026-12-18 | First entry. `product_a` repacked with the static RRO at `/product/overlay/SerapisDesktopMode/SerapisDesktopMode.apk`; `Force enable mirroring` absent, `canHostTasks=true` stable, 0 SystemUI crashes, `createDesk` skipped as desktop ineligible, Settings launched and displayed; visual acceptance fast-fails because the guest keyguard re-showed and occluded both windows; Task 1 stays blocked. |
