# Track E: the portable alpha package

Date: 2026-12-08
Host: Windows 10 22H2 (build 19045).

## Result

`cargo xtask package` (with `SERAPIS_CROSVM` set to the pinned `crosvm.exe`) builds the release
binaries and writes `dist/serapis-0.1.0-alpha-win-x64/` and a `.zip` (4.18 MB). The zip contains:

- `serapis.exe`, `serapis-supervisor.exe` (release builds)
- `crosvm.exe` (pin `80376d9`)
- `sensors_host_win.py`
- `launcher.ps1`, `preflight-windows.ps1`
- `README.txt`, `LICENSE`, `NOTICE`, `ATTRIBUTION.md`
- `docs/{quickstart,limitations,troubleshooting,uninstall}.md`
- `SHA256SUMS` (SHA-256 of every other file)

The package is unsigned (stated in `README.txt`). The guest image is not bundled; `serapis init
--vendor <dir>` assembles it.

## Not yet run

- The package has not been exercised on a *clean* Windows 10 22H2 and Windows 11 machine (acceptance
  row 2).
- The one-hour stability run (row 11) is not done, so `v0.1.0-alpha` is not tagged (row 13).

## History

| Date | Change |
|---|---|
| 2026-12-08 | `xtask package` produces the portable zip with checksums and user docs. |
