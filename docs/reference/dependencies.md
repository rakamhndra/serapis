# Approved dependencies

The dependency policy in the [M1 plan](../plans/2026-12-01-m1-single-window.md) (§2) says every
third-party crate has to be named in an ADR or in this directory before it is added. This file
is that register. Add a row in the same commit that adds the dependency.

Rules:

1. A crate is listed before `Cargo.toml` uses it.
2. The license must be MIT, Apache-2.0, or a compatible dual license. See the component
   license matrix in [design §9.1](../design/2026-12-01-serapis-design.md).
3. No crate may pull in a second networking stack. The network path is decided by
   [ADR-0008](../adr/0008-network-mechanism.md).
4. `unsafe` stays out of these crates. Only `serapis-vmm-control` may use it, and only with
   `#![allow(unsafe_code)]` and a written reason.

| Crate | Version | License | Used by | Reason |
|---|---|---|---|---|
| `serde` | 1.0 | MIT or Apache-2.0 | `serapis-core` and later crates | derive `Deserialize` for profiles and RPC types |
| `serde_json` | 1.0 | MIT or Apache-2.0 | `serapis-core` and later crates | the profile files and the RPC payloads are JSON |
| `thiserror` | 2.0 | MIT or Apache-2.0 | `serapis-core` and later crates | named error variants without hand-written `Display` |
| `proptest` | 1 | MIT or Apache-2.0 | `serapis-core` dev-dependency | property tests over event sequences in the state machine |
| `sha2` | 0.10 | MIT or Apache-2.0 | `serapis-provision`, `xtask` | SHA-256 of a downloaded image, compared with the channel `id`, and release digest checks |
| `clap` | 4 | MIT or Apache-2.0 | `serapis-cli` | the command surface is declared, not hand-parsed |
| `tokio` | 1 | MIT | `serapis-supervisor` and later crates | the async runtime: a paused clock in tests and the supervisor loop |
| `getrandom` | 0.3 | MIT or Apache-2.0 | `serapis-supervisor` | random session token generation for the control handshake |
| `base64` | 0.22 | MIT or Apache-2.0 | `serapis-cli`, `serapis-agent-protocol` | decode the base64 PNG that `getScreenshot` returns and the base64 BGRA `getAppIcon` payload |
| `winresource` | 0.1.34 | MIT | `serapis-shell`, `serapis-cli` (Windows-only build dependency) | embed the Serapis PE icon and version metadata in shipped executables |
| `windows-reactor` | 0.101 | MIT or Apache-2.0 | `serapis-shell` (Windows-only) | WinUI 3 shell per [ADR-0039](../adr/0039-windows-winui3-shell.md) |
| `windows-reactor-setup` | 0.101 | MIT or Apache-2.0 | `serapis-shell` (Windows-only build dependency) | self-contained Windows App SDK runtime per [ADR-0039](../adr/0039-windows-winui3-shell.md) |
| `windows-pickers` | 0.101 | MIT or Apache-2.0 | `serapis-shell` (Windows-only) | native file pickers via the reactor feature per [ADR-0039](../adr/0039-windows-winui3-shell.md) |
| `apk-info` | 1.1.1 | Apache-2.0 | `serapis-shell` | APK manifest/resources label and icon parsing for phone app identity per [ADR-0043](../adr/0043-app-label-icon-identity.md) |
| `gtk4` | 0.11.5 | MIT | `serapis-shell` (Linux-only) | GTK 4 widgets and `glib` timeout loop per [ADR-0040](../adr/0040-linux-relm4-gtk4-ui.md) |
| `libadwaita` | 0.9.2 | MIT | `serapis-shell` (Linux-only) | Adwaita application window, dark color scheme, and GNOME 45 / libadwaita 1.4 baseline per [ADR-0040](../adr/0040-linux-relm4-gtk4-ui.md) |
| `relm4` | 0.11.0 | Apache-2.0 OR MIT | `serapis-shell` (Linux-only) | Linux host UI component runtime with features `libadwaita` and `gnome_45` per [ADR-0040](../adr/0040-linux-relm4-gtk4-ui.md) |
| `tray-icon` | 0.29.0 | MIT OR Apache-2.0 | `serapis-shell` (Linux-only) | StatusNotifierItem tray via `default-features = false, features = ["ksni"]` to avoid the GTK3/libappindicator stack; transitive `ksni` 0.3.9 is Unlicense (approved exception in [ADR-0040](../adr/0040-linux-relm4-gtk4-ui.md)) |
