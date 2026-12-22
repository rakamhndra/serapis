# 0033 - Shell console suppression, bounded in-app logs, loopback single-instance forwarding, and APK install deduplication

- **Date:** 2026-12-22
- **Status:** Accepted
- **Decides:** release console behavior, in-app log retention, single-instance IPC transport, and duplicate `.apk` request handling for `serapis-shell`
- **Related:** [0006](0006-shell-egui.md), [0023](0023-launcher-gui-egui-shell.md), [0024](0024-diagnostics-bundle-contract.md), and `DESIGN.md`

## Context

Release builds of `serapis-shell` are launched as Windows GUI applications, but the binary still uses the console subsystem.
That leaves a visible console window behind the launcher and lets stderr output target a handle that may not exist in a packaged GUI launch.
The shell also logs runtime events only to stderr, so everyday users cannot inspect launcher or VM events from the app when no console is attached.

A second double-click on the launcher or an `.apk` file association starts a second `serapis-shell` process today.
Without a lightweight single-instance path, the user gets multiple management windows and repeated `.apk` requests.
Adding a new crate such as `windows`, `windows-sys`, or `single-instance` would violate the workspace `std` only and `unsafe_code = "deny"` boundaries for this small coordination problem.

## Decision

1. `serapis-shell` applies `#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]` at the crate root so release builds use the Windows GUI subsystem while debug builds keep the console.
   Runtime log writes no longer rely on an attached stderr handle: events go to the in-app ring buffer, and stderr mirroring is skipped for Windows release builds.
2. The launcher exposes a bounded in-app Logs pane behind a `Show logs` setting that defaults to `false` and is hidden when disabled.
   The ring buffer is thread safe, keeps at most 500 entries and at most 128 KiB of UTF-8 text, evicts the oldest entries on overflow, and truncates a single oversized entry to the byte cap.
   The pane uses a flat monospace surface container with `Copy` and `Clear` actions, matching `DESIGN.md`; no separate console or log window is added.
   The UI caches the formatted snapshot behind a monotonic generation counter and registers a lightweight repaint callback only while the pane is visible, so worker log entries appear while the window is idle without per-frame re-formatting.
3. Single-instance forwarding uses `std::net` loopback TCP on `127.0.0.1` ports `47800..=47809` with the `SERAPIS_IPC_V1` magic prefix, a 200 ms connect and read timeout, and a 4,096 byte maximum line length.
   The wire commands are `SERAPIS_IPC_V1 FOCUS` and `SERAPIS_IPC_V1 INSTALL_APK\t<path>`, and a responder must reply `SERAPIS_IPC_V1 OK` before the caller treats it as an active Serapis instance.
   A second process exits with code `0` after a valid acknowledgement; otherwise the first free port is bound and a background listener thread starts before native window creation, delivering `Focus` or `InstallApk` events to the GUI and requesting a repaint once the `egui` context is available.
   If binding hits `AddrInUse` during a concurrent launch race, the binder probes that port once for a Serapis acknowledgement before moving to the next port.
   Each accepted connection is handled by a short-lived worker with the 200 ms timeout and at most 32 concurrent workers, so a slow peer or connect flood cannot stall the accept loop; transient accept errors are logged with a short backoff instead of spinning.
   Invocations with `--launch` skip forwarding so existing task-window launch scripts keep their behavior, and a non-`.apk` `--install-apk` argument is rejected before forwarding with exit code `2` and a best-effort pre-GUI report.
   If all ten ports are occupied by unrelated processes, the shell runs without IPC instead of failing.
   Malformed, non-UTF-8, oversized, timed-out, and closed sockets are rejected cleanly without panicking.
4. `.apk` install requests are deduplicated by canonicalized path, falling back to a normalized case-folded string on Windows when the path cannot be canonicalized yet.
   A duplicate request is ignored when the same path is still pending or was accepted within a five second TTL, and the ignored request is logged once to the in-app ring buffer.
   Releasing a finished or failed install clears both the pending entry and the TTL suppression so an explicit retry is accepted immediately.
5. The loopback protocol is local coordination only: it is not a public RPC method, carries no authentication, and binds only to the fixed machine-wide IPv4 loopback ports for a same-user desktop session.
   Multi-user host isolation and per-user tokens are out of scope for this alpha, and any local process that can reach those ports is trusted to at most focus the shell or stage an `.apk` path for user confirmation.

## Alternatives

- **Always use the Windows GUI subsystem.**
  Rejected because debug builds need the console for development and integration diagnostics.
- **Ship a separate console log window or tray log viewer.**
  Rejected because it adds a second window surface, more navigation, and copy controls outside the existing launcher; a flat in-app pane covers the alpha need.
- **Add `single-instance` or `windows-sys` for a named mutex or named pipe.**
  Rejected because loopback TCP covers focus and `.apk` forwarding with `std` only, keeps unit tests platform neutral, and avoids new crates and `unsafe`.
- **Deduplicate `.apk` requests by raw string equality.**
  Rejected because file associations and drag events can produce different separators, relative paths, or Windows letter case for the same file.

## Consequences

- Release Windows builds show no attached console, while debug builds keep console output for developers.
- The in-app Logs pane has bounded memory and renders only when enabled; clearing or copying logs acts on the same thread-safe buffer that runtime events write to.
- Single-instance IPC adds no crate, no `unsafe`, no `windows` dependency, and no RPC surface row; tests bind `127.0.0.1:0` ephemeral ports so Windows and Linux CI runs never collide.
- Occupied local ports degrade to running without IPC rather than blocking startup.
- All repository and UI text stays English and follows the minimal copy and surface rules in `DESIGN.md`.
