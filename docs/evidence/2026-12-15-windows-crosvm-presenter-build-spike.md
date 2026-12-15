# Windows: a `vulkan_display` build compiles but still cannot present (ADR-0007)

| Item | Value |
|---|---|
| date | 2026-12-15 |
| OS / version | Windows 10 Pro 22H2, build 19045 |
| CPU / RAM | Intel Core i5-8350U (4c/8t) / 8,421,474,304 B (7.84 GiB) |
| GPU / driver | Intel UHD Graphics 620 / 31.0.101.2141 |
| display | one 1920x1080 monitor at 125% scaling (120 DPI observed by the harness) |
| crosvm | commit `80376d9fc557e3d6a43de84f43a93e49e535d5dd`, compiled from source, `crosvm 0.1.0` |
| crosvm toolchain | Rust `1.88.0` from the tree's own `rust-toolchain` file |
| host toolchain | Rust `1.100.0`; MSVC `14.44.35207`; Windows SDK `10.0.26100.0`; CMake `4.5.1`; Ninja `1.13.2`; `protoc` `36.2`; Python `3.15.2` |
| guest kernel | `Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761` through the agent disk |
| guest disk | 12,884,901,888 B, SHA-256 `c6ca22f616944c8be1c78942f7c7cb86e28c512b3f404437e740ca7cd6e7f31e` |
| code under test | branch `docs/windows-crosvm-presenter-build-spike`; no product code changes |

Paths are placeholders: `<crosvm-dir>` is the pinned source tree, `<build-dir>` its `target/` directory, `<session-dir>` the throwaway data directory, `<temp-dir>` the scratch directory outside the repository, `<vendor-dir>` the extracted image set.

## Why this run exists

The 2026-12-14 audit established that the packaged alpha binary cannot present: it imports no graphics runtime, `3d`/`gfxstream` fail at rutabaga init, and `2d` boots without a presenter ([presenter audit](2026-12-14-windows-crosvm-presenter.md)).
That audit could not say whether a **rebuild** of the same pin would present, because it only read the shipped binary.
This run answers the rebuild question with a real compile on this host and a real guest boot, and it prices the two routes ADR-0007 lists.
Per the approved plan the work stops at documentation: no crosvm source file was patched.

## 1. Host, toolchain, and pre-flight

| Check | Value |
|---|---|
| free space on `C:` before the build | 21,712,191,488 B (20.22 GiB) |
| free space before the guest disk was staged | 21,437,186,048 B |
| free space after the build and the failed fast-fail link | 19,702,624,256 B |
| crosvm tree size, no `target/` | 21,977,944 B |
| `git rev-parse HEAD` | `80376d9fc557e3d6a43de84f43a93e49e535d5dd` |
| `git status --short` | empty |
| `HypervisorPresent` | True |
| missing tools that were **not** installed | `clang`/LLVM, Vulkan SDK, Meson |

The pinned tree carries its own `rust-toolchain` file (`1.88.0`), so the build used `1.88.0` even though the host toolchain is `1.100.0`.
Nothing was installed for this run.

## 2. Static capability map at the pin

Three properties were confirmed by reading the pinned tree before the build.
They are the reason the run was designed to prove a negative.

| ID | Finding | Where |
|---|---|---|
| F1 | `gfxstream_display` links a native import library that nothing on this host provides | `gpu_display/src/gpu_display_win/surface.rs:59` `#[link(name = "gfxstream_backend")]` |
| F2 | `vulkan_display` is compiled in, but crosvm never supplies `VulkanCreateParams`, so every surface keeps `HostDisplayWrapper::Uninitialized` | `gpu_display/src/gpu_display_win/mod.rs:166` (only construction site), `:488` (the bail), and no `VulkanCreateParams { .. }` anywhere else in the tree |
| F3 | the top-level window is never shown: `start_hidden` is stored but never read, and `GuiWindow::show()` has no caller | `gpu_display/src/gpu_display_win/surface.rs:108,120`; `window.rs:541` |

Commands:

```powershell
rg -n -F "gfxstream_backend" <crosvm-dir>\gpu_display\src
rg -n "VulkanCreateParams" --glob *.rs <crosvm-dir>
rg -n "HostDisplayWrapper::Uninitialized" <crosvm-dir>\gpu_display\src
rg -n "start_hidden" <crosvm-dir>\gpu_display
rg -n "pub fn show\(|\.show\(\)" <crosvm-dir>\gpu_display
```

Output, abridged:

