# Remaining work to v0.1.0-alpha

> **For agentic workers:** this is a roadmap, not a task-level plan. Each build track below gets
> its own design spec (brainstorming) and task-level plan (writing-plans) before implementation.
> Track the tracks here; track the tasks in each track's own plan.

**Goal:** ship the first public alpha, `v0.1.0-alpha`, on Windows x64
([ADR-0013](../adr/0013-windows-first-v0.1.0-alpha.md),
[Windows plan](2026-12-07-windows-v0.1.0-alpha.md)).

**Architecture:** the host is a supervisor that owns crosvm and the guest lifecycle, a CLI and an
egui shell that reach it over the control socket, and a materialised Android guest with a system
agent on `hvc3`/`hvc4`. W1 (boot) and W2 (control plane) are done; the rest is the session
lifecycle, the app surface, and the release.

**Baseline (verified 2026-12-07):** `main` == `origin/main`; `cargo xtask ci` green (46 test
binaries, docs, i18n); the `tools/m0` Python tests green.

| Done | Evidence |
|---|---|
| M0 Windows wall (missing `frp`) and W1 `sys.boot_completed=1` | [boot spike](../evidence/2026-12-07-windows-boot-spike.md) |
| W2 control plane (transport seam, `run-mp`/named pipes, TCP control socket) | [W2 evidence](../evidence/2026-12-07-windows-w2-control-plane.md) |
| ADR-0014 accepted | [ADR-0014](../adr/0014-windows-transport.md) |

## How the tracks map to the acceptance table

| Acceptance row | Track |
|---|---|
| 3 `serapis init` | B |
| 4 `session start` window, 9 `session stop`, 10 recovery | C |
| 5 install, 6 launch, 7 shot, 8 audio | A (needs the agent) + D |
| 1 prerequisites | done (P0.6) |
| 2 install, 11 stability, 12 docs, 13 release | E |
| a real `status` value | A |

## Track A: the guest agent (unblocks a real `status`, rows 5-7)

The only recorded blocker. Needs a Linux build host (the plan section 2 names it); the old VM is
gone. Steps: install Gradle 8.14.3 + JDK 17 + Android SDK 35 there; build `guest/agent`; sign with
the platform key; inject into `super.raw` with the M1 `tools/m1/lp_tool.py` path (`mkfs.erofs`,
`avbtool`); rebuild the GPT disk. Gate: `serapis status` returns a value from the real guest, and
`app list --json` shows an installed package. Design needed: no (the M1 tooling exists); it is an
infrastructure task with a short runbook.

Status (2026-12-08): **done** on a GitHub Codespace build host. The agent was built, injected, and
the real guest answered `status` and `app shot`; `app list` is still unimplemented (Track D). The
graceful `session stop` leaves crosvm multiprocess workers (row 9), which needs a tree kill. See
[the evidence](../evidence/2026-12-08-track-a-guest-agent.md).

## Track B: `serapis init` (row 3)

`serapis init` must download or verify the image, write the config, and assemble the boot disk
(reuse `tools/m0/build_gpt_disk.py` logic in `serapis-hypervisor`). The `serapis-provision` crate
already downloads and verifies; the command is not wired. `session start` depends on it. Design
needed: light (the CLI surface is in `cli.md`).

Status (2026-12-08): `serapis init --vendor <dir>` is wired (`image::build` plus a Rust port of the
GPT builder in `serapis-hypervisor::gpt`), idempotent, and the produced disk boots (`vda1..vda19`).
The remote download channel is not built, so row 3 is partial. See
[the evidence](../evidence/2026-12-08-track-b-init.md).

## Track C: W3 session lifecycle, window, input (rows 4, 9, 10) — done 2026-12-07

