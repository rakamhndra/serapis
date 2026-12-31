# M3 plan: per-app windows

> **Historical status note:** this closed Windows/WHPX plan records the M3 implementation; `eframe` references in its task notes are historical because [ADR-0039](../adr/0039-windows-winui3-shell.md) replaced that shell with WinUI 3 and Win32 task windows.
> The current plan is [2026-12-29-v0.6.0-alpha-native-ui.md](2026-12-29-v0.6.0-alpha-native-ui.md).

> **Status: Task 1's vertical slice passed on 2026-12-18, Task 2 passed on 2026-12-18, Task 3 passed on 2026-12-19, Task 4 passed on 2026-12-19, Task 5 passed on 2026-12-19, Task 6 passed on 2026-12-19, Task 7 passed on 2026-12-19, and Task 8 passed on 2026-12-20.**
> **Task 8 passed on 2026-12-20:** all five §4 exit gates are met for Windows/WHPX and the live single-window M1 regression passes on `efd9196` with `gpt-agent.raw` `6ad9dba6...`; evidence: [M3 acceptance](../evidence/2026-12-20-m3-acceptance.md).
> **Task 7 passed on 2026-12-19:** eight apps ran in eight windows for 30 minutes; `dumpsys SurfaceFlinger --list` stayed flat per wave (318 then 326/326) with two close/reopen churns and no layer accumulation (final 298), 8 guest displays and 8 touch devices bound, GDI/USER handles and process memory stayed flat, and only the pre-existing Bluetooth `am_crash` lines appeared; evidence: [Task 7 probe](../evidence/2026-12-19-m3-task7-stress-8win.md).
> **Task 6 passed on 2026-12-19:** each attached task window gets its own `Serapis.App.<package>` AppUserModelID, a 96x96 BGRA icon from the guest `getAppIcon` handler and `ICON_BIG`/`ICON_SMALL` from an `OwnedIcon`; three windows show three distinct taskbar identities, Settings/DeskClock/Gallery3d give three distinct icon pixel hashes, every `app_icon` render uses `AdaptiveIconDrawable`, and GDI/USER handles return after close and across three open/close cycles; evidence: [Task 6 probe](../evidence/2026-12-19-m3-task6-taskbar-icons.md).
> **Task 5 passed on 2026-12-19:** `closeTask` and `app close` clear the task display's forced size and density and run the `stopApp` path; a closed task leaves the active activity list and SurfaceFlinger, its package stays installed and relaunches on the freed display, the hidden crosvm child and siblings stay intact, and focus hands off to the surviving window; evidence: [Task 5 probe](../evidence/2026-12-19-m3-task5-close-task.md).
> **Task 4 passed on 2026-12-19:** live host resize moves the Win32 child and dispatches debounced `resizeTask`/`app resize` with per-window proportional DPI; two real Win32 snap cycles at 958x1041@458 keep dp width 335, restore to 670x1200@320, task 15 stays isolated, and Task 3 invariants hold; evidence: [Task 4 probe](../evidence/2026-12-19-m3-task4-resize-dpi.md).
> **Task 3 passed on 2026-12-19:** Win32 viewport focus synchronizes to guest task focus/`onResume`, keyboard goes only to the focused app, and per-scanout touch devices reach displays 0, 2 and 3; evidence: [Task 3 probe](../evidence/2026-12-19-m3-task3-focus-input.md).
> **Task 2 passed on 2026-12-18:** `session start --displays` allocates a fixed scanout pool, `launchApp` returns optional `task_id`, and `TaskRegistry` hosts three shell-launched apps in three eframe windows on guest displays 0, 2 and 3; evidence: [Task 2 probe](../evidence/2026-12-18-m3-task-registry-windows.md).
> ADR-0007 is Accepted for Windows/WHPX, Path A with the 2D WndProc-side GDI presenter, so the present endpoint and window ownership are decided ([ADR-0007](../adr/0007-window-ownership.md), [follow-up evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter-followup.md)).
> The Task 1 prototype produced two visible host windows and the guest sees two displays, but the stock phone image mirrors the second display and refuses task launches there ([evidence](../evidence/2026-12-17-m3-window-bridge.md)).
> The 2026-12-18 follow-up lifted that mirror policy: display 2 reports `canHostTasks=true` and Settings launches and displays, but WMShell's freeform desk creation on display 0 crashes SystemUI in a loop, so the app still does not appear in window #1 ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-mode.md)).
> A static RRO attempt on the same day kept the property reverted and injected `config_isDesktopModeSupported=true` at `/system/overlay`, but `/system/overlay` is not a scanned overlay folder, so `Force enable mirroring` still fired and the launch was refused ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-policy.md)).
> Moving the same RRO to the repacked `product_a` at `/product/overlay` lifted the mirror policy and the launch displayed with no desktop crash or freeform switch on display 0, but the guest keyguard re-showed and occluded both windows, so the visual acceptance still fails ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-product-rro.md)).
> A host-only follow-up on the same image closed the slice: the probe's touch swipe on window #0 plus crosvm `--input multi-touch[path=display]` moved the keyguard `LOCKSCREEN -> GONE`, and the captures show Settings in window #1 and launcher home in window #0 ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-product-rro-unlocked.md)).
> Single-monitor and IME remain accepted limitations of the presenter.
> The technical content of M3 also depends on the M1 result.
> All M3 task numbers and §4 gates are verified by linked evidence.

