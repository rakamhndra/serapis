# Material You reference (superseded)

This document is superseded by [DESIGN.md](../../DESIGN.md) for all host UI work.
[ADR-0039](../adr/0039-windows-winui3-shell.md) replaced the egui/eframe Material 3 Expressive Windows UI with native WinUI 3, and [ADR-0040](../adr/0040-linux-relm4-gtk4-ui.md) set the Linux relm4/GTK4/libadwaita stack; both supersede [ADR-0006](../adr/0006-shell-egui.md) and [ADR-0023](../adr/0023-launcher-gui-egui-shell.md).
The old purple baseline tokens, Windows accent HCT generation, bundled fonts/icons, and custom spring motion are historical and must not be used.
Use the fixed emerald/mint and charcoal roles and native toolkit typography defined in [DESIGN.md](../../DESIGN.md) and [palette.rs](../../crates/serapis-shell/src/palette.rs).
