# Track E: the portable alpha package

Date: 2026-12-08
Host: Windows 10 22H2 (build 19045).

## Result

`cargo xtask package` (with `SERAPIS_CROSVM` set to the pinned `crosvm.exe`) builds the release
binaries and writes `dist/serapis-0.1.0-alpha-win-x64/` and a `.zip`. The zip contains:

- `serapis.exe`, `serapis-supervisor.exe` (release builds)
- `crosvm.exe` (pin `80376d9`) and the runtime libraries it loads, `libslirp-0.dll` and `r8Brain.dll`
- `sensors_host_win.py`
- `launcher.ps1`, `preflight-windows.ps1`
- `README.txt`, `LICENSE`, `NOTICE`, `ATTRIBUTION.md`
- `docs/{quickstart,limitations,troubleshooting,uninstall}.md`
- `SHA256SUMS` (SHA-256 of every other file)

The package is unsigned (stated in `README.txt`). The guest image is not bundled; `serapis init
--channel <url>` (or `--vendor <dir>`) assembles it.

## Not yet run

- A machine with none of the build toolchain (a *clean* Windows 10 22H2 or Windows 11 host), for
  acceptance row 2.
- ~~`v0.1.0-alpha` is not tagged yet (row 13).~~ Tagged and published 2026-12-09 after a rebuild
  from the release commit ([rebuild](2026-12-09-alpha-rebuild.md)).

## The portable zip exercised (acceptance row 2)

2026-12-08. The zip was unpacked into a fresh directory, then driven end to end with only the
files it ships:

| Step | Command | Result |
|---|---|---|
| checksums | `SHA256SUMS` re-hashed | 12 files, 0 mismatches |
| init | `serapis.exe --data-dir <dir> init --vendor cf-img` | 19 partitions; a second run reported `already-initialized` |
| launch | `launcher.ps1 -DataDir <dir>` | preflight `OK` (12 checks), `session started (booting)` |
| readiness | `serapis.exe status --json` | `{"state":"ready","agent":{"agent_version":"0.1.0","boot_state":"ready"}}` |
| apps | `app list --json` | 154 packages, including `dev.serapis.agent` |
| capture | `app shot com.android.settings --json` | `{"bytes":651457}`, a valid 720x1080 PNG |
| stop | `session stop` | `stopping`, then `state: stopped` and no `crosvm` |

### Bug found and fixed: crosvm's runtime libraries were not shipped

`crosvm.exe` on Windows loads `libslirp-0.dll` and `r8Brain.dll` from its own directory. The first
zip contained only `crosvm.exe`, so starting it failed with `STATUS_DLL_NOT_FOUND`
(`0xC0000135`) before it printed anything; the supervisor restarted the guest three times and then
reported `crosvm did not connect to hvc3 and hvc4 within 15 s`. `xtask package` now copies the two
libraries and runs the packaged `crosvm.exe version` as a self-check, so a missing library fails
the package instead of the user.

The launcher also needs Python 3 on `PATH`: the sensors responder is a Python script. Preflight
now checks it by running the interpreter (the Microsoft Store `python` alias is a stub that exits
non-zero), and `README.txt` and the quickstart state the requirement.

Not done here: the run is on the development host. A machine with none of the build toolchain is
still untested for row 2.

## History

| Date | Change |
|---|---|
| 2026-12-08 | `xtask package` produces the portable zip with checksums and user docs. |
| 2026-12-08 | The zip was exercised end to end (init, launcher, ready, `app list`/`shot`, stop); the missing crosvm DLLs were found and the package now ships and checks them. |
