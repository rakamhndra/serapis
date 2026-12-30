# 0036 - Shortcut ownership contract, manifest-tracked planner, and safe cleanup

- **Date:** 2026-12-23
- **Status:** Accepted; shortcut icon paths and identity cache cleanup amended 2026-12-30 by [0043](0043-app-label-icon-identity.md)
- **Decides:** which mode creates Start Menu and Desktop shortcuts, how Serapis tracks ownership, what cleanup may delete, the per-app AppUserModelID format, and NSIS uninstall folder alignment
- **Related:** [0034](0034-unified-setup-nsis-channel-v2.md), [0035](0035-byo-phone-tool-boundary-and-pairing.md), [0026](0026-per-user-nsis-windows-installer.md), [0021](0021-m3-taskbar-icons.md), and `DESIGN.md`

## Context

Custom AOSP apps and phone apps can both be pinned by users, but the two modes have different ownership expectations.
Custom AOSP apps belong to the local VM image, so their shortcuts can stay in sync with the installed app list and should disappear when that image is deleted or the user leaves Custom AOSP mode.
My Phone apps belong to the user's own device and the user's own shell, so Serapis must never create or remove shortcuts for them without an explicit user action.
A cleanup implementation that scans and deletes everything under a Start Menu folder risks removing unrelated user `.lnk` files, so ownership needs an explicit manifest and a narrow deletion boundary.

## Decision

1. Custom AOSP mode auto-syncs installed app shortcuts inside `Start Menu\Programs\Serapis\`.
   Each generated shortcut is recorded in `shortcut-manifest.json` under the data directory with `schema_version = 1` and entries containing `owner`, `location`, `package`, `label`, `filename`, and `aumid`.
   The manifest is written atomically through a temporary file and rename, and a corrupt or unknown manifest load returns a clean error instead of panicking or guessing ownership.
2. BYO Phone mode is manual-only and creates zero automatic Start Menu entries.
   The user pins explicitly with `Add to Start Menu` or `Add to Desktop`, and those entries use `owner = my_phone` with `location = start_menu` or `location = desktop` in the same manifest.
3. Safe cleanup obeys these rules:
   - Switching away from Custom AOSP or deleting the Custom AOSP image removes only manifest-owned `custom_aosp` entries at the Start Menu location.
   - Unrelated user `.lnk` files and explicit manual Desktop pins are never silently deleted.
   - `remove_owned_shortcuts` deletes only direct children of the target folder whose name matches a manifest entry, ends in `.lnk`, contains no path separator or `..`, is a regular file rather than a symlink, and resolves strictly inside the target folder.
   - Cleanup reports deleted count with skipped and failed items and never panics; the pure planners (`plan_aosp_sync`, `plan_custom_aosp_cleanup`, `plan_manual_pin`, `plan_manual_unpin`) decide every change before any filesystem call.
   - Planners reject filename collisions at the same location, and manual pin and unpin operate only on `my_phone` entries.
4. The NSIS installer places the launcher shortcut in the dedicated `$SMPROGRAMS\Serapis\Serapis.lnk` folder and uninstall removes `$SMPROGRAMS\Serapis` plus the legacy `$SMPROGRAMS\Serapis.lnk` path.
   Uninstall still keeps `%LOCALAPPDATA%\Serapis` unless the unchecked-by-default data checkbox is selected, and Start Menu entries outside the dedicated Serapis folder are outside the cleanup boundary.
5. The launcher keeps AppUserModelID `Serapis.Launcher`, and per-app shortcuts use `Serapis.App.<sanitized-package>`.
   Package validation requires at least two dot-separated segments, each starting with an ASCII letter and containing only ASCII alphanumerics or `_`, with the final AUMID capped at 128 characters.
   Shortcut filenames reject path separators, `..`, control and reserved filename characters, Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1` to `COM9`, `LPT1` to `LPT9`), the reserved launcher name `Serapis.lnk`, and names longer than 255 UTF-16 code units, strip trailing dots and spaces, and end in `.lnk`.
6. This PR adds only the pure module, manifest persistence, planners, safe cleanup helper, ADR, NSIS alignment, and cross-platform tests.
   No new Rust crates, no new unsafe code, and no `adb` or `scrcpy` app listing, launching, or live Windows `.lnk` COM or PowerShell spawning for phone apps are added here; those stay in v0.5.

## Alternatives

- **Auto-sync shortcuts for My Phone apps as well.**
  Rejected because Serapis does not own the user's phone app list or the user's Start Menu layout, and scanning or syncing it without an explicit action would violate the BYO Phone boundary.
- **Make both modes manual-only.**
  Rejected because Custom AOSP shortcuts should follow the installed apps of the Serapis-owned VM image and clean up when the image is deleted.
- **Delete the whole Start Menu folder recursively during runtime cleanup.**
  Rejected because users may place their own `.lnk` files there; manifest ownership plus direct-child validation is the narrow deletion boundary.
- **Infer ownership from the folder contents without a manifest.**
  Rejected because Serapis could not distinguish its generated shortcuts from user files or explicit manual pins after a restart.
- **Keep the launcher shortcut at `$SMPROGRAMS\Serapis.lnk`.**
  Rejected because generated app shortcuts need a dedicated `Serapis` folder, and uninstall can then target one owned folder cleanly.

## Consequences

- Custom AOSP shortcuts stay in sync with the installed app list and disappear on mode switch or image deletion without touching manual pins or user shortcuts.
- My Phone app shortcuts exist only after an explicit user pin and are never removed by Custom AOSP cleanup.
- The manifest and sanitization rules are pure-tested on Windows and Linux without a Start Menu or Windows shell.
- NSIS install and uninstall align on `$SMPROGRAMS\Serapis`, while the user data directory remains preserved by default.
- v0.5 can add live `.lnk` creation and phone app launching on top of the same manifest and ownership contract.

## Amendment (2026-12-30)

- Manifest schema version stays `1`; each entry may carry an optional `icon` string, and a legacy entry without the field loads with `icon_path = None`.
- The `icon` field is a trimmed path ending in `.ico` with no control characters; an invalid icon value rejects the manifest as corrupt rather than being ignored or rewritten.
- The `.lnk` writer passes the cached icon path through `SERAPIS_SHORTCUT_ICON` and sets `IconLocation` to `<icon>,0` when the value is non-empty, falling back to `<target-exe>,0`.
- A cached icon change replaces the manifest entry and its `.lnk` file because planned entries compare icon paths for equality; filename collision, ownership, and manual-pin rules are unchanged.
- The local AOSP app cache lives at `<data-dir>/app-icons/apps.json` with schema version `1`, mapping each validated package to an optional label and optional `<package>/icon.ico` relative path.
- Stale cache entries and their package icon directories are removed when the installed package list no longer references them, while packages pinned by manual My Phone shortcuts are kept.
- Custom AOSP shortcut cleanup also prunes cached AOSP app identity entries and icon directories, leaving manual My Phone pins and their icons untouched.
- Startup shortcut sync uses the cached labels and icons while the local VM is off, and identity refresh re-runs the same manifest-owned sync after labels or icons change.
