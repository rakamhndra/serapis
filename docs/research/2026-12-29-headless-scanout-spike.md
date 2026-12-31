# Spike S3: headless crosvm scanout hiding on Windows

- **Date:** 2026-12-29
- **Status:** Research spike result; no product code changed
- **Scope:** can Serapis hide every crosvm scanout window at session start so AOSP boots headlessly and show only the scanout attached to a launched app task, without changing crosvm or the gfxstream presenter?
- **Method:** source-driven review of the Win32 and crosvm code paths plus a throwaway two-process Win32 prototype in `<temp-dir>/spike-headless/spike.cs`.

## Verdict

Yes, Win32-only hiding is viable with the existing crosvm patches and with no `LaunchSpec`, profile, CLI or crosvm change.
The mechanism is to let crosvm create and show its scanout windows, then continuously hide top-level `CROSVM` windows from the shell process with `ShowWindow(SW_HIDE)`, and to let the existing `attach_window` path reparent and `ShowWindow(SW_SHOWNA)` a scanout when a task attaches.
The current code does not do this yet because `guest_windows_by_area` filters out hidden windows and the shell has no boot-time visibility enforcer.
A live VM could not be started because the local guest image is missing, so the presenter behavior while hidden is verified from source and a Win32 prototype, not from a live AOSP boot.

## Verified findings

### Existing Win32 window code

`hide_window` already calls `ShowWindow(SW_HIDE)` and `show_window` already calls `ShowWindow(SW_SHOWNA)` ([win32_window.rs:237](../../crates/serapis-vmm-control/src/win32_window.rs), [win32_window.rs:251](../../crates/serapis-vmm-control/src/win32_window.rs)).
The module documents that `EnumWindows` enumerates top-level windows only and that a reparented window becomes a child ([win32_window.rs:12](../../crates/serapis-vmm-control/src/win32_window.rs)).
`windows_with_class_prefix("CROSVM")` enumerates top-level `CROSVM*` windows across processes ([win32_window.rs:304](../../crates/serapis-vmm-control/src/win32_window.rs)), and the shell calls it through `native::guest_windows` ([native.rs:59](../../crates/serapis-shell/src/native.rs)).
`guest_windows_by_area` currently rejects every window where `visible` is false ([win32_window.rs:483](../../crates/serapis-vmm-control/src/win32_window.rs)), orders windows by distinct client area ([win32_window.rs:495](../../crates/serapis-vmm-control/src/win32_window.rs)), and fails closed on duplicate client areas ([win32_window.rs:498](../../crates/serapis-vmm-control/src/win32_window.rs)).
The distinct-size ordering is a cross-crate contract with `gpu_argument`, which emits decreasing initial sizes such as `[mode=windowed[720,1280]]`, `[mode=windowed[700,1240]]`, and `[mode=windowed[680,1200]]` ([commands.rs:1420](../../crates/serapis-cli/src/commands.rs), [commands.rs:1425](../../crates/serapis-cli/src/commands.rs)).
`attach_window` captures the original parent, rectangle and style, reparents into the viewport, applies `child_style`, moves the child, and calls `show_window(child)` with `SW_SHOWNA` ([win32_window.rs:620](../../crates/serapis-vmm-control/src/win32_window.rs), [win32_window.rs:675](../../crates/serapis-vmm-control/src/win32_window.rs)).
`AttachedWindow::detach` restores the original parent, style bits and rectangle, without destroying the crosvm window ([win32_window.rs:573](../../crates/serapis-vmm-control/src/win32_window.rs)).
The existing close path detaches and then hides the guest window ([window.rs:1935](../../crates/serapis-shell/src/window.rs), [window.rs:1940](../../crates/serapis-shell/src/window.rs)), and ADR-0020 records that `attach_window` shows the child again with `SW_SHOWNA` for slot reuse ([0020-m3-close-task.md:29](../adr/0020-m3-close-task.md)).
Existing evidence confirms the detach style caveat: hiding a visible child before detach made it visible again because detach restored the captured `WS_VISIBLE` style, so close detaches first and hides second ([2026-12-19-m3-task5-close-task.md:175](../evidence/2026-12-19-m3-task5-close-task.md)).
In the headless flow the hidden window's captured style lacks `WS_VISIBLE`, so detach restores a hidden top-level window even before the explicit hide; the explicit hide remains safe and required for the visible-origin close case.
`focus_child` uses `AttachThreadInput` plus `SetFocus` and then detaches the input queue ([win32_window.rs:969](../../crates/serapis-vmm-control/src/win32_window.rs)), and `activate_window` calls `SetForegroundWindow(host)` before focusing the child ([win32_window.rs:1030](../../crates/serapis-vmm-control/src/win32_window.rs)).
`MoveWindow` and `SetWindowPos` are documented in this module as synchronous across processes and able to wait if the owning thread stops pumping messages ([win32_window.rs:821](../../crates/serapis-vmm-control/src/win32_window.rs), [win32_window.rs:871](../../crates/serapis-vmm-control/src/win32_window.rs)).

