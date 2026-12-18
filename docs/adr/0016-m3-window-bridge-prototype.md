# 0016 - M3 WindowBridge prototype: display targeting

- **Date:** 2026-12-17
- **Status:** Accepted
- **Decides:** the guest display-targeting contract and the Task 1 prototype scope for M3

## Context

[ADR-0007](0007-window-ownership.md) is Accepted for Windows/WHPX: Path A, reparenting a crosvm-owned window, with the 2D WndProc-side GDI presenter.

[M3 Task 1](../plans/2026-12-01-m3-per-app-windows.md) must show one app in a separate native host window and answer the three prototype questions in §5 of that plan.

The display side of the pinned crosvm already maps one virtio-gpu scanout to one surface and one HWND, and the `0001` presenter patch keeps its frame slot per surface; the only Windows blocker is the single-display guard at `src/crosvm/cmdline.rs` at pin `80376d9`.

The guest agent is already a platform-signed system app (`sharedUserId="android.uid.system"`) with `MANAGE_ACTIVITY_TASKS` and `READ_FRAME_BUFFER`, and it already launches activities in-process and runs `am` commands.

`docs/reference/control-api.md` and `docs/reference/cli.md` are public interfaces, so adding a parameter and its command counterpart needs this ADR.

## Decision

1. **Scanout N is host window N.** The guest treats each virtio-gpu scanout as a display, and scanout 0 stays the Android default display.
2. **`launchApp` gains an optional `display_id`.** The parameter defaults to 0, so an absent `display_id` leaves the request identical to the legacy shape.
3. **`serapis app launch <pkg> --display <id>`** is the CLI counterpart; the flag is omitted for the default display.
4. **The WindowBridge prototype lives inside `guest/agent` as `WindowBridge.kt`.** The class stays separable so Task 2 can extract it into `guest/window-bridge` when `WindowCommand` lands. [ADR-0017](0017-m3-host-task-windows.md) keeps it inside `guest/agent` for Task 2 and defers extraction with `WindowCommand`.
5. **The prototype logs its display and surface experiments** under the logcat tag `WINDOWBRIDGE`; the hand-over and mirror probes are diagnostic only and change no app-visible state.
6. **A multi-display session for the prototype is started through the existing external-supervisor pattern.** The supervisor's `--gpu-argument` carries the two-display value and the documented `--control` path is used, so no `session start` option and no `LaunchSpec` change are made.

## Rejected alternatives

**A VirtualDisplay in the guest.** SurfaceFlinger composites a virtual display and does not back it with a separate virtio-gpu scanout, so it cannot produce a distinct host window.

**A separate `guest/window-bridge` app now.** It would need the same platform signing and system-image entry as the agent plus an IPC path, because `hvc3` belongs to the agent.

**A `session start` option or profile field for display count now.** That is a public interface change that belongs with Task 2's window configuration, not with this prototype.

**Repeating the deprecated `--gpu-display` flag.** crosvm deprecates it in favour of `--gpu displays=[...]`, which `LaunchSpec.gpu_argument` already passes through unchanged.

## Prototype result (2026-12-17)

The host side works: two display parameters produce two visible `CROSVM_1` windows (720x1080 and 536x960), and the guest `DisplayManager` sees two displays.

The vertical slice does not complete on this phone image ([evidence](../evidence/2026-12-17-m3-window-bridge.md)).

`ActivityTaskManager` refuses `launchDisplayId=2` because `LogicalDisplay.canHostTasks` is false for the second display.

`SecondaryDisplayPolicy` forces the `Settings.Secure` setting `mirror_built_in_display` to 1 when `DesktopModeHelper.isDesktopModeSupportedOnInternalDisplay` is false, so the second built-in display mirrors display 0 and cannot host tasks.

Task 1 therefore stops at the fast-fail condition with the layer recorded; the `display_id?` contract remains valid but needs a guest configuration that supports desktop mode on the internal display before one app can occupy the second window.

## Guest desktop-mode attempt (2026-12-18)

A second attempt set `persist.wm.debug.desktop_mode_enforce_device_restrictions` to `0` in `tools/m1/serapis-hvc.rc` (`on post-fs-data`, before zygote) ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-mode.md)).

`DesktopModeHelper.ENFORCE_DEVICE_RESTRICTIONS` is a `static final` read from that property when the class loads in `system_server`, so the value has to precede zygote.

