# 0018 - M3 focus synchronization and per-display touch input

- **Date:** 2026-12-18
- **Status:** Accepted
- **Decides:** the Task 3 focus contract and multi-display input routing

## Context

Task 2 left focus and pointer input on secondary displays unresolved. crosvm on Windows already creates one touchscreen event device per `--input multi-touch` entry and routes events by `window.scanout_id()` through `EventDeviceIds::PerScanoutDevices`, but Serapis emitted only one device.

crosvm's Windows device setup only inherited display dimensions for touchscreen index 0; later devices fell back to 1280x1024. Android 17 InputReader did not infer display associations for the three crosvm touchscreens: Gate 1 showed all three bound to display 0.

The platform exposes permission-gated `addUniqueIdAssociationByDescriptor` on the input service, checked by `ASSOCIATE_INPUT_DEVICE_TO_DISPLAY`. The system-signed Serapis agent can associate each crosvm touchscreen descriptor with the matching display unique ID at boot.

## Decision

1. `LaunchSpec.display_inputs` carries the display count from the CLI through the supervisor. Windows emits one `--input multi-touch[path=display]` per display.
2. crosvm patch `0003-windows-per-scanout-touch-device.patch` derives missing touch axis dimensions for every scanout from its GPU display parameters.
3. `guest/agent` adds `ASSOCIATE_INPUT_DEVICE_TO_DISPLAY` and binds each `Crosvm Virtio Multitouch Touchscreen N` to the Nth guest display by descriptor at boot.
4. `serapis-agent-protocol::window` adds `WindowCommand::Focus` and `FocusState`. The agent RPC method is `focusTask`; an absent `task_id` queries the focused task and display, while a positive id focuses that task and confirms the focused state.
5. `serapis app focus [task_id]` is the CLI counterpart.
6. The shell watches the Win32 foreground viewport and sends one `focusTask` when it changes to another registered task. It polls guest focus and activates the matching host window without echoing a focus command.
7. On host focus, the shell attaches its thread input queue to the crosvm child window, calls `SetFocus`, and detaches again so key messages reach crosvm's keyboard WndProc.
8. Keyboard remains one global crosvm keyboard; Android routes keys to the focused task. IME remains the accepted ADR-0007 limitation.

## Consequences

- `docs/reference/control-api.md`, `cli.md`, and `crosvm-flags.md` record the new method, CLI command, and repeated input flag.
- The agent APK and system image need rebuilding for focus RPC and touchscreen association.
- crosvm requires `0001`, `0002`, and `0003`.
- Secondary touch and keyboard focus are verified on displays 0, 2, and 3; focus changes only from guest UI not caused by a registered task remain polled, not event-streamed.
- Per-window resize and DPI policy reuse the same display host and focus target through [ADR-0019](0019-m3-resize-and-per-window-dpi.md).
