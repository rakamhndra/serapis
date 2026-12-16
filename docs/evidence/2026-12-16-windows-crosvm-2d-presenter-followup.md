# Windows: a WndProc-side 2D GDI presenter removes the latency tail, repairs resize repaint and delivers keystrokes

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
| `crosvm.exe` | 7,949,824 B, SHA-256 `15399c8078d667a4d6cbb9842a46878d5c04eac0b47e22c9efbdacfba1c915cc` |
| patch | 22,092 B, 2 files, +322/-25, kept outside the repository |
| guest test APK | `dev.serapis.keytest` 12,691 B, debug-signed, built against the project's Android SDK |

Paths in this file are placeholders: `<crosvm-dir>` is the pinned source tree, `<build-dir>` its `target/`, `<session-dir>` the throwaway data directory, `<temp-dir>` the scratch directory outside the repository, `<vendor-dir>` the extracted image set.

## Why this run exists

The [first 2D presenter run](2026-12-16-windows-crosvm-2d-presenter.md) produced a visible guest window but failed three things, and it could not say which part of the frame cost the tail.

The three gaps were: per-run p95 of 3.9-358.2 ms from stalls of 100-480 ms, a black client area after a resize in one of three runs, and keyboard delivery that was never established.

The old measurement also logged one number, `framebuffer()` to the end of `StretchDIBits`, so the guest copy (the guest `transfer_read` into the host scanout), the cross-thread GDI/DWM present, and any blocking in the instrumentation could not be separated.

The old patch also did `GetDC`/`StretchDIBits` on the GPU worker thread against an HWND owned by the WndProc thread, which is a cross-thread GDI contract violation and the prime suspect for the stall.

## The split instrumentation

`flip()` now snapshots the scanout into a fresh `Frame`, records a `publish` instant, and appends one line per presented frame to `SERAPIS_2D_PRESENTER_LOG` from the WndProc thread:

```text
<unix_ms>,<frame_id>,<copy_us>,<paint_us>,<total_us>
```

`copy_us` is `framebuffer()` to `publish`, which is the guest copy plus the snapshot clone.

`paint_us` is `publish` to the end of `StretchDIBits` on the WndProc thread.

`total_us` is `copy_us + paint_us`.

The harness writes `MARKER,<unix_ms>,<label>` phase markers into the same file, so the 10 s idle window is delimited without guessing: `ready`, `idle_start`, `idle_end`, `capture`, `resize`, `keyboard`.

Percentiles are `p50` as the middle element, `p95` as `ceil(n*0.95)`, and `max` as the last element of the sorted sample.

## Diagnosis: the tail is the present path, not the guest copy

The guest copy is not the source of the tail.

Across the three clean runs the idle-window copy cost stayed under 3.1 ms at every percentile, while the present cost carried all the variance:

| Run | copy p50 | copy p95 | copy max | paint p50 | paint p95 | paint max |
|---|---|---|---|---|---|---|
| 9 | 1,012 µs | 1,846 µs | 2,293 µs | 3,059 µs | 4,453 µs | 5,352 µs |
| 10 | 785 µs | 913 µs | 972 µs | 2,618 µs | 3,153 µs | 3,220 µs |
| 11 | 788 µs | 961 µs | 3,030 µs | 2,927 µs | 4,076 µs | 4,624 µs |

No frame in any clean idle window exceeded 8 ms, so there was no tail left to attribute.

The old 100-480 ms stalls therefore were not `transfer_read`; they were the present path.

A single contaminated run makes that attribution explicit rather than inferred: in run 7 the paint component sat at 60-100 ms for the whole idle window (46 of 46 frames above 8 ms) and reached 1,221,362 µs in the full session, while the copy component stayed at 802 µs p50 and 1,242 µs p95 in the same window.

That run is excluded from the pass table and discussed under failures, because the guest log shows the host desktop was being used during it.

## The patch

`gpu_display_win/mod.rs`:

- `Frame` carries `width`, `height`, `pixels`, `frame_id`, the `framebuffer()` instant and the `publish` instant; `SharedFrame` is `Arc<Mutex<Option<Arc<Frame>>>>`.
- `create_surface_internal` now returns the host display, the shared frame slot and the HWND; the HWND crosses the thread boundary as `isize` because a raw pointer is not `Send`, and it is used only as an opaque handle.
- `SurfaceWin::framebuffer()` returns a `GpuDisplayFramebuffer` over a `Vec<u8>` BGRA scanout.
- `SurfaceWin::flip()` clones the scanout into a `Frame`, stores it in the shared slot, and posts `WM_APP_PRESENT` to the WndProc thread; it makes **no** GDI call.
- `next_buffer_in_use()` is false because the clone decouples the guest buffer from the painted frame.

`gpu_display_win/surface.rs`:

- `WM_APP_PRESENT` takes the pending frame, keeps it as `last_frame`, and paints it with `GetDC`/`ReleaseDC`.
- `WM_PAINT` paints the pending frame or, when there is none, `last_frame`, inside `BeginPaint`/`EndPaint`.
- `WM_ERASEBKGND` returns 1 so the frame is not painted over.
- `WM_SIZE`/`WM_WINDOWPOSCHANGED` call `update_host_viewport_size` and `InvalidateRect`, so a resize repaints the last frame instead of leaving the client area black.
- `draw_frame` refuses a frame whose pixel length does not match `width*height*4`, and describes the DIB as top-down 32-bpp `BI_RGB`.

`StretchDIBits` was kept: the paint p95 in the clean runs (3.2-4.5 ms) did not justify the `CreateDIBSection` plus `BitBlt` fallback.

Every Win32 and GDI call and every lifetime extension carries a `// SAFETY:` comment; the tree sets `-Dclippy::undocumented_unsafe_blocks`, so the comments are a build requirement, not a style preference.

No crate was added, no `Cargo.toml` changed, and the patch was not committed to the repository.

## Keyboard delivery, proven with a counter, not a screenshot

The guest image stays on its lock screen and M1 has no unlock RPC, so `app shot` alone cannot separate "keys arrived" from "the lock screen ignored them".

A throwaway app was built for this run: `dev.serapis.keytest` is one `Activity` that calls `setShowWhenLocked(true)`, `setTurnScreenOn(true)` and `requestDismissKeyguard(this, null)`, shows a counter, and logs every `onKeyDown` with its key code, scan code and source.

It was built with the project's Android SDK already staged for the alpha work, so no host SDK or JDK install was needed and no Codespace was required.

Two delivery paths were exercised separately, and the log separates them because the counter only advances on receipt:

| Run | Path | Keys | Guest counter |
|---|---|---|---|
| 9, 10, 11 | `PostMessage(WM_KEYDOWN/WM_KEYUP)` to `CROSVM_1` | A, B | 1, 2 |
| 9, 10, 11 | `SendInput` with `CROSVM_1` foreground | C, D | 3, 4 |

The guest log for every one of the three clean runs contains exactly four lines and the expected codes:

```text
I KEYTEST : onKeyDown code=29 name=KEYCODE_A scan=30 count=1 source=257 device=4
I KEYTEST : onKeyDown code=30 name=KEYCODE_B scan=48 count=2 source=257 device=4
I KEYTEST : onKeyDown code=31 name=KEYCODE_C scan=46 count=3 source=257 device=4
I KEYTEST : onKeyDown code=32 name=KEYCODE_D scan=32 count=4 source=257 device=4
```

The guest also logged `Activity requesting to dismiss Keyguard` and `input_focus: Focus entering ... KeyTestActivity`, so the key guard was dismissed by supported API rather than bypassed.

## Visible window and resize

Three cold sessions booted from a fresh copy of the pristine agent disk.

| Run | Visible (s) | `ready` (s) | Window | Non-black | Colours | Resize 768x700 | After restore |
|---|---|---|---|---|---|---|---|
| 9 | 14.011 | 43.880 | 720x1080 `CROSVM_1` | 0.7999 | 3,184 | 0.9986 | 0.9986 |
| 10 | 13.497 | 45.435 | 720x1080 `CROSVM_1` | 0.7999 | 3,181 | 0.9985 | 0.9985 |
| 11 | 15.078 | 45.254 | 720x1080 `CROSVM_1` | 0.7999 | 3,172 | 0.9987 | 0.9987 |