**Goal:** three apps run as three native windows that can be snapped, minimised, and closed
separately, instead of one window holding all of Android.

**Estimated duration:** 6-8 weeks, part time, after M1 stabilises.

---

## 1. Entry requirements

| Requirement | Reason |
|---|---|
| M1 closed with acceptance evidence | M3 stacks bugs across two layers if M1 is not stable. On Windows, the `v0.1.0-alpha` acceptance closes the M1 feature set ([alpha acceptance](../evidence/2026-12-07-windows-alpha-acceptance.md)); the Linux M1 table stays open until a non-nested KVM host exists |
| A Windows spike resolves [ADR-0007](../adr/0007-window-ownership.md) (Accepted for Windows/WHPX) | it determines how task surfaces reach host windows; path A (reparent crosvm's window) and path C (texture into `egui`) were left open for M3 by [W3](2026-12-07-windows-w3-session-window.md). **Run 2026-12-14: not resolved.** Path C has no frame source; path A's Win32 mechanics work, but the pinned build never shows a guest window, so there is nothing to attach or sample ([evidence](../evidence/2026-12-14-windows-adr-0007-spike.md)). **Run 2026-12-16: satisfied for Windows.** Path A with the 2D WndProc-side GDI presenter met the 8 ms idle target in 3 of 3 cold runs, non-black resize in 3 of 3 and guest-side keyboard in 3 of 3, with single-monitor and IME accepted as written limits ([follow-up evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter-followup.md), [ADR-0007](../adr/0007-window-ownership.md)) |
| The supervisor runs for 2 hours without a forced restart | M3 adds another lifecycle layer |
| The Guest Agent has `launchApp` and `stopApp` | M3 extends them instead of starting from zero |

The ADR-0007 spike is a hard gate, not a parallel track.

The alpha shell does not receive guest pixels ([W3](2026-12-07-windows-w3-session-window.md)).
On the pinned build crosvm creates a hidden display-window pool but has no presenter, so no visible guest window exists ([spike evidence](../evidence/2026-12-14-windows-adr-0007-spike.md)).
No host multi-window code may start until the spike can select and record a usable surface path with the criteria in §5.
The M1 Task 10 spike and its measurements were scoped to Linux/KVM and do not transfer to Windows.

The Windows spike ran on 2026-12-14 and returned **blocked**, not a verdict: the pinned Windows crosvm creates its display window pool but never shows a window, so path A had only a hidden 1x1 window to attach to and path C had no frame source ([evidence](../evidence/2026-12-14-windows-adr-0007-spike.md)).
The prerequisite for re-running it was a crosvm Windows build that presents the guest surface (`gfxstream_display` or `vulkan_display`), or a written decision to accept a capture-based host surface.

A follow-up audit of the pinned binary explained why: `--gpu` accepts `2d`, `3d` and `gfxstream`, but only `2d` initializes; `3d`/`gfxstream` fail at rutabaga init, and the binary imports no gfxstream/Vulkan/D3D/DXGI runtime ([presenter evidence](../evidence/2026-12-14-windows-crosvm-presenter.md)).
Re-pinning crosvm with a presenter was a separate decision, not part of this plan's gate.

A 2026-12-16 follow-up added a 2D CPU/GDI presenter to the pinned tree: it produced a visible 720x1080 guest window, but the per-run p95 was 3.9-358.2 ms, resize repaint was flaky and keyboard delivery was not established ([evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter.md)).

A second 2026-12-16 run closed those three gaps: the blit moved to the WndProc thread, resize repaint and keyboard delivery passed in 3 of 3 cold runs, and the idle p95 was 4.1-5.5 ms against the unchanged 8 ms target ([follow-up evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter-followup.md)).
Single-monitor and IME are not established, and one run degraded to 60-100 ms per frame while the host desktop was in use; both are recorded as accepted limitations in [ADR-0007](../adr/0007-window-ownership.md).

**Gate status: satisfied for Windows.**
[ADR-0007](../adr/0007-window-ownership.md) is Accepted for Windows/WHPX with Path A and the 2D presenter, and the patches are archived at `tools/crosvm/` under design decision L8 ([crosvm README](../../tools/crosvm/README.md)).

The Task 1 prototype ran on 2026-12-17 and hit the guest fast-fail: two `CROSVM_1` windows appear (720x1080 and 536x960) and the guest sees displays 0 and 2, but `SecondaryDisplayPolicy` forces `mirror_built_in_display` on for built-in secondary displays when desktop mode is unsupported on the internal display, so display 2 is a mirror with `canHostTasks=false` and `ActivityTaskManager` refuses `launchDisplayId=2` ([evidence](../evidence/2026-12-17-m3-window-bridge.md)).
On 2026-12-18 the `persist.wm.debug.desktop_mode_enforce_device_restrictions=0` attempt made `LogicalDisplay 2` report `canHostTasks=true` and `ActivityTaskManager` accepted and displayed `com.android.settings` on display 2, but WMShell's `DesksController.createDesk` then asked for a freeform root task (`windowingMode=5`) on display 0, which the image rejects, so `com.android.systemui` crash-looped and the windows showed neither Settings nor home ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-mode.md)).
Task 1 is not complete. The property change was reverted after this result, so the image keeps its safe stock mirroring behaviour; the next attempt needs a guest configuration that can host the freeform desk desktop mode creates, or keeps the desktop-mode shell path off the internal display, recorded in [ADR-0016](../adr/0016-m3-window-bridge-prototype.md).

A later 2026-12-18 attempt injected a static RRO APK at `/system/overlay/SerapisDesktopMode/SerapisDesktopMode.apk` that sets `config_isDesktopModeSupported=true` while keeping the property reverted, but `PackagePartitions.SYSTEM_PARTITIONS` marks the system partition `containsOverlay=false`, so the guest never scanned the overlay, `SecondaryDisplayPolicy` still logged `Force enable mirroring`, `canHostTasks` ended false, and the launch was refused; display 0 showed no crash and no freeform switch ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-policy.md)).

