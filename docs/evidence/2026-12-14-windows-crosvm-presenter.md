# Windows: the pinned `crosvm` has no display presenter (ADR-0007)

| Item | Value |
|---|---|
| date | 2026-12-14 |
| OS / version | Windows 10 Pro 22H2, build 19045 |
| CPU / RAM | Intel Core i5-8350U (4c/8t) / 7.8 GB |
| GPU / driver | Intel UHD Graphics 620 / 31.0.101.2141 |
| display | one monitor, 1920x1080, 125% scaling (120 DPI) |
| crosvm | `crosvm 0.1.0`, pin `80376d9`, the `v0.1.0-alpha` package binary |
| guest kernel | `Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761` |
| image build ID | `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug` |
| guest disk | agent disk, 12,884,901,888 B, SHA-256 `c6ca22f616944c8be1c78942f7c7cb86e28c512b3f404437e740ca7cd6e7f31e` |
| code under test | branch `docs/windows-crosvm-presenter-investigation`; this run changes no product code |

Paths are placeholders: `<package-dir>` is the unpacked alpha package, `<session-dir>` the throwaway
data directory, `<evidence-dir>` the scratch directory outside the repository.

## Why this run exists

The Windows ADR-0007 spike found that the pinned build presents no guest window: it creates a pool of
hidden 1x1 HWNDs and never calls `show()` ([spike](2026-12-14-windows-adr-0007-spike.md)). That
evidence could not distinguish three explanations:

1. the display backend is present but the window is never shown;
2. the `gfxstream`/`virglrenderer` backends are not compiled into the binary;
3. the `--gpu` value is accepted by the parser but no presenter exists at all.

This run separates them with the binary, its PE imports, and direct runtime failures. Per the
approved plan, the work stops at documentation: no `crosvm` rebuild is attempted on this branch.

## 1. The argument parser accepts every backend, including ones that are not built

`<package-dir>\crosvm.exe run --help` is 578 lines. The `--gpu` help text advertises:

```text
backend=(2d|virglrenderer|gfxstream) - Which backend to use for virtio-gpu
```

Parser probes ran without a hypervisor or kernel, so only argument parsing was exercised. The
missing-kernel error (`failed to open kernel image ... 0xe0000037`) proves parsing succeeded:

| `--gpu backend=` | Result |
|---|---|
| `2d` | accepted, failed later at the missing kernel |
| `3d` | accepted, failed later at the missing kernel |
| `virglrenderer` | accepted, failed later at the missing kernel |
| `gfxstream` | accepted, failed later at the missing kernel |
| `bogus` (negative control) | rejected: `unknown variant \`bogus\`, expected one of \`2D\`, \`2d\`, \`3D\`, \`3d\`, \`virglrenderer\`, \`gfxstream\`` |

**Parser acceptance is not build capability.** The enum exists in every build; the renderer behind it
does not have to.

## 2. The PE import table has no graphics presenter runtime

The host has no `dumpbin`, `llvm-objdump`, `objdump`, or `strings`, so the import directory was
parsed directly (standard-library PE reader). The binary is PE32+ x64 with 22 imported DLLs:

```text
VCRUNTIME140.dll  advapi32.dll  api-ms-win-core-synch-l1-2-0.dll
api-ms-win-crt-heap/locale/math/runtime/stdio  api-ms-win-shcore-scaling-l1-1-1.dll
avrt.dll  bcrypt.dll  bcryptprimitives.dll  gdi32.dll  kernel32.dll
mmdevapi.dll  ntdll.dll  ole32.dll  r8Brain.dll  user32.dll
winhvemulation.dll  winhvplatform.dll  winmm.dll
```

Missing, and required by every candidate presenter:

| Import | Needed for | Present |
|---|---|---|
| `gfxstream_backend.dll` | gfxstream host rendering | **no** |
| `vulkan-1.dll` | `vulkan_display`, Vulkan WSI | **no** |
| `d3d11.dll`, `dxgi.dll` | D3D/DXGI presentation or capture | **no** |

`gdi32.dll` and `user32.dll` are generic window/GDI support, not a guest-frame presenter.
String scans agree: `host_display feature is not enabled` is present; `gfxstream_backend_setup_window`
and `vulkan_display` occur zero times; `virglrenderer` appears three times as text, not as an import.

## 3. Runtime: `gfxstream` and `virglrenderer` fail at rutabaga init, `2d` is the only backend that starts

Three candidates were run directly (not through the supervisor) with the real kernel and initramfs
from the existing image tree plus the agent disk, so stderr could be captured verbatim. The argv was
taken from the supervisor's `--print-argv` output; only the `--gpu` value changed.

`backend=gfxstream` and `backend=3d` produce the **same** failure, about two seconds after start:

```text
ERROR devices::virtio::gpu] failed to build rutabaga invalid rutabaga build parameters
ERROR devices::virtio::vhost_user_backend::handler] Failed to start queue 0: failed to initialize gpu frontend
INFO  crosvm::sys::windows::main] exiting with crash
```

