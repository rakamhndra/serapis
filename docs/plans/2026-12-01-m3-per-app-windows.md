# M3 plan: per-app windows

> **Status: outline plus one mandatory prototype, and the prototype is blocked.** The Windows
> ADR-0007 spike ran on 2026-12-14 and could not decide the path: the pinned Windows crosvm presents
> no guest window at all ([evidence](../evidence/2026-12-14-windows-adr-0007-spike.md)). A 2026-12-16
> 2D presenter produced a visible guest window, but the per-run p95 was unstable, resize repaint was
> flaky and keyboard was not established ([evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter.md)).
> A follow-up the same day closed those three gaps and met the 8 ms idle target in three cold runs, but
> single-monitor and IME stay not established, so ADR-0007 stays Proposed
> ([follow-up evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter-followup.md)).
> The technical content of M3 also depends on the M1 result. The numbers here are not verified.

**Goal:** three apps run as three native windows that can be snapped, minimised, and closed
separately, instead of one window holding all of Android.

**Estimated duration:** 6-8 weeks, part time, after M1 stabilises.

---

## 1. Entry requirements

| Requirement | Reason |
|---|---|
| M1 closed with acceptance evidence | M3 stacks bugs across two layers if M1 is not stable. On Windows, the `v0.1.0-alpha` acceptance closes the M1 feature set ([alpha acceptance](../evidence/2026-12-07-windows-alpha-acceptance.md)); the Linux M1 table stays open until a non-nested KVM host exists |
| A Windows spike resolves [ADR-0007](../adr/0007-window-ownership.md) (still Proposed) | it determines how task surfaces reach host windows; path A (reparent crosvm's window) and path C (texture into `egui`) were left open for M3 by [W3](2026-12-07-windows-w3-session-window.md). **Run 2026-12-14: not resolved.** Path C has no frame source; path A's Win32 mechanics work, but the pinned build never shows a guest window, so there is nothing to attach or sample ([evidence](../evidence/2026-12-14-windows-adr-0007-spike.md)). **Run 2026-12-16: still not resolved, but path A is now testable** — a visible guest window, non-black resize and guest-side keyboard delivery in 3 of 3 cold runs, with single-monitor and IME open ([follow-up evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter-followup.md)) |
| The supervisor runs for 2 hours without a forced restart | M3 adds another lifecycle layer |
| The Guest Agent has `launchApp` and `stopApp` | M3 extends them instead of starting from zero |

The ADR-0007 spike is a hard gate, not a parallel track. The alpha shell does not receive guest
pixels ([W3](2026-12-07-windows-w3-session-window.md)); on the pinned build crosvm creates a
hidden display-window pool but has no presenter, so no visible guest window exists
([spike evidence](../evidence/2026-12-14-windows-adr-0007-spike.md)). No host multi-window code may
start until the spike can select and record a usable surface path with the criteria in §5. The M1
Task 10 spike and its measurements were scoped to Linux/KVM and do not transfer to Windows.

The Windows spike ran on 2026-12-14 and returned **blocked**, not a verdict: the pinned Windows
crosvm creates its display window pool but never shows a window, so path A had only a hidden 1x1
window to attach to and path C had no frame source ([evidence](../evidence/2026-12-14-windows-adr-0007-spike.md)).
The gate therefore stays closed. The prerequisite for re-running it is a crosvm Windows build that
presents the guest surface (`gfxstream_display` or `vulkan_display`), or a written decision to accept
a capture-based host surface; until one exists, tasks 1-8 cannot start.

A follow-up audit of the pinned binary explains why: `--gpu` accepts `2d`, `3d` and `gfxstream`, but
only `2d` initializes; `3d`/`gfxstream` fail at rutabaga init, and the binary imports no
gfxstream/Vulkan/D3D/DXGI runtime ([presenter evidence](../evidence/2026-12-14-windows-crosvm-presenter.md)).
Re-pinning crosvm with a presenter is a separate decision, not part of this plan's gate.

A 2026-12-16 follow-up added a 2D CPU/GDI presenter to the pinned tree: it produced a visible
720x1080 guest window, but the per-run p95 was 3.9-358.2 ms, resize repaint was flaky and keyboard
delivery was not established ([evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter.md)).
The gate stays blocked and ADR-0007 stays Proposed; the next step is a presenter follow-up or the
Route 2 decision (gfxstream plus aemu), not task 1.

A second 2026-12-16 run closed those three gaps: the blit moved to the WndProc thread, resize repaint
and keyboard delivery passed in 3 of 3 cold runs, and the idle p95 was 4.1-5.5 ms against the
unchanged 8 ms target ([follow-up evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter-followup.md)).
The gate still stays blocked, but for a narrower reason: ADR-0007 remains Proposed because
single-monitor and IME are not established, and because the CPU present path fell to 60-100 ms per
frame in one run while the host desktop was in use. The open decision is therefore the Route 2 choice
(gfxstream plus aemu) or a written acceptance of the single-monitor and no-IME limits, not another
presenter patch.

## 2. What gets built

`WindowBridge` is a system app in the guest that holds `SurfaceControl` and
`ActivityTaskManager`. One task equals one surface equals one host window. It deliberately
does not use framework hooks (approach B was rejected in design document §1) and does not
use XWayland-style redirection.

| Component | Responsibility | Crate/module |
|---|---|---|
| `WindowBridge` (guest) | task list, surface access, change reports | `guest/window-bridge` |
| `TaskRegistry` (host) | maps `taskId` → host window | `serapis-shell::tasks` |
| `WindowCommand` | `create`, `resize`, `focus`, `close` | `serapis-agent-protocol::window` |
| Lifecycle sync | `onStop`/`onResume` ↔ focus and window visibility | `serapis-supervisor` |

## 3. Task list

| # | Task | Estimate | Completion evidence |
|---|---|---|---|
| 1 | `WindowBridge` prototype: one task, one surface, one window | 2 wks | one app appears in a separate window |
| 2 | `TaskRegistry` plus dynamic window creation in `eframe` | 1 wk | three apps, three windows |
| 3 | Focus sync ↔ `onResume` | 1 wk | the focused app receives input |
| 4 | Resize and per-window DPI | 1 wk | window snapping does not break the app layout |
| 5 | Closing a window calls `stopApp`, not a process `kill` | 3 days | the task leaves `dumpsys activity activities` (and the future `window list`), and its surface is gone from `dumpsys SurfaceFlinger`; the package stays installed in `app list --json` |
| 6 | Notifications: one app, one taskbar icon | 1 wk | each app has a different taskbar icon |
| 7 | Stress test: 8 windows, 30 minutes | 1 wk | no surface leak in `dumpsys SurfaceFlinger` |
| 8 | M3 acceptance | 3 days | evidence file |

## 4. Exit requirements

| Gate | Requirement |
|---|---|
| Three windows | three apps open at once, each can be snapped |
| Lifecycle | closing a window calls `onStop` in the guest instead of killing the VM |
| Focus | the keyboard goes to the focused window with no stray events |
| Stability | 8 windows for 30 minutes without a surface leak |
| No regressions | the M1 acceptance tests still pass |

## 5. Questions the prototype must answer

1. Can `SurfaceControl` hand over the surface of a task that is already running without
   restarting the activity? If not, M3 needs a fresh `launchApp` per window and that has to
   be written down as a limitation.
2. Can one surface be shown in two host windows (for example primary and secondary
   displays)?
3. What is the memory cost of each extra window?

Answers go in the prototype evidence file before task 2 starts.

## 6. Risks

| Risk | Impact | Mitigation |
|---|---|---|
| `SurfaceControl` is an internal API that changes between versions | M3 is fragile | pin to one image build; retest when the build moves |
| IME across two windows | input does not reach the right app | test before task 4 |
| Wrong lifecycle sync | an app stops when another window is focused | contract tests for `onStop`/`onResume` |

## 7. Revision history

| Date | Change | Reason |
|---|---|---|
| 2026-12-01 | Initial outline | marks the dependency on ADR-0007 |
| 2026-12-10 | Recorded that the Windows alpha closes the M1 feature set, made the Windows ADR-0007 spike a hard gate, and corrected Task 5's evidence to a task/surface check instead of `app list` | `app list` returns installed packages, which `stopApp` does not remove; the alpha leaves window ownership to M3 |
| 2026-12-14 | Ran the Windows ADR-0007 spike: path C fast-failed at the surface-export gate, path A's Win32 mechanics were measured, and the pinned crosvm presented no window, so the gate stays blocked | the spike returned blocked rather than a path choice ([evidence](../evidence/2026-12-14-windows-adr-0007-spike.md)) |
| 2026-12-14 | Binary audit: the pin compiles only the 2D path; `3d`/`gfxstream` fail at rutabaga init and no Vulkan/D3D/DXGI runtime is imported | the gate's prerequisite is a re-pinned crosvm, not another configuration ([evidence](../evidence/2026-12-14-windows-crosvm-presenter.md)) |
| 2026-12-15 | Rebuilt the pin with `vulkan_display`: it compiles but never supplies `VulkanCreateParams` and never shows the window, so the prerequisite is a crosvm source change or a gfxstream build, not only a rebuild ([evidence](../evidence/2026-12-15-windows-crosvm-presenter-build-spike.md)) | the 2026-12-14 audit could not say whether a rebuild was enough; it is not |
| 2026-12-16 | A 2D CPU/GDI presenter on the pin produced a visible 720x1080 guest window, but the per-run p95 was 3.9-358.2 ms, resize repaint was flaky and keyboard was not established; the gate stays blocked and ADR-0007 stays Proposed ([evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter.md)) | a visible window exists, but the ADR criteria and the keyboard path are not established |
| 2026-12-16 | Follow-up: WndProc-side present, `WM_PAINT`/`WM_SIZE` repaint and a keytest counter closed the three gaps; idle p95 4.1-5.5 ms, resize non-black 3/3, keyboard counter 1-4 for `PostMessage` and `SendInput`; the gate still stays blocked because single-monitor and IME are not established and one run degraded under host desktop activity ([follow-up evidence](../evidence/2026-12-16-windows-crosvm-2d-presenter-followup.md)) | all three gaps were measurable separately, and the residual cost sits in the CPU blit path, which is a Route 2 argument rather than an ADR-0007 Acceptance |
