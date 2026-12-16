# Windows: a 2D CPU/GDI presenter shows the guest, but the latency tail is unstable

| Item | Value |
|---|---|
| date | 2026-12-16 |
| OS / version | Windows 10 Pro 22H2, build 19045; the interactive session was **Active** (no host lock screen) |
| CPU / RAM / GPU | Intel Core i5-8350U (4c/8t) / 7.8 GB / Intel UHD Graphics 620 |
| driver version | 31.0.101.2141 |
| crosvm | pin `80376d9fc557e3d6a43de84f43a93e49e535d5dd`, compiled from source with the patch below |
| crosvm toolchain | Rust `1.88.0` from the tree, MSVC `14.44.35207`, Windows SDK `10.0.26100.0`, CMake `4.5.1`, Ninja `1.13.2`, Python `3.15.2` |
| guest image | build `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug` |
| guest kernel | `Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761` |
| guest disk | 12,884,901,888 B, SHA-256 `1fa39a1078e560ca2a972a91c13c7374070bd533eb908e8edc30fca7ed392ecb` |
| `crosvm.exe` | 7,945,216 B, SHA-256 `c6c66eeb6126220cb82e10cb1fcd06221c00bdd578c32ed8d5682ed0fabfd508` |
| patch | 12,895 B, 2 files, +164/-18, kept outside the repository |

Paths in this file are placeholders: `<crosvm-dir>` is the pinned source tree, `<build-dir>` its `target/`, `<session-dir>` the throwaway data directory, `<temp-dir>` the scratch directory outside the repository, `<vendor-dir>` the extracted image set.

## Why this run exists

The 2026-12-15 build spike proved that a rebuild alone is not enough: `vulkan_display` compiles, but crosvm never supplies `VulkanCreateParams`, never shows the window, and the 2D `ResourceFlush` path has no framebuffer or presenter ([build evidence](2026-12-15-windows-crosvm-presenter-build-spike.md)). This run tested the cheaper alternative: keep the only backend that initializes on WHPX (`backend=2d`), add the missing CPU framebuffer and GDI presentation to `SurfaceWin`, show the window, and measure the ADR-0007 criteria.

## Static findings that set the patch

| Finding | Where |
|---|---|
| The WinAPI display opens with no Vulkan params | `devices/src/virtio/gpu/mod.rs:1433-1438` passes `None` |
| No params means every host display is `Uninitialized` | `gpu_display_win/mod.rs:166-174` |
| The non-`vulkan_display` branch never sends the host display back | `gpu_display_win/mod.rs:184-185` creates the `Arc` but has no `host_display_sender.send`, so the socket at `:204-212` cannot receive it; a 2D-only build therefore cannot create a surface until the patch adds the send |
| `backend=2d` flushes through the copy path | `devices/src/virtio/gpu/virtio_gpu.rs:414-448`: `import_resource_to_display` fails for a 2D resource, then `framebuffer_region(...).ok_or(ErrUnspec)` |
| The Windows surface has no framebuffer and no flip | `gpu_display/src/lib.rs:222-224` (default `None`), `:237-239` (default no-op), `:615-625`; `SurfaceWin` at `gpu_display_win/mod.rs:419-515` overrides neither |
| The window is created 1x1 and hidden | `window_procedure_thread.rs:561-577` |
| `start_hidden` is stored but never read, and `show()` has no caller | `gpu_display_win/surface.rs:108,120`; `window.rs:541-547` |
| The Vulkan path needs external memory and a layout transition | `gpu_display_win/mod.rs:323-349` accepts only Vulkan image/semaphore imports; `:460-479` requires `FlipToExtraInfo::Vulkan` plus a release timepoint, while `virtio_gpu.rs:419` passes `None, None, None`; `vulkan/post_worker.rs:560-600` needs a matching physical device, and this host has no Vulkan ICD |

## The patch

`gpu_display_win/mod.rs`:

- `SurfaceWin` gains `hwnd`, `width`, `height`, a `Vec<u8>` BGRA scanout, and a `last_flush_start` marker.
- `create_surface_internal` captures the HWND with `BasicWindow::handle` and sends it as `isize` (a raw pointer is not `Send`); the value is used only while the window lives and is passed back to Win32 as an opaque handle, with a `// SAFETY:` comment.
- The non-`vulkan_display` branch sends the uninitialized host display back to the caller, fixing the missing send.
- `framebuffer()` returns a `GpuDisplayFramebuffer` over the CPU scanout; `next_buffer_in_use()` is false because GDI is synchronous; `flip()` presents with `StretchDIBits` to the window DC, with the DIB described as top-down 32-bpp `BI_RGB` and a `// SAFETY:` comment covering the handle, the buffer length and the released DC.
- `SERAPIS_2D_PRESENTER_LOG`, when set, appends the copy+blit interval in microseconds per flip.

`gpu_display_win/surface.rs`:

- `DisplayProperties` is created once and passed to `NoopWindowManager`.
- Unless `start_hidden` is true, `Surface::new` sets the initial window position/size and calls `GuiWindow::show()`.

No crate was added, no Cargo file changed, and the patch was not committed to the repository.

## Build

```
Command: cargo check -p gpu_display
Output: Finished dev profile; one pre-existing warning in vm_control

Command: cargo build --release --no-default-features --features \
    audio,balloon,document-features,gpu,qcow,usb,libvda-stub,virtio_wl,whpx,composite-disk
Output: Finished release profile in 28m 21s; 8 pre-existing warnings in crosvm's
        Windows sys glue; none from gpu_display
```

