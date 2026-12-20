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

## `0002-windows-multi-display.patch`

| Item | Value |
|---|---|
| crosvm pin | `80376d9fc557e3d6a43de84f43a93e49e535d5dd` |
| base patch | `0001-windows-2d-presenter-followup.patch` |
| size | 4,951 B |
| diff stat | 3 files, `+3/-71` |
| SHA-256 | `363717da1c74eaffe2ecf411228c9091e9709de9fb5f0bb143fe1a52047b140c` |
| license | BSD-3-Clause, matching crosvm (see below) |
| evidence | [2026-12-17-m3-window-bridge.md](../../docs/evidence/2026-12-17-m3-window-bridge.md) |
| decision | [ADR-0016](../../docs/adr/0016-m3-window-bridge-prototype.md) |

This patch is a delta on top of `0001` and must be applied after it.

It removes the Windows-only single-display guard in `src/crosvm/cmdline.rs` and updates the
multi-display tests in `src/crosvm/gpu_config.rs`, so a two-display `--gpu` value is accepted on
Windows.

It also carries three import-order fixes and one `matches!` formatting fix in
`gpu_display/src/gpu_display_win/surface.rs`, so the `0001` file passes stable `cargo fmt --check`
without editing `0001`.

It applies on top of the `0001` tree and not on the pristine pin.

## `0003-windows-per-scanout-touch-device.patch`

| Item | Value |
|---|---|
| crosvm pin | `80376d9fc557e3d6a43de84f43a93e49e535d5dd` |
| base patch | `0002-windows-multi-display.patch` |
| size | 1,682 B |
| diff stat | 1 file, `+10/-12` |
| license | BSD-3-Clause, matching crosvm |
| decision | [ADR-0018](../../docs/adr/0018-m3-focus-and-display-input.md) |

This delta applies after `0002`. For every multi-touch device index it derives missing width and height from the matching GPU display parameters instead of using 1280x1024 for indices above 0.

## `0004-windows-virtio-input-nonblocking-read.patch`

| Item | Value |
|---|---|
| crosvm pin | `80376d9fc557e3d6a43de84f43a93e49e535d5dd` |
| base patch | `0003-windows-per-scanout-touch-device.patch` |
| size | 3,413 B |
| diff stat | 1 file, `+63/-4` |
| SHA-256 | `215da3ccaad022f5b69ddc0705eda85bc5639ac060b6ca63c2d550acd11ac4eb` |
| license | BSD-3-Clause, matching crosvm |
| evidence | [2026-12-21-issue16-crosvm-virtio-input-stderr.md](../../docs/evidence/2026-12-21-issue16-crosvm-virtio-input-stderr.md) |
| decision | issue #16; [ADR-0018](../../docs/adr/0018-m3-focus-and-display-input.md) Windows input path |

This delta applies after `0003`. It changes `devices/src/virtio/input/event_source.rs` so a `WouldBlock` read from a Windows non-blocking input pipe is treated as an empty read (`Ok(0)`) instead of `EventsReadError`, `Interrupted` retries the read, and other read errors still fail; two unit tests cover the `WouldBlock` and fatal-error cases.

## Apply

```text
git -C <crosvm-dir> checkout 80376d9fc557e3d6a43de84f43a93e49e535d5dd
git -C <crosvm-dir> apply --check <repo>/tools/crosvm/0001-windows-2d-presenter-followup.patch
git -C <crosvm-dir> apply <repo>/tools/crosvm/0001-windows-2d-presenter-followup.patch
git -C <crosvm-dir> apply --check <repo>/tools/crosvm/0002-windows-multi-display.patch
git -C <crosvm-dir> apply <repo>/tools/crosvm/0002-windows-multi-display.patch
git -C <crosvm-dir> apply --check <repo>/tools/crosvm/0003-windows-per-scanout-touch-device.patch
git -C <crosvm-dir> apply <repo>/tools/crosvm/0003-windows-per-scanout-touch-device.patch
git -C <crosvm-dir> apply --check <repo>/tools/crosvm/0004-windows-virtio-input-nonblocking-read.patch
git -C <crosvm-dir> apply <repo>/tools/crosvm/0004-windows-virtio-input-nonblocking-read.patch
```

