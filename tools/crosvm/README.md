# crosvm patches

Out-of-tree patches that Serapis applies to its pinned crosvm tree.

The patches live here rather than in a fork so the divergence is visible in review and can be
upstreamed under design decision [L8](../../docs/design/2026-12-01-serapis-design.md).

## `0001-windows-2d-presenter-followup.patch`

| Item | Value |
|---|---|
| crosvm pin | `80376d9fc557e3d6a43de84f43a93e49e535d5dd` |
| size | 22,092 B |
| diff stat | 2 files, `+322/-25` |
| SHA-256 | `34b2f3c494701decdb7a535c428ac0a44958a87727687ed7d9d4b3e826270516` |
| license | BSD-3-Clause, matching crosvm (see below) |
| evidence | [2026-12-16-windows-crosvm-2d-presenter-followup.md](../../docs/evidence/2026-12-16-windows-crosvm-2d-presenter-followup.md) |
| decision | [ADR-0007](../../docs/adr/0007-window-ownership.md) |

The patch is self-contained against the pristine pin; it is not stacked on another patch in this
directory.

It applies on top of the upstream tree and not on top of a previous patch from this repository.

## Apply

```text
git -C <crosvm-dir> checkout 80376d9fc557e3d6a43de84f43a93e49e535d5dd
git -C <crosvm-dir> apply --check <repo>/tools/crosvm/0001-windows-2d-presenter-followup.patch
git -C <crosvm-dir> apply <repo>/tools/crosvm/0001-windows-2d-presenter-followup.patch
```

The patch touches `gpu_display/src/gpu_display_win/mod.rs` and
`gpu_display/src/gpu_display_win/surface.rs`.

A clean `git status --porcelain` in `<crosvm-dir>` after `--check` means the check did not mutate
the tree.

## Build

The build needs CMake, Ninja and protoc on `PATH`, plus the MSVC x64 toolchain.

```text
cargo build --release --no-default-features --features "audio,balloon,document-features,gpu,qcow,usb,libvda-stub,virtio_wl,whpx,composite-disk"
```

The reference environment is Rust `1.88.0` from the tree, MSVC `14.44.35207`, Windows SDK
`10.0.26100.0`, CMake `4.5.1`, Ninja `1.13.2` and Python `3.15.2`.

Expected output in `<build-dir>/release/`:

| Artifact | Size | SHA-256 |
|---|---|---|
| `crosvm.exe` | 7,949,824 B | `15399c8078d667a4d6cbb9842a46878d5c04eac0b47e22c9efbdacfba1c915cc` |

Stage `crosvm.exe` with the DLLs the build emits beside it: `libslirp-0.dll`, `r8Brain.dll`,
`ucrtbased.dll` and `vcruntime140d.dll`.

The hash identifies the exact binary the 2026-12-16 evidence was measured with; a rebuild on a
different toolchain can change it without changing behaviour.

`cargo check -p gpu_display` finishes clean, and `cargo fmt --all --check` lists only the two
pre-existing files `x86_64/src/acpi.rs` and `x86_64/src/cpuid.rs` under stable rustfmt; neither
patched file is listed.

## What the patch changes

`gpu_display/src/gpu_display_win/mod.rs`:

- Adds `Frame` (width, height, BGRA pixels, frame id, copy and publish instants) and the
  `SharedFrame` slot `Arc<Mutex<Option<Arc<Frame>>>>` shared between the GPU worker and WndProc
  threads.
- `create_surface_internal` returns the host display, the shared frame slot and the HWND; the
  handle crosses the thread boundary as `isize` and is passed back to Win32 as an opaque window
  handle.
- `SurfaceWin::framebuffer()` returns a `GpuDisplayFramebuffer` over a CPU BGRA scanout.
- `SurfaceWin::flip()` snapshots the scanout into a `Frame`, publishes it and posts
  `WM_APP_PRESENT`; it makes no GDI call on the GPU worker thread.
- Fixes the missing `host_display_sender.send` in the non-`vulkan_display` branch.
- Adds the `WM_APP_PRESENT` message id (`WM_APP + 1`).

`gpu_display/src/gpu_display_win/surface.rs`:

- Shows the window at its configured position and size unless `start_hidden` is set.
- `WM_APP_PRESENT` takes the pending frame, retains it as `last_frame`, and paints it with
  `GetDC`/`ReleaseDC`.
- `WM_PAINT` paints the pending frame or `last_frame` inside `BeginPaint`/`EndPaint`.
- `WM_ERASEBKGND` returns 1 so the window does not erase over the frame.
- `WM_SIZE` and `WM_WINDOWPOSCHANGED` call `update_host_viewport_size` and `InvalidateRect`, so a
  resize repaints the retained frame instead of leaving a black client area.
- `draw_frame` rejects a frame whose pixel length does not match `width * height * 4` and describes
  the DIB as top-down 32-bpp `BI_RGB`.
- `SERAPIS_2D_PRESENTER_LOG`, when set, appends one line per presented frame:
  `<unix_ms>,<frame_id>,<copy_us>,<paint_us>,<total_us>`.

Every `unsafe` block and lifetime extension carries a `// SAFETY:` comment; the tree enables
`-Dclippy::undocumented_unsafe_blocks`.

No crate is added and no `Cargo.toml` or lock file is changed by the patch.

## License

The patched files are crosvm sources, so this patch is **BSD-3-Clause**, not Apache-2.0.

Both files keep their upstream header: "Use of this source code is governed by a BSD-style license
that can be found in the LICENSE file."

The patch is build input for a local crosvm build and is not distributed as part of a Serapis
release artifact.

## L8 upstreaming plan

Design decision L8, "Patches to crosvm/gfxstream go upstream", is operational: a long-lived fork of
an active project means carrying the divergence forever.

The target for upstreaming is crosvm's Windows `gpu_display` backend.

The patch carries two fixes that are upstream-worthy on their own, independent of the presenter
design:

1. The non-`vulkan_display` branch of `create_surface_internal` creates a `HostDisplayWrapper` but
   never sends it back on `host_display_sender`, so a 2D-only build cannot create a surface until
   the send is added.
2. `start_hidden` is parsed and stored but never read, and `GuiWindow::show()` has no caller, so the
   display window is created 1x1 and hidden.

Until upstream accepts the change, the patch is carried here and applied against the pin recorded
above.

If upstream declines the CPU presenter, or if Route 2 (`gfxstream` plus `aemu`) lands first, this
patch is retired; Route 2 replaces the CPU blit rather than tuning it.

## Known limits

- One surface per presenter: the patch holds one scanout, one frame slot and one HWND.
- Single monitor only; multi-monitor behaviour is not established.
- IME is not established; keyboard delivery is proven for key codes only.
- The CPU/GDI blit degrades to 60-100 ms per frame when the host desktop is busy, because it paints
  to a window DC that DWM is also compositing.
- Presentation uses `StretchDIBits` only; the `CreateDIBSection` plus `BitBlt` fallback was not
  needed for the measured budget.