Repacking `product_a` with the same RRO at `/product/overlay/SerapisDesktopMode/SerapisDesktopMode.apk` fixed the scan problem: PackageManager scanned it, `canHostTasks` stayed true, `Force enable mirroring` was absent, `createDesk` was skipped as desktop ineligible, SystemUI had no crash, and Settings launched and displayed on display 2, but the guest keyguard re-showed after unlock and occluded both windows, so window #1 showed the lock screen instead of Settings and window #0 was not on launcher home ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-product-rro.md)).

A host-only follow-up on the same image closed the Task 1 vertical slice: `window-bridge-probe.ps1` swipes up on window #0 and the hypervisor passes `--input multi-touch[path=display]` so the guest has a touchscreen; the keyguard transitions `LOCKSCREEN -> GONE` (`keyguardShowing=false`), Settings displays on display 2 without a later pause or stop, and the after captures show Settings in window #1 and launcher home in window #0 ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-product-rro-unlocked.md)). The run keeps 0 SystemUI deaths, 0 freeform switches on display 0 and 1 pre-existing `com.android.bluetooth` `am_crash` line; the touchscreen is bound to display 0, so pointer input on display 2 is not established.

## 2. What gets built

`WindowBridge` is a system app in the guest that holds `SurfaceControl` and
`ActivityTaskManager`. One task equals one surface equals one host window. It deliberately
does not use framework hooks (approach B was rejected in design document §1) and does not
use XWayland-style redirection.