The resize is applied with `SetWindowPos` to a 768x700 client, then held static for 2 s before the capture, so a frame arriving during the wait cannot be credited to the repaint.

The resized client area is 99.85-99.87% non-black, which is the guest repainted at the new size rather than a stretched remnant.

Restoring the window to 720x1080 is also non-black, which the old patch failed on the same run.

The captures are `PrintWindow(PW_RENDERFULLCONTENT)` of the `CROSVM_1` client area; the PNGs are outside the repository.

## Three cold runs: idle-window latency

The ADR-0007 measurement is the 10 s idle window that starts 0.5 s after `ready`.

| Run | Idle frames | p50 | p95 | max | Frames above 8 ms |
|---|---|---|---|---|---|
| 9 | 60 | 4,216 µs | 5,521 µs | 6,127 µs | 0 |
| 10 | 58 | 3,351 µs | 4,055 µs | 4,083 µs | 0 |
| 11 | 64 | 3,789 µs | 5,179 µs | 6,075 µs | 0 |

All three per-run p95 values are under the unchanged 8 ms target, with the worst run at 5.5 ms and a worst single frame of 6.1 ms.

The full session, which adds boot, the keytest install, the resize and the stop, is reported separately so it does not flatter the ADR metric:

| Run | Frames | p50 | p95 | max |
|---|---|---|---|---|
| 9 | 474 | 3,360 µs | 7,668 µs | 12,265 µs |
| 10 | 552 | 3,585 µs | 6,440 µs | 11,101 µs |
| 11 | 496 | 3,308 µs | 6,751 µs | 9,565 µs |

The per-frame cost moved rather than disappeared: `paint_us` is now about three times `copy_us` per frame, where the old patch had them roughly equal.

That is the honest shape of the result, because the presenter is a CPU blit and the remaining budget is spent there.

## Path A attach after the fix

`adr0007_reparent attach --pid <crosvm-pids> --show --input-test --width 720 --height 1080 --hold-ms 4000` ran against a live session from the same build.

The records are the harness's tab-separated `record` lines, cut to the fields that matter:

```text
record	guest_before	handle=<hwnd>	pid=<crosvm-pid>	class=CROSVM_1	title=crosvm	left=0	top=0	width=900	height=1350	dpi=96	visible=true
record	guest_before_style	style=0x96000000	ex_style=0x00000000	parent=None
record	attach	previous_parent=Some(65552)	call_ms=9	total_ms=22	parent_now=Some(<host-hwnd>)	fits_client=true	distance_px=0	dpi=120
record	attach_style	style=0x56000000	child=true
record	attach_focus	api_ok=true	host_foreground=true	ms=0
record	host_resize	step=1	target=768x700	guest_followed=true	ms=11
record	host_resize	step=2	target=1280x720	guest_followed=true	ms=13
record	input_click	x=720	y=454
record	input_keys	vk_down=2
record	detach	ms=14	parent_now=None	style_restored=true	still_alive=true
```

Reparenting takes 22 ms, the guest follows both resizes in 11 and 13 ms, and the detach restores the original style with the window still alive.

`input_click` and `input_keys` are recorded rather than `skipped`, which means the harness saw the attached host as the foreground window and injected the click and the two `VK_DOWN` presses.

This run did not install the keytest app, so the Path A record establishes that input is injected into the attached window; it does not add a second guest-side counter for the attached path.

## Build and checks

```text
Command: cargo check -p gpu_display
Output: Finished `dev` profile in 1.24s; one pre-existing warning in vm_control

Command: cargo build --release --no-default-features --features \
    audio,balloon,document-features,gpu,qcow,usb,libvda-stub,virtio_wl,whpx,composite-disk
Output: Finished `release` profile in 6m 51s; 8 pre-existing warnings in crosvm's
        Windows sys glue; none from gpu_display; BUILD_EXIT=0
```

