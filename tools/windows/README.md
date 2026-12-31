# Windows tools

This directory holds the Windows launcher wrapper, preflight script, and per-user NSIS installer source.

## Launcher wrapper and preflight

- `launcher.ps1` is the portable-zip launcher wrapper (ADR-0023).
- `preflight-windows.ps1` is the host preflight script called by the shell and by hand.
- `serapis.nsi` is the per-user NSIS installer script (ADR-0026, ADR-0034, ADR-0042).
- `build_target.rs` is the shared target and version helper included by the Windows resource build scripts for `serapis-shell` and `serapis-cli`; both embed `assets/brand/serapis.ico` through `winresource`.

## Installer prerequisites

`cargo xtask installer` needs:

- `SERAPIS_CROSVM` pointing at the pinned `crosvm.exe` with `libslirp-0.dll` and `r8Brain.dll` beside it, exactly as for `cargo xtask package`.
- Pinned NSIS 3.10 `makensis` on `PATH`, at `%ProgramFiles(x86)%\NSIS\makensis.exe`, or via the `MAKENSIS` environment variable pointing at `makensis.exe`.
- Windows PowerShell, used once by the installer to set the Start Menu shortcut `System.AppUserModel.ID` to `Serapis.Launcher` via `set-shortcut-aumid.ps1`.

The installer reuses the same staging directory as the portable zip, then writes `dist/serapis-<version>-win-x64-setup.exe`.
It is per-user (`%LOCALAPPDATA%\Programs\Serapis`), leaves `%LOCALAPPDATA%\Serapis` untouched, and offers the `.apk` association unchecked under `HKCU\Software\Classes`.
Interactive installs ask for one setup mode, **AOSP (recommended)** or **ADB-scrcpy**, and the Finish page runs Setup with that mode; `/S` defaults to AOSP and launches nothing.
The installer also writes the per-user `Serapis` Run entry for `serapis-shell.exe --tray` and packages the self-contained Windows App SDK runtime beside `serapis-shell.exe`.
The installer is unsigned; SmartScreen warnings are expected until signing is added.

```powershell
$env:SERAPIS_CROSVM = '<crosvm-dir>\crosvm.exe'
cargo xtask package
cargo xtask installer
```

When `makensis` is missing, `cargo xtask installer` exits with a clear error before touching `dist/`.
