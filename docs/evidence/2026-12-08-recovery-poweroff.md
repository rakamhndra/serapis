# Recovery after a forced power-off (acceptance row 10)

Date: 2026-12-08
Host: Windows 10 22H2 (build 19045), WHPX, crosvm `80376d9`; guest agent `0.1.0`.
Package: `dist/serapis-0.1.0-alpha-win-x64` from the portable zip.

## Method

1. `serapis session start` on the agent-injected disk; `status --json` reached
   `{"state":"ready","agent":{"boot_state":"ready"}}` (supervisor pid 4084).
2. A hard power-off: `taskkill /F /IM crosvm.exe`. All four crosvm processes were terminated at
   once (PIDs 9812, 7080, 8480, 5000).
3. `status --json` sampled every five seconds, then a screenshot, then a graceful stop.

## Result

| Time after the kill | State |
|---|---|
| 0 s to ~15 s | `booting` (the supervisor noticed the dead guest and restarted it) |
| ~23 s | `ready` again; same supervisor pid 4084, `updated_ms` advanced once |
| after recovery | `app shot com.android.settings` returned `{"bytes":650843}`, so the guest agent works |
| stop | `stopping`, then `state: stopped`; no `crosvm` remains |

The supervisor did not need a new `init` or a manual restart, and it never reported `ready` while
the guest was dead. **Row 10 passes.**

## History

| Date | Change |
|---|---|
| 2026-12-08 | Killed all crosvm processes; the supervisor restarted the guest and `status` returned to `ready` in ~23 s. |
