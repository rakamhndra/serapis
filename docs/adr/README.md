# Architecture Decision Records

Decisions that affect the architecture, licensing, or project process are recorded here as
ADRs: short, permanent notes that explain **why** something was decided, not only what was
decided.

The design document answers "how the system works". An ADR answers "why not another way".

## Index

| # | Title | Status |
|---|---|---|
| [0001](0001-record-architecture-decisions.md) | Recording architecture decisions | Accepted |
| [0002](0002-license-apache-2.0.md) | Apache-2.0 license | Accepted |
| [0003](0003-developer-first.md) | First user: developer | Accepted |
| [0004](0004-hvc-control-channel.md) | Control channel uses virtio-console, not vsock | Accepted; physical port count amended by [0010](0010-console-port-layout.md) |
| [0005](0005-snapshot-as-separate-mode.md) | Snapshot as a separate mode | Accepted |
| [0006](0006-shell-egui.md) | Shell uses egui, not Tauri | Superseded by [0039](0039-windows-winui3-shell.md) and [0040](0040-linux-relm4-gtk4-ui.md) |
| [0007](0007-window-ownership.md) | Guest window ownership | Accepted for Windows/WHPX (Path A + 2D presenter); Linux/KVM undecided |
| [0008](0008-network-mechanism.md) | User-mode networking mechanism for v1 | Accepted for the Linux path; Q2, Q4, Q6 deferred to v1.5; Windows path stays closed |
| [0009](0009-host-sensors-service.md) | Host sensors service for the Cuttlefish guest | Proposed; M0 implementation reaches `sys.boot_completed` |
| [0010](0010-console-port-layout.md) | Virtio-console layout uses twenty ports | Accepted |
| [0011](0011-m1-scope-after-m0.md) | M1 scope and entry conditions after M0 | Accepted; Linux-only scope amended by [0013](0013-windows-first-v0.1.0-alpha.md) |
| [0012](0012-rpc-wire-format.md) | RPC wire format over `hvc3` | Accepted |
| [0013](0013-windows-first-v0.1.0-alpha.md) | Windows is the v0.1.0-alpha target | Accepted |
| [0014](0014-windows-transport.md) | Windows transport: named pipes and loopback TCP | Accepted (2026-12-07); one-frame Windows round trip passes |
| [0015](0015-windows-audio.md) | No audio flag is sent on Windows; the guest's card state is not established | Superseded by [ADR-0028](0028-windows-audio-transport.md) |
| [0016](0016-m3-window-bridge-prototype.md) | M3 WindowBridge prototype: display targeting | Accepted |
| [0017](0017-m3-host-task-windows.md) | M3 host task windows and the fixed scanout pool | Accepted |
| [0018](0018-m3-focus-and-display-input.md) | M3 focus synchronization and per-display touch input | Accepted |
| [0019](0019-m3-resize-and-per-window-dpi.md) | M3 resize and per-window DPI | Accepted |
| [0020](0020-m3-close-task.md) | M3 close task and window cleanup | Accepted |
| [0021](0021-m3-taskbar-icons.md) | M3 taskbar identity and per-app window icons | Accepted |
| [0022](0022-m3-runtime-stats.md) | M3 runtime stats and surface leak telemetry | Accepted |
| [0023](0023-launcher-gui-egui-shell.md) | Launcher GUI uses egui and lives in serapis-shell | Superseded by [0039](0039-windows-winui3-shell.md) and [0040](0040-linux-relm4-gtk4-ui.md) |
| [0024](0024-diagnostics-bundle-contract.md) | Diagnostics bundle contract | Accepted |
| [0025](0025-guest-image-repack-provenance.md) | Official guest image repack, provenance, and filesystem | Accepted; `aosp-ci-mirror` provenance amended by [0038](0038-aosp-ci-mirror-vendor-zip-channel.md) |
| [0026](0026-per-user-nsis-windows-installer.md) | Per-user NSIS Windows installer | Accepted; installer pages, setup mode, and tray autostart amended by [0034](0034-unified-setup-nsis-channel-v2.md) and [0042](0042-two-option-installer-and-runtime-payload.md) |
| [0028](0028-windows-audio-transport.md) | Windows audio reuses crosvm's vhost-user virtio-snd and win_audio; no second transport or unsafe crate | Accepted |
| [0032](0032-dual-backend-local-vm-and-adb-phone.md) | Dual backend model: local AOSP VM and ADB phone | Accepted |
| [0033](0033-shell-console-logs-single-instance.md) | Shell console suppression, bounded in-app logs, loopback single-instance forwarding, and APK install deduplication | Accepted |
| [0034](0034-unified-setup-nsis-channel-v2.md) | Slim branded NSIS installer, unified setup modes, channel v2 provenance, and safe image deletion | Accepted |
| [0035](0035-byo-phone-tool-boundary-and-pairing.md) | BYO Phone tool boundary, version detection, and wireless pairing validators | Accepted; tool download boundary amended by [0032](0032-dual-backend-local-vm-and-adb-phone.md); app branding environment and icon contract amended by [0043](0043-app-label-icon-identity.md) |
| [0036](0036-shortcut-ownership-and-cleanup.md) | Shortcut ownership contract, manifest-tracked planner, and safe cleanup | Accepted; shortcut icon paths and identity cache cleanup amended 2026-12-30 by [0043](0043-app-label-icon-identity.md) |
| [0037](0037-scrcpy-multi-window-orchestrator.md) | Scrcpy 5.1+ multi-window orchestrator and launcher UX contract | Accepted; window icon, label source, and child environment amended 2026-12-30 by [0043](0043-app-label-icon-identity.md) |
| [0038](0038-aosp-ci-mirror-vendor-zip-channel.md) | AOSP CI mirror vendor zip channel | Accepted |
| [0039](0039-windows-winui3-shell.md) | Windows host UI uses WinUI 3 through windows-reactor with Win32 task windows and a self-contained runtime | Accepted |
| [0040](0040-linux-relm4-gtk4-ui.md) | Linux host UI uses relm4 0.11 with gtk4 0.11.5 and libadwaita 0.9.2 | Accepted; Phase 5 implementation details amended 2026-12-30 |
| [0041](0041-tray-resident-shell-and-lazy-aosp.md) | Tray-resident shell and lazy AOSP start | Accepted |
| [0042](0042-two-option-installer-and-runtime-payload.md) | Two-option installer and self-contained Windows App SDK runtime payload | Accepted |
| [0043](0043-app-label-icon-identity.md) | App label and icon identity | Accepted |

Numbers 0027 and 0029-0031 are reserved and intentionally absent ([ADR-0038](0038-aosp-ci-mirror-vendor-zip-channel.md)).

## Creating a new ADR

1. Copy the structure from the last ADR, next number.
2. Fill in the sections: **Context**, **Decision**, **Consequences**.
3. Status: `Proposed` -> `Accepted` or `Rejected`. An accepted ADR is not deleted; if it
   changes, write a new ADR that supersedes it.
4. Add a row to the table above.
5. Include it in the same pull request as the change it supports.
