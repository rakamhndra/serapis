# 0007 - Guest window ownership in M1

- **Date:** 2026-12-01
- **Status:** **Proposed**. The 2026-12-14 Windows spike could not decide it: the pinned Windows
  build presents no guest window, so neither path can be measured
  ([evidence](../evidence/2026-12-14-windows-adr-0007-spike.md)). A 2026-12-15 rebuild of the same
  pin shows that a rebuild alone does not change that
  ([build evidence](../evidence/2026-12-15-windows-crosvm-presenter-build-spike.md)). A 2026-12-16
  minimal 2D presenter produced a visible 720x1080 guest window, but the per-run p95 was unstable,
  resize repaint was flaky and keyboard delivery was not established
  ([evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter.md)). A follow-up the same day
  moved the blit to the WndProc thread and closed all three gaps on the idle metric, but
  single-monitor and IME stay not established and the CPU present path still degrades to 60-100 ms
  per frame when the host desktop is busy
  ([follow-up evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter-followup.md)).
- **Related:** [ADR-0006](0006-shell-egui.md)

## Context

The design document states "one host window containing the guest surface", but does not
state who owns that window. The difference is not a detail: it determines how many times
a frame is copied, how IME works, and whether the same code can run on X11, Wayland, and
Windows.

What is available today:

| Path | Mechanism | Cost |
|---|---|---|
| A. Reparenting | crosvm creates its own window; the Shell calls `SetParent` (Win32) or `XReparentWindow` (X11) | zero copies; fragile on focus, z-order, and IME |
| B. Wayland | crosvm becomes a Wayland client; the Shell becomes a minimal compositor (`smithay`) | zero copies; the Shell must become a compositor |
| C. Texture | crosvm renders to a shared buffer; the Shell uploads it as an `egui` texture | one copy per frame; most portable |

Path B depends on the crosvm display backend available for the `gfxstream` feature. That
is **not verified** and must be checked from `crosvm run --help` before it is considered
seriously.

## Decision to be taken

Decided in M1 Task 10 after a 3 day spike on paths A and C, with evidence:

1. additional p95 latency (target: less than or equal to 8 ms above the direct path),
2. whether the window attaches correctly on resize and multi-monitor,
3. whether keyboard and IME reach the guest without losing events,
4. the amount of platform-specific code required.

Selection rule: **A is used if it attaches without losing keyboard events**; if not, C.
B is considered only if the crosvm Wayland backend is proven to exist and A fails.

## Spike result (2026-12-14, Windows)

The Windows spike ran on the pinned `v0.1.0-alpha` crosvm and stopped before it could compare A with
C ([evidence](../evidence/2026-12-14-windows-adr-0007-spike.md)).

1. **There is no host presentation to own.** crosvm creates a pool of 16 `CROSVM_1` windows at 1x1
   and never shows one: `NoopWindowManager` is used and nothing calls `GuiWindow::show()` at pin
   `80376d9`. The guest renders, but only guest-side (`app shot` returns a 720x1080 PNG while the
   host shows nothing). The alpha and W3 records counted the created HWND, not a visible window.
2. **Path C has no frame source.** The command line offers no surface export, and the only
   presenters are in-process HWND consumers (`gfxstream_backend_setup_window` under
   `gfxstream_display`, a Vulkan host display under `vulkan_display`); this build enables neither.
   Closing that gap means changing crosvm or building a capture stack, which this project does not
   do.
3. **Path A's Win32 half works.** Finding the HWND by process id, changing the style (with the frame
   recalculated through `SetWindowPos(SWP_FRAMECHANGED)`), `SetParent` into a host window, resizing
   with the host, taking the foreground, and detaching all succeeded in 0-10 ms per operation, and the
   guest window survived the round trip. A Windows `Win+Left` test snapped the host to the left half
    and the guest child followed. The attached HWND was the hidden 1x1 pool window. Its pixels stayed
    black under `PrintWindow`, so guest display and keyboard/IME criteria were not exercised.