### Shell and session lifecycle

`App::start_session` only spawns `run_launcher_command(LauncherCommand::Start)` and handles the `Start` event by refreshing launcher state ([window.rs:2649](../../crates/serapis-shell/src/window.rs), [window.rs:2845](../../crates/serapis-shell/src/window.rs)).
`run_session_start` spawns the detached supervisor and returns at `Booting` or `Ready` ([commands.rs:1069](../../crates/serapis-cli/src/commands.rs), [commands.rs:1133](../../crates/serapis-cli/src/commands.rs)), while crosvm is spawned later inside the supervisor ([serapis-supervisor.rs:385](../../crates/serapis-supervisor/src/bin/serapis-supervisor.rs)).
The supervisor's `LaunchSpec` passes `gpu_argument` verbatim as `--gpu` and emits keyboard, mouse and one multi-touch device per display ([lib.rs:564](../../crates/serapis-hypervisor/src/lib.rs), [lib.rs:581](../../crates/serapis-hypervisor/src/lib.rs)).
The shell captures scanout handles lazily at the first launch or pending attach ([window.rs:1652](../../crates/serapis-shell/src/window.rs), [window.rs:1989](../../crates/serapis-shell/src/window.rs)), so on a fresh boot nothing currently touches the crosvm windows before the first app launch.
`try_attach_pending` calls `native::attach(title, guest)` and records host and guest handles after attach ([window.rs:2020](../../crates/serapis-shell/src/window.rs)), and `show_task_viewports` creates one eframe viewport per registered task ([window.rs:1761](../../crates/serapis-shell/src/window.rs)).
`cleanup_tasks` detaches every attachment but does not hide the detached guest windows ([window.rs:2580](../../crates/serapis-shell/src/window.rs)).
A later shell process currently finds no hidden scanouts because `guest_windows_by_area` counts only visible windows, as recorded in the Task 6 evidence ([2026-12-19-m3-task6-taskbar-icons.md:146](../evidence/2026-12-19-m3-task6-taskbar-icons.md)).

### Crosvm presenter and window procedure

Patch `0001` creates a per-scanout `Surface`, sets its initial position and size, and calls `GuiWindow::show()` unless `display_properties.start_hidden` is true ([0001-windows-2d-presenter-followup.patch:358](../../tools/crosvm/0001-windows-2d-presenter-followup.patch)).
The same patch's `flip()` copies the scanout into a fresh `Frame`, publishes it, and posts `WM_APP_PRESENT` to the HWND from the GPU worker thread ([0001-windows-2d-presenter-followup.patch:216](../../tools/crosvm/0001-windows-2d-presenter-followup.patch)).
The WndProc handles `WM_APP_PRESENT`, `WM_PAINT` and `WM_ERASEBKGND` independently of any visibility check ([0001-windows-2d-presenter-followup.patch:400](../../tools/crosvm/0001-windows-2d-presenter-followup.patch)).
`paint_from_present_message` takes the pending frame, retains it as `last_frame`, gets the window DC with `GetDC`, draws with `StretchDIBits`, and releases the DC ([0001-windows-2d-presenter-followup.patch:516](../../tools/crosvm/0001-windows-2d-presenter-followup.patch)).
`WM_SIZE` and `WM_WINDOWPOSCHANGED` update the host viewport size and call `InvalidateRect` ([0001-windows-2d-presenter-followup.patch:426](../../tools/crosvm/0001-windows-2d-presenter-followup.patch)), so the reparent, style refresh and move in `attach_window` invalidate the client area and `WM_PAINT` draws the retained `last_frame`.
No visibility test, minimum-size check, DWM call, swapchain or focus dependency exists in the 2D presenter WndProc; the presenter uses CPU/GDI only.
The pinned local binary `<repo>/dist/serapis-0.5.0-alpha-win-x64/crosvm.exe` has SHA-256 `6a5b29cb441ea8347496fdeb99901c2f5fb1eb7d0d4c8b424839bdacdc390129`, matching the README hash for patches `0001` through `0004` ([README.md:116](../../tools/crosvm/README.md)).
Its `run-mp --help` output documents `GpuDisplayParameters` key `hidden[=true|=false] - If the display window is initially hidden (default: false)` alongside `mode=(borderless_full_screen|windowed[width,height])` and `displays=[[GpuDisplayParameters]]`.
Patches `0002`, `0003` and `0004` only remove the Windows single-display guard, derive per-scanout touch dimensions, and fix nonblocking virtio-input reads ([0002-windows-multi-display.patch:41](../../tools/crosvm/0002-windows-multi-display.patch), [README.md:50](../../tools/crosvm/README.md), [README.md:63](../../tools/crosvm/README.md)).

