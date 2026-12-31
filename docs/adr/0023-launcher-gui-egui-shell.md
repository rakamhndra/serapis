# 0023 - Launcher GUI uses egui and lives in serapis-shell

- **Date:** 2026-12-21
- **Status:** Accepted
- **Superseded by:** [0039](0039-windows-winui3-shell.md) and [0040](0040-linux-relm4-gtk4-ui.md)
- **Decides:** the launcher toolkit, crate boundary, and MVP host control path

## Context

The alpha still asks everyday users to run `launcher.ps1`, watch the preflight output, start the session, and wait for `ready` before the shell opens.
[ADR-0006](0006-shell-egui.md) already selects `eframe`, `egui`, and `accesskit` through `serapis-shell`, and [ADR-0024](0024-diagnostics-bundle-contract.md) provides the host-side `serapis logs collect` command.
`serapis-shell` already owns the themed management window, the `serapis-cli` dependency, and the per-app task-window hosting, while a separate launcher crate would duplicate UI plumbing and change the package manifest.

## Decision

1. The launcher lives in `serapis-shell` as `launcher` and `launcher_ui` modules and becomes the default management view.
   No `serapis-launcher` crate or second GUI binary is added.
2. The toolkit remains the existing `eframe`, `egui`, and `accesskit` versions in `Cargo.lock`.
   No new dependency, license obligation, `unsafe` block, or direct `windows`/`windows-sys` crate is introduced.
3. The launcher orchestrates preflight, session start and stop, diagnostics collection, app listing, and APK installation through the sibling `serapis.exe` or `serapis` CLI with `--json`.
   The CLI owns the existing preflight script, detached supervisor startup, readiness wait, diagnostics archive, and APK upload logic.
4. The installed-apps Launch button pushes the package into the existing shell `launch_queue` and control path.
   It does not call `serapis app launch`, because CLI-launched tasks are not adopted by the shell, and no new RPC, `LaunchSpec`, boot property, supervisor flag, guest change, or crosvm patch is added.
5. The MVP shows a status card, a parsed preflight summary, Start, Stop, Collect Diagnostics, Open Data Folder, installed apps with Launch, and an Install APK path field with drag-and-drop support.
   The existing manual package and Screenshot controls stay under a collapsed Developer section so no shell capability is lost.
6. `tools/windows/launcher.ps1` becomes a thin compatibility wrapper that sets the runtime environment variables, optionally runs `serapis init --vendor`, and opens `serapis-shell.exe`.
   Preflight, session start, and readiness waiting move into the GUI; first-run image onboarding remains deferred to the wrapper's `-Vendor` option or `serapis init`.
7. All subprocess work runs on worker threads through channels, and session polling uses `state.json` once per second while the session is booting or restarting.
   The egui update loop never blocks on a subprocess or control call.

The MVP explicitly excludes the notification-area tray and Win32/COM hooks, the NSIS installer, the optional root toggle, the BYO ARM `bridge.img`, the microG Google layer, native file-dialog dependencies, and live guest diagnostics collection.
Those topics remain with their separate ADR-0026, ADR-0029, ADR-0030, and ADR-0031 tracks.

## Alternatives

A new `serapis-launcher` crate was rejected for the MVP because it would require explicit approval, a dependencies-row entry, duplicated theme and packaging work, and another integration path into the shell's existing launch queue.
Slint, Tauri, and WebView were rejected under ADR-0006 because they add a second UI stack or web runtime without removing the existing egui shell.
Calling `serapis_cli::commands::execute` directly from the UI thread was rejected because the functions print to stdout, may block for seconds, and cannot return structured errors to the GUI.
Adding `rfd` for a native file picker was rejected for the MVP because a path field plus egui drag-and-drop covers the APK trigger without a new dependency.
Doing native WHPX and CRT probes in Rust was rejected for this MVP because the existing `preflight-windows.ps1` already owns the authoritative checks.

## Consequences

- `docs/adr/README.md`, `docs/design/2026-12-07-material-you.md`, `docs/alpha/quickstart.md`, `docs/alpha/troubleshooting.md`, `tools/windows/launcher.ps1`, and the packaged `README.txt` wording are updated in the same change.
- The launcher has platform-neutral unit and integration tests for state mapping, action enablement, preflight parsing, app and diagnostics parsing, CLI argument specs, folder-opener selection, APK filtering, and worker-safe types.
- No contract API, dependency lockfile, `NOTICE`, `ATTRIBUTION.md`, image, or supervisor artifact changes.
- Follow-up work can add a native file picker, tray integration, and first-run image onboarding through their own accepted ADRs.
