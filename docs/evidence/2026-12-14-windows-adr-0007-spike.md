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
```

Two runs produced the same picture; five runs in total (two before the frame fix, three after) stayed
within these ranges:

| Measurement | Range over five runs |
|---|---|
| `SetParent` call | 0-3 ms |
| attach total (style + refresh + reparent + place + fit) | 1-6 ms |
| guest frame equals host client area | yes, 0 px distance in every run |
| guest DPI after attach | 120 in every run |
| host resize 768x700 → guest followed | 1-9 ms |
| host resize 1280x720 → guest followed | 2-6 ms |
| `SetForegroundWindow(host)` reached foreground | yes, 0-2 ms |
| detach (`SetParent(NULL)`, style restore, frame refresh, position restore) | 6-21 ms |
| style restored exactly | yes in every run |
| window alive after detach | yes in every run |
| guest pixels under `PrintWindow` | one colour, `0,0,0` |

So the Win32 mechanics are cheap and reversible: attach, resize propagation, focus, and detach all
work, and the guest HWND survives the round trip. `SetParent` returned a non-null previous parent
(`Some(65552)`) even though `GetParent` reported none before the style change; the harness records
both rather than assuming a cause.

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

## Session-level numbers (the only objective timings available)

Three cold boots on the agent disk, `serapis session start` → `ready`:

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

"Time until the window opens" has no meaning here: no window opens. Earlier records that quoted
"1.6 s to the first crosvm process" measured process creation, not a window.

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
   propagation, focus, detach) works and costs 0-21 ms per step on this host, and the guest window
   survives the round trip. The guest pixels stay black even when the window is forced visible,
   which matches the missing presenter.

Not established:

1. Whether path A keeps keyboard and IME alive: no rendered surface and a null input result.
2. The p95 latency difference between direct and embedded presentation: there is no direct
   presentation to compare against.
3. Multi-monitor and per-monitor DPI behaviour: the host has one 1920x1080 display at 125%.
4. Any per-window memory cost: the only windows measurable are empty pool windows.

## Verdict

Neither path meets ADR-0007's criteria, and the reason is upstream of the choice: **the Windows
display path has no presenter.** ADR-0007 stays **Proposed**; the M3 gate stays blocked. The next
useful step is not a window-ownership prototype but a crosvm Windows build that actually presents
(`gfxstream_display` or `vulkan_display`), or a written decision to accept a capture-based host
surface. Until then, path A and path C cannot be compared.

## History

| Date | Change |
|---|---|
| 2026-12-14 | Created: path C stopped at the source-level gate; path A mechanics measured on the hidden pool window; no visible guest window on the pinned Windows build; ADR-0007 stays Proposed |