```text
gpu_display\src\gpu_display_win\surface.rs:59:#[link(name = "gfxstream_backend")]
gpu_display\src\lib.rs:67:pub struct VulkanCreateParams {
gpu_display\src\gpu_display_win\mod.rs:173: None => HostDisplayWrapper::Uninitialized,
gpu_display\src\gpu_display_win\mod.rs:488: HostDisplayWrapper::Uninitialized => {
gpu_display\src\gpu_display_win\surface.rs:108:    pub start_hidden: bool,
gpu_display\src\gpu_display_win\surface.rs:120:        start_hidden: params.hidden,
gpu_display\src\gpu_display_win\window.rs:541:    pub fn show(&self) {
```

`VulkanCreateParams` appears only as a type (definition, two `Option<` fields, one closure parameter); no code constructs one.

## 3. Dependency and license gate

`cargo metadata` was resolved for the Windows feature set with and without `vulkan_display` and the two package sets were diffed.

| Measure | Value |
|---|---|
| packages without `vulkan_display` | 331 |
| packages with `vulkan_display` | 343 |
| added by the feature | 12 |
| added crates with a copyleft-only or missing license | 0 |
| `Cargo.lock` in `<crosvm-dir>` before/after the build | unchanged (`SHA-256 780D6836…A8F44`) |

Added crates and licenses:

| Crate | Version | License |
|---|---|---|
| `ash` | 0.37.3+1.3.251 | MIT OR Apache-2.0 |
| `vulkano` | 0.31.1 | MIT/Apache-2.0 |
| `vk-parse` | 0.8.0 | Apache-2.0/MIT |
| `bytemuck` | 1.14.0 | Zlib OR Apache-2.0 OR MIT |
| `bytemuck_derive` | 1.5.0 | Zlib OR Apache-2.0 OR MIT |
| `crossbeam-queue` | 0.3.11 | MIT OR Apache-2.0 |
| `xml-rs` | 0.8.19 | MIT |
| `core-foundation` / `core-foundation-sys` / `core-graphics-types` | 0.9.4 / 0.8.6 / 0.1.3 | MIT OR Apache-2.0 (macOS-gated) |
| `malloc_buf` / `objc` | 0.0.6 / 0.2.7 | MIT (macOS-gated) |

Every added crate is permissive, so design §9.1 ("Rust crates: MIT/Apache-2.0 dual, attribution, low risk") covers them.
Nothing is redistributed by this spike, so `NOTICE` and `ATTRIBUTION.md` did not change.

## 4. Build result: `vulkan_display` compiles

```powershell
cd <crosvm-dir>
cargo build --release --no-default-features --features audio,balloon,document-features,gpu,qcow,usb,libvda-stub,virtio_wl,whpx,composite-disk,vulkan_display
```

| Measure | Value |
|---|---|
| exit code | 0 |
| wall time | 503.3 s (8 m 23 s), n=1 |
| warnings | 8, all in crosvm's Windows sys glue (unused imports and one unused variable); none from `gpu_display`, `vulkano`, or `ash` |
| `<build-dir>\release\crosvm.exe` | 8,953,344 B |
| `crosvm.exe` SHA-256 | `93CB3FE09E63CF1F050A122ADA8099602BCD0A4BB7CDE33A44FAFE49511B9283` |
| `<build-dir>` after this build | 1,420,068,620 B |
| `<build-dir>` after the failed fast-fail link | 1,943,388,281 B |
| `crosvm version` | `crosvm 0.1.0` |

The build is a cold build: the tree had no `target/` at the start.
A copy of `crosvm.exe` placed outside `<build-dir>` fails to start with `0xC0000135` until `r8Brain.dll` (213,504 B, from the alpha package of the same pin) sits next to it.
That is packaging information, not a build defect.

## 5. PE import delta against the shipped alpha binary

Both binaries were parsed with the same standard-library PE reader.

| Import | alpha (2026-12-07) | `vulkan_display` build (2026-12-15) |
|---|---|---|
| total imported DLLs | 22 | 23 |
| `vulkan-1.dll` | no | **no** |
| `gfxstream_backend.dll` | no | **no** |
| `d3d11.dll` | no | **no** |
| `dxgi.dll` | no | **no** |
| `gdi32.dll` / `user32.dll` | yes / yes | yes / yes |
| difference | — | adds `api-ms-win-crt-string-l1-1-0.dll` |

The Vulkan loader is not a static import because `ash` loads it at runtime, so the import table cannot settle this question on its own.
The runtime section below does.

## 6. Fast-fail: the gfxstream routes

