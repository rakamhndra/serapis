# Windows clean-machine package test: the zip runs without Python or a toolchain, but needs the Visual C++ debug runtime

| Item | Value |
|---|---|
| date | 2026-12-15 |
| OS / version | Windows 10 Pro 22H2, build 19045 |
| CPU / RAM / GPU | Intel Core i5-8350U (4c/8t) / 8,421,474,304 B (7.84 GiB) / Intel UHD Graphics 620 |
| driver version | 31.0.101.2141 |
| crosvm | `crosvm 0.1.0`, pin `80376d9` (the packaged binary, not a rebuild) |
| package | `serapis-0.1.0-alpha-win-x64.zip`, 5,966,839 B, SHA-256 `2969aaa48f689a244a63ce67132bda83d9fb9601a832587e7c1c7d15a3b06dab` |
| guest disk | `gpt.raw`, 12,884,901,888 B, SHA-256 `c6ca22f616944c8be1c78942f7c7cb86e28c512b3f404437e740ca7cd6e7f31e` |
| code under test | branch `docs/windows-clean-package-verification`; only `tools/windows/preflight-windows.ps1` is product code |

Paths are placeholders: `<vendor-dir>` is the directory holding the pinned `crosvm.exe` and its DLLs, `<temp-dir>` the scratch directory outside the repository, `<session-dir>` the throwaway data directory, `<image-dir>` the extracted image set.

## Why this run exists

Row 2 of the alpha acceptance says the portable zip installs and runs, but that claim was only ever tested on a development host ([Track E](2026-12-08-track-e-packaging.md)).
The row asks for a machine with none of the build toolchain and without Python 3.
No second machine was available, Windows Sandbox is disabled on this host and cannot expose WHPX, so the test isolates the environment at the process level instead: the package runs from `<temp-dir>` with a PATH that contains only Windows system directories and with `USERPROFILE` redirected to an empty directory.

The run also carries two approved changes: the preflight now separates required runtime checks from developer checks (D1(b)), and the VC++ runtime is documented rather than bundled (D2(b)).

## 1. Artifact and checksums

```powershell
$env:SERAPIS_CROSVM = '<vendor-dir>\crosvm.exe'
cargo xtask package
tar -xf dist\serapis-0.1.0-alpha-win-x64.zip -C <temp-dir>\clean
```

| Measure | Value |
|---|---|
| `cargo xtask package` exit | 0 |
| build + package wall time | 45.6 s cold, 2.6 s rebuilt after the preflight change (`n=1` each; the first run started from an empty `target/` after `cargo clean`) |
| zip | 5,966,839 B, SHA-256 `2969aaa48f689a244a63ce67132bda83d9fb9601a832587e7c1c7d15a3b06dab` |
| `SHA256SUMS` entries | 11 |
| files re-hashed | 11 |
| mismatches | **0** |
| `.py` files in the zip | **0** |

Package contents, top level:

| File | Bytes |
|---|---|
| `serapis.exe` | 1,274,368 |
| `serapis-supervisor.exe` | 1,208,320 |
| `crosvm.exe` | 7,939,072 |
| `libslirp-0.dll` | 3,579,230 |
| `r8Brain.dll` | 213,504 |
| `preflight-windows.ps1` | 5,456 |
| `launcher.ps1` | 1,045 |
| `README.txt`, `LICENSE`, `NOTICE`, `ATTRIBUTION.md` | 325 / 11,357 / 350 / 2,457 |
| `docs/` | `quickstart.md`, `limitations.md`, `troubleshooting.md`, `uninstall.md` |

The packaged `crosvm.exe version` self-check inside `cargo xtask package` passed (`crosvm 0.1.0`), so the package is internally consistent.

## 2. Load-time dependencies of the shipped binaries

Measured with a standard-library PE import reader over the unpacked files.

| Binary | Imports | Non-Windows dependency |
|---|---|---|
| `serapis.exe` | 13 | `VCRUNTIME140.dll` |
| `serapis-supervisor.exe` | 14 | `VCRUNTIME140.dll` |
| `crosvm.exe` | 22 | `VCRUNTIME140.dll`, `r8Brain.dll`, `libslirp-0.dll` (app-local), `winhvemulation.dll` / `winhvplatform.dll` (WHPX feature) |
| `libslirp-0.dll` | 8 | none: `msvcrt.dll`, `KERNEL32`, `ADVAPI32`, `IPHLPAPI`, `ole32`, `SHELL32`, `USER32`, `WS2_32` |
| **`r8Brain.dll`** | **3** | **`ucrtbased.dll`, `VCRUNTIME140D.dll`** |