| Component | Responsibility | Crate/module |
|---|---|---|
| `WindowBridge` (guest) | task list, surface access, change reports | `guest/window-bridge` |
| `TaskRegistry` (host) | maps `taskId` → host window | `serapis-shell::tasks` |
| `WindowCommand` | `create`, `resize`, `focus`, `close` | `serapis-agent-protocol::window` |
| Lifecycle sync | `onStop`/`onResume` ↔ focus and window visibility | `serapis-supervisor` |

## 3. Task list

| # | Task | Estimate | Completion evidence |
|---|---|---|---|
| 1 | `WindowBridge` prototype: one task, one surface, one window — **vertical slice passed on 2026-12-18**; two host windows and two guest displays exist, the product_a RRO lifts the mirror policy and the host-side swipe unlock shows Settings in window #1 and launcher home in window #0; pre-existing `com.android.bluetooth` crash and display-0-only touch routing recorded as limits | 2 wks | one app appears in a separate window |
| 2 | `TaskRegistry` plus dynamic window creation in `eframe` — **passed on 2026-12-18**; fixed scanout pool, shell-launched tasks on displays 0, 2 and 3, three distinct task windows; pointer input and focus stay deferred to Task 3 and external CLI launch adoption is deferred | 1 wk | [three apps, three windows](../evidence/2026-12-18-m3-task-registry-windows.md) |
| 3 | Focus sync ↔ `onResume` — **passed on 2026-12-19**; host focus focuses the guest task, keyboard reaches only the focused fixture, and touch routes to displays 0, 2 and 3 | 1 wk | [focused app receives input](../evidence/2026-12-19-m3-task3-focus-input.md) |
| 4 | Resize and per-window DPI — **passed on 2026-12-19**; Win32 child follows host client, `resizeTask`/`app resize` scales density proportionally to keep dp width constant, restore returns to baseline, task 15 stays isolated, Task 3 invariants hold | 1 wk | [window snapping does not break the app layout](../evidence/2026-12-19-m3-task4-resize-dpi.md) |
| 5 | Closing a window calls `stopApp`, not a process `kill` — **passed on 2026-12-19**; host close and `app close` call `closeTask`, which clears forced display size/density and runs the `stopApp` path; the task leaves the active activity list and SurfaceFlinger, the package stays installed and relaunches on the freed display, the crosvm child hides without killing crosvm, siblings stay intact, and focus hands off | 3 days | [closing a window stops the task and releases its window](../evidence/2026-12-19-m3-task5-close-task.md) |
| 6 | Notifications: one app, one taskbar icon — **passed on 2026-12-19**; the shell sets a per-window `Serapis.App.<package>` AppUserModelID on the eframe viewport, fetches a 96x96 BGRA icon from the guest over `getAppIcon`, and sets `ICON_BIG` and `ICON_SMALL` from an `OwnedIcon` that is cleared on close; three windows show distinct taskbar identities and distinct icons, and handles return after close and three cycles | 1 wk | [each app has a different taskbar icon](../evidence/2026-12-19-m3-task6-taskbar-icons.md) |
| 7 | Stress test: 8 windows, 30 minutes — **passed on 2026-12-19**; eight apps in eight windows over the full 1800 s soak, `getRuntimeStats` sampled `dumpsys SurfaceFlinger --list` every 120 s with flat layer counts per wave (318 then 326/326, final 298), two close/reopen churns without layer accumulation, 8 displays and 8 touch devices, stable GDI/USER handles and memory, 0 SystemUI crashes | 1 wk | [no surface leak in `dumpsys SurfaceFlinger`](../evidence/2026-12-19-m3-task7-stress-8win.md) |
| 8 | M3 acceptance — **passed on 2026-12-20**; all five §4 exit gates are met for Windows/WHPX, the live single-window M1 regression passes on `efd9196` with `gpt-agent.raw` `6ad9dba6...`, and the Gate 1/Gate 2 wording calibrations are recorded | 3 days | [M3 acceptance](../evidence/2026-12-20-m3-acceptance.md) |

