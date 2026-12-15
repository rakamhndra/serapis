# Windows: `r8Brain.dll` rebuilt with the Release CRT, and the r8brain licence audit closed

| Item | Value |
|---|---|
| date | 2026-12-15 |
| OS / version | Windows 10 Pro 22H2, build 19045 |
| CPU / RAM / GPU | Intel Core i5-8350U (4c/8t) / 8,421,474,304 B (7.84 GiB) / Intel UHD Graphics 620 |
| crosvm | `crosvm 0.1.0`, pin `80376d9`, unchanged binary |
| upstream library | `avaneev/r8brain-free-src`, tag `version-6.5`, commit `3c930bf6825c0cfea4a813210c83b1a650c820b5` |
| upstream licence | MIT, `Copyright (c) 2013-2023 Aleksey Vaneev` |
| toolchain | MSVC `14.44.35207`, `cl` from Visual Studio 2022 Community |
| package | `serapis-0.1.0-alpha-win-x64.zip`, 5,939,708 B, SHA-256 `84bb3f6dc1911b98e7a9d7055c00a1309c37a9f562af0ddde72d5c324e76e8e4` |
| code under test | branch `fix/windows-r8brain-release-crt`; documentation only, no Rust change |

Paths are placeholders: `<crosvm-dir>` is the pinned source tree, `<vendor-dir>` the directory holding the shipped `crosvm.exe` and its DLLs, `<temp-dir>` the scratch directory outside the repository, `<session-dir>` the throwaway data directory.

## Why this run exists

The 2026-12-15 clean-package run found that the shipped `r8Brain.dll` is a debug build importing `ucrtbased.dll` and `VCRUNTIME140D.dll`, which the Visual C++ redistributable does not install, so a clean Windows host could not start `crosvm` ([clean-package run](2026-12-15-windows-clean-package.md), defect 1).
The 2026-12-14 presenter audit left the same DLL as an open licence item in design §9.1.
This run replaces the DLL with a Release-CRT build of the same upstream library, closes the licence audit, and re-runs the clean-environment flow.

## 1. What `crosvm.exe` needs from the DLL

| Measurement | Before | After |
|---|---|---|
| `dumpbin /imports:r8Brain.dll crosvm.exe` | `r8b_process`, `r8b_create`, `r8b_delete` | unchanged |
| `dumpbin /exports r8Brain.dll` | `r8b_clear`, `r8b_create`, `r8b_delete`, `r8b_process` (4) | `r8b_clear`, `r8b_create`, `r8b_delete`, `r8b_inlen`, `r8b_process` (5) |
| `dumpbin /dependents r8Brain.dll` | `KERNEL32`, `VCRUNTIME140D`, `ucrtbased` | `KERNEL32`, `VCRUNTIME140`, `VCRUNTIME140_1`, `api-ms-win-crt-heap/math/runtime` |
| file size | 213,504 B | 70,656 B, SHA-256 `7a2503e20539454ad49ad60e3240fbc09a109c889400698a72ace555e3b8291c` |

The three imported names are undecorated `extern "C"` symbols, and x64 has no calling-convention variants, so the DLL is a drop-in replacement: **`crosvm.exe` was neither rebuilt nor relinked**, and the `80376d9` pin is untouched.
`r8b_inlen` is an additional export in 6.5 that crosvm does not import; extra exports do not affect an importer.

The new dependency `VCRUNTIME140_1.dll` is part of the same Microsoft Visual C++ 2015-2022 (x64) Redistributable that the package already documents, so it adds no new prerequisite class.

## 2. Where the old DLL came from

`<crosvm-dir>/win_audio/build.rs` downloads every r8brain file at build time from `https://storage.googleapis.com/chromeos-localmirror/distfiles/prebuilts/windows/x86_64/msvc/r8brain/{debug|release}/1/<file>`, including `ucrtbased.dll` and `vcruntime140d.dll`, and records `TODO(b:253039132) build prebuilts locally on windows from build.rs`.
The package version is `<crosvm-dir>/win_audio/prebuilts_version` = `1`.
So the *release* prebuilt that upstream publishes is itself debug-linked: the defect is in the prebuilt, and no crosvm feature flag can fix it.

## 3. Licence audit (closes design §9.1)

```powershell
git clone --depth 1 --branch version-6.5 https://github.com/avaneev/r8brain-free-src <temp-dir>\r8brain
```

