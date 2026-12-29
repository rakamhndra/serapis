# 0040 - Linux host UI uses relm4 0.11 with gtk4 0.11.5 and libadwaita 0.9.2

- **Date:** 2026-12-30
- **Status:** Accepted
- **Decides:** the Linux v0.6.0-alpha host UI toolkit, feature subset, tray path, shared toolkit-neutral controller reuse, and Phase 2 to Phase 5 removal plan
- **Related:** [0006](0006-shell-egui.md), [0023](0023-launcher-gui-egui-shell.md), and [0039](0039-windows-winui3-shell.md)

## Context

Phase 0 research verified that `relm4` 0.11.0 requires `gtk4 ^0.11.2` and optional `libadwaita ^0.9.1`, while `libadwaita` 0.9.2 requires `gtk4 ^0.11`, giving an effective MSRV of 1.93.
`relm4` uses the `libadwaita` feature plus a `gnome_XX` preset such as `gnome_45` for the GTK widget and styling baseline.
GNOME has no native tray without StatusNotifierItem/AppIndicator, and GTK4 has no toplevel aspect-ratio API.
The Linux M1 shell is paused because there is no local KVM/GPU host for runtime acceptance.
[ADR-0039](0039-windows-winui3-shell.md) replaces the egui/eframe Windows UI, and keeping egui only on Linux would leave a second UI stack and the M3 Expressive rendering modules in the repository.

## Decision

1. The Linux host UI uses `relm4` 0.11.0 with `gtk4` 0.11.5 and `libadwaita` 0.9.2, with `relm4` features `libadwaita` and `gnome_45` as the baseline preset or the chosen preset, behind a target-gated Linux UI module.
2. The Linux host UI reuses the shared toolkit-neutral controller, `launcher_state`, `palette`, `hint`, and `wake` seam extracted in Phase 1.
3. The Linux tray uses StatusNotifierItem, with `ksni` as a candidate whose dependency approval belongs to Phase 5.
4. Linux views and the Linux CI compile gate land in Phase 5, and system GTK/libadwaita versus Flatpak runtime packaging is decided in Phase 5.
5. egui/eframe and the M3 Expressive rendering modules are removed from the repository in Phase 2 rather than kept as a second stack, which supersedes [ADR-0006](0006-shell-egui.md) and [ADR-0023](0023-launcher-gui-egui-shell.md) together with [ADR-0039](0039-windows-winui3-shell.md).

## Alternatives

- **Keep egui on Linux.**
  Rejected because it creates a second UI stack and conflicts with the v0.6.0-alpha requirement to remove the M3 Expressive host UI.
- **Use `tray-icon` default features with GTK3/AppIndicator.**
  Rejected because it pulls in a second GTK3 dependency alongside GTK4.
- **Use a web or WebView UI.**
  Rejected for the same reasons recorded in [ADR-0006](0006-shell-egui.md) about frame delivery and an extra web runtime.
- **Call raw GTK C FFI directly.**
  Rejected because the workspace `unsafe_code = "deny"` policy keeps `unsafe` out of shell UI code.

## Consequences

- The Linux shell binary has a temporary no-UI or gated placeholder between Phase 2 and Phase 5.
- The honest GNOME tray limitation and the Wayland aspect-ratio caveat are documented instead of hidden.
- Linux runtime acceptance still requires a non-nested KVM/GPU host, so Phase 5 carries the compile gate and runtime validation separately.
