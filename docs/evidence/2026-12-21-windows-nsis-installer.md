# Windows: per-user NSIS installer (ADR-0026)

| Item | Value |
|---|---|
| date | 2026-12-21 |
| OS / version | Windows 10 Pro 22H2, build 19045 |
| CPU / RAM | Intel Core i5-8350U (4c/8t) / 7.8 GB |
| GPU / driver | Intel UHD Graphics 620 / 31.0.101.2141 |
| crosvm | `crosvm 0.1.0`, packaged copy SHA-256 `4379487a6ed755d2d1c43c2e3dabcefaa308c1903a61a3371ffe042fdfed07c9` |
| PR #43 | merged on `origin/main` as `7aac48f` (`fix(crosvm): handle nonblocking virtio-input empty reads on Windows`) |
| NSIS | portable `nsis-3.10.zip` extracted to `<temp-dir>/nsis-3.10`; `makensis.exe /VERSION` printed `v3.10` |
| output | `dist/serapis-0.2.0-alpha-win-x64-setup.exe`, 6,002,345 B, SHA-256 `0622408a9006ca410ef3e9d2aa7ea487f98a8c3029f7dfaf595def45ee0ee67c` |
| portable zip | `dist/serapis-0.2.0-alpha-win-x64.zip`, SHA-256 `cb334a4eca0765fd56cef22404ba0069f93f510b24ba648ea6165c59d1f0f6a0` (unchanged; matches its `.sha256` sidecar) |

Paths are placeholders: `<temp-dir>` is the temporary verification directory, `<repo>` is the repository root, and `<session-dir>` is the throwaway data directory.

## Why this run exists

ADR-0026 selects a checked-in NSIS script that reuses the `cargo xtask package` stage instead of adding MSI, `winget`, or a new Cargo dependency.
The goal is a per-user installer that keeps the portable zip unchanged, preserves `%LOCALAPPDATA%\Serapis` across install and upgrade, sets the Start Menu shortcut and launcher AUMID to `Serapis.Launcher`, and leaves `.apk` association opt-in under `HKCU`.

## Build verification

`makensis` was not present on the host `PATH` or in the standard NSIS directories.
A temporary verification copy of NSIS 3.10 was extracted under `<temp-dir>` and passed through `MAKENSIS`; nothing was installed system-wide.
The packaged crosvm copy came from the existing `<repo>/dist/serapis-0.2.0-alpha-win-x64` stage, copied to `<temp-dir>/serapis-crosvm-source`.

Command:

```text
cargo xtask installer
```

Output with `MAKENSIS` and `SERAPIS_CROSVM` set:

```text
$ cargo build --release --bin serapis --bin serapis-supervisor --bin serapis-shell
    Finished `release` profile [optimized] target(s) in 0.41s
$ <repo>\dist\serapis-0.2.0-alpha-win-x64\crosvm.exe version
crosvm 0.1.0
[2026-12-20T21:11:14.145761100+00:00 INFO  crosvm] exiting with success
Output: "<repo>\dist\serapis-0.2.0-alpha-win-x64-setup.exe"
Processed 1 file, writing output (x86-unicode):
Install: 4 pages (256 bytes), 2 sections (1 required) (4144 bytes), 465 instructions (13020 bytes), 241 strings (9742 bytes), 1 language table (310 bytes).
Uninstall: 4 pages (320 bytes), 1 section (2072 bytes), 359 instructions (10052 bytes), 185 strings (6852 bytes), 1 language table (282 bytes).
Total size:                  6002345 / 20592877 bytes (29.1%)
built <repo>\dist\serapis-0.2.0-alpha-win-x64-setup.exe
```

Without `MAKENSIS` or an installed `makensis`, the command exited 1 with:

```text
makensis not found; install pinned NSIS 3.x or set MAKENSIS to makensis.exe, then rerun `cargo xtask installer`
```

PE header and output hash check:

```text
size 6002345
dos 4d5a
pe_offset 0xd8
signature b'PE\x00\x00'
SHA256 0622408a9006ca410ef3e9d2aa7ea487f98a8c3029f7dfaf595def45ee0ee67c
```

The portable zip hash stayed `cb334a4eca0765fd56cef22404ba0069f93f510b24ba648ea6165c59d1f0f6a0`, matching `serapis-0.2.0-alpha-win-x64.zip.sha256`.

## Install, upgrade, and uninstall smoke

`%LOCALAPPDATA%\Serapis` was confirmed absent before the run, then created as the throwaway data directory with marker files (`smoke-data.txt`, `smoke-upgrade.txt`, and `smoke-after-install.txt`).
The installer was run silently into `<temp-dir>\serapis-install-smoke`:

```text
dist\serapis-0.2.0-alpha-win-x64-setup.exe /S /D=<temp-dir>\serapis-install-smoke
```

| Check | Result |
|---|---|
| installed payload | 18 files present including `serapis-shell.exe`, `crosvm.exe`, the two DLLs, `docs/`, `SHA256SUMS`, and `uninstall.exe` |
| uninstall entry | `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Serapis` with `DisplayVersion 0.2.0-alpha` and `InstallLocation <temp-dir>\serapis-install-smoke` |
| Start Menu shortcut | `Serapis.lnk` target `<temp-dir>\serapis-install-smoke\serapis-shell.exe`; `Serapis.Launcher` found as UTF-16LE at byte offset 1498 of the 1,603 B `.lnk` |
| opt-in `.apk` section | unchecked in silent install; `HKCU\Software\Classes\Serapis.APK` absent; existing `.apk` default remained `MuMuPlayerGlobal.apk` |
| data preservation | all marker files in `%LOCALAPPDATA%\Serapis` remained after install |
| upgrade | second silent run detected the existing uninstall entry, reused the same install directory, preserved all marker files and the shortcut AUMID |
| uninstall default | silent `uninstall.exe /S` removed `<temp-dir>\serapis-install-smoke`, `Serapis.lnk`, `HKCU\Software\Serapis`, and the uninstall entry; all marker files remained in `%LOCALAPPDATA%\Serapis` |
| cleanup | the throwaway `%LOCALAPPDATA%\Serapis` directory was removed after the run; the existing `.apk` default stayed `MuMuPlayerGlobal.apk` |

The uninstaller's custom checkbox *"Also remove Serapis data and Android images"* is covered by the static NSIS test for unchecked-by-default state and the guarded `RMDir /r "$LOCALAPPDATA\Serapis"` line.
The interactive checkbox click path was not exercised in this silent smoke because silent uninstalls skip custom pages.

## Focused tests and limits

Focused tests were written first and failed to compile before implementation (`xtask` missing installer helpers, `serapis-shell` missing `LAUNCHER_APP_USER_MODEL_ID` and `parse_shell_args`).
After implementation, `cargo test -p xtask` passed 8 tests and `cargo test -p serapis-shell --lib` passed 45 tests.
No Android VM was booted for this installer smoke; the installer payload and lifecycle were exercised on the host only.
No system-wide NSIS was installed; the temporary NSIS 3.10 copy under `<temp-dir>` was used only for verification.

## History

| Date | Change |
|---|---|
| 2026-12-21 | Initial evidence: NSIS 3.10 build, PE/SHA-256 check, install/upgrade/uninstall smoke, and data preservation recorded. |
| 2026-12-21 | Rebuilt and re-smoked after OCR review follow-ups; output size and SHA-256 updated. |
| 2026-12-21 | Second review follow-up (PROPVARIANT size, shell argument prefill validation, makensis lookup); rebuilt and re-smoked, final size and SHA-256 updated. |