| Item | Value |
|---|---|
| licence | MIT |
| copyright | `Copyright (c) 2013-2023 Aleksey Vaneev` (the tag's own `LICENSE`; `master` says 2013-2026) |
| obligation | include the copyright line and the permission notice in copies; no source or modification disclosure |
| `DLL/r8bsrc.h` versus `win_audio/src/r8brain_sys/bindings.rs` | `r8b_create`, `r8b_delete`, `r8b_process` identical; 6.5 adds `r8b_inlen` |
| redistribution | permitted; recorded in `NOTICE` and `ATTRIBUTION.md` |

Design §9.1's row changes from "the r8brain license, must be audited before M5" to MIT with an attribution obligation and low risk.

## 4. Build

Two translation units, because the upstream DLL project links the cache definitions from `r8bbase.cpp`; compiling `DLL/r8bsrc.cpp` alone fails with nine `LNK2019` unresolved statics.

```cmd
call "<vs-install>\Common7\Tools\VsDevCmd.bat" -arch=x64 -host_arch=x64
cd <temp-dir>\r8brain
cl /nologo /O2 /MD /EHsc /LD /DNDEBUG /Fe:<temp-dir>\build\r8Brain.dll /Fo:<temp-dir>\build\ DLL\r8bsrc.cpp r8bbase.cpp
```

| Measure | Value |
|---|---|
| exit code | 0 |
| failed first attempt | `LNK2019` × 9 for `CDSPRealFFTKeeper::StateSync`, `CDSPFIRFilterCache::Objects`, `CDSPFracDelayFilterBankCache::Objects`, and related statics until `r8bbase.cpp` was added |
| output | `r8Brain.dll` 70,656 B and `r8Brain.lib` |
| exports | 5, all undecorated |
| debug CRT imports | **0** |

## 5. Package

```powershell
$env:SERAPIS_CROSVM = '<vendor-dir>-release\crosvm.exe'
cargo xtask package
```

The vendor directory is a copy of `<vendor-dir>` with the new `r8Brain.dll`; `xtask` was not modified.

| Measure | Value |
|---|---|
| packager self-check (`crosvm.exe version`) | `crosvm 0.1.0`, exit 0 — proves the new DLL loads |
| package time | 2.6 s (`n=1`, warm `target/`) |
| zip | 5,939,708 B, SHA-256 `84bb3f6dc1911b98e7a9d7055c00a1309c37a9f562af0ddde72d5c324e76e8e4` |
| `SHA256SUMS` | 11 entries, 11 re-hashed, **0 mismatches** |
| `.py` files | **0** |
| packaged `r8Brain.dll` | 70,656 B, SHA-256 `7a2503e2…` (identical to the build output) |

## 6. Clean-environment re-run

The same process-isolated harness as the 2026-12-15 run: `PATH` = system directories only, `USERPROFILE` redirected, `SERAPIS_*`/`ANDROID_HOME`/`CARGO_HOME`/`RUSTUP_HOME` unset.

| Step | Result |
|---|---|
| developer tools unresolvable | 8 of 8 |
| packaged preflight | 5 PASS runtime checks, 8 `WARN` developer checks, **exit 0** |
| guest disk | 12,884,901,888 B, SHA-256 `c6ca22f6…`, copied in 34.8 s |
| launcher | starts the session; its post-install preflight still reports `FAIL disk free >= 20 GB` at 11.5 GB and continues |
| readiness | `ready`, `python_processes_max=0` |
| `app list` | 152 packages, includes `dev.serapis.agent` |
| `app shot` | 671,086 B, 720x1080 PNG |
| `session stop` | `stopping`, **0** leftover processes |

No audio path was exercised: the pinned crosvm refuses `--virtio-snd` on Windows, so `r8b_*` is imported at load and never called.

## 7. Follow-up: the preflight still demands the debug CRT

**Resolved 2026-12-15** ([follow-up](2026-12-15-windows-preflight-followups.md)): the check now requires `vcruntime140.dll` and `vcruntime140_1.dll` and no longer probes the debug runtime, so a clean host without Visual Studio passes.

`tools/windows/preflight-windows.ps1` required `ucrtbased.dll` and `vcruntime140d.dll` because the defect it was written against needed them.
With this DLL those files are no longer a requirement, so the check is now stricter than the artifact: a clean machine without Visual Studio would see `FAIL vc++ runtime (x64)` even though `crosvm` starts.
`tools/**` is outside this change's scope, so the check is left as is and this note records the follow-up.

## 8. What this proves and what it does not

| Established | Not established |
|---|---|
| The shipped DLL is built from MIT source at a recorded tag, with no debug-CRT imports | That the resampler produces correct audio (the alpha never enables `--virtio-snd`) |
| `crosvm.exe` loads the new DLL and reaches `ready` with the clean-path flow | That a fresh Windows install runs: the VC++ 2015-2022 x64 redistributable (now including `vcruntime140_1.dll`) remains a documented prerequisite |
| The licence obligation is recorded in `NOTICE` and `ATTRIBUTION.md` | Whether upstream's own prebuilt gets fixed for other consumers |

## History

| Date | Change |
|---|---|
| 2026-12-15 | Created: `r8Brain.dll` rebuilt from `version-6.5` with `/MD` (70,656 B, no `ucrtbased`/`VCRUNTIME140D`, 5 exports), `crosvm.exe` loads it unchanged, package `84bb3f6d…`, clean-path session reaches `ready` with 152 packages and a 720x1080 shot, MIT obligation recorded |
| 2026-12-15 | §7 follow-up closed: the preflight checks only `vcruntime140.dll` and `vcruntime140_1.dll` ([follow-up](2026-12-15-windows-preflight-followups.md)) |
