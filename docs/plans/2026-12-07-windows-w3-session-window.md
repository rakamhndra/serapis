# Windows plan W3: session, window and input

> **Historical status note:** this 2026-12-07 plan records the Material You egui shell and its historical commands are not current guidance; [ADR-0039](../adr/0039-windows-winui3-shell.md) replaced that UI with native WinUI 3.
> The current plan is [2026-12-29-v0.6.0-alpha-native-ui.md](2026-12-29-v0.6.0-alpha-native-ui.md).

**Status:** implemented (2026-12-07); see the
[evidence](../evidence/2026-12-07-windows-w3-session-window.md). Track C of the
[remaining-alpha plan](2026-12-07-windows-remaining-alpha.md) and Phase W3 of the
[Windows plan](2026-12-07-windows-v0.1.0-alpha.md).

> **Correction (2026-12-14):** "the guest window" in this plan refers to a created HWND, not a
> visible Android surface. The pinned Windows build creates hidden 1x1 display-window HWNDs but
> never presents the guest. The alpha acceptance row for a visible guest window is now **not
> established** ([spike evidence](../evidence/2026-12-14-windows-adr-0007-spike.md)).

This phase makes a session real: `serapis session start` brings up the VM and its guest window,
`serapis session stop` takes it down with nothing left behind, and a Material You shell shows the
session and drives the app actions. It closes acceptance rows 4, 9 and 10.

## 1. Goal and definition of done

1. `serapis session start` opens crosvm's guest window with the Android surface and returns when
   the VM is up.
2. `serapis session stop` leaves no `crosvm` process.
3. Killing the VM makes `serapis status --json` report it and the supervisor restart it.
4. The shell is a Material You window that shows the session and issues the app RPCs.

## 2. Locked decisions

| # | Decision | Source |
|---|---|---|
| 1 | crosvm owns the guest window; the shell does not embed it | the user |
| 2 | The CLI owns the supervisor process; `session start` spawns it, `session stop` stops it | the user |
| 3 | `session stop` is a reserved supervisor-local RPC method, not a new frame kind | the user |
| 4 | The shell is a Material You status and controls window beside the guest window | the user |
| 5 | Host-side input forwarding is not built; crosvm's window captures keyboard and mouse | this design |
| 6 | The supervisor loops `spawn -> run` and restarts on `Restart` or a link death | this design |
| 7 | The session state is a file the supervisor writes, not an RPC, so `status` works without the agent | this design |

## 3. Window and input

The supervisor launches crosvm with `--gpu displays=[[mode=windowed[720,1280]]],backend=2d` (the
alpha display path) plus `--display-window-keyboard` and `--display-window-mouse`, so the guest
home screen appears in crosvm's own window and that window captures the keyboard and mouse
(`crosvm run --help` at pin `80376d9`). No host-side `sendTouch`/`sendKey` path is built in W3.