Therefore the selection rule cannot be applied yet: A does not demonstrably keep keyboard events,
and C has no source to render. This ADR stays **Proposed**. Its criteria stay as written, and the
latency target is **not** redefined after the fact.

## Binary capability of the Windows pin (2026-12-14)

A follow-up audit asked whether a different `--gpu` value on the same binary could produce frames
([evidence](../evidence/2026-12-14-windows-crosvm-presenter.md)). It cannot:

- `--gpu` **parses** `2d`, `3d`/`virglrenderer`, and `gfxstream`, but only `2d` initializes. `3d` and
  `gfxstream` exit with `failed to build rutabaga invalid rutabaga build parameters` and
  `failed to initialize gpu frontend`.
- The binary's PE import table has no `gfxstream_backend`, `vulkan-1`, `d3d11`, or `dxgi`; the only
  graphics-adjacent imports are `gdi32` and `user32`. `host_display feature is not enabled` is
  present and no `GuiWindow::show()` caller exists.
- `GpuMode::Host` maps to `backend=gfxstream` (`serapis-hypervisor`), so **host mode cannot run on
  this pin**; a supervisor `--gpu-argument` with `backend=gfxstream` fails during GPU device creation.

Consequently the pinned binary cannot be configured into a presenter. The only routes to frames are
a re-pinned crosvm with `gfxstream_display` (A) or `vulkan_display` (B), or a capture/stream stack
(C, outside the project boundary). A rebuild is a separate decision; this branch does not attempt it.

## Rebuild capability of the pin (2026-12-15)

A build spike compiled the pin on Windows x64 from source and re-ran the window check ([evidence](../evidence/2026-12-15-windows-crosvm-presenter-build-spike.md)).
It settles the question the packaged binary could not: **a rebuild alone does not produce a presenter**.

- `vulkan_display` **compiles** (503 s, 8.95 MB, 12 additional permissive crates, lock file unchanged), but crosvm never constructs `VulkanCreateParams`, so every surface keeps `HostDisplayWrapper::Uninitialized` and `flip_to` can only answer `HostDisplay is not initialized for this surface`.
- The top-level window is still never shown: `start_hidden` is parsed and never read, and `GuiWindow::show()` still has no caller.
- `gfxstream` fails in the `rutabaga_gfx` build script (`pkg-config ... gfxstream_backend`), and `gfxstream_display` fails at link with `LNK1181: cannot open input file 'gfxstream_backend.lib'`; both need a Windows gfxstream plus aemu build first.
- Runtime with `backend=2d`: the guest boots, crosvm creates 16 hidden 1x1 `CROSVM_1` windows, every `ResourceFlush` returns `ErrUnspec`, and no `flip_to`, `HostDisplay`, or `vulkan` line is logged.
- The rebuilt binary still runs a full Serapis session to `ready`, and the Win32 attach/detach mechanics still work (attach 3 ms, the guest follows a resize in 4 ms, detach 6 ms).

Therefore the next step is a **written decision**, not another build: supply `VulkanCreateParams` and show the window (a crosvm source patch that must go upstream), build gfxstream plus aemu for Windows, or accept a capture path.

## 2D presenter result (2026-12-16)

A minimal 2D CPU/GDI presenter on the pinned tree produced the first **visible non-black guest window** on WHPX. A 720x1080 `CROSVM_1` window showed the Android lock screen at 79.99% non-black with about 3,000 colours in three runs. The patch adds `SurfaceWin::framebuffer`/`flip` (`StretchDIBits`), shows the window, and fixes the non-`vulkan_display` surface-creation send ([evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter.md)).

It does **not** establish Path A. The combined three-run p95 was 5,690 us, but the per-run p95 was 3,925 / 151,630 / 358,174 us; two sessions had 100-480 ms stalls. Resize repaint was black in one of three runs, and keyboard/IME delivery was not established because the guest stayed on its lock screen and M1 has no input RPC. The 8 ms target and the four criteria are **unchanged**. The next step is a presenter follow-up (shared last-frame repaint, a tail investigation, an unlocked-guest keyboard test) or Route 2 (gfxstream plus aemu), not a status change.