## 4. Exit requirements

| Gate | Requirement |
|---|---|
| Three windows | three apps open at once, each can be snapped |
| Lifecycle | closing a window calls `onStop` in the guest instead of killing the VM |
| Focus | the keyboard goes to the focused window with no stray events |
| Stability | 8 windows for 30 minutes without a surface leak |
| No regressions | the M1 acceptance tests still pass |

## 5. Questions the prototype must answer

1. Can `SurfaceControl` hand over the surface of a task that is already running without
   restarting the activity? If not, M3 needs a fresh `launchApp` per window and that has to
   be written down as a limitation.
2. Can one surface be shown in two host windows (for example primary and secondary
   displays)?
3. What is the memory cost of each extra window?

Answers go in the prototype evidence file before task 2 starts.

## 6. Risks

| Risk | Impact | Mitigation |
|---|---|---|
| `SurfaceControl` is an internal API that changes between versions | M3 is fragile | pin to one image build; retest when the build moves |
| IME across two windows | input does not reach the right app | test before task 4 |
| Wrong lifecycle sync | an app stops when another window is focused | contract tests for `onStop`/`onResume` |

## 7. Revision history

| Date | Change | Reason |
|---|---|---|
| 2026-12-01 | Initial outline | marks the dependency on ADR-0007 |
| 2026-12-10 | Recorded that the Windows alpha closes the M1 feature set, made the Windows ADR-0007 spike a hard gate, and corrected Task 5's evidence to a task/surface check instead of `app list` | `app list` returns installed packages, which `stopApp` does not remove; the alpha leaves window ownership to M3 |
| 2026-12-14 | Ran the Windows ADR-0007 spike: path C fast-failed at the surface-export gate, path A's Win32 mechanics were measured, and the pinned crosvm presented no window, so the gate stays blocked | the spike returned blocked rather than a path choice ([evidence](../evidence/2026-12-14-windows-adr-0007-spike.md)) |
| 2026-12-14 | Binary audit: the pin compiles only the 2D path; `3d`/`gfxstream` fail at rutabaga init and no Vulkan/D3D/DXGI runtime is imported | the gate's prerequisite is a re-pinned crosvm, not another configuration ([evidence](../evidence/2026-12-14-windows-crosvm-presenter.md)) |
| 2026-12-15 | Rebuilt the pin with `vulkan_display`: it compiles but never supplies `VulkanCreateParams` and never shows the window, so the prerequisite is a crosvm source change or a gfxstream build, not only a rebuild ([evidence](../evidence/2026-12-15-windows-crosvm-presenter-build-spike.md)) | the 2026-12-14 audit could not say whether a rebuild was enough; it is not |
| 2026-12-16 | A 2D CPU/GDI presenter on the pin produced a visible 720x1080 guest window, but the per-run p95 was 3.9-358.2 ms, resize repaint was flaky and keyboard was not established; the gate stays blocked and ADR-0007 stays Proposed ([evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter.md)) | a visible window exists, but the ADR criteria and the keyboard path are not established |
| 2026-12-16 | Follow-up: WndProc-side present, `WM_PAINT`/`WM_SIZE` repaint and a keytest counter closed the three gaps; idle p95 4.1-5.5 ms, resize non-black 3/3, keyboard counter 1-4 for `PostMessage` and `SendInput`; the gate still stays blocked because single-monitor and IME are not established and one run degraded under host desktop activity ([follow-up evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter-followup.md)) | all three gaps were measurable separately, and the residual cost sits in the CPU blit path, which is a Route 2 argument rather than an ADR-0007 Acceptance |
| 2026-12-16 | ADR-0007 accepted for Windows/WHPX, the crosvm patch archived at `tools/crosvm/`, the gate marked satisfied for Windows and Task 1 marked ready to plan with the multi-surface prototype as its first step | the single-monitor and no-IME limits were accepted in writing and the patch is preserved under design decision L8 ([ADR-0007](../adr/0007-window-ownership.md), [crosvm README](../../tools/crosvm/README.md)) |
| 2026-12-17 | Task 1 prototype ran: `0002` multi-display patch gives two visible host windows and the guest sees displays 0 and 2, but `SecondaryDisplayPolicy` forces mirroring and `canHostTasks=false` on display 2, so `launchDisplayId=2` is refused; Task 1 stuck at fast-fail, Task 2 stays blocked ([evidence](../evidence/2026-12-17-m3-window-bridge.md)) | the guest platform refuses task hosting on a mirrored built-in secondary display on this phone image ([ADR-0016](../adr/0016-m3-window-bridge-prototype.md)) |
| 2026-12-18 | `persist.wm.debug.desktop_mode_enforce_device_restrictions=0` set before zygote gives display 2 `canHostTasks=true` and the Settings launch is accepted and displayed, but WMShell's freeform desk creation on display 0 fails with `unsupported windowingMode=5` and crash-loops SystemUI, so the app still does not appear in window #1; Task 1 stays blocked ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-mode.md)) | lifting the mirror policy is not enough without freeform desk support on this image ([ADR-0016](../adr/0016-m3-window-bridge-prototype.md)) |
| 2026-12-18 | Static RRO attempt: overlay APK setting `config_isDesktopModeSupported=true` injected at `/system/overlay/SerapisDesktopMode` with the property reverted; `OverlayManager` never scanned it because `PackagePartitions` marks the system partition `containsOverlay=false`, so `Force enable mirroring` still fired, `canHostTasks` ended false and the launch was refused; Task 1 stays blocked ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-policy.md)) | a scanned overlay folder needs product or system_ext repacking, which the current image build does not do ([ADR-0016](../adr/0016-m3-window-bridge-prototype.md)) |
| 2026-12-18 | Product_a RRO placement: `product_new.img` repacked with `/product/overlay/SerapisDesktopMode/SerapisDesktopMode.apk`, its hashtree descriptor re-signed in `vbmeta_system.img` and written into `super.raw`; overlay scanned, `canHostTasks=true` stable, no `Force enable mirroring`, desk skipped as desktop ineligible, 0 SystemUI crashes, Settings launched and displayed, display 0 stayed non-freeform; visual acceptance fast-fails because the guest keyguard re-showed and occluded both windows; Task 1 stays blocked ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-product-rro.md)) | the overlay and policy now pass on product_a, but the host capture shows the lock screen instead of Settings and home ([ADR-0016](../adr/0016-m3-window-bridge-prototype.md)) |
| 2026-12-18 | Host-side swipe unlock: probe swipe on window #0 plus `--input multi-touch[path=display]` gives the guest a touchscreen; keyguard `LOCKSCREEN -> GONE`, `keyguardShowing=false`, Settings visible in window #1 and launcher home in window #0, 0 SystemUI deaths, 1 pre-existing `com.android.bluetooth` `am_crash` line; Task 1 vertical slice passes ([evidence](../evidence/2026-12-18-m3-window-bridge-desktop-product-rro-unlocked.md)) | the product_a RRO and host touch input close the visual slice; remaining limits are the Bluetooth crash and display-0-only touch routing ([ADR-0016](../adr/0016-m3-window-bridge-prototype.md)) |
| 2026-12-18 | Task 2 three-window probe passes: fixed three-display pool with guest ids 0, 2 and 3, Settings/DeskClock/Gallery2 launched as tasks 13/14/15, all three attached to distinct eframe windows with non-black captures, 0 SystemUI deaths and 1 pre-existing Bluetooth crash; pointer/focus and external launch adoption remain deferred ([evidence](../evidence/2026-12-18-m3-task-registry-windows.md), [ADR-0017](../adr/0017-m3-host-task-windows.md)) | Task 2 closes on the three-app/three-window criterion without claiming secondary-display input |
| 2026-12-19 | Task 3 focus/input probe passes: crosvm `0003` gives per-scanout touch sizes, agent binds touch devices to displays 0/2/3, Win32 viewport focus triggers guest `setFocusedRootTask`, keyboard reaches only the focused fixture, touch reaches displays 2 and 3, 0 SystemUI deaths ([evidence](../evidence/2026-12-19-m3-task3-focus-input.md), [ADR-0018](../adr/0018-m3-focus-and-display-input.md)) | Task 3 closes on focused input delivery without changing profiles or extracting a new guest app |
| 2026-12-19 | Task 4 resize/DPI probe passes: `resizeTask` and `app resize` use `IWindowManager` with allowlisted `WRITE_SECURE_SETTINGS`, two real Win32 snap cycles at 958x1041@458 keep dp width 335 with a deterministic MoveWindow fallback, restore returns to 670x1200@320, task 15 stays isolated, Task 3 focus/keyboard/touch and `[0, 2, 3]` association hold, 0 SystemUI deaths ([evidence](../evidence/2026-12-19-m3-task4-resize-dpi.md), [ADR-0019](../adr/0019-m3-resize-and-per-window-dpi.md)) | Task 4 closes on live host resize and per-window DPI without a new crosvm patch or crate |
| 2026-12-19 | Task 5 close probe passes: host `WM_CLOSE` and `serapis app close` call `closeTask`, which calls `clearResize` and the `stopApp` path; tasks 15/14/16 leave the active activity list and SurfaceFlinger, packages stay installed and relaunch as task 16 on display 3, the crosvm child stays alive hidden, sibling windows keep their handles and captures, focus hands off to Settings task 13, 0 SystemUI deaths ([evidence](../evidence/2026-12-19-m3-task5-close-task.md), [ADR-0020](../adr/0020-m3-close-task.md)) | Task 5 closes on window lifecycle cleanup without a crosvm patch or new crate |
| 2026-12-19 | Task 6 taskbar probe passes: `getAppIcon` returns a 96x96 BGRA `AdaptiveIconDrawable` render under the 128 KiB cap, the shell sets `PKEY_AppUserModel_PreventPinning` then `PKEY_AppUserModel_ID` (`Serapis.App.<package>`) on each task viewport and `WM_SETICON` `ICON_BIG`/`ICON_SMALL` from `CreateIconIndirect`, three windows show distinct AUMIDs and Settings/DeskClock/Gallery3d show three distinct icon pixel hashes, GDI/USER handles return after close and across three open/close cycles, Tasks 1-5 regression holds, 0 SystemUI deaths ([evidence](../evidence/2026-12-19-m3-task6-taskbar-icons.md), [ADR-0021](../adr/0021-m3-taskbar-icons.md)) | Task 6 closes on per-app taskbar identity and icons without a crosvm patch, new crate or profile change |
| 2026-12-19 | Task 7 stress probe passes: `getRuntimeStats` samples `dumpsys SurfaceFlinger --list` layer count and guest available memory every 120 s across a 30-minute eight-window soak; wave baselines 318 then 326/326 with zero steady slope, two close/reopen churns drop 28 layers each and do not accumulate, final close returns to 298, GDI/USER slopes 0 and -0.064/h, 8 displays and 8 touch devices bound, 0 SystemUI crashes ([evidence](../evidence/2026-12-19-m3-task7-stress-8win.md), [ADR-0022](../adr/0022-m3-runtime-stats.md)) | Task 7 closes on 8 windows for 30 minutes without a surface leak, without a crosvm patch, new crate or profile change |
| 2026-12-20 | Task 8 M3 acceptance passes: all five §4 exit gates are mapped to Tasks 1-7 evidence and the live single-window M1 regression passes on `efd9196` with `gpt-agent.raw` `6ad9dba6...`; Gate 1 and Gate 2 wording calibrations are recorded ([evidence](../evidence/2026-12-20-m3-acceptance.md)) | M3 closes for Windows/WHPX while Linux/KVM stays paused and the alpha zip remains unchanged |