This resolves [ADR-0007](../adr/0007-window-ownership.md) for the alpha as "the guest window is
crosvm's; the shell does not embed the surface". Path A (reparent) and path C (texture) stay open
for M3, which is where window embedding belongs (the design's two-stage windowing). The deviation
from the design's "one window" is recorded as an accepted alpha limitation.

## 4. The shell

`serapis-shell` becomes a Material You egui window that runs beside the guest window. It shows the
session state and profile from `getStatus`, and offers the app actions (`list`, `install`,
`launch`, `shot`) by issuing the same RPCs as the CLI. Theming comes from the tokens in
[Material You](../design/2026-12-07-material-you.md) applied through a custom egui theme (colours,
type scale, shape, spacing, elevation), not a Material component library
([ADR-0006](../adr/0006-shell-egui.md)). The shell imports no platform-specific window API
(the [ADR-0007](../adr/0007-window-ownership.md) constraint) and reaches the supervisor through
the shared control client.

## 5. Session lifecycle

| Command | Behaviour |
|---|---|
| `serapis session start` | read `<data-dir>/session.toml`, resolve the supervisor binary (a sibling of `serapis`, overridable for tests), assemble its command line, spawn it detached, and return once `<data-dir>/run/session.json` reports the VM `running` (crosvm spawned and the transport connected). It does not wait for READY. |
| `serapis session stop` | when the state is `ready`, send the reserved method `session.stop` on the control socket; the supervisor kills crosvm, replies, and exits. Otherwise the control loop is not running (it starts after `boot_completed`), so terminate the supervisor tree by the pid in `state.json`. Either way no `crosvm` is left. |
| `serapis status --json` | read `<data-dir>/run/session.json` and report `{state, pid, updated_ms}` (row 10); when the state is `ready` and the agent answers, add the `getStatus` fields. |

**State file.** The supervisor writes `<data-dir>/state.json` atomically (write then rename)
on every transition, carrying the supervisor state machine's state
(`crates/serapis-core/src/state.rs`, lowercased: `booting`, `ready`, `restarting`, `stopping`,
`failed`) plus its PID and a timestamp. The CLI and the shell read it, so `status` and the shell
work without the guest agent; the file is authoritative for the VM lifecycle.

**Recovery.** The supervisor binary loops `spawn -> run`. On `Outcome::Restart` (a missed
heartbeat or a boot timeout) or a link death it re-spawns crosvm and runs again; it exits only on
`Outcome::Shutdown` or after the state machine reaches `Failed`. So killing the VM makes the
supervisor bring it back, which is acceptance row 10.

READY (the state after the token handshake and `boot_completed`) needs the guest agent
(Track A). Until it exists the supervisor keeps booting and, after the boot timeout, restarts; the
guest window still opens and shows the surface during boot.

## 6. Config and data dir

The supervisor keeps its flag interface. `session start` reads a small `<data-dir>/session.json`:

| Key | Meaning |
|---|---|
| `profile` | the device profile name |
| `memory_mb` | guest RAM |
| `gpu_mode` | `guest` (the 2D backend) for the alpha |
| `session` | the pipe/endpoint session name |
| `image_dir` | the extracted image directory |
| `disk` | the GPT disk image |

`serapis init` (Track B) writes this file. For W3 evidence it is written once by hand. The
supervisor records its PID beside `control.json` for diagnostics.

## 7. The reserved control method

`session.stop` is an `RpcRequest` the supervisor's control loop handles locally: it kills crosvm,
writes an `RpcResponse`, and exits, instead of forwarding to the guest. It is documented in
[control-api.md](../reference/control-api.md) as a **supervisor-level** method (adding a method is
a minor change per `control-api.md` §1); it is not a guest method. The frame format is unchanged
([ADR-0012](../adr/0012-rpc-wire-format.md)), so no ADR amendment is needed.

## 8. Coupling to the other tracks

- Row 4 (the guest window) works without the agent; `session start` returns once the window is up.
- A stable READY and any `status` value need the guest agent, which is Track A.
- The disk must exist; `serapis init` (Track B) produces it, and W3 assumes a provisioned
  `image_dir` and disk.

## 9. Testing and evidence

Unit tests (no VM):

- the `session.toml` round-trip and the spec/argv construction `session start` performs;
- the `session.json` state file round-trip (atomic write and read), including each state;
- the `session.stop` interception: it is answered locally and not forwarded to the guest;
- the supervisor restart loop: `Restart` re-spawns, `Shutdown` does not;
- the Material You token mapping to an egui theme.

Live evidence:

- `serapis session start` opens crosvm's window with the Android home screen (needs the working
  guest, not the agent);
- `serapis session stop` leaves no `crosvm` (a process check);
- killing crosvm makes `serapis status --json` report it and the supervisor restart it.

## 10. Out of scope

- gfxstream and window embedding (M3); the guest window is crosvm's.
- Host-side input forwarding (`sendTouch`, `sendKey`), clipboard and files (W4).
- `serapis init`'s download (Track B) and the guest agent (Track A).
- Audio (W4 or an accepted limitation).

## 11. Revision history

| Date | Change |
|---|---|
| 2026-12-07 | Created from the W3 brainstorm: crosvm owns the window, the CLI owns the supervisor, `session.stop` is a reserved method, the shell is a Material You status and controls window. |