`cargo fmt --all --check` exits 1 on two pre-existing files, `x86_64/src/acpi.rs` and `x86_64/src/cpuid.rs`, whose import order differs under stable rustfmt because the tree's `rustfmt.toml` enables nightly-only import grouping. Neither file is touched by this patch, and the check did not list either patched file.

## Visible-window gate: pass

Three cold sessions booted the guest from a fresh copy of the pristine agent disk and started crosvm with the patch. Each produced a **visible** `CROSVM_1` window with the Android lock screen, not a black surface.

| Run | Window | Non-black | Distinct colours | Guest `app shot` | Resize to 768x700 |
|---|---|---|---|---|---|
| 1 | 720x1080 | 0.7999 | 3,140 | 648,079 B | 0.0000 (1 colour) |
| 2 | 720x1080 | 0.7999 | 2,946 | 644,110 B | 0.9987 (3,167 colours) |
| 3 | 720x1080 | 0.7999 | 3,060 | 671,086 B | 0.9988 (3,110 colours) |

The captures are `PrintWindow(PW_RENDERFULLCONTENT)` of the `CROSVM_1` client area; the PNGs are outside the repository (`<temp-dir>/crosvm-2d-results/runN-window.png`, SHA-256 `b2285390…`, `2814351d…`, `340b6630…`). The host session was Active, so the lock screen in the image is the **guest's** lock screen, not the host's.

## Boot and latency

| Run | Visible (s) | Visible from `session start` (s) | `ready` (s) | Flushes | p50 | p95 | max |
|---|---|---|---|---|---|---|---|
| 1 | 12.376 | 13.785 | 36.246 | 315 | 1,436 µs | **358,174 µs** | 482,624 µs |
| 2 | 12.259 | 13.633 | 35.963 | 328 | 1,417 µs | **151,630 µs** | 430,461 µs |
| 3 | 12.709 | 14.070 | 38.436 | 369 | 1,344 µs | **3,925 µs** | 6,355 µs |
| combined | — | — | — | 1,012 | 1,403 µs | **5,690 µs** | 482,624 µs |

The combined three-run p95 is 5,690 µs, under the 8 ms target, but the per-run p95 is **not stable**: two of three sessions contain 100-480 ms stalls. The p50 is 1.3-1.4 ms in every run. The target is unchanged and this is not recorded as a pass: the tail is the user-visible behaviour, and two runs fail it.

The measurement window is `framebuffer()` (the start of the copy path) to the end of `StretchDIBits`; it includes the guest-to-host copy and the blit. The crosvm stderr (`info!`) was not used because the supervisor discards it; the numbers come from `SERAPIS_2D_PRESENTER_LOG`, written by the patched `flip()`.

## Resize and keyboard

- **Resize** is flaky: run 1 captured black after the 768x700 resize (one colour), runs 2 and 3 captured the guest (0.9987, 0.9988). The presenter only draws when the guest flushes; a static lock screen can leave the resized client area black until the next guest frame. A shared last-frame buffer and a `WM_PAINT`/`WM_SIZE` repaint are missing.
- **Keyboard is not established**: the guest stayed on its lock screen, the before/after `app shot` images were identical in every run (run 1 before and after both SHA-256 `509cb0f1…`), and M1 has no unlock or input RPC. The test sent two `VK_DOWN` events to the foreground `CROSVM_1` window after `SetForegroundWindow`; whether they reached the guest cannot be separated from the lock screen ignoring them.

## Failures and limits

1. The pin's non-`vulkan_display` surface creation is broken by the missing `host_display_sender.send`; the 2026-12-15 build used `vulkan_display`, which hid it. The patch fixes it, but the finding belongs in the upstream discussion.
2. The per-run p95 is unstable at 3.9 / 151.6 / 358.2 ms. The combined p95 hides the stalls; the per-run table is the honest view.
3. Resize repaint is timing-dependent and can be black.
4. Keyboard/IME delivery is not established.
5. `cargo fmt --all --check` cannot pass with stable rustfmt on this tree because of the two untouched files and the nightly-only rustfmt options.

## Verdict

The 2D CPU/GDI presenter produces the first **visible non-black guest window** on this pin and WHPX: a 720x1080 `CROSVM_1` window showing the Android lock screen at 79.99% non-black with about 3,000 colours, in three runs. That closes the "there is no presenter" blocker for Path A.

It does **not** clearly establish Path A under ADR-0007:

- the per-run p95 is unstable and two of three runs are far above 8 ms;
- resize repaint is flaky;
- keyboard and IME are not established.

ADR-0007 therefore stays **Proposed**, with its criteria and the 8 ms target unchanged. The next step is either a presenter follow-up (shared last-frame repaint, a tail investigation, and an unlocked-guest keyboard test) or the Route 2 decision (gfxstream plus aemu); this evidence does not select one.

## Cleanup

Each run ended with `session stop`, no `crosvm` or `serapis-supervisor` process, the throwaway session directory removed, and the pristine disk hash unchanged. The final state had 0 matches for `crosvm`/`serapis-supervisor`, `<crosvm-dir>` clean at `80376d9`, and the pristine disk still `1fa39a10…`. The binary staging directory was removed after the runs; the patch and the raw captures/logs stay outside the repository.

## History

| Date | Change |
|---|---|
| 2026-12-16 | First entry. 2D CPU/GDI presenter patch; a visible 720x1080 non-black window in three runs; combined p95 5,690 µs but per-run p95 3.9-358.2 ms; resize flaky; keyboard not established; ADR-0007 stays Proposed. |