## 2D presenter follow-up result (2026-12-16)

The follow-up ran the three gaps from the previous entry as separate experiments on the same pin, with the frame cost split into `copy_us` (`framebuffer()` to publish, the guest copy) and `paint_us` (publish to the end of the blit) ([follow-up evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter-followup.md)).

1. **The tail was the present path, not the guest copy.** `copy_us` stayed under 3.1 ms in every idle window, while `paint_us` carried the variance. The patch now clones the scanout in `flip()`, publishes it as `Arc<Frame>`, and posts `WM_APP_PRESENT`; the WndProc thread owns `GetDC`/`ReleaseDC` and `BeginPaint`/`EndPaint`, so no GDI call runs on the GPU worker thread.
2. **Resize repaint is fixed.** `WM_SIZE`/`WM_WINDOWPOSCHANGED` call `update_host_viewport_size` and `InvalidateRect`, `WM_PAINT` repaints a retained `last_frame`, and `WM_ERASEBKGND` returns 1. The resized client area was 99.85-99.87% non-black in 3 of 3 runs, at both the resized and the restored size.
3. **Keyboard delivery is established.** A throwaway `dev.serapis.keytest` app showed a counter and logged `onKeyDown`. `PostMessage(WM_KEYDOWN)` to `CROSVM_1` delivered A and B, and `SendInput` with the guest foreground delivered C and D, advancing the counter 1 to 4 in 3 of 3 runs. Path A attach with `--input-test` also reparented the window in 22 ms, followed both resizes in 11-13 ms, injected input rather than skipping, and detached with the style restored.

All three per-run idle p95 values were under 8 ms (5,521 / 4,055 / 5,179 us, worst single frame 6,127 us), so the latency criterion is met on the idle window that §Decision defines.

The ADR nonetheless stays **Proposed**, and the four criteria and the 8 ms target stay as written:

- **Single-monitor and IME remain not established.** This host has one monitor and the keytest app proves key codes, not composition.
- **The CPU present path is still fragile under host activity.** A fourth cold run, excluded from the pass table and reported in the evidence, fell to `paint_us` of 60-100 ms per frame (idle p95 85,262 us, full-session paint max 1,221,362 us) while the host desktop was in use; stray `TAB` and `CTRL_LEFT` keys in the guest log prove that use. The remaining cost and the remaining fragility are both in blitting to a window DC that DWM is also compositing.

That second point is the argument for Route 2 (`gfxstream` plus `aemu`), which replaces the CPU blit rather than tuning it. Whether to accept single-monitor and no-IME in writing is a reviewer decision; this result does not make it.


## Consequences until the decision is made

- `serapis-shell` must not import platform-specific window APIs before this ADR has
  status Accepted.
- The frame path in design document §3.3 still applies; what is undecided is only the
  present endpoint, not the render path.
- If the result is C, the M0 latency number (guest side) is no longer the full picture
  and must add the measured copy cost.
- **A Windows presenter comes first.** Until a crosvm Windows build shows the guest surface in a
  window (or a capture-based host surface is accepted in writing), there is nothing for A or C to
  attach or sample, and M3 multi-window work stays blocked.
- **Do not offer `GpuMode::Host` on Windows with the current pin.** The only backend that initializes
  there is `2d`, and it has no presenter; `gfxstream`/`3d` fail at rutabaga init
  ([evidence](../evidence/2026-12-14-windows-crosvm-presenter.md)). The hypervisor enforces this: a
  Windows/WHPX launch spec with `GpuMode::Host` fails validation with `GpuHostNeedsPresenter`
  before crosvm starts.
- The spike's Win32 helpers live in `serapis-vmm-control` (`win32_window`) behind a harness
  example, not in the shell; they are a measurement tool until this ADR is Accepted.