### 6.1 rutabaga `gfxstream` fails at the build script

```powershell
cargo check --no-default-features --features gpu,whpx,gfxstream
```

| Measure | Value |
|---|---|
| exit code | 101 |
| failure point | `rutabaga_gfx` build script, before any link |

```text
--- stderr
Error: Could not run `PKG_CONFIG_ALLOW_SYSTEM_LIBS=1 PKG_CONFIG_ALLOW_SYSTEM_CFLAGS=1 pkg-config --libs --cflags gfxstream_backend`
The pkg-config command could not be found.
...
warning: build failed, waiting for other jobs to finish...
```

`rutabaga_gfx` 0.1.80 `build.rs` probes `gfxstream_backend` through `pkg-config` unless `GFXSTREAM_PATH`/`GFXSTREAM_PATH_RELEASE`/`GFXSTREAM_PATH_DEBUG` points at a built gfxstream; it then also probes `aemu_base`, `aemu_host_common`, `aemu_logging`, and `aemu_snapshot`.
None of that exists on this host.

A narrower attempt, `cargo check -p rutabaga_gfx --features gfxstream`, is not a valid test: cargo answers `cannot specify features for packages outside of workspace`, because `rutabaga_gfx` is a registry dependency.
It is recorded here so the discarded attempt is not mistaken for evidence.

### 6.2 `gfxstream_display` fails at link time

```powershell
cargo build --release --no-default-features --features audio,balloon,document-features,gpu,qcow,usb,libvda-stub,virtio_wl,whpx,composite-disk,vulkan_display,gfxstream_display
```

| Measure | Value |
|---|---|
| exit code | 101 |
| failure point | final link of `crosvm.exe` |

```text
error: linking with `link.exe` failed: exit code: 1181
= note: LINK : fatal error LNK1181: cannot open input file 'gfxstream_backend.lib'
```

The earlier successful `crosvm.exe` was not replaced by the failed link; its SHA-256 still matched.

## 7. Runtime A: direct `run-mp` with `backend=2d`

A direct run was used so crosvm's own stderr could be read; the supervisor discards it (`Stdio::null()`).
`virtio-input` storm lines were removed with `findstr /V` before the file was written, so no raw storm size is quoted here.

```text
crosvm.exe run-mp --initrd <session-dir>\initramfs.img --block path=<session-dir>\gpt.raw \
  --params console=hvc0 --mem size=3072 --cpus num-cores=4 --no-usb --no-smt \
  --serial hardware=virtio-console,num=1,name=hvc0,type=file,path=<session-dir>\hvc0.log \
  --serial hardware=serial,type=file,path=<session-dir>\serial.log \
  --socket \\.\pipe\serapis-spike \
  --gpu "displays=[[mode=windowed[720,1280]]],backend=2d" \
  --display-window-keyboard --display-window-mouse <session-dir>\kernel.bin
```

| Observation | Value |
|---|---|
| process tree | 4 `crosvm.exe` processes (multiprocess runner) |
| guest display size reported by the GPU device | 720x1080 |
| top-level windows at 45 s and at 85 s | 16 × `CROSVM_1` at 1x1, invisible; 1 × `IME` at 0x0, invisible |
| visible non-console windows | 0 |
| stderr lines after storm filtering | 2,133 (296,422 B) |
| `ResourceFlush` failures | 1,331 in about 125 s |
| `flip_to` log lines | 0 |
| `HostDisplay` / `host_display` log lines | 0 |
| `vulkan` (case-insensitive) log lines | 0 |
| guest console | reached Android userspace (system_server and sensors service messages) |

The GPU device answers every guest flush with `ErrUnspec`, and the guest kernel reports it:

```text
ERROR devices::virtio::gpu] error processing gpu command ResourceFlush: ErrUnspec
[drm:virtio_gpu_dequeue_ctrl_func [virtio_gpu]] *ERROR* response 0x1200 (command 0x104)
```

At this pin the 2D flush takes the copy path: `VirtioGpuScanout::import_resource_to_display` has no import to offer without a 3D resource, so `virtio_gpu.rs:435-448` asks for `framebuffer_region` and returns `ErrUnspec` when it is absent.
That path never calls `flip_to`, which is why the presenter's own bail message does not appear.
The result is still the one that matters: **no frame reaches the host**, and the Vulkan branch is never entered.

## 8. Runtime B: Serapis session and the Win32 attach harness

The same `crosvm.exe` was then driven through the real supervisor path with `GpuMode::Guest` (`backend=2d`), against a throwaway `<session-dir>` holding the permanent agent disk.
`GpuMode::Host` was not used.

