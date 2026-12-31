# 0039 - Windows host UI uses WinUI 3 through windows-reactor with Win32 task windows and a self-contained runtime

- **Date:** 2026-12-30
- **Status:** Accepted
- **Decides:** the Windows v0.6.0-alpha host UI toolkit, tray ownership, launcher window contract, self-contained Windows App SDK runtime, Windows 10 delay-load linker arguments, and native Win32 task-window boundary
- **Related:** [0006](0006-shell-egui.md), [0023](0023-launcher-gui-egui-shell.md), [0037](0037-scrcpy-multi-window-orchestrator.md), [0040](0040-linux-relm4-gtk4-ui.md), [Spike S1](../research/2026-12-29-winui3-reactor-spike.md), and [Spike S3](../research/2026-12-29-headless-scanout-spike.md)

## Context

The egui/eframe M3 Expressive launcher recorded in [ADR-0006](0006-shell-egui.md) and [ADR-0023](0023-launcher-gui-egui-shell.md) is replaced for v0.6.0-alpha.
`windows-reactor` 0.101.0 is Microsoft-maintained preview software under MIT OR Apache-2.0 with MSRV 1.95 and pins Windows App SDK 2.6.4.
Spike S1 proved that a self-contained runtime plus the Windows 10 22H2 delay-load fix starts a dark WinUI 3 window and a `NotifyIcon` tray declaration on this host.
`windows-reactor` provides a built-in `NotifyIcon` tray, pickers, drag-and-drop, virtualization, dark theme through `WindowVisuals` constraints and `maximizable(false)`, and raw HWND access through `ComponentContext::run_window`, but it has no child-HWND embedding API.
The Phase 1 egui adapter seam is already extracted, so the controller, `Wake`, `palette`, `launcher_state`, and `hint` logic are toolkit-neutral.
Per-app Android task windows already rely on the Win32 host-window and `attach_window` path in `crates/serapis-vmm-control`.

## Decision

1. The Windows shell UI uses `windows-reactor` 0.101.0 with `windows-pickers` 0.101.0 enabled through its `reactor` feature, and `windows-reactor-setup` 0.101.0 as a build dependency to stage a self-contained Windows App SDK 2.6.4 runtime.
   `windows-reactor` and its companion crates are pinned to the exact version because the API is preview.
2. The Windows build script stages the self-contained runtime and adds `/DELAYLOAD:api-ms-win-appmodel-runtime-l1-1-5.dll` plus `delayimp.lib` as binary link arguments so the binary starts on Windows 10 22H2.
3. Per-app Android task windows stay native Win32 host windows implemented in `serapis-vmm-control`, with no child-HWND interop into the WinUI 3 process and no crosvm or `LaunchSpec` change.
4. The resident core is tray-first through `NotifyIcon`, with a tray menu that opens the launcher, exposes one dynamic start or stop action, and quits.
   The launcher opens from the tray or first run as a fixed 4:3, non-maximizable window with standard Windows title-bar Minimize and Close buttons, a dark default, minimal copy, and delayed hover hints through the toolkit-neutral `DelayedHover` policy; the launcher header and content do not duplicate those window buttons.
   Minimizing the launcher from the title bar hides it to the tray, and closing the launcher from the title-bar Close button, Alt+F4, or `WM_CLOSE` stops the session and exits the process.
5. The workspace MSRV is raised to 1.95 for `windows-reactor`, and egui/eframe and the M3 Expressive host UI are removed rather than kept as a second stack.

## Alternatives

- **Embed Win32 task windows as children of the WinUI 3 process through Composition or child-HWND interop.**
  Rejected because it adds risk and `unsafe` code, would require a crosvm patch, and competes with the proven toolkit-independent Win32 host-window boundary.
- **Keep egui on Windows 10 only.**
  Rejected because it forces a permanent dual UI stack and keeps the M3 Expressive host modules that v0.6.0-alpha removes.
- **Use a framework-dependent Windows App SDK runtime.**
  Rejected because it fails on Windows 10 without the delay-load and self-contained staging that Spike S1 verified.
- **Use the raw `windows` crate directly for WinUI 3.**
  Rejected because it loses the XAML features and safe component model that `windows-reactor` supplies and pushes `unsafe` into Serapis shell code.
- **Track `windows-reactor` by a loose version range.**
  Rejected because preview releases can change the API and linker contract between patches.

## Consequences

- The self-contained runtime DLL tree and locale/resource directories are staged beside the executable, about 136 MB in the debug spike.
- Builds need network access or a pre-seeded NuGet cache, and the staging download currently needs retry or resume handling for flaky transfers.
- Windows 10 builds depend on the two delay-load linker arguments, so they belong in the build script and a startup smoke check.
- Preview API churn is confined to the Windows adapter module because the controller, palette, launcher state, hint, and wake seam stay toolkit-neutral.
- Win32 task windows remain toolkit-independent and require no crosvm patch or `LaunchSpec` change.
