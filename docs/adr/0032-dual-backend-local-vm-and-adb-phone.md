# 0032 - Dual backend model: local AOSP VM and ADB phone

- **Date:** 2026-12-23
- **Status:** Accepted
- **Decides:** the unified launcher backend model, capability and readiness contracts, unlimited concurrent phone windows with one audio/clipboard owner, the local VM image hosting target, the on-demand scrcpy setup boundary, and dual-mode `--install-apk`
- **Related:** [0023](0023-launcher-gui-egui-shell.md), [0033](0033-shell-console-logs-single-instance.md), [0034](0034-unified-setup-nsis-channel-v2.md), [0035](0035-byo-phone-tool-boundary-and-pairing.md), [0036](0036-shortcut-ownership-and-cleanup.md), and `DESIGN.md`

## Context

Serapis v0.5 serves two backends from one launcher: the local custom AOSP VM and the user's own Android phone over ADB and scrcpy.
The v0.4 alpha models the choice as a persisted `LauncherMode` and draws separate ad hoc controls for each mode, but it has no single capability or readiness contract for app rows, shortcuts, APK installation, or window limits.
The v0.5 plan also locks several decisions that must be written down before the download, pairing, scrcpy, and APK code lands in PR-11 through PR-14.
Those decisions cover the Cloudflare R2 channel hosting target, the on-demand scrcpy tool download, unlimited concurrent phone windows, and the dual-mode `--install-apk` path.

## Decision

1. The launcher uses one pure backend model in `crates/serapis-shell/src/backend.rs`.
   `BackendKind` has two values, `LocalVm` and `AdbPhone`, and maps one-to-one with the persisted `LauncherMode` values `custom_aosp` and `my_phone`.
   `BackendCapabilities` records `auto_start_menu_shortcuts`, `manual_pin_shortcuts`, `supports_apk_install`, `supports_virtual_display`, and `max_concurrent_windows`, while `SetupReadiness` and `AppItem` expose honest setup state and unified app rows to the UI.
   The module is pure state and conversion logic with no filesystem, network, process, or UI calls, so it tests on Windows and Linux without a phone or VM.
2. Capability contract by backend:
   - `LocalVm` auto-syncs Start Menu shortcuts (`auto_start_menu_shortcuts = true`) and leaves manual phone pinning off, matching [ADR-0036](0036-shortcut-ownership-and-cleanup.md).
   - `AdbPhone` never creates automatic Start Menu shortcuts (`auto_start_menu_shortcuts = false`), allows explicit manual pins (`manual_pin_shortcuts = true`), supports APK installation, and supports virtual displays through scrcpy `--new-display`.
   - `AdbPhone` allows unlimited concurrent app windows: no `max 3` hard cap exists, `max_concurrent_windows` is `None`, and the launcher shows the live active window count.
   - One session owns host audio and clipboard at a time (`AUDIO_CLIPBOARD_OWNERS = 1`); opening more phone windows never creates a second audio or clipboard owner.
   - `supports_apk_install` is `true` for both backends.
3. The `LocalVm` image hosting target is a Cloudflare R2 HTTPS endpoint reached through the existing channel v2 manifest plus HTTP Range resume transport, with a local `Import image` fallback for user-supplied images.
   PR-11 implements the `Import image` fallback and R2 channel use without adding an HTTP client crate; the existing system `curl` transport and provenance rules stay in force.
4. The `AdbPhone` one-click setup path in PR-11 fetches the official `scrcpy-win64-v5.1.zip` asset on demand and verifies its pinned SHA-256 digest before extraction; the archive includes `adb 37.0.4` and matches the minimum versions in [ADR-0035](0035-byo-phone-tool-boundary-and-pairing.md).
   A `Locate folder` fallback remains for users who already have their own `adb >= 37.0.4` and `scrcpy >= 5.1`, and Serapis still does not put these tools in the installer payload.
   This decision amends the no-download boundary in [ADR-0035](0035-byo-phone-tool-boundary-and-pairing.md) for v0.5: downloads are on-demand, digest verified, and avoidable.
5. The existing `--install-apk <path>` entry point and its `.apk` validation, single-instance IPC forwarding, and `ApkDedup` stay unchanged.
   In `LocalVm` mode it uses the current supervisor install path; in `AdbPhone` mode PR-12 extends the same accepted request to `adb install -r`, so both backends share one install request contract and dedup window.
6. PR-10 implements only the brand asset sync, the emerald/mint `DESIGN.md` and `theme.rs` update with pure painter primitives, this ADR, the pure backend module, the landscape bento launcher layout with honest pending states, and cross-platform tests.
   PR-10 does not implement the Cloudflare R2 or scrcpy HTTP download, live `adb pair` or `adb connect`, scrcpy window spawning, live `.lnk` creation, or `adb install -r`; those land in PR-11 through PR-14.
   PR-10 adds no Rust crates, no `unsafe` code, and no RPC methods.

## Alternatives

- **Keep separate ad hoc mode flags in `window.rs` and `launcher_ui.rs`.**
  Rejected because shortcut ownership, APK install, and future phone tools need one capability contract that can be tested without rendering.
- **Cap phone mode at three concurrent windows.**
  Rejected because the user's phone apps should open as many windows as the host can show; the single audio and clipboard owner protects host resources without an arbitrary window cap.
- **Bundle scrcpy and adb in the installer payload.**
  Rejected because the installer stays small and per-user, and the upstream tools stay out of the Serapis payload; on-demand SHA-256 verified download plus `Locate folder` covers both online and offline users.
- **Add an HTTP client crate for the R2 image endpoint.**
  Rejected because the workspace already uses the system `curl` transport with argv only, and PR-10 adds no dependencies.
- **Install phone APKs through a new RPC method.**
  Rejected because the existing `--install-apk` path, IPC forwarding, and dedup already define one request boundary that can dispatch to `adb install -r`.

## Consequences

- The launcher has one backend and capability vocabulary for Settings, Setup, Home, shortcuts, and APK installation.
- AdbPhone mode promises unlimited concurrent windows while still guaranteeing one audio and clipboard owner; the UI shows the active window count instead of a hidden cap.
- v0.5 has written targets for R2 image hosting, on-demand scrcpy v5.1 setup, and dual-mode APK install before the implementation PRs start.
- PR-10 ships no fake download progress, no fake phone apps, and no enabled Connect or Pair Phone controls before the real flows exist.
- The tool download boundary in ADR-0035 is explicitly amended for v0.5 rather than silently changed.
