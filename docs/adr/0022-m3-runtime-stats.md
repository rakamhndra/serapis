# 0022 - M3 runtime stats and surface leak telemetry

- **Date:** 2026-12-19
- **Status:** Accepted
- **Decides:** the Task 7 `getRuntimeStats` diagnostics contract and the surface-leak sampling boundary

## Context

The Task 7 exit gate is no surface leak in `dumpsys SurfaceFlinger` across eight windows for thirty minutes.
The agent already runs `dumpsys SurfaceFlinger --list` inside `closeTask`'s `close_verify` for the closed package, but no RPC exposes a layer count or a guest memory reading.
The developer bridge (`serapis dev adb`) is a stub and its guest loopback path is deferred, so the host has no adb path into the guest.
The pinned image gives the system-signed agent `dumpsys` access; `close_verify` already records `surface_exit=0` and `queries_ok=true`.

## Decision

1. `serapis-agent-protocol::rpc` adds `Method::GetRuntimeStats` (wire name `get_runtime_stats`).
   `serapis-agent-protocol::stats` adds `RuntimeStats { surface_layers, mem_avail_kb }` and `parse_runtime_stats`, which accepts a JSON-string envelope or an object and rejects missing, mistyped or out-of-range fields.
2. `serapis dev stats [--json]` is the CLI counterpart; it maps to `getRuntimeStats` and prints the parsed `RuntimeStats`.
3. The guest `RuntimeStats` counts the non-blank lines of `dumpsys SurfaceFlinger --list` and reads `ActivityManager.MemoryInfo.availMem / 1024`.
   `Commands` serves `get_runtime_stats` with no new permission, rejects a non-zero exit or `Permission Denial`, rejects an empty layer list, and logs `WINDOWBRIDGE: runtime_stats surface_layers=... mem_avail_kb=...`.
4. The Task 7 probe samples `serapis dev stats --json` every 120 s during the 30-minute soak and asserts the layer count stays within the baseline band, the least-squares slope stays at or below +0.5 layers/hour, the count returns near the pre-launch baseline after every close-all, and the post-relaunch baseline stays within 4 layers of the first wave.
5. `profiles/`, `LaunchSpec`, supervisor arguments and crosvm patches are unchanged; crosvm stays on `0001`, `0002` and `0003`.
   No new Rust crate is added.

## Alternatives

Using the existing `close_verify` log alone was rejected because it proves only that a closed package has no layer, not that the total SurfaceFlinger layer count stays flat over thirty minutes.
Reaching the guest through `serapis dev adb` was rejected because that path is a stub and the guest loopback bridge is not implemented.
Returning the full `dumpsys SurfaceFlinger` text was rejected because the probe needs two numbers, not a multi-megabyte reply near the 1 MiB frame limit.

## Consequences

- `docs/reference/control-api.md` and `docs/reference/cli.md` record `getRuntimeStats` and `dev stats`.
- The guest agent APK, `system_new.img`, `vbmeta_system.img` and `gpt-agent.raw` are rebuilt for the new handler; `product_new.img` and `crosvm.exe` stay unchanged.
- Task 7 can sample SurfaceFlinger layer counts and guest available memory without adb.