With the restrictions off, `isDesktopModeSupportedOnInternalDisplay` and `isDeviceEligibleForDesktopMode` return true, `SecondaryDisplayPolicy` stops forcing the mirror setting, and `LogicalDisplay` logs `Set canHostTasks for display 2: true`.

`serapis app launch com.android.settings --display 2` is then accepted by `ActivityTaskManager` and records `Displayed com.android.settings/.Settings`.

The vertical slice still does not complete: on unlock, WMShell's `DesksController.createDesk` asks `TaskOrganizer` for a freeform desk root task (`windowingMode=5`) on display 0, `Task$Builder.validateRootTask` rejects it with `Can't create root task for unsupported windowingMode=5`, and `com.android.systemui` crash-loops, so the windows show the boot animation and a white bar instead of home and Settings.

The image is Android 17 (`CP2A.260605.016`, `com.android.build.system_ext.os_version = 17`), not AOSP 15 as the 2026-12-17 text above says.

Rejected alternatives:

- A runtime `Settings.Secure` write of `mirror_built_in_display=0` is reverted by `DisplayManagerService.SettingsObserver`, which re-runs `SecondaryDisplayPolicy.forceEnableMirrorBuiltInDisplaySettingIfNeeded()` while desktop mode is unsupported.
- A `Settings.Global` write never reaches the `Settings.Secure` reader.
- An RRO for `config_isDesktopModeSupported` cannot be carried by the repacked `system_a` partition: `PackagePartitions.SYSTEM_PARTITIONS` marks the system partition `containsOverlay=false`, so `/system/overlay` is never scanned; a scanned overlay folder would need repacking product or system_ext as well.
- `VirtualDisplay` remains rejected because it has no separate scanout and therefore no host window.

Task 1 stays blocked: lifting the guest mirror policy is necessary but not sufficient until the image can host the freeform desk that desktop mode creates, or the desktop-mode shell path is kept off the internal display.

The rc change was reverted after this result, so the property stays a rejected mechanism.

## Static desktop-mode RRO attempt (2026-12-18)

A third attempt kept the device restrictions at their default and injected a static RRO APK that sets framework bool `config_isDesktopModeSupported=true` at `/system/overlay/SerapisDesktopMode/SerapisDesktopMode.apk` ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-policy.md)).

The overlay compiled, was signed with the platform key, and is present in `system_new.img`, but the guest never scanned it: `OverlayManager` reported the stock 18 `IdmapParams` and no `SerapisDesktopMode` entry.

`PackagePartitions.SYSTEM_PARTITIONS` in `android17-release` constructs `PARTITION_SYSTEM` with `containsOverlay=false`, while vendor, odm, oem, product and system_ext are true, so an APK in `/system/overlay` is invisible to PackageManager and `OverlayManagerService`.

Consequently `config_isDesktopModeSupported` stayed false, `DesktopModeHelper.canEnterDesktopMode` stayed false, `SecondaryDisplayPolicy` logged `Force enable mirroring`, `DisplayManagerService` set `Update mirrorBuiltInDisplaySetting: true`, `LogicalDisplay` set `canHostTasks=false` for display 2, and the display-targeted Settings launch was refused with `Permission Denial`.

The display 0 blast-radius check passed in this run: both host windows showed non-black lock screen frames (0.5112 and 0.5211), no `com.android.systemui` crash occurred, and no display switched to freeform.

The RRO mechanism is rejected for the system partition because it cannot carry a scanned overlay; the next attempt moves the overlay to the repacked `product_a` partition.

Task 1 stays blocked.

## Static desktop-mode RRO on product_a (2026-12-18)

A fourth attempt kept the device restrictions at their default and repacked `product_a` with the same static RRO at `/product/overlay/SerapisDesktopMode/SerapisDesktopMode.apk`, re-signing its hashtree descriptor in `vbmeta_system.img` and writing `product_new.img` into the `product_a` extent of `super.raw` ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-product-rro.md)).

`PackageManager` scanned `/product/overlay/SerapisDesktopMode`, `LogicalDisplay` kept `Set canHostTasks for display 2: true` with no later `false`, `SecondaryDisplayPolicy` never logged `Force enable mirroring`, and `ActivityTaskManager` started and displayed `com.android.settings/.Settings` on display 2 with no `Permission Denial`.

The display 0 blast-radius check passed: `DesktopDisplayModeController` reported `isDefaultDisplayDesktopEligible=false`, `DesktopDisplayEventHandler` skipped desk creation for displays 0 and 2 as `desktop ineligible`, there were 0 `createDesk`/`createDeskRoot`/`Can't create root task` lines, 0 `com.android.systemui` deaths or `am_crash` lines, and display 0 never switched to freeform.

