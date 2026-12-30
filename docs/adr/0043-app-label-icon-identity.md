# 0043 - App label and icon identity

- **Date:** 2026-12-30
- **Status:** Accepted
- **Decides:** the app label and icon source contract for local VM apps and My Phone apps, the per-package icon cache layout, the neutral fallback icon, cache invalidation and cleanup rules, and rejection of alternative icon mechanisms
- **Related:** [0032](0032-dual-backend-local-vm-and-adb-phone.md), [0035](0035-byo-phone-tool-boundary-and-pairing.md), [0036](0036-shortcut-ownership-and-cleanup.md), and [0037](0037-scrcpy-multi-window-orchestrator.md)

## Context

Phone app windows and shortcuts still show the scrcpy window icon and a package-tail label instead of the real Android app identity.
scrcpy v5.1 and v5.2 have no `--window-icon` option and load the window icon from `scrcpy.png` in `SCRCPY_ICON_DIR`.
The local custom AOSP VM already has the guest agent render real 96x96 BGRA icons through `PackageManager`, and now exposes `get_app_label` alongside `get_app_icon`.
A phone exposes real labels through `scrcpy --list-apps` and real icons only through the package APK: `adb shell pm path`, `adb pull`, and host-side `AndroidManifest.xml` plus `resources.arsc` parsing.
The launcher, task window, and Start Menu or Desktop shortcut should present the same app image and label.

## Decision

1. Local VM app identity comes from the guest agent through the existing `get_app_icon` RPC and the `get_app_label` RPC added in commit `2e9861d`.
   The shell calls the CLI counterparts (`serapis app icon` and `serapis app label`) and never pulls or parses APKs for the local VM backend.
2. Phone app labels come from `scrcpy --list-apps` output matched to the installed package list.
   `-` and `*` rows, 30-column padded short names, 30-or-more-character continuation lines, duplicates, headers, and malformed lines are parsed by a pure std parser.
   A package missing from `--list-apps`, such as a non-launchable package, keeps the `display_label` package-tail heuristic.
   A label is never used to build a filesystem path.
3. Phone app icons are extracted on the host from the installed base APK.
   The flow runs `adb -s <serial> shell pm path <package>`, selects the first listed base APK, runs `adb -s <serial> pull` into a bounded temporary file with a timeout and size cap, and parses the APK with the approved `apk-info` crate.
   Label resolution reads `<application android:label>` with resource references resolved through `resources.arsc`.
   Icon resolution walks every resource configuration for `<application android:icon>`, follows reference aliases with a bounded depth, selects the highest-density raster `.png` candidate and then `.webp`, and skips XML adaptive or vector entries.
   The extraction result carries the encoded raster bytes with their PNG or WebP format; a missing manifest label falls back to the package tail, and a missing or unsupported raster icon yields no icon so the neutral fallback applies.
4. The icon cache lives under `<data-dir>/app-icons/<package>/` with `icon.ico` and `scrcpy.png`.
   The `<package>` segment is validated through `shortcuts::app_user_model_id`, which rejects invalid packages and path traversal.
   `scrcpy.png` is the scrcpy window icon for that package, and `icon.ico` is the shared icon for `.lnk` shortcuts and other Windows shell surfaces.
   Writes are atomic per file through a temporary file and rename.
5. Icons are encoded with std-only encoders from square BGRA pixels, such as the 96x96 payload from the guest agent.
   The ICO encoder writes one 32-bit BMP DIB frame with a bottom-up BGRA image and a 32-bit-padded AND mask marking zero-alpha pixels.
   The PNG encoder writes RGBA scanlines with filter byte 0 and a valid zlib stream using stored deflate blocks, so no compression crate or extra dependency is needed.
6. A neutral emerald icon is generated into `<data-dir>/app-icons/_fallback/` and returned by `ensure_fallback_icon_dir`.
   The fallback directory is a reserved constant, not a package path, and scrcpy children without a real extracted icon point `SCRCPY_ICON_DIR` at the fallback directory so scrcpy never falls back to its own icon.
7. Scrcpy children receive `SCRCPY_ICON_DIR=<data-dir>/app-icons/<package>` from the orchestrator.
   The existing verified argv stays unchanged: no `--window-icon` is emitted, `--window-title` carries the sanitized real label, and `--vd-name` carries the sanitized real label.
   Window icon, taskbar identity, and shortcut icon use the same cached app image and the existing `Serapis.App.<package>` AppUserModelID.
8. Cache invalidation and cleanup are package-scoped.
   The cache is rewritten when the package version changes or a cache miss occurs, and a stale entry is replaced atomically.
   `remove_icon_cache` deletes `<data-dir>/app-icons/<package>` when the last shortcut or app reference for that package is removed, and it treats a missing directory as success.
   The reserved `_fallback` directory is never removed with package cleanup.

## Alternatives

- **Invoke `aapt2 dump badging` for labels and icons.**
  Rejected because `aapt2` is an Android SDK build-tool not bundled by Serapis, its icon output points at adaptive XML rather than a raster, and external tool presence is unreliable.
- **Write a full in-repo ZIP, DEFLATE, AXML, and ARSC parser.**
  Rejected because the parser surface is large and security-sensitive; the maintained Apache-2.0 `apk-info` crate already handles malformed and tampered APKs.
- **Patch the scrcpy binary or rename files in the user's scrcpy install directory.**
  Rejected because it mutates user-supplied tools, breaks on upgrade, and violates the BYO tool boundary in ADR-0035.
- **Retitle or re-icon scrcpy windows with Win32 `WM_SETICON` and `SetWindowTextW` after spawn.**
  Rejected because it adds cross-process FFI and lifetime races for behavior that `SCRCPY_ICON_DIR`, `--window-title`, and `--vd-name` already provide natively.
- **Decode APK icons with an additional image crate.**
  Rejected for this slice because no image decoder crate is approved; the extraction contract returns encoded raster bytes and the std encoders cover BGRA pixel sources without a new dependency.
- **Store icons in the repository or derive cache paths from app labels.**
  Rejected because icons are runtime data and labels can collide, contain reserved characters, or change independently of the package.

## Consequences

- The local VM and My Phone backends share one app identity model with real labels and icons where the device can provide them.
- Phone windows launched by the orchestrator carry a validated per-package `SCRCPY_ICON_DIR`, and a neutral fallback icon replaces missing extractions.
- The icon cache is deterministic, validated, atomic, and cleanable per package without touching the fallback icon.
- The shell adds the approved `apk-info` crate and its transitive dependencies, recorded in [docs/reference/dependencies.md](../reference/dependencies.md).
- Live phone APK extraction and PNG-in-ICO shell rendering remain unverified on this host without an attached device; unit tests cover parsers, icon candidate ranking, path validation, and both encoders.
