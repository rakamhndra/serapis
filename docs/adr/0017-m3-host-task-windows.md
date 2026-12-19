# 0017 - M3 host task windows and the fixed scanout pool

- **Date:** 2026-12-18
- **Status:** Accepted
- **Decides:** the Task 2 host-window contract and amendments to [ADR-0016](0016-m3-window-bridge-prototype.md)

## Context

Task 2 maps each Android task to one native host window and demonstrates three apps in three windows. ADR-0016 deferred the product-level multi-display configuration, `WindowCommand`, the `TaskRegistry` and dynamic eframe windows to this task.

crosvm creates a display window for every configured scanout when the VM starts. Its Windows presenter has no display hot-add command at pin `80376d9` with patches `0001` and `0002`, so Task 2 cannot add a scanout after boot.

The Windows crosvm windows have the same class and no scanout identifier.
The Task 2 contract therefore uses distinct initial window sizes to order the scanouts by client area and fails closed when two visible windows have the same area.

## Decision

1. `serapis session start --displays <N>` creates `N` guest displays from 1 to 16, defaulting to 1. Only `--gpu guest` accepts a value above 1.
2. The CLI builds the existing `--gpu-argument` value. `LaunchSpec`, the supervisor arguments and profiles are unchanged.
3. Scanouts are a fixed pool allocated at VM start.
   Host windows are created dynamically when the shell registers a task; scanouts are not hot-added.
4. The `launchApp` result may return a JSON object with a positive `task_id`.
   A missing `task_id` keeps the legacy `ok` result.
5. `serapis-shell::tasks::TaskRegistry` maps each task id to one display slot, one viewport title and the attached host and guest window handles.
6. On Windows the shell creates one eframe viewport per task, reparents the matching crosvm child window into it, and restores the crosvm window before the viewport goes away.
   The shell never destroys a crosvm-owned window.
7. Shell-initiated launches are registered.
   External CLI launches are not adopted in Task 2 and remain on the crosvm top-level windows until task reconciliation lands.
8. The multi-touch device remains bound to display 0.
   Task 2 makes no claim about pointer input or focus on secondary displays; focus belongs to Task 3.
9. `serapis-agent-protocol::window` and `WindowCommand` add `focusTask`/`WindowCommand::Focus` in Task 3; resize and close remain deferred to Tasks 4 and 5.
   Task 2 added only optional task-id parsing in the existing RPC envelope.
   Task 4 resolves resize and per-window DPI through [ADR-0019](0019-m3-resize-and-per-window-dpi.md).
10. `WindowBridge` remains inside `guest/agent`.
    Extracting `guest/window-bridge` is deferred until a task needs a separate system app and its IPC path.

## Alternatives

A new crosvm patch that labels each window with its scanout was rejected for Task 2 because distinct initial sizes provide a fail-closed mapping without another out-of-tree patch and rebuild divergence.
A display hot-add command was rejected because it is a larger crosvm control contract outside the one-week scope.
Adding `listDisplays` and `listTasks` plus CLI counterparts was rejected for this slice; their absence is recorded as the external-launch limitation above.
Extracting a second guest app was rejected because it adds signing, image and IPC work without improving the three-window acceptance.

## Consequences

- `docs/reference/cli.md` records `session start --displays`.
- `docs/reference/control-api.md` records the optional `task_id` and the shell-only launch limit.
- `profiles/`, `LaunchSpec`, supervisor arguments and crosvm patches are unchanged.
- The guest agent APK and system image must be rebuilt for the optional task id.
- Task 3 resolves secondary-display input routing and focus through [ADR-0018](0018-m3-focus-and-display-input.md).
- Task 4 replaces the initial-size mapping with explicit resize ownership through [ADR-0019](0019-m3-resize-and-per-window-dpi.md).
- Task 5 resolves close through [ADR-0020](0020-m3-close-task.md): the shell detaches and hides the crosvm child window and calls `closeTask` instead of destroying the crosvm window.
