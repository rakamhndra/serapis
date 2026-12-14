# Windows ADR-0007 spike: the guest window is never presented, so ownership cannot be decided

| Item | Value |
|---|---|
| date | 2026-12-14 |
| OS / version | Windows 10 Pro 22H2, build 19045 |
| CPU / RAM | Intel Core i5-8350U (4c/8t) / 7.8 GB |
| GPU / driver | Intel UHD Graphics 620 / 31.0.101.2141 |
| display | one monitor, 1920x1080 physical, 125% scaling (120 DPI at the harness) |
| crosvm | `crosvm 0.1.0`, pin `80376d9`, the `v0.1.0-alpha` package binary |
| image build ID | `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug` |
| guest kernel | `Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761` |
| guest disk | agent disk, 12,884,901,888 B, SHA-256 `c6ca22f616944c8be1c78942f7c7cb86e28c512b3f404437e740ca7cd6e7f31e` |
| display mode | `--gpu displays=[[mode=windowed[720,1280]]],backend=2d` (the alpha path) |
| code under test | branch `spike/adr-0007-windows-window-ownership` |

Paths in this file are placeholders: `<repo>` is the clone, `<session-dir>` the throwaway data
directory, `<package-dir>` the unpacked alpha package, `<vendor-dir>` the extracted image
directory, `<agent-disk>` the agent disk image, `<out>` the scratch directory outside the repo.

## Why this run exists

