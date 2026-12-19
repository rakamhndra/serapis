# 0020 - M3 close task and window cleanup

- **Date:** 2026-12-19
- **Status:** Accepted
- **Decides:** the Task 5 close contract, display override cleanup, host window hide lifecycle and focus handoff

## Context

[ADR-0017](0017-m3-host-task-windows.md) leaves Task 5 to detach the host window and stop the app instead of destroying a crosvm-owned window.
[ADR-0019](0019-m3-resize-and-per-window-dpi.md) exposes `clearResize` for rollback and leaves task-close cleanup to Task 5.
The M1 `stopApp` method runs `am force-stop` in the guest, which removes the package's tasks and surfaces while leaving the package installed.

Task 4 leaves forced display size and density applied on a task's display until a later resize or close.
The shell currently creates task viewports without intercepting a close request, and `Attachment::detach` restores the crosvm window as a visible top-level window.
A closed task must release its display slot and its focus and resize state without killing `crosvm.exe` or hiding the window forever when the slot is reused.

## Decision

1. `serapis-agent-protocol::window` adds `WindowCommand::Close { task_id }` and `CloseState { task_id, display_id, cleared, stopped }`.
   The RPC method is `closeTask` (`Method::CloseTask`); the result parser accepts the JSON-string envelope or an object and rejects zero task ids, invalid display ids and non-boolean flags.
2. `serapis app close <task_id>` is the CLI counterpart and accepts a positive `i32`-bounded task id.
3. The guest `WindowBridge.close` resolves the task display and package from ActivityTaskManager, calls `clearResize` for the display, then runs `Shell.forceStop`, the same `am force-stop` path `stopApp` uses.
   It verifies the package remains installed, logs `close_task`, `resize_clear` and `close_verify`, and returns `cleared=false` when the display clear is partial instead of hiding that result.
   `close_verify` runs `dumpsys activity activities` and `dumpsys SurfaceFlinger --list` after the stop up to ten 100 ms attempts; absence means no active `* Task{` entry or `* Hist` activity record and no package surface layer, and a permission denial is reported as `queries_ok=false` rather than as absence.
4. The shell intercepts a viewport close request with `ViewportCommand::CancelClose` and runs `closeTask` on a worker thread.
   A duplicate close request is ignored, a failed close keeps the window open and reports the error, and a failed `closeTask` falls back to `stopApp` by the registered package with `cleared=false`.
5. On success the shell detaches the crosvm child with `Attachment::detach`, which restores its original parent, style and geometry without destroying it, then hides it with `ShowWindow(SW_HIDE)`.
   The task registry entry is removed, the display slot is freed, and resize and focus memory for the task are forgotten.
6. `serapis-vmm-control` exposes `hide_window` and `show_window`, and `attach_window` shows the child with `SW_SHOWNA` after reparenting so a scanout window hidden by an earlier close is visible when its slot is reused.
   crosvm stays on patches `0001`, `0002` and `0003` with no new patch or rebuild.
7. Closing the focused window forgets the closed task in `FocusCoordinator`, resets `last_foreground` when it matched the closed host window, and sends `focusTask` to a surviving attached task, which the existing focus confirmation activates.
   Stale focus replies for a closing or removed task are ignored, and a close of a non-focused window leaves its siblings, their geometry and the current focus untouched.
8. `profiles/`, `LaunchSpec`, supervisor arguments, boot properties and crosvm patches are unchanged.

## Alternatives

Reusing `stopApp` alone was rejected because it leaves forced display size and density behind and adds no `WindowCommand::Close` counterpart for deterministic CLI probes.
A host process kill was rejected because it bypasses the guest lifecycle and can leave task state behind.
Destroying the crosvm window was rejected under [ADR-0007](0007-window-ownership.md): the shell never destroys a crosvm-owned window.
A new crosvm control command for hiding a scanout was rejected because Win32 reparenting and `ShowWindow` already own the host window lifecycle.
A new Rust crate was rejected because the close policy is small and stays in `serapis-shell` and `serapis-agent-protocol`.

## Consequences

- `docs/reference/control-api.md` and `docs/reference/cli.md` record `closeTask` and `app close`.
- The guest agent APK, `system_new.img`, `vbmeta_system.img` and `gpt-agent.raw` are rebuilt for the new guest handler.
- `product_new.img`, the fixtures and `crosvm.exe` stay unchanged.
- [ADR-0017](0017-m3-host-task-windows.md) and [ADR-0019](0019-m3-resize-and-per-window-dpi.md) deferrals resolve through this decision.
- Task 6 can drop a task's taskbar icon on the same close path, and Task 7 can verify that repeated close and reopen leaks no surfaces.