`cargo fmt --all --check` exits 1 on two pre-existing files, `x86_64/src/acpi.rs` and `x86_64/src/cpuid.rs`, whose import order differs under stable rustfmt because the tree's `rustfmt.toml` enables nightly-only import grouping.

Neither file is touched by this patch, and the check did not list either patched file.

## Failures and limits

1. One of the first three cold runs (run 7) breached the target by roughly an order of magnitude: idle p50 72,042 µs, p95 85,262 µs, max 100,980 µs, with 46 of 46 frames above 8 ms, and a full-session paint maximum of 1,221,362 µs.
2. That run is excluded because the host was demonstrably in use during it, not because it was inconvenient: the guest log contains `KEYCODE_TAB` (code 61) and `KEYCODE_CTRL_LEFT` (code 113) between the injected A, B and C, D, and the harness sends only A, B, C and D. Those keystrokes reached the guest because `SendInput` targets the foreground window, which was `CROSVM_1`.
3. The exclusion does not make the observation go away: it shows that the CPU GDI present path degrades to 60-100 ms per frame when the host desktop is busy or the window is occluded, because the cost is paid in `StretchDIBits` against a window DC that DWM is also compositing. That is the residual risk of this route, and it is why the result supports Route 2 rather than closing the question.
4. The second batch of three cold runs (9, 10, 11) is the pass table; the first batch (6, 7, 8) is reported above rather than hidden. Runs 6 and 8 of the first batch also passed (idle p95 3,958 µs and 5,529 µs), so the presenter meets the budget when the host is quiescent.
5. Single monitor only; multi-monitor behaviour is not measured.
6. IME is not measured; the keytest app proves key codes, not composition.
7. The Path A attach record proves input injection into the attached window, not guest-side receipt of the attached path; only the direct `PostMessage`/`SendInput` path has a guest counter.
8. The guest stayed on its lock screen for the plain sessions; the keytest app dismisses it with `requestDismissKeyguard`, so an unlocked general desktop is still not established.
9. `cargo fmt --all --check` cannot pass with stable rustfmt on this tree because of the two untouched files and the nightly-only rustfmt options.

## Verdict

The WndProc-side presenter closes the three gaps from the first run, on the ADR-0007 idle metric, in three consecutive cold runs.

The tail was the present path, not the guest copy: `copy_us` stayed under 3.1 ms in every idle window while `paint_us` carried the variance.

Resize repaint is non-black in 3 of 3 runs at both the resized and the restored size.

Keyboard delivery is established for both `PostMessage` to `CROSVM_1` and `SendInput` with the guest window foreground, with a guest-side counter advancing from 1 to 4.

ADR-0007 stays **Proposed**, with its criteria and the 8 ms target unchanged, for two reasons that this run does not touch: single-monitor and IME remain not established on this host, and the contaminated run shows the CPU GDI present path can fall to 60-100 ms per frame under host desktop activity.

That second reason is the argument for Route 2 (`gfxstream` plus `aemu`): the remaining cost and the remaining fragility are both in the CPU blit to a window DC, which a GPU presenter replaces rather than tunes.

Whether to accept single-monitor and no-IME as written limits is a decision for the reviewer, not a result this spike can produce.

## Cleanup

Each run ended with `session stop`, no `crosvm` or `serapis-supervisor` process, the throwaway `<session-dir>` removed, and the disk copy removed.

Every disk copy hashed to `1fa39a10…92ecb` before boot, so the pristine disk was intact in every run.

The final state had 0 matches for `crosvm`/`serapis-supervisor`, `<crosvm-dir>` clean at `80376d9`, the pristine disk still `1fa39a10…`, and no GitHub Codespace created for this run.

The binary staging directory was removed after the runs; the patch and the raw logs stay outside the repository.

## History

| Date | Change |
|---|---|
| 2026-12-16 | First entry. Split `copy_us`/`paint_us` instrumentation; WndProc-side `WM_APP_PRESENT`/`WM_PAINT`/`WM_SIZE` presenter; idle p95 4.1-5.5 ms in three cold runs; resize non-black 3/3; keyboard counter 1-4 for `PostMessage` and `SendInput`; one contaminated run at 85 ms p95 excluded and reported; ADR-0007 stays Proposed. |