The runtime mount alternative was rejected because `/product/overlay` is read-only and has no free target path, and an overlayfs upper on tmpfs before `OverlayManagerService` scan would rely on unverified kernel and init behaviour.

The vertical slice still does not complete: `SystemUI` started a boot keyguard transition `OFF -> LOCKSCREEN` after the keyguard-hide callback, so Settings was paused 30 ms after resume and both host captures show the lock screen instead of Settings and launcher home.

Task 1 stays blocked.

## Host-side swipe unlock on product_a (2026-12-18)

A fifth run kept the same image and APK artifacts and changed only the host: the probe posts a left-button drag on window #0 (crosvm forwards it as touch events) and the hypervisor's `display_input` argv adds `--input multi-touch[path=display]`, because the Windows crosvm backend creates a touchscreen only for a multi-touch `virtio_input` entry ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-product-rro-unlocked.md)).

The guest adds `Crosvm Virtio Multitouch Touchscreen 0` (`sources=TOUCHSCREEN`, 720x1080, `mode DIRECT`, display id 0), the swipe drives `KeyguardTransitionRepository` `LOCKSCREEN -> GONE` with `keyguardShowing=false`, and `ActivityTaskManager` displays `com.android.settings/.Settings` without a later pause or stop.

Both host captures pass: window #1 (guest display 2, 536x960) shows the Settings main page and window #0 (guest display 0, 720x1080) shows the Android launcher home. `canHostTasks` stays true, `Force enable mirroring` is absent, `createDesk` is skipped as desktop ineligible, display 0 never switches to freeform, and `com.android.systemui` has 0 deaths.

One `am_crash` line for `com.android.bluetooth` (native crash) appears in this run and in the earlier pre-touch run, so it is guest-image noise rather than a SystemUI or desktop-mode failure. The multi-touch device is bound to display 0, so pointer input on display 2 is not established by this run.

The Task 1 vertical slice (one app in a separate window) is met.

## Consequences

- `docs/reference/control-api.md` records `display_id?` on `launchApp`, and `docs/reference/cli.md` records `--display <id>` on `app launch`.
- `serapis-cli::launch_request` carries `display_id` only when asked, so existing agents and tests keep the old parameter shape.
- `WindowCommand` in `serapis-agent-protocol::window`, the `TaskRegistry`, dynamic eframe windows and the product-level multi-display configuration are deferred to Task 2; [ADR-0017](0017-m3-host-task-windows.md) records the Task 2 decisions and defers `WindowCommand` to the tasks that own resize, focus and close.
- The crosvm multi-display change is archived out of tree as `tools/crosvm/0002-windows-multi-display.patch` in addition to `0001`, and goes upstream under design decision L8 (`b/332910955`).
- `getScreenshot` stays on the default display; the scanout-1 content is checked from the host window capture.
- Task 1 completion evidence (one app in a separate window) was not met on the stock phone image; the product_a RRO plus the host-side swipe unlock closed it on 2026-12-18, with Task 2 no longer blocked on the guest desktop-mode restriction.
- Task 1 remains blocked after 2026-12-18: `canHostTasks=true` and the display-targeted launch pass, but the freeform desk crash loop keeps the app out of window #1 ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-mode.md)).
- Task 1 remains blocked after the static RRO attempt: `/system/overlay` is not a scanned overlay folder on Android 17, so `Force enable mirroring` still wins ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-policy.md)).
- Task 1 remains blocked after the product_a RRO placement: the overlay, `canHostTasks=true`, the launch and the display 0 check pass, but the guest keyguard re-showed and occluded both windows ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-product-rro.md)).
- Task 1 passes after the host-side swipe unlock: `--input multi-touch[path=display]` gives the guest a touchscreen, the swipe moves the keyguard `LOCKSCREEN -> GONE`, Settings is visible in window #1 and launcher home in window #0; the pre-existing `com.android.bluetooth` crash and display-0-only touch routing remain recorded limits ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-product-rro-unlocked.md)).