[ADR-0007](../adr/0007-window-ownership.md) is still Proposed. Its decision rule is: **use path A
(reparent crosvm's window) if it attaches without losing keyboard events; otherwise use path C
(render the surface into `egui`)**. The [M3 plan](../plans/2026-12-01-m3-per-app-windows.md) makes a
Windows spike a hard gate before any multi-window code, because the M1 Task 10 measurements were
taken on Linux/KVM and do not transfer to the Windows 2D backend.

This run had two jobs: establish what the pinned Windows crosvm can give a host window, and measure
path A against the criteria ADR-0007 lists.

## What the pinned crosvm can present

### The command line offers no cross-process surface

`<package-dir>\crosvm.exe run --help` (575 lines) was captured and searched. The display-related
surface is:

```text
--gpu ... displays=[[GpuDisplayParameters]] - The list of virtual displays to create
           mode=(borderless_full_screen|windowed[width,height])
           hidden[=true|=false]
           horizontal-dpi=INT / vertical-dpi=INT
--display-window-keyboard   capture keyboard input from the display window
--display-window-mouse      capture keyboard input from the display window
```

There is no flag for an exported surface, a shared buffer, a DXGI handle, or an IPC endpoint. The
only consumer of the display is the crosvm process itself.

### The Windows display backend renders in-process, and this build has no presenter

At pin `80376d9` in the crosvm tree:

- `gpu_display/src/gpu_display_win/surface.rs` creates a `Surface` on a `GuiWindow` (an HWND) and
  uses `NoopWindowManager as WindowManager`.
- `gpu_display/src/gpu_display_win/window_manager.rs` defines `NoopWindowManager`, whose
  `new()`, `set_initial_window_pos()` and `handle_window_pos_message()` are empty.
- `gpu_display/src/gpu_display_win/window.rs` has `GuiWindow::show()` (which calls `ShowWindow`),
  but **nothing in `gpu_display_win` calls it**; the only `show()` call sites in the tree are the
  definition and unrelated ones.
- Presentation into the HWND is compiled in only as an in-process call:
  `gfxstream_backend_setup_window(hwnd, ...)` under `gfxstream_display`, or a Vulkan host display
  under `vulkan_display`. The `flip_to` path without `vulkan_display` answers
  `host_display feature is not enabled`.
- The alpha binary was built without `gfxstream_display` and without `vulkan_display`
  (`docs/reference/crosvm-flags.md`, history row 2026-12-07). A byte scan of the packaged
  `crosvm.exe` finds the `host_display feature is not enabled` string and does not find the
  `gfxstream_backend_setup_window` symbol.

The consequence is measurable: crosvm creates the display window pool, then never shows any of it.

### Measured: windows exist, none is visible

With a session at `ready`, enumerating every top-level window of every `crosvm.exe` process gave:

| Window | Count | Geometry | Visible |
|---|---|---|---|
| `CROSVM_1` (display pool) | 16 | 1x1 at 0,0 | no |
| `IME` (`Default IME`) | 1 | 0x0 | no |
| `ConsoleWindowClass` | 1 | 895x518 at 120 DPI | yes, but it is the console of `crosvm.exe`, not the guest |

crosvm's own stderr confirms the surface is created without a presenter:

```text
INFO gpu_display::gpu_display_win::window] Creating GUI window for scanout 0
INFO gpu_display::gpu_display_win::window] Created window 0x61007e
...
INFO gpu_display::gpu_display_win::surface] Creating surface 2 to associate with scanout 0
```

A full-screen capture at `ready` shows the desktop and one black window titled with the
`crosvm.exe` path (the console). No Android surface is on screen.

### Forcing the pool window visible does not produce pixels

The harness applies the style with `SetWindowLongW` and then calls
`SetWindowPos(..., SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)`,
because `SetWindowLongW` only writes cached data and a `WS_CHILD` change does not take effect
without it. With the style applied, `ShowWindow(SW_SHOW)` called, and the window parented and sized
to the host client area, `PrintWindow(hwnd, PW_RENDERFULLCONTENT)` on the guest window returns a
1010x538 image with **one** colour: `0,0,0`, luma mean 0.00, standard deviation 0.00, dominant
fraction 1.0000.

The instrument was checked on the same host in the same session: the same call on the browser window
returned 422 distinct colours (luma mean 28.85, standard deviation 33.44), so an all-black result is
not a property of `PrintWindow` here. Screen capture was dropped as evidence because the desktop was
in use during the run and the region behind the host window changed between samples; the first
capture path produced 93% black and the later one 39% dominant colour purely because the browser
behind it changed. The HWND-level `PrintWindow` result is the one this file relies on.

### Correction to the earlier record

The W3 and alpha evidence say crosvm's 2D window is created and row 4 passes. Both statements hold
only for **creation**: an HWND pool exists and `app shot` reads the guest framebuffer through the
agent. Neither recorded a visible host window, and this run shows there is none. The alpha's "window"
claim should be read as "the guest is running and can be screenshotted", not "the user sees the
guest on screen".

## Path C fast-fail

Path C needs a frame source outside crosvm. The evidence above says there is none:

1. no command-line or IPC export of the surface;
2. the presenter is an in-process HWND consumer, and this build does not even enable it;
3. the only alternatives left are modifying crosvm to export frames, or building a capture stack
   (DXGI desktop duplication / `PrintWindow` / GDI) in Serapis.

Both alternatives are out of scope for this spike and for the project's "no own GPU or capture
stack" boundary ([ADR-0007](../adr/0007-window-ownership.md), project principles). **Path C was
stopped before a prototype was written**, as the task required. The `egui` texture path cannot be
measured against a frame source that does not exist.

## Path A: mechanics, measured

The Win32 surface is isolated in `crates/serapis-vmm-control/src/win32_window.rs` (safe wrappers,
`// SAFETY:` on every block) and driven by
`crates/serapis-vmm-control/examples/adr0007_reparent.rs`. No `unsafe` was added to
`serapis-shell`, and no crate was added. The harness creates its own host window, finds the guest
HWND by process id, reparents it, resizes, focuses, detaches, and prints tab-separated records.

Command (abridged; `<pids>` are the `crosvm.exe` processes of the session):

```text
adr0007_reparent.exe attach --pid <p1> --pid <p2> --pid <p3> --pid <p4> \
    --handle <hwnd> --show --hold-ms 20000
adr0007_reparent.exe attach --pid <p1> --pid <p2> --pid <p3> --pid <p4> \
    --handle <hwnd> --show --snap-test --hold-ms 20000
```

The first command is the ordinary attach/resize/focus/detach pass. The second injects the Windows
`Win+Left` snap chord while the host is foreground, then records the resulting frame and guest
parent. All Win32 mutations are isolated in the example and `serapis-vmm-control`; the shell remains
untouched.

Repeated ordinary attach runs showed the same mechanical result; the table gives the observed range,
not a percentile distribution. The single `--snap-test` run is listed separately because the
injected Windows chord did not change the host geometry and its first subsequent resize did not
settle.

| Measurement | Ordinary attach runs |
|---|---|
| `SetParent` call | 0-1 ms |
| attach total (style + refresh + reparent + place + fit) | 2-6 ms |
| guest frame equals host client area | yes, 0 px distance in every run |
| guest DPI after attach | 120 in every run |
| host resize 768x700 → guest followed | 1-6 ms; all ordinary runs followed |
| host resize 1280x720 → guest followed | 1-6 ms; all ordinary runs followed |
| `SetForegroundWindow(host)` reached foreground | yes, 0-2 ms |
| host z-order | nearest previous top-level handle recorded; foreground remained host |
| detach (`SetParent` to original parent, style restore, frame refresh, position restore) | 3-10 ms |
| style restored exactly | yes in every run |
| window alive after detach | yes in every run |
| guest pixels under `PrintWindow` | one colour, `0,0,0`, 1.0000 dominant fraction |

`adr0007_reparent.exe attach` was run with `--snap-test` after verifying that the host was
foreground. The harness injects Win+Left and pumps its message queue until the host frame changes
and the guest matches the new client area:

| Observation | Result |
|---|---|
| host frame before chord | 900x700 at (80,80) |
| host frame after snap | 976x1088 at (-8,0) |
| guest follows the snapped client rectangle | yes, within 2 px |
| guest parent remains the host | yes |
| resize after snap (768x700, 1280x720) | 29 ms and 67 ms; guest client followed both |

This confirms the Windows shell snapped the host in this run. An earlier harness version slept
without pumping `WM_SIZE` and produced an invalid no-change result; that attempt is excluded. The
current harness verifies the resulting bounds and guest-follow result instead of treating the hotkey
call itself as proof.

So the Win32 mechanics are cheap and reversible in the ordinary run: attach, resize propagation,
focus and detach all work, and the guest HWND survives the round trip.

The attached guest window reports 96 DPI before parenting and 120 DPI (the host's 125% scale) after
`SetParent`. Microsoft's `SetParent` documentation says cross-process parenting can force-reset the
child process's DPI awareness; this is a process-wide side effect, not proof of correct multi-monitor
DPI handling. The crosvm worker is stopped after each run, so no reset persisted to a later run.

The `SetParent` API's non-null previous-handle result and `GetAncestor(GA_PARENT)`'s normalized parent
record are both kept in the raw harness output; the evidence does not infer a cause from that
difference.

What this does **not** show is a working path A: the window it attached is the hidden 1x1 pool
window that crosvm never presents. There is no rendered surface to judge, so the criteria that
matter (visible attach, keyboard/IME integrity, latency) cannot be evaluated on this pin.

## Input

The harness clicked the centre of the attached guest area once and sent `VK_DOWN` twice through
`keybd_event`, because crosvm was started with `--display-window-keyboard`. The guest was asked for
a screenshot before and after (Settings foreground, 720x1080):

| Sample | Bytes | Pixel difference |
|---|---|---|
| before | 651,670 | — |
| after | 651,670 | mean channel difference 0.000, changed fraction 0.0000 |

The negative result is consistent with two explanations and the run does not separate them: the
keys never reached the guest, or Settings does not change visibly on two DPAD presses. **Keyboard
delivery is not established.** IME was not exercised: the only IME artefact is a hidden
`Default IME` window owned by crosvm. **IME is not established.**

## Session-level numbers; direct-window baseline unavailable

Three cold boots on the agent disk, `serapis session start` → `ready`:

Command: set `SERAPIS_CROSVM` to the pinned package binary, then run `serapis --data-dir <session-dir> session start`; poll `serapis --data-dir <session-dir> status --json` until `state=ready`.

| Boot | `session start` call | time to `ready` |
|---|---|---|
| 1 | 787 ms | 38.87 s |
| 2 | 775 ms | 27.50 s |
| 3 | 174 ms | 22.68 s |

Guest screenshot through the agent (`app shot`, 720x1080 PNG):

| Sample | Latency | Bytes |
|---|---|---|
| 1 | 2,184 ms | 644,110 |
| 2 | 1,029 ms | 651,510 |
| 3 | 825 ms | 648,643 |

`app shot` has no host-window latency because it calls the guest agent directly.

| Metric | p50 | p95 (nearest rank) | max | n |
|---|---:|---:|---:|---:|
| `session start` → agent `ready` | 27,499 ms | 38,865 ms | 38,865 ms | 3 |
| guest `app shot` response | 1,029 ms | 2,184 ms | 2,184 ms | 3 |

These are session/screenshot metrics, **not** a substitute for the ADR's p95 extra presentation
latency. That comparison remains unmeasurable without a visible direct path and a Path C frame source.

## M3 prototype questions

| Question | Answer |
|---|---|
| Can `SurfaceControl` hand over a running task's surface? | Not tested. `WindowBridge` was not built: the host cannot present even one surface, so a per-task surface would have nowhere to go |
| Can one surface be shown in two host windows? | Not established; no surface reaches the host |
| Memory cost of each extra window | Not established. The 16-window pool exists, but it carries no surface; a per-window cost measured on empty 1x1 windows would be misleading |

## Cleanup

Each run ended with `serapis session stop`. After every stop no `crosvm.exe` remained
(`crosvm_after_stop` empty), the harness reported the guest handle `gone=true`, and
`serapis status --json` returned `{"state":"stopped"}`. The throwaway session directory was removed
after the run.

## What this establishes, and what it does not

Established, with commands and numbers above:

1. The pinned Windows crosvm, as shipped in `v0.1.0-alpha`, creates its display window pool but
   never shows a window; the guest is rendered guest-side and reachable only through `app shot`.
2. There is no cross-process surface interface, so path C cannot be built without changing crosvm
   or adding a capture stack.
3. The Win32 half of path A (find by pid, `SetParent`, style change with `SWP_FRAMECHANGED`, resize
   propagation, focus, detach) works and costs 0-10 ms per operation on the ordinary path. The
   guest window survives the round trip, but its pixels stay black even when forced visible.
4. A single Windows `Win+Left` Snap test placed the host at the left half, and the guest child
   followed the snapped client bounds; the result and host z-order readings are recorded above.

Not established:

1. Whether path A keeps keyboard and IME alive: no rendered surface and a null input result.
2. The p95 latency difference between direct and embedded presentation: there is no direct
   presentation to compare against.
3. Moving across monitors or mixed-DPI displays: only one 1920x1080 display at 125% was present.
   Reparenting changed the window's reported DPI from 96 to 120, but that is not a multi-monitor test.
4. Any per-window memory cost: the only windows measurable are empty pool windows.

## Verdict

Neither path meets ADR-0007's criteria, and the reason is upstream of the choice: **the Windows
display path has no presenter.** ADR-0007 stays **Proposed**; the M3 gate stays blocked. A follow-up
binary audit shows the pinned build compiles only the 2D path and imports no Vulkan/D3D/DXGI
runtime ([presenter evidence](2026-12-14-windows-crosvm-presenter.md)).

The next useful step is not a window-ownership prototype but a crosvm Windows build that actually
presents (`gfxstream_display` or `vulkan_display`), or a written decision to accept a capture-based
host surface. Until then, path A and path C cannot be compared.

## Sources

Microsoft API contracts used by the harness:

- [SetParent](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setparent):
  style bits are not changed automatically; set `WS_CHILD` before attaching and restore the
  non-child style after detaching. The same page documents cross-process DPI-awareness reset.
- [SetWindowLongW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowlongw):
  zero is ambiguous without `SetLastError(0)` and reading `GetLastError`; frame-style changes are
  cached until `SetWindowPos(SWP_FRAMECHANGED)`.
- [SetWindowPos](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowpos):
  `SWP_FRAMECHANGED` recalculates the frame without changing size, position, or z-order.
- [GetAncestor](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getancestor):
  `GA_PARENT` reads the real parent and excludes the owner returned by `GetParent` for popup
  windows.
- [PrintWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-printwindow):
  used only to capture the already-existing guest HWND for this diagnosis; it is not proposed as a
  Path C frame transport.

Pinned crosvm source (commit `80376d9`):

- `gpu_display/src/gpu_display_win/surface.rs`: Windows `Surface` uses
  `NoopWindowManager as WindowManager`.
- `gpu_display/src/gpu_display_win/window_manager.rs`: `NoopWindowManager` performs no window
  placement or show action.
- `gpu_display/src/gpu_display_win/window.rs`: `GuiWindow::show()` exists but has no caller in the
  Windows display path at this pin.
- `gpu_display/src/gpu_display_win/mod.rs`: without `vulkan_display`, `flip_to` returns
  `host_display feature is not enabled`.
- `gpu_display/src/gpu_display_win/surface.rs`: `gfxstream_backend_setup_window` is compiled only
  with `gfxstream_display`.

## History

| Date | Change |
|---|---|
| 2026-12-14 | Created: path C stopped at the source-level gate; path A mechanics measured on the hidden pool window; no visible guest window on the pinned Windows build; ADR-0007 stays Proposed |