### Official Win32 API contract

`ShowWindow` sets the show state and documents `SW_HIDE` as hiding the window and `SW_SHOWNA` as displaying it in its current size and position without activation ([ShowWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-showwindow)).
`ShowWindow` also documents the first-call `STARTUPINFO` caveat: the first `ShowWindow` call from the owning application can be redirected by startup information, so a shell hide issued before crosvm's own show can be undone by crosvm's first show and the enforcer must retry after creation.
`IsWindowVisible` returns whether the window and its ancestors have `WS_VISIBLE` and explicitly notes that the state is the style bit ([IsWindowVisible](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-iswindowvisible)).
`EnumWindows` enumerates top-level windows and explicitly does not enumerate child windows ([EnumWindows](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-enumwindows)), which means attached crosvm children disappear from a top-level scanout enforcer automatically.
`SetWindowPos` supports `SWP_HIDEWINDOW`, `SWP_NOACTIVATE`, `SWP_NOZORDER` and `SWP_FRAMECHANGED`, and its remarks state that cross-session `hwnd` operations fail while same-session operations are supported ([SetWindowPos](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowpos)).
`GetClientRect` returns the client rectangle and remains meaningful for a hidden top-level window ([GetClientRect](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getclientrect)).
`ShowWindowAsync` posts the show-window event to the owning message queue specifically to avoid a nonresponsive owner blocking the caller ([ShowWindowAsync](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-showwindowasync)).
`SetForegroundWindow` is restricted by the foreground lock and succeeds only for allowed processes or conditions ([SetForegroundWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setforegroundwindow)).
`AttachThreadInput` shares focus and keyboard state between queues and is the documented way for another thread to call `SetFocus` across queues ([AttachThreadInput](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-attachthreadinput), [SetFocus](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setfocus)).

## Live artifact check

Not runnable because no guest image is present locally.
The repository has packaged binaries under `<repo>/dist/serapis-0.5.0-alpha-win-x64/` including `crosvm.exe`, `serapis.exe`, `serapis-shell.exe` and `serapis-supervisor.exe`, but the portable zip contains no kernel, initrd or disk image entries.
`%LOCALAPPDATA%\Serapis\session.json` exists, but it points to `gpt.raw` in the same directory, `images/` is empty, and there is no `gpt.raw`, `kernel.bin`, `initramfs.img` or `super.raw` there; there is also no `data/` directory in the repository.
The quickstart says the guest image is not bundled and requires `init` or Setup AOSP ([quickstart.md:34](../alpha/quickstart.md), [quickstart.md:49](../alpha/quickstart.md)).
No VM was started and no session state under `%LOCALAPPDATA%` was modified.

## Throwaway Win32 prototype