`0001` touches `gpu_display/src/gpu_display_win/mod.rs` and `gpu_display/src/gpu_display_win/surface.rs`.
`0002` touches `gpu_display/src/gpu_display_win/surface.rs`, `src/crosvm/cmdline.rs` and `src/crosvm/gpu_config.rs`.
`0004` touches `devices/src/virtio/input/event_source.rs`.

A clean `git status --porcelain` in `<crosvm-dir>` after each `--check` means the check did not
mutate the tree.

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
| `crosvm.exe` after `0001` only | 7,949,824 B | `15399c8078d667a4d6cbb9842a46878d5c04eac0b47e22c9efbdacfba1c915cc` |
| `crosvm.exe` after `0001` and `0002` | 7,949,824 B | `905b4b571965f404695a32acf7cfb29b854216962aea2c49cd70614c4cb63928` |
| `crosvm.exe` after `0001` through `0004` | 7,930,880 B | `6a5b29cb441ea8347496fdeb99901c2f5fb1eb7d0d4c8b424839bdacdc390129` |

Stage `crosvm.exe` with the DLLs the build emits beside it: `libslirp-0.dll`, `r8Brain.dll`,
`ucrtbased.dll` and `vcruntime140d.dll`.

The hashes identify the exact binaries the 2026-12-16 and 2026-12-17 evidence was measured with; a
rebuild on a different toolchain can change them without changing behaviour.

`cargo check -p gpu_display` finishes clean, and `cargo fmt --all --check` lists only pre-existing
untouched files under stable rustfmt (`hypervisor/src/haxm.rs`, `hypervisor/src/x86_64.rs`,
`x86_64/src/acpi.rs`, `x86_64/src/cpuid.rs`); none of the patched files is listed.

## What `0001` changes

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

## What `0002` changes

`src/crosvm/cmdline.rs`:

- Removes the Windows-only `num_displays > 1` guard that returned "Only one display is supported".

`src/crosvm/gpu_config.rs`:

- Enables the two multi-display parse tests on Windows by dropping their android/linux-only guard.
- Removes the Windows-only `parse_gpu_options_and_gpu_display_options_multi_display_unsupported_on_windows` test, which asserted the removed guard.

`gpu_display/src/gpu_display_win/surface.rs`:

- Import-order and `matches!` formatting only; no behavior change.

## What `0004` changes

`devices/src/virtio/input/event_source.rs`:

- `EventSourceImpl::receive_events` loops on `ErrorKind::Interrupted` and treats `ErrorKind::WouldBlock` as an empty read (`Ok(0)`), because Windows non-blocking named pipes report `ERROR_NO_DATA` as `WouldBlock` when no input is pending.
- Other read errors still map to `InputError::EventsReadError`, so real failures and disconnects keep their existing logging and exit behavior.
- Unit tests cover a `WouldBlock` read returning zero events and a fatal read error still being reported.

## License

The patched files are crosvm sources, so these patches are **BSD-3-Clause**, not Apache-2.0.

The patched files keep their upstream header: "Use of this source code is governed by a BSD-style
license that can be found in the LICENSE file."

The patches are build input for a local crosvm build and are not distributed as part of a Serapis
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

`0002` carries the upstream `b/332910955` TODO: the single-display restriction on Windows. It
goes upstream with the same patch series.

`0004` is an independent Windows input fix and should go upstream with the same patch series.

If upstream declines the CPU presenter, or if Route 2 (`gfxstream` plus `aemu`) lands first, this
patch is retired; Route 2 replaces the CPU blit rather than tuning it.

## Known limits

- Each presenter pair (scanout, frame slot, HWND) serves one guest display; a second window needs a
  second scanout and a second surface, which `0002` enables.
- Single monitor only in the original ADR-0007 evidence; multi-display behaviour is measured in the
  2026-12-17 evidence.
- IME is not established; keyboard delivery is proven for key codes only.
- The CPU/GDI blit degrades to 60-100 ms per frame when the host desktop is busy, because it paints
  to a window DC that DWM is also compositing.
- Presentation uses `StretchDIBits` only; the `CreateDIBSection` plus `BitBlt` fallback was not
  needed for the measured budget.