`backend=2d` is the only candidate that reaches the guest. It creates 16 `CROSVM_1` HWNDs (plus one
IME window and the console), all 1x1 and hidden:

| Backend | Parser | Runtime | HWNDs observed | Visible non-console | `PrintWindow(guest)` |
|---|---|---|---|---|---|
| `2d` | accepted | runs; guest boots | 16 pool + IME + console | 0 | one colour, `0,0,0` |
| `3d` | accepted | **fails at rutabaga init** | pool created, then crash | 0 | not reachable |
| `gfxstream` | accepted | **fails at rutabaga init** | pool created, then crash | 0 | not reachable |

The `2d` control is a single 100 s run with the agent disk. `PrintWindow(PW_RENDERFULLCONTENT)` on
the first `CROSVM_1` HWND returned a 1x1 image with luma mean 0.00, standard deviation 0.00, and a
single dominant colour at fraction 1.0000. The same instrument returned 422 colours on a browser
window in the earlier spike session, so a one-colour result is not an instrument limitation.

## 4. Source cross-check at the pin

- `gpu_display` exposes `gfxstream_display` and `vulkan_display` as build features.
  `gfxstream_display` adds the in-process `gfxstream_backend_setup_window(hwnd, ...)` call;
  `vulkan_display` adds the Vulkan host display. Neither feature is in the documented alpha build
  (`docs/reference/crosvm-flags.md`, history row 2026-12-07), and neither import exists in the PE.
- `gpu_display/src/gpu_display_win/surface.rs` uses `NoopWindowManager`, and no code path in
  `gpu_display_win` calls `GuiWindow::show()`.
- Without `vulkan_display`, `flip_to` answers `host_display feature is not enabled`.
- `devices::virtio::gpu` maps `backend=2d` to `Rutabaga2D`, which has no host frame import on
  Windows; `2d` boots but nothing is presented.

## 5. What this establishes

1. The pinned Windows binary compiles **only the 2D virtio-gpu path**. `3d`/`virglrenderer` and
   `gfxstream` are accepted by `--gpu` but cannot initialize (`invalid rutabaga build parameters`).
2. Even if a 3D backend were present, this binary has **no window presenter**: no Vulkan, D3D, DXGI,
   or gfxstream-backend runtime, `NoopWindowManager`, and no `show()` caller. The absence is not a
   configuration or `hidden` flag issue.
3. `GpuMode::Host` in `serapis-hypervisor` maps to `backend=gfxstream`
   (`crates/serapis-hypervisor/src/lib.rs`), so **host mode cannot work on this pin**. The supervisor
   maps a `--gpu-argument` containing `backend=gfxstream` to `GpuMode::Host`; a session configured
   that way fails during GPU device creation.

## 6. What is not established

- Whether any *other* crosvm Windows build can present. This run used the packaged pin only; per the
  approved plan it does not rebuild crosvm.
- Whether `vulkan_display` alone would be sufficient after a rebuild, or whether gfxstream is the
  better route. Both need a build and a test.
- Presentation latency, multi-monitor, IME, and per-window memory: no frame reaches the host, so
  none of these can be measured.

## 7. Options for a real presenter (no selection)

| Option | What it needs | Cost and risk |
|---|---|---|
| A. Re-pin with `gfxstream_display` (and `gfxstream`) | Windows `gfxstream_backend` library, a crosvm rebuild, packaging the runtime DLLs/static libs, a host with the build toolchain | high; new binary and packaging surface; renderer still must be validated on WHPX |
| B. Re-pin with `vulkan_display` | Vulkan-capable host, crosvm rebuild with the feature, Vulkan loader/ICD on the target | high; Vulkan host display must be validated, and it is still a crosvm-owned window (Path A) rather than an exported surface |
| C. Capture or stream the crosvm window | a capture stack in Serapis (DXGI duplication/GDI) or a streaming encoder | outside the project boundary: this is the capture stack ADR-0007 rejects |

A rebuild is a separate decision with its own kill criteria; it is not part of this branch.

## 8. Observation outside the main result

The `2d` run's stderr grew to 555.3 MB, dominated by repeated lines:

```text
ERROR devices::virtio::input] error receiving events: failed to read events from the source: The pipe is being closed. (os error 232)
```

The guest still booted and the HWND pool stayed up, so the storm is a logging/input-lifecycle
defect, not a display failure. It is recorded here because it makes stderr unusable as evidence
without filtering; it deserves its own issue and was not analysed further.

## Verdict

The pinned binary **does not compile a display presenter**. ADR-0007 stays **Proposed**; the M3 gate
stays closed. The next step is a decision between re-pinning crosvm with a presenter (A or B) and
accepting a capture path (C), not another configuration of the current binary.

## History

| Date | Change |
|---|---|
| 2026-12-14 | Created: parser accepts `2d`/`3d`/`gfxstream`; PE has no gfxstream/Vulkan/D3D/DXGI import; `gfxstream` and `3d` fail at rutabaga init; `2d` boots but presents nothing; ADR-0007 stays Proposed |