The prototype was compiled with the local .NET Framework `csc.exe` from `<temp-dir>/spike-headless/spike.cs` and ran two processes on the same desktop: a target process created two top-level class `CROSVM_1` windows, and a controller process acted as the shell.
The controller found both windows, called `ShowWindow(SW_HIDE)` from its own process, and observed `IsWindowVisible` become false for both.
`EnumWindows` still returned both hidden top-level windows, and `GetClientRect` still reported distinct nonzero client sizes (`704x845` and `684x845` under this host's DPI).
Posting `WM_APP_PRESENT` to the hidden window still ran its WndProc and incremented its present counter, and painting after show also ran.
The controller then reparented one hidden window into a visible host window with `SetParent`, changed it to `WS_CHILD`, refreshed with `SetWindowPos(SWP_FRAMECHANGED | ...)`, moved it with `MoveWindow`, and called `ShowWindow(SW_SHOWNA)`; it became visible, had the host as `GetAncestor(GA_PARENT)`, while the sibling scanout stayed hidden.
The controller attached its input queue to the target UI thread, called `SetFocus` on the reparented child, observed `GetFocus` return the child handle, and observed a `WM_SETFOCUS` count and a delivered `WM_KEYDOWN` in the target WndProc.
`SetForegroundWindow(host)` returned false and `GetForegroundWindow()` did not match the host in this non-foreground console session, which matches the documented foreground lock restriction rather than any hide/show defect.
The controller detached the window, restored its style, hid it with `SW_HIDE`, showed it again with `SW_SHOWNA`, and hid it again, all with the expected visibility results.
The prototype confirms cross-process same-desktop hide/show, hidden enumeration, preserved client sizes, hidden WndProc processing, hidden-child reparent/show, and focus/input handoff after show.

## Recommended mechanism

Use a shell-owned, continuous Win32 visibility enforcer for top-level `CROSVM` windows and make scanout enumeration hidden-window aware, with no crosvm patch and no `LaunchSpec` change.
Start the enforcer before or as `start_session` launches the session, and keep it running while the shell is alive and the session is active so it catches crosvm's first show, shell restarts, and windows restored by detach.
The enforcer should enumerate top-level windows whose class starts with `CROSVM`, hide every one with `ShowWindowAsync(hwnd, SW_HIDE)` or an equivalent nonblocking hide, and ignore failures for windows that vanish mid-enumeration.
Because `EnumWindows` excludes children, attached crosvm scanouts are not seen by the enforcer; `attach_window` already reparents then calls `SW_SHOWNA`, so only an attached scanout becomes visible.
Change `guest_windows_by_area` to consider both visible and hidden top-level `CROSVM` windows with positive client area, keep the duplicate-area fail-closed check, and sort by distinct client area as today.
Keep the existing task-to-scanout mapping in `start_next_launch`, `try_attach_pending`, and `TaskRegistry`; the pinned distinct initial sizes remain the deterministic mapping key while the windows are hidden.
On first attach, call the existing activation/focus path after `attach_window` succeeds so the newly shown viewport is foregrounded and the crosvm child receives keyboard focus without waiting for a later focus poll.
On close, keep `Attachment::detach` followed by `hide_window`; update `cleanup_tasks` to hide detached guest windows as well so a shell exit during a running session does not expose former task windows.
If CLI-only `serapis session start` without the shell must also be headless, add a Windows pre-ready hider in the supervisor immediately after crosvm spawn that stops once the session reaches ready or hands off to the shell; this is optional and conflicts with the supervisor's platform-agnostic comment at [serapis-supervisor.rs:5](../../crates/serapis-supervisor/src/bin/serapis-supervisor.rs), so it should be an explicit product decision.
Do not use `hidden=true` as the primary mechanism: the pinned binary accepts it, but patch `0001` skips the initial `set_pos` block when `start_hidden` is set, so the window is not sized to the distinct display areas and the area-slot mapping cannot identify scanouts without another mapping key or a crosvm patch.

## Touch points

| File | Function or item | Change |
|---|---|---|
| [win32_window.rs](../../crates/serapis-vmm-control/src/win32_window.rs) | `guest_windows_by_area` | Remove the visible-only filter, keep positive client area and duplicate-area fail-closed checks, and update the error text. |
| [win32_window.rs](../../crates/serapis-vmm-control/src/win32_window.rs) | enumeration or hide helper | Add a small helper that hides every top-level `CROSVM` window, optionally using `ShowWindowAsync` or reporting the list hidden; reuse existing `hide_window`. |
| [native.rs](../../crates/serapis-shell/src/native.rs) | `guest_windows` and Windows stub | Expose the hidden-aware enumeration and hide call with the non-Windows stubs kept symmetrical. |
| [window.rs](../../crates/serapis-shell/src/window.rs) | `start_session`, `poll_launcher_events`, `update` | Start and poll the enforcer before crosvm's first show and while the session is active; log hide counts once instead of per frame. |
| [window.rs](../../crates/serapis-shell/src/window.rs) | `try_attach_pending` | After successful attach, invoke the existing host activation and `focus_child` path so a newly shown task gets foreground and keyboard focus. |
| [window.rs](../../crates/serapis-shell/src/window.rs) | `cleanup_tasks` | Hide each guest window after detach, matching `finish_close`. |
| [commands.rs](../../crates/serapis-cli/src/commands.rs) | `gpu_argument` | No change; distinct initial sizes remain the scanout ordering contract. |
| [0001-windows-2d-presenter-followup.patch](../../tools/crosvm/0001-windows-2d-presenter-followup.patch) | none | No change recommended. |

## Risks and open points

- **Hide/show race and first-show flash:** crosvm shows each window from its WndProc thread while booting; the shell enforcer may race creation and crosvm's first `ShowWindow` call, and the official docs note first-call `STARTUPINFO` behavior, so the enforcer must keep polling and a short visible flash before the first hide is possible.
- **Blocking on a hung crosvm:** synchronous `ShowWindow` or `SetWindowPos` from the shell thread can block if crosvm stops pumping messages, as the module already warns for `MoveWindow` and `SetWindowPos`; run the enforcer on a worker thread and prefer `ShowWindowAsync` or `SetWindowPos` with `SWP_ASYNCWINDOWPOS`.
- **Hidden enumeration ambiguity:** hidden top-level `CROSVM` windows may include helper or stale pool windows, and duplicate client areas currently fail closed; verify the exact hidden window set on a live pinned crosvm before removing the visible filter, or pin the handles captured at creation.
- **Foreground activation:** `SetForegroundWindow` is restricted and the prototype confirmed it fails from a non-foreground console process; existing task focus works in foreground shell sessions per ADR-0018 evidence, but the first attach from a hidden headless boot cannot rely on `SW_SHOWNA` alone to focus the viewport.
- **Shell crash or exit:** if the shell exits without detaching/hiding, the enforcer disappears and any restored original-visible windows can reappear; hiding in `cleanup_tasks` and a supervisor fallback or restart-time enforcer cover the normal paths, not a hard kill.
- **Other crosvm instances:** class-prefix enumeration is desktop-wide and could hide windows from another crosvm session or helper; scope by session or process tree if multiple sessions become possible.
- **Presenter pixels while hidden:** patch `0001` still copies and paints every flush while hidden because `flip()` posts and the WndProc takes `GetDC`; this likely adds CPU cost while hidden, and its visual correctness while hidden was not measured on a live VM.
- **Input and IME:** hidden windows cannot be foreground or keyboard-focused, so attach must show before focus; keyboard is proven for key codes and IME remains the accepted ADR-0007 limitation ([0007-window-ownership.md:67](../adr/0007-window-ownership.md)).
- **No crosvm patch recommended:** the current WndProc has no visibility dependency, so a crosvm patch is only warranted if zero-flash boot or hidden-time presenter cost becomes a requirement; any patch or `LaunchSpec` change needs explicit user approval and an ADR reference.

## Verified versus uncertain

**Verified by source, official docs or prototype**
- Cross-process same-desktop `ShowWindow(SW_HIDE)` and `SW_SHOWNA` work, hidden windows stay alive and enumerable by `EnumWindows`, and hidden windows keep distinct client sizes.
- Hidden top-level windows still run their WndProc for `WM_APP_PRESENT`, and a hidden window can be reparented, shown with `SW_SHOWNA`, focused with `AttachThreadInput` plus `SetFocus`, and receive keyboard messages.
- Existing `attach_window` already shows hidden scanouts and handles reparenting; `finish_close` already detaches then hides; `cleanup_tasks` does not hide.
- `guest_windows_by_area` currently excludes hidden windows and the shell has no boot-time hider.
- Pinned `crosvm.exe` is the `0001`-through-`0004` build by SHA-256 and documents both `hidden` and `windowed` display parameters; patch `0001` honors `start_hidden` by skipping `set_pos` and `show()`.
- Local guest VM is not runnable because the image files are absent.

**Uncertain until a live VM run**
- Whether hidden crosvm presenter paint and `last_frame` retention produce correct pixels on first attach/show in a real boot, including the transition from lock screen to the launched app.
- The exact set of top-level and hidden `CROSVM` windows at boot with patches `0001`-`0004`, and whether any helper windows collide in client area when the visible filter is removed.
- The visible flash duration and whether a polling enforcer can hide before the first guest frame is composited on this host.
- Hidden-time CPU cost of `flip()` plus `GetDC`/`StretchDIBits` and whether it affects boot time or frame latency.
- First-attach foreground/focus behavior when the scanout was hidden from boot and no viewport has yet been activated.