Implemented: `session start/stop`, the `state.json` lifecycle file, the bounded restart loop, the
crosvm display-window pool (`--display-window-keyboard/mouse`), and the Material You shell. Rows 9
and 10 pass live. **Row 4 is not established:** the pinned build creates hidden 1x1 HWNDs and never
presents guest pixels ([correction and spike evidence](../evidence/2026-12-14-windows-adr-0007-spike.md)).
The W3 record's earlier "window" wording meant a created HWND, not a visible guest window. A stable
READY still waits on Track A.

## Track D: W4 apps (rows 5-8)

`app install/launch/stop/shot` and audio, over the existing agent RPC methods (`install_package`,
`launch_app`, `get_screenshot`). Depends on A (a real guest) and C (a window for `launch`/`shot`).
Design needed: light (the methods and `cli.md` exist).

Status (2026-12-08): `app list`, `launch` and `shot` pass live; `install` returns a structured
failure for a persistent APK (a user APK is still needed). See
[the evidence](../evidence/2026-12-08-track-d-app-surface.md).

## Track E: W5 release (rows 2, 11, 12, 13)

Portable zip + launcher, quickstart/troubleshooting/limitations/uninstall docs, the one-hour
stability run, and the `v0.1.0-alpha` tag with checksums and changelog. Depends on C and D.
Design needed: no (the packaging plan is in the Windows plan section 10).

Status (2026-12-08): `cargo xtask package` builds the portable zip (binaries, crosvm, sensors host,
launcher, preflight, licence files, docs, `SHA256SUMS`); the user docs are in `docs/alpha/`. The
one-hour stability run (row 11) passed ([evidence](../evidence/2026-12-08-stability-run.md)).
Published on 2026-12-09: the artifact was rebuilt from the release commit, because the first zip
predated the `session stop` fix, re-exercised end to end, and tagged. See
[the packaging evidence](../evidence/2026-12-08-track-e-packaging.md) and
[the rebuild evidence](../evidence/2026-12-09-alpha-rebuild.md).

## Recommended sequence

1. **C is done** (2026-12-07).
2. **A next** (infrastructure): the guest agent unblocks a real `status`, READY, and rows 5-7; the
   Linux build host is the dependency.
3. **B**, then **D** (D needs A and C), then **E**.

The immediate next action is a design pass on W3 (Track C): the window/frame/input decisions, the
`session start/stop` semantics, and the Material You application to the shell.

## Status

- **C** done (2026-12-07).
- **A** done: the guest agent is built, injected and verified
  ([evidence](../evidence/2026-12-08-track-a-guest-agent.md)).
- **B** done: `serapis init` assembles the disk, and `--channel` downloads, verifies and extracts
  the image ([evidence](../evidence/2026-12-08-track-b-init.md)).
- **D** done: `app list`/`launch`/`shot` live, and a user APK installs
  ([evidence](../evidence/2026-12-08-track-d-app-surface.md),
  [row 5](../evidence/2026-12-08-row-5-user-apk.md)).
- **E** done: the portable zip ships crosvm's runtime DLLs and was exercised end to end
  ([evidence](../evidence/2026-12-08-track-e-packaging.md)).

The one-hour stability run (row 11) passes, the forced power-off recovers (row 10), and the
session-stop race is fixed (row 9). Twelve of the thirteen rows are closed; row 4, a visible guest
window, is **not established** because the pinned crosvm has no presenter
([spike](../evidence/2026-12-14-windows-adr-0007-spike.md)). `v0.1.0-alpha` was tagged and
published on 2026-12-09 after a rebuild from the release commit
([rebuild](../evidence/2026-12-09-alpha-rebuild.md)).
A machine with none of the build toolchain is still untested for row 2.

## Revision history

| Date | Change |
|---|---|
| 2026-12-07 | Created after verifying W1 and W2 and the green CI. |
| 2026-12-08 | Rows 1-12 completed; tag deferred by the maintainer. |
| 2026-12-09 | Row 13 closed: artifact rebuilt, re-exercised, tagged `v0.1.0-alpha`, and released. |
