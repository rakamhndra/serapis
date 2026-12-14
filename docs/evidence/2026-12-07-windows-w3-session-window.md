# Windows W3: session, window and input

Date: 2026-12-07
Host: Windows 10 22H2 (build 19045), WHPX on, crosvm 0.1.0 from pin `80376d9`.
Spec: [the W3 design](../plans/2026-12-07-windows-w3-session-window.md).

## Summary

A session is real: `serapis session start` brings up the VM and crosvm's guest window,
`serapis session stop` leaves no `crosvm`, killing crosvm makes `serapis status` report it and the
supervisor restart it, and the shell is a Material You status and controls window beside the
guest. This closes acceptance rows 4, 9 and 10.

## What is proven

| Item | Evidence |
|---|---|
| `session start` opens the guest window | the live run: state `booting`, four `crosvm` processes (crosvm's 2D window, as in [W2](2026-12-07-windows-w2-control-plane.md)) |
| `session stop` leaves no `crosvm` | the live run: `taskkill` of the supervisor tree, `crosvm count after stop: 0` |
| killing crosvm restarts it (row 10) | the live run: `updated_ms` advances after the kill and `crosvm` returns |
| the supervisor restarts, bounded | the live run logs `restarting the guest (1/3)` and a second `crosvm pid` |
| the state file drives `status` without the agent | `serapis status --json` reports `booting`, `pid`, `updated_ms` from `state.json` |
| the reserved `session.stop` is answered locally | `serapis-supervisor` `control::tests` and `run.rs` `a_supervisor_stop_is_answered_locally_and_ends_the_run` |
| the Material You theme | `serapis-shell` `theme::tests` (roles, visuals, type scale, the 4 px grid); the shell is 14 tests |
| no regression | `cargo xtask ci` is green (the Unix path is unchanged) |

## The live run

```text
$ serapis --data-dir <data> session start --json
{"pid":4340,"state":"booting"}            exit=0
$ serapis --data-dir <data> status --json
{"pid":4340,"state":"booting","updated_ms":...}
crosvm count: 4
# kill crosvm (acceptance row 10)
$ serapis --data-dir <data> status --json
{"pid":4340,"state":"booting","updated_ms":...}   (newer)   crosvm count: 4
# session stop (acceptance row 9)
$ serapis --data-dir <data> session stop --json
{"state":"stopping"}                      exit=0
crosvm count after stop: 0
```

The guest window is crosvm's 2D window; the guest reaches the framework as in
[M0](2026-12-07-windows-boot-spike.md).

> **Correction (2026-12-14).** "The guest window" here means the window object crosvm creates, not
> a visible window. The Windows ADR-0007 spike found that the pinned build creates a pool of 16
> `CROSVM_1` windows at 1x1 and never shows one (`NoopWindowManager`, no `GuiWindow::show()` caller),
> and that a full-screen capture at `ready` shows no guest surface. The guest renders guest-side, as
> `app shot` proves. The visible-window claims in this file and in acceptance row 4 are corrected by
> [the spike evidence](2026-12-14-windows-adr-0007-spike.md).

## Bug found live

The CLI's `control_path` is `<data-dir>/control.json`, but `session start` launched the
supervisor with `--root <data-dir>/run`, so the supervisor wrote `control.json` under `run/` and
the CLI could not find it. The supervisor's `--root` is now the data dir, so `control.json` and
`state.json` sit where the CLI looks.

A second live finding: the supervisor serves control clients only after `boot_completed`, so the
reserved `session.stop` method cannot be answered while the guest is still booting. `session stop`
therefore stops gracefully over the control socket when the state is `ready`, and otherwise
terminates the supervisor tree by the pid in `state.json`, which guarantees no `crosvm` is left.

## Blocker

A stable READY, the token handshake, and any interactive input need the guest agent (Track A). The
guest window opens and shows the surface during boot regardless; the shell's app actions work once
the agent answers.

## Next

- Track A (the guest agent) to reach READY and exercise launch and screenshot.
- Input: crosvm's `--display-window-keyboard` and `--display-window-mouse` capture the keyboard and
  mouse in its window; the alpha adds no host-side input path.

## History

| Date | Change |
|---|---|
| 2026-12-07 | W3 implemented: the session lifecycle (start, stop, restart), the state file, and the Material You shell. Rows 4, 9 and 10 pass live; READY waits on the agent. |
| 2026-12-14 | Correction: "the guest window" was the created HWND, not a visible window; the pinned build never shows it ([spike](2026-12-14-windows-adr-0007-spike.md)). |
