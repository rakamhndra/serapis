# 0007 - Guest window ownership in M1

- **Date:** 2026-12-01
- **Status:** **Proposed**. The 2026-12-14 Windows spike could not decide it: the pinned Windows
  build presents no guest window, so neither path can be measured
  ([evidence](../evidence/2026-12-14-windows-adr-0007-spike.md))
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
- The spike's Win32 helpers live in `serapis-vmm-control` (`win32_window`) behind a harness
  example, not in the shell; they are a measurement tool until this ADR is Accepted.
