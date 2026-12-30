# 0026 - Per-user NSIS Windows installer

- **Date:** 2026-12-21
- **Status:** Accepted; installer pages, setup mode, and tray autostart amended by [0034](0034-unified-setup-nsis-channel-v2.md) and [0042](0042-two-option-installer-and-runtime-payload.md)
- **Decides:** the Windows installer stack, per-user install and data layout, shortcut identity, opt-in `.apk` association, upgrade behavior, and unsigned distribution boundary

## Context

The Windows alpha ships only as the portable zip `dist/serapis-<version>-win-x64.zip` built by `cargo xtask package`.
The [M5 plan](../plans/2026-12-01-m5-distribution.md) still names MSI or `winget`, while [ADR-0013](0013-windows-first-v0.1.0-alpha.md) deferred an installer so the alpha could ship the zip sooner.
Ordinary users need a Start Menu entry, a per-user uninstall entry, an optional `.apk` association, and an upgrade path that keeps the multi-gigabyte Android images and session data.
The environment has no new Cargo dependency budget, no second UI stack, no WebView2, and no elevation requirement.

## Decision

1. The installer is a checked-in NSIS script, `tools/windows/serapis.nsi`, compiled by `cargo xtask installer` with a pinned NSIS 3.x `makensis`.
   No `cargo-packager`, WiX, MSI, `winget`, or new crate is added.
2. The installer is per-user only: `RequestExecutionLevel user`, no UAC prompt, no HKLM writes, no `$PROGRAMFILES`, no services, and no drivers.
   Program files install to `%LOCALAPPDATA%\Programs\Serapis\`, and the per-user uninstall entry lives at `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Serapis`.
3. User data stays at `%LOCALAPPDATA%\Serapis\` (`default_data_dir()`).
   Install and upgrade never write or delete that directory; only the uninstaller removes it, and only when the unchecked-by-default checkbox *"Also remove Serapis data and Android images"* is checked.
4. The payload is the shared staging directory produced for `cargo xtask package`, with one `File /r "${STAGE_DIR}\*"` instruction.
   The portable zip remains unchanged; the installer output is `dist/serapis-<version>-win-x64-setup.exe`.
   File lists and manifest checks stay in one xtask helper so the two artifacts cannot drift.
5. The Start Menu shortcut `$SMPROGRAMS\Serapis.lnk` targets `$INSTDIR\serapis-shell.exe` and carries the AppUserModelID `Serapis.Launcher`.
   `serapis-shell.exe` sets the same explicit AppUserModelID on its main window through the existing `serapis-vmm-control` Win32 helper, so taskbar grouping and the shortcut match without new `unsafe` or `windows-sys`.
   Windows has no built-in NSIS shortcut AUMID switch, so the installer bundles `tools/windows/set-shortcut-aumid.ps1` and runs it with the built-in PowerShell.
6. The `.apk` file association is an optional installer section, unchecked by default, stored only under `HKCU\Software\Classes\`.
   Its open verb is `serapis-shell.exe --install-apk "%1"`, which prefills the launcher's Install APK path.
   The installer leaves an existing non-Serapis `.apk` default or `UserChoice` unchanged, and the uninstaller removes only Serapis-owned values and the `Serapis.APK` ProgID.
   `.apks`, `.apkm`, and `.xapk` remain deferred.
7. Upgrades install over the same per-user directory and preserve `%LOCALAPPDATA%\Serapis\` including images, logs, and `state.json`.
   Before replacing binaries the installer runs `$INSTDIR\serapis.exe --data-dir "$LOCALAPPDATA\Serapis" session stop`; if the launcher, guest, or supervisor is still running it aborts with an actionable message and never force-kills.
   The uninstaller runs the same stop and running-process check before removing binaries.
8. The installer is unsigned in this change.
   Users will see the Windows SmartScreen unknown-publisher warning, documented in the alpha quickstart and troubleshooting pages; SignPath signing and a self-updater remain deferred.

## Alternatives

MSI and WiX were rejected because they add a toolchain and authoring model for an alpha that needs one per-user directory, a shortcut, and optional HKCU associations.
`cargo-packager` was rejected because a small NSIS script already reuses the existing xtask stage without a new crate or file list.
A machine-wide Program Files install was rejected because it requires UAC and conflicts with per-user data and uninstall containment.
Auto-checking the `.apk` association was rejected because changing an existing file default without consent is surprising; the optional section keeps it explicit.
Killing running Serapis processes during upgrade was rejected because it can corrupt a guest disk; stopping the session and aborting is safer.

## Consequences

- `docs/adr/README.md`, the M5 distribution plan, `docs/alpha/quickstart.md`, `docs/alpha/troubleshooting.md`, `docs/alpha/uninstall.md`, `docs/evidence/README.md`, and `tools/windows/README.md` describe the installer, paths, SmartScreen caveat, and association behavior.
- `cargo xtask installer` shares staging with `cargo xtask package`, fails clearly when `makensis` is missing, and writes only `dist/serapis-<version>-win-x64-setup.exe`.
- Static NSIS tests and shell argument tests cover the per-user path, data-preservation rules, shortcut AUMID, opt-in HKCU association, stage consumption, output name, and `--install-apk` parsing.
- `serapis-shell` gains `LAUNCHER_APP_USER_MODEL_ID`, `--install-apk <path>` prefill, and main-window AUMID application through the existing Win32 helper; the vmm-control ID validator accepts the `Serapis.` namespace.
- The portable zip, Cargo manifests, lockfile, guest, supervisor, protocol, images, and crosvm sources are unchanged.
- Code signing, self-update, `.apks`/`.apkm`/`.xapk`, a system-wide association, and MSI/winget packaging remain follow-up work.