The last row is the finding of this run: `r8Brain.dll` in the shipped package is a **debug build**.
`ucrtbased.dll` and `VCRUNTIME140D.dll` are the debug C runtime; they are installed by Visual Studio, are not part of `vc_redist.x64.exe`, and are not in the Windows base image.
Because `crosvm.exe` imports `r8Brain.dll`, the loader resolves that chain at process start, so on a machine without the Visual C++ debug runtime `crosvm.exe` fails with `STATUS_DLL_NOT_FOUND` (`0xC0000135`) before it prints anything.

`VCRUNTIME140.dll` (release) is the documented prerequisite for the Serapis binaries and crosvm; the Microsoft redistributable covers it, and the [Redistribute Visual C++ Files](https://learn.microsoft.com/en-us/cpp/windows/redistributing-visual-cpp-files) page lists the release redistributables as the deployable set, which is why the debug runtime is not a documented prerequisite but a defect.

## 3. Clean-environment definition

The child environment is the package directory plus:

```text
PATH         = %SystemRoot%\system32;%SystemRoot%;%SystemRoot%\System32\Wbem
USERPROFILE  = <temp-dir>\empty-profile
HOME/TEMP/TMP= <temp-dir>
unset        = SERAPIS_CROSVM, SERAPIS_SUPERVISOR, SERAPIS_SENSORS_HOST, ANDROID_HOME,
               CARGO_HOME, RUSTUP_HOME
```

Why `USERPROFILE` is redirected: the preflight looks for `cmake`, `ninja`, and `protoc` under `%USERPROFILE%\serapis-tools` when they are not on PATH, so a stripped PATH alone would not simulate a machine without those tools.

Assertions in that environment:

| Tool | Result |
|---|---|
| `rustup`, `cargo`, `cmake`, `ninja`, `protoc`, `python`, `py`, `git` | **all unresolvable** (8/8) |
| `powershell.exe` | only reachable by absolute path, which is why the harness uses one |

## 4. Preflight: two runs, two different answers

### 4.1 Before the guest disk exists (25.9 GB free)

```text
PASS os                         Windows build 19045, x64
PASS hypervisor (WHPX)          HypervisorPresent=True
PASS cpu virtualization         VirtualizationFirmwareEnabled=False, HypervisorPresent=True
PASS disk free >= 20 GB         25.9 GB free on C:
PASS vc++ runtime (x64)         release and debug runtime present
WARN tool: rustup               not found (not needed to run the alpha)
WARN tool: cargo                not found (not needed to run the alpha)
WARN tool: cmake                not found (not needed to run the alpha)
WARN tool: ninja                not found (not needed to run the alpha)
WARN tool: protoc               not found (not needed to run the alpha)
WARN tool: git                  not found (not needed to run the alpha)
WARN ANDROID_HOME               not set (not needed to run the alpha)
WARN build-tools 35             n/a (not needed to run the alpha)
preflight OK (8 developer check(s) not found; not needed to run the alpha)
```

Exit code **0**.
This is the D1(b) behaviour: a machine with no toolchain and no Python passes, and the eight developer checks are informative.
The same environment with `-RequireDevTools` turns those eight rows into `FAIL` and exits **1** (`8 required check(s) failed`), which is the intended escape hatch for a development machine.

### 4.2 Inside `launcher.ps1`, after the 12 GiB disk exists (15.9 GB free)

```text
FAIL disk free >= 20 GB         11.5 GB free on C:
...
1 required check(s) failed
session started (booting), pid 9724
```

Exit code **1**, and the launcher continued anyway.
The first run saw 15.9 GB free at this point and the second 11.5 GB; the number follows whatever else is on the disk, but the floor is always already spent.
The 20 GB floor is a *pre-install* budget: after `init` and the agent disk are in place, 12 GiB are already spent, so the launcher's re-run always reports one required failure on a host that met the floor before installing.
This does not stop the session, but it is a second defect: the check should account for an initialized data directory.

## 5. The launcher flow

The launcher was started with file redirection, not a pipe, because capturing its stdout in a PowerShell pipeline never returns; the cause is a handle held by a detached child, and the same flow with a file worked.

| Step | Result (final artifact, second run) |
|---|---|
| launcher process | exited within the 90 s wait |
| launcher output | the preflight block above, then `session started (booting), pid 7780`, then `state: booting` |
| readiness | `status --json` reached `ready` inside the 120 s budget: `{"agent":{"agent_version":"0.1.0","boot_state":"ready"},"state":"ready"}` |
| Python processes | **max 0** sampled on every poll |
| `app list --json` | **152** packages, includes `dev.serapis.agent` |
| `app shot com.android.settings --json` | `{"bytes":648212}`, a **720x1080** PNG |
| `session stop` | `stopping`, then 0 `crosvm`/`serapis-supervisor` |
| leftovers | **0** after stop and after the harness `finally` |

The five earlier runs produced the same shape: 152 packages, a 720x1080 PNG (649,673 B, 649,771 B, 644,110 B, 644,196 B, and 648,212 B), 0 Python processes, and 0 leftovers.
The PNG size varies with the guest's rendered frame, which is why it is not a constant.

Disk staging: `gpt.raw` copied from the permanent agent disk in 36.1 s, SHA-256 verified as `c6ca22f6…` before boot.
`init --vendor` was not run: it needs 8 GiB `super.raw` plus 12 GiB `gpt.raw` at peak, and row 3 of the acceptance already proves `init` ([Track B](2026-12-08-track-b-init.md)).

## 6. What this establishes and what it does not

| Established | Not established |
|---|---|
| The zip is self-consistent: 11 checksums, 0 mismatches, no Python file, crosvm self-check passes | That the zip runs on a clean Windows install: `r8Brain.dll` needs the Visual C++ **debug** runtime |
| The package runs with no Rust, MSVC, CMake, Ninja, protoc, git, Python, or `py` on PATH | WHPX behaviour inside Windows Sandbox (disabled on this host, and not expected to expose nested virtualization) |
| The preflight passes a clean end-user environment once the toolchain rows are informational | That the debug-CRT defect is the only missing dependency of a fresh image |
| A full session reaches `ready`, lists 152 packages, returns a 720x1080 screen, and stops without leftovers in that environment | Behaviour on a second physical machine (locale, DPI, driver) |
| The post-init disk check reports a false required failure | How many clean machines carry the debug CRT from a game or IDE |

## 7. Defects found

| # | Defect | Impact | Fix |
|---|---|---|---|
| 1 | `r8Brain.dll` is a debug build importing `ucrtbased.dll` and `VCRUNTIME140D.dll` | A clean Windows host cannot start `crosvm`, so the alpha does not run at all; the release redistributable does not help | **fixed 2026-12-15**: rebuilt from `r8brain-free-src` `version-6.5` with `/MD`, 70,656 B, no debug-CRT imports ([r8brain fix](2026-12-15-windows-r8brain-release-crt.md)) |
| 2 | The preflight disk floor is re-checked after `init` has spent it | Every launch on a host that met the 20 GB floor prints `1 required check(s) failed` | **fixed 2026-12-15**: the floor is phase-aware, 20 GB before install and 5 GB once `gpt.raw` exists ([follow-up](2026-12-15-windows-preflight-followups.md)) |

## 8. Cleanup

The session stopped with 0 `crosvm` and 0 `serapis-supervisor` processes.
The throwaway `<session-dir>`, the extracted package, and the screenshot were deleted; free space returned to 25,326,788,608 B.
No Windows feature was enabled, no redistributable was installed, and `xtask/src/main.rs` was not changed.

## History

| Date | Change |
|---|---|
| 2026-12-15 | Created: packaged zip verified (11 checksums, 0 mismatches, 0 `.py`); clean PATH and empty `USERPROFILE` with all 8 developer tools absent; preflight passes 5 runtime checks and warns on 8 developer checks (and fails 8 with `-RequireDevTools`); the launcher reaches `ready`, lists 152 packages, captures a 720x1080 shot, and stops cleanly; two defects found (`r8Brain.dll` debug CRT; post-init disk floor). The zip was rebuilt five times to pick up review fixes to the preflight and the flow re-run on the final 5,966,839 B artifact with the same result |
| 2026-12-15 | Defect 1 fixed after this run: the shipped `r8Brain.dll` is rebuilt from `version-6.5` with the Release CRT and the package re-verified ([r8brain fix](2026-12-15-windows-r8brain-release-crt.md)); the numbers above stay as measured on the debug build |
| 2026-12-15 | Defect 2 fixed after this run: the disk floor is phase-aware (20 GB before install, 5 GB once `gpt.raw` exists) and the debug-CRT probe is gone ([follow-up](2026-12-15-windows-preflight-followups.md)); the numbers above stay as measured |
