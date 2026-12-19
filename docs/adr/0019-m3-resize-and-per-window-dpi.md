# 0019 - M3 resize and per-window DPI

- **Date:** 2026-12-19
- **Status:** Accepted
- **Decides:** the Task 4 resize contract, resize ownership, per-window DPI policy and the runtime-display exception to [ADR-0017](0017-m3-host-task-windows.md)

## Context

Task 2 mapped each task to one host window and used distinct initial crosvm window areas to order scanouts, leaving resize ownership to Task 4.
Task 3 added focus synchronization and per-display touch input, so a snap or resize now needs to resize both the Win32 child window and the guest display that hosts the task.

The Windows presenter stretches the guest display into its child window, and the guest display keeps its own logical size and density until something changes them.
The pinned image exposes `IWindowManager.setForcedDisplaySize` and `IWindowManager.setForcedDisplayDensityForUser` for runtime display size and density overrides.
The pinned crosvm build already has the presenter and multi-display patches `0001`, `0002` and `0003`; Task 4 does not need a new VMM control message or a new crate.

## Decision

1. `serapis-agent-protocol::window` adds `WindowCommand::Resize { task_id, width, height, dpi }` and `ResizeState { task_id, display_id, width, height, dpi }`.
   The RPC method is `resizeTask`; the result accepts the same JSON-string envelope or object as `focusTask`.
   The result parser rejects zero, negative, non-integer and `i32`-overflowing dimensions or density.
2. `serapis app resize <task_id> --width <px> --height <px> --dpi <dpi>` is the CLI counterpart.
   Values are positive `i32` integers so the Java guest can parse them without overflow.
3. The shell owns the resize policy and the Win32 geometry.
   It tracks each attached task's physical client rectangle, moves the crosvm child immediately with `MoveWindow`, and sends one debounced `resizeTask` after the host size settles.
   The pinned bootstrap scanout handle mapping is never re-enumerated after a resize because window areas are no longer a stable ordering key.
4. The shell baseline for a task is the host client size recorded at attach and the pinned image base density `320` (`androidboot.lcd_density=320`).
   On attach the shell reconciles the baseline through the same debounced path, so restore and repeat cycles land on the same target.
5. The DPI policy keeps dp width constant by scaling density proportionally to the clamped width: `dpi = round(base_dpi * width / base_width)`.
   Width and height clamp to `160..=4096` and density clamps to `120..=640`.
   State is per task, restore returns to the task baseline, and debounce coalesces intermediate sizes to the latest desired target with a `150 ms` settle delay.
6. The shell sends `resizeTask` through one persistent non-blocking worker channel.
   Stale replies whose task detached, whose display changed or whose target is no longer desired are ignored, and a closed worker channel is reported and respawned with in-flight targets requeued.
7. The guest `WindowBridge` resolves `task_id` to its display from the `ActivityTaskManager` root task list, validates the same `160..=4096` px and `120..=640` dpi bounds at the guest trust boundary, then calls `IWindowManager.setForcedDisplaySize` and `IWindowManager.setForcedDisplayDensityForUser` through `ServiceManager.getService("window")` for the current user.
   It logs `WINDOWBRIDGE: resize_task task=... display=... width=... height=... dpi=...` and returns `ResizeState` as the accepted target echoed after both calls succeed; Android applies the configuration asynchronously.
   The agent declares `WRITE_SECURE_SETTINGS` under a `privapp-permissions` allowlist entry installed by `tools/m1/build-agent-image.sh`, and exposes `clearResize` for rollback (restoring the agent's previous applied target when present); task-close cleanup remains Task 5.
8. The guest never computes a resize target and never edits profiles, boot properties, `LaunchSpec` or supervisor arguments.
   The runtime display override is the single exception to the boot-property rule: it changes only the target display's forced size and density in the guest.
9. The debug input fixture declares configuration changes and logs `screenWidthDp`, `screenHeightDp`, `densityDpi`, view size and `onConfigurationChanged` under `INPUT_FIXTURE` so resize and density changes are observable from logcat.

## Alternatives

A new crosvm patch `0004` for a display resize control message was rejected because the presenter already stretches the guest surface and Android owns runtime display size and density through `IWindowManager`.
A new Rust crate for resize coordination was rejected because the policy is a small pure module in `serapis-shell::tasks` and the guest side stays in `guest/agent`.
Re-enumerating crosvm windows by client area after every resize was rejected because snapping changes the areas and would break the bootstrap scanout ordering.

## Consequences

- `docs/reference/control-api.md`, `docs/reference/cli.md` and `docs/reference/boot-properties.md` record `resizeTask`, `app resize` and the runtime-display exception.
- The guest agent APK, fixture APKs and `system_new.img` must be rebuilt for Task 4; `product_new.img` stays unchanged.
- crosvm stays on patches `0001`, `0002` and `0003`, with no new patch and no rebuild divergence.
- `profiles/`, `LaunchSpec` and supervisor arguments are unchanged.
- [ADR-0017](0017-m3-host-task-windows.md) Task 4 resize ownership and [ADR-0018](0018-m3-focus-and-display-input.md) focus/input contracts compose with this decision.
- Task 5 resolves task-close display cleanup through [ADR-0020](0020-m3-close-task.md), which calls `clearResize` before the `stopApp` path.
