# Windows: the preflight follows the Release CRT and the disk phase

| Item | Value |
|---|---|
| date | 2026-12-15 |
| OS / version | Windows 10 Pro 22H2, build 19045 |
| CPU / RAM | Intel Core i5-8350U (4c/8t) / 8,421,474,304 B (7.84 GiB) |
| files under test | `tools/windows/preflight-windows.ps1`, `tools/windows/launcher.ps1` |
| code under test | branch `fix/windows-preflight-followups`; PowerShell only, no Rust change |
| host state during the run | 22.82 GB free before the spacer, 17.23 GB under it, 22.82 GB after cleanup |

Paths are placeholders: `<session-dir>` is a throwaway data directory, `<temp-dir>` the scratch directory outside the repository, `<vendor-dir>` the directory holding the shipped binaries.

## Why this run exists

The 2026-12-15 clean-package run left two follow-ups ([clean-package run](2026-12-15-windows-clean-package.md)):

1. the preflight still required `ucrtbased.dll` and `vcruntime140d.dll` because the artifact it was written against was debug-linked, while the shipped `r8Brain.dll` has been a Release-CRT build since [the r8brain fix](2026-12-15-windows-r8brain-release-crt.md);
2. the preflight applied the 20 GB pre-install floor on every launch, so a second `launcher.ps1` run reported `1 required check(s) failed` on a host that had already met the floor before `init` spent 20 GiB.

This run removes both, stops the launcher when the preflight fails, and makes the disk probe refuse to guess when it cannot identify the target volume.

## 1. The CRT row now matches the artifact

| Before | After |
|---|---|
| required `vcruntime140.dll` **and** `ucrtbased.dll` + `vcruntime140d.dll` | requires `vcruntime140.dll` and `vcruntime140_1.dll` only |
| a clean host without Visual Studio failed | a clean host with the redistributable passes |
| detail `release and debug runtime present` | detail `vcruntime140 and vcruntime140_1 present` |

`vcruntime140_1.dll` is added because the release `r8Brain.dll` imports it; `crosvm.exe` imports `vcruntime140.dll`.
Each file is looked for in `System32` (or `Sysnative` from a 32-bit process) and next to the script, because the loader searches the application directory first.
The row is still skipped on non-AMD64 hosts, which have already failed the OS row.

## 2. The disk row is phase-aware and volume-honest

The phase is not a flag the caller can get wrong: it mirrors what `init` will actually do.

| Condition | `init` behaviour | Floor | Row |
|---|---|---|---|
| `<session-dir>` lacks any of `gpt.raw`, `session.json`, `kernel.bin`, `initramfs.img` | rebuilds `super.raw` (8 GiB) and `gpt.raw` (12 GiB) | 20 GB | `disk free >= 20 GB … (before install)` |
| all four exist, or `-Initialized` is passed | reports `already-initialized` and writes nothing | 5 GB | `disk free >= 5 GB … (initialized; the image set already occupies about 20 GiB)` |

That four-file test is the same condition as `run_init` in `crates/serapis-cli/src/commands.rs`, including its file type: each probe uses `Test-Path -LiteralPath … -PathType Leaf`, so a directory or a wildcard character in the path cannot be mistaken for an install.

The measured volume is the one `init` will write to:

- with `-DataDir`, the path is resolved against the PowerShell location, so `Set-Location D:\serapis` plus `-DataDir .\data` measures `D:`;
- without `-DataDir`, both the phase and the volume follow `init`'s default, the per-user default directory, or `.serapis` when that variable is unset, instead of assuming `C:`;
- `launcher.ps1` makes the data path absolute before it calls the preflight **and** `serapis.exe`, so both resolve the same directory;
- a junction, symlink, or folder mount makes the path text lie about the volume, so the row **FAILs** rather than measure the wrong drive;
- a path whose volume cannot be read (UNC, an unmapped mount) **FAILs** with `cannot measure free space for <path>; check the target volume manually`;
- the row never falls back to `C:` when a target was given.

## 3. A failed preflight now stops the launcher

Previously `& $preflight` only ended the child script: the launcher went on to `init` and wrote 20 GiB onto a volume that had just failed the floor check.
The launcher now inspects `$LASTEXITCODE`, prints `preflight failed (exit N); stopping before the install`, and exits non-zero, so nothing is written.

## 4. Test matrix

All runs used one host. `launcher.ps1` was staged next to the built `serapis.exe` in `<temp-dir>` and invoked against a data directory without `session.json`, so a passing preflight is followed by the CLI prerequisite error and **no VM or `crosvm` process starts**.
`ready-data` holds all four files; `partial-data` holds only `gpt.raw`.