| Observation | Value |
|---|---|
| `session start` → `status --json` | `ready`, `agent_version 0.1.0`, `boot_state ready` |
| crosvm processes | 4 |
| windows | 16 × `CROSVM_1` 1x1 invisible, 1 × `IME` 0x0, 1 console window 895x518 visible (crosvm's own console) |
| harness target | `CROSVM_1`, `handle=0x3408620`, 1x1, `dpi=96`, `visible=false` |
| `SetParent` | 1 ms; attach total 3 ms; previous parent `Some(65552)` |
| fit after attach | 0 px distance from the host client area; guest DPI 120 |
| host resize 768x700 / 1280x720 | guest followed in 4 ms and 4 ms |
| focus | `SetForegroundWindow` succeeded in 0 ms; foreground is the host |
| `show` | previous visibility `false`, i.e. the harness had to force it |
| detach | 6 ms, style restored, window still alive |
| leftover `crosvm`/`serapis-supervisor` after cleanup | 0 |

So the rebuilt binary runs a full Serapis session, and the Win32 half of ADR-0007 path A still works against it.
The window it attaches is still the hidden 1x1 pool window, because F3 is unchanged by the feature flag.

## 9. Measurement limits

The build is a single run (`n=1`): a cold build is a one-off event, not a distribution, so no p50/p95 is reported for it.
The runtime observations are also `n=1` per configuration and are labelled as such.
No presentation latency is reported: no frame reaches the host, so there is nothing to time against a direct path.
Only one 1920x1080 display at 125% scaling was present; multi-monitor and mixed-DPI behaviour were not exercised.

## 10. What this establishes and what it does not

| Established | Not established |
|---|---|
| The pin compiles on Windows x64 with `vulkan_display` in 503 s, 8.95 MB, with 8 pre-existing warnings | Whether any crosvm version presents on Windows without a source change |
| The build adds 12 permissive crates and changes no lock file | Whether `vulkan_display` would present if `VulkanCreateParams` were supplied |
| `gfxstream` fails at the rutabaga build script and `gfxstream_display` at `LNK1181` for `gfxstream_backend.lib` | How gfxstream behaves on WHPX once built |
| The rebuilt binary imports no Vulkan, D3D, DXGI, or gfxstream runtime and logs no Vulkan activity | Presentation latency, multi-monitor, IME, per-window memory |
| A Serapis session reaches `ready` on the rebuilt binary and the Win32 attach/detach mechanics still work | Whether path A keeps keyboard and IME alive with live pixels |

Two of the three ADR-0007 questions stay unanswerable for the same reason as on 2026-12-14: there is no visible surface to attach or sample.

## 11. Cleanup

Each phase ended with the session stopped, the staged data directory deleted, and no `crosvm.exe` or `serapis-supervisor.exe` left running (`leftover_processes=0` after `taskkill /T /F`).
`<crosvm-dir>\target` was deleted after `crosvm.exe` was copied to `<temp-dir>`; free space returned from 19.70 GB to 21.44 GB.
The guest disk was a throwaway copy, and its SHA-256 matched the 2026-12-10 agent disk before boot.

## 12. Cost of the next step (no selection)

| Route | Work required | Risk |
|---|---|---|
| Supply `VulkanCreateParams` and show the window (patch crosvm) | one construction site for the params, honour `start_hidden`, and call `GuiWindow::show()`; then rebuild and re-run this spike | low code volume, but it forks the pin and must go upstream (design L8); Vulkan-on-WHPX still unproven |
| Build gfxstream + aemu for Windows | CMake/clang toolchain, gfxstream and `aemu_*` libraries, a `gfxstream_backend.lib`/`.dll` packaging surface, then rebuild and re-run | days of work and a second native dependency set to ship and audit |
| Accept a capture-based host surface | a DXGI/GDI capture stack inside Serapis | outside the project boundary, and ADR-0007 already rejects it as path C |

A rebuild alone is not sufficient, because of F2 and F3.

## History

| Date | Change |
|---|---|
| 2026-12-15 | Created: `vulkan_display` compiles (503 s, 8.95 MB, 12 permissive crates); PE imports no Vulkan/D3D/DXGI/gfxstream runtime; `gfxstream` fails at the rutabaga build script and `gfxstream_display` at `LNK1181`; a 2D guest boots with 16 hidden 1x1 windows and 1,331 failed flushes; a Serapis session reaches `ready` and the Win32 attach mechanics still work; ADR-0007 stays Proposed |
