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

## Track B: `serapis init` (row 3)

`serapis init` must download or verify the image, write the config, and assemble the boot disk
(reuse `tools/m0/build_gpt_disk.py` logic in `serapis-hypervisor`). The `serapis-provision` crate
already downloads and verifies; the command is not wired. `session start` depends on it. Design
needed: light (the CLI surface is in `cli.md`).

## Track C: W3 session lifecycle, window, input (rows 4, 9, 10)

The biggest host-code track. `session start/stop` parse but have no handler; the supervisor is
launched by hand today. Needs: a supervisor launch/stop from the CLI or shell; the egui window
showing the guest surface (frame blit) and forwarding input; a clean stop that leaves no crosvm;
recovery when the VM dies. Open design decisions (owner of the window, frame path, input mapping,
stop semantics, Material You theming) mean this needs its own design spec first. Design needed:
yes.

## Track D: W4 apps (rows 5-8)

`app install/launch/stop/shot` and audio, over the existing agent RPC methods (`install_package`,
`launch_app`, `get_screenshot`). Depends on A (a real guest) and C (a window for `launch`/`shot`).
Design needed: light (the methods and `cli.md` exist).

## Track E: W5 release (rows 2, 11, 12, 13)

Portable zip + launcher, quickstart/troubleshooting/limitations/uninstall docs, the one-hour
stability run, and the `v0.1.0-alpha` tag with checksums and changelog. Depends on C and D.
Design needed: no (the packaging plan is in the Windows plan section 10).

## Recommended sequence

1. **C now** (design spec, then task-level plan, then build): it is fully doable on this host, it
   has the most product value, and it is the largest risk.
2. **A in parallel** (infrastructure): arrange the Linux build host so the agent is ready when C
   finishes.
3. **B**, then **D** (D needs A and C), then **E**.

The immediate next action is a design pass on W3 (Track C): the window/frame/input decisions, the
`session start/stop` semantics, and the Material You application to the shell.

## Revision history

| Date | Change |
|---|---|
| 2026-12-07 | Created after verifying W1 and W2 and the green CI. |