| # | Case | Free | Exit | PASS | FAIL | Disk row | After the preflight |
|---|---|---|---|---|---|---|---|
| 1 | `preflight-windows.ps1` | 22.8 GB | 0 | 13 | 0 | `PASS disk free >= 20 GB … (before install)` | – |
| 2 | `… -RequireDevTools` | 22.8 GB | 0 | 13 | 0 | `PASS … >= 20 GB …` | – |
| 3 | `… -DataDir <empty>` | 22.8 GB | 0 | 13 | 0 | `PASS … >= 20 GB …` | – |
| 4 | `… -DataDir <ready>` | 22.8 GB | 0 | 13 | 0 | `PASS … >= 5 GB … (initialized; …)` | – |
| 5 | `… -Initialized` | 22.8 GB | 0 | 13 | 0 | `PASS … >= 5 GB …` | – |
| 6a | `… -DataDir <empty>`, 6 GB spacer | 17.2 GB | **1** | 12 | 1 | `FAIL … >= 20 GB …` | – |
| 6b | `…` bare, 6 GB spacer | 17.2 GB | **1** | 12 | 1 | `FAIL … >= 20 GB …` | – |
| 6c | `… -DataDir <ready>`, 6 GB spacer | 17.2 GB | 0 | 13 | 0 | `PASS … >= 5 GB …` | – |
| 6d | `… -DataDir <partial>`, 6 GB spacer | 17.2 GB | **1** | 12 | 1 | `FAIL … >= 20 GB …` | – |
| 7 | `launcher.ps1 -DataDir <empty>` | 17.2 GB | **1** | 12 | 1 | `FAIL … >= 20 GB` | `preflight failed (exit 1); stopping before the install`, no CLI call |
| 8 | `launcher.ps1 -DataDir <ready>` | 17.2 GB | 0 | 13 | 0 | `PASS … >= 5 GB` | `no session config` |
| 9 | `launcher.ps1 -DataDir <ready> -Vendor <missing>` | 17.2 GB | 0 | 13 | 0 | `PASS … >= 5 GB` | `no session config` |
| 10 | `launcher.ps1 -DataDir <partial> -Vendor <missing>` | 17.2 GB | **1** | 12 | 1 | `FAIL … >= 20 GB` | `preflight failed (exit 1)`, no CLI call |
| 11 | `preflight-windows.ps1 -DataDir \\server\share\data` | 17.2 GB | **1** | 12 | 1 | `FAIL … cannot measure free space for \\server\share\data; check the target volume manually` | – |
| 12 | `preflight-windows.ps1 -DataDir <junction>` | 22.8 GB | **1** | 12 | 1 | `FAIL … cannot measure free space for <junction>; check the target volume manually` | – |

The `PASS`/`FAIL` tag is the only thing that changes between phases; the row count stays at 13 on this host, so the acceptance wording does not change.

## 5. What is not exercised

- **A negative CRT case.** The host carries both release runtime files, so the "missing redistributable" branch is not triggered. The code is a plain `Test-Path` over two names; `rg -n "ucrtbased|vcruntime140d"` over `tools/` returns 0.
- **A real second volume.** The junction and UNC refusals are tested, but no data directory on a second physical volume was available, so a correct non-`C:` measurement is not demonstrated (only that an ambiguous one is refused).
- **A real boot.** No VM runs here; the boot path is covered by [the clean-package run](2026-12-15-windows-clean-package.md).
- **An empty `SystemRoot`.** The CRT row has a guard for it, but clearing the variable breaks WMI before the row is reached, so that branch is inspection-only.
- **The launcher's `$null` exit code.** The guard treats a missing `$LASTEXITCODE` as "no verdict"; the current preflight always sets it, so the branch is inspection-only.

## 6. Packaging notes

- The packaged copies of both scripts pick this change up on the next `cargo xtask package`; the current `dist/` zip predates it.
- `-Initialized` remains an explicit override for scripted use; `launcher.ps1` relies on the data directory instead.

## 7. Cleanup

The 6,000,000,000-byte spacer, the staged package copy, the stub data directories, and the junction were removed in `finally`.
Free space returned to 22.82 GB, and no `crosvm` or `serapis-supervisor` process ran at any point.

## History

| Date | Change |
|---|---|
| 2026-12-15 | Created: CRT row reduced to the release runtime; disk floor derived from the four leaf files `init` checks and measured on the target volume (`-DataDir` or the per-user default), refusing junctions and unmeasurable paths; the launcher absolutises the path and aborts on a failed preflight; twelve cases across fifteen runs verified (17.2 GB free: pre-install FAIL exit 1, complete install PASS exit 0, `-Vendor` follows the directory, UNC and junction FAIL exit 1) |
