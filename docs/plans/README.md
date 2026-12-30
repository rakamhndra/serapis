# Execution plans

One file per milestone. The design document covers what the product is and why; a plan
gives the steps, the files they touch, and how each step is tested.

## Rules

1. A plan must run without questions. Exact commands, exact paths, expected output. If a
   step cannot be written that clearly, it is not ready to start.
2. Evidence closes a milestone, not opinion. Every gate has a number or a result file.
   Results go in `docs/evidence/`, not into the head of the person running the plan.
3. Plans can be revised, but never edited quietly. Revisions go in the history table of
   the plan file, with a reason.
4. A plan that depends on an earlier milestone stays at outline level. Writing 200 steps
   for M4 before M0 is done produces fiction.
5. Every task ends with a commit, so each change can be reviewed on its own.

## Live plan

| Work | File | Status | Next gate |
|---|---|---|---|
| v0.6.0-alpha native UI | [2026-12-29-v0.6.0-alpha-native-ui.md](2026-12-29-v0.6.0-alpha-native-ui.md) | **Phases 0-6 implemented in the branch; Phase 7 release gate pending; runtime verification pending live VM, phone, and KVM/GPU host** | Phase 7 release gate |

The live plan summarizes the approved v0.6.0-alpha work and its actual phase status.
Start current work from that file, not from the historical milestone bodies below.

## Milestone history (historical reference)

The milestone plans below are kept intact as the historical record of M0-M5 and the Windows alpha delivery.
Commands, host prerequisites, Linux start steps, and toolkit references inside M0, M1, M3, W3, and the historical sections below are historical and must not be treated as current setup guidance.
Later Windows releases after `v0.2.0-alpha` shipped the NSIS installer, Windows audio, guest image repack, dual local-VM/ADB-phone backends, shortcut pinning, and Channel v2; their package evidence is in `docs/evidence/`.

| Milestone | File | Status | Historical next step |
|---|---|---|---|
| M0 | [2026-12-01-m0-feasibility.md](2026-12-01-m0-feasibility.md) | **Failed: boot 293 s, gfxstream presents no updates, Windows reaches the framework but not `boot_completed`; the direct boot, dm-verity, the sensors service and the twenty-port console layout work** | see the [M0 verdict](../evidence/2026-12-01-m0-decision.md) |
| M1 | [2026-12-01-m1-single-window.md](2026-12-01-m1-single-window.md) | **Not accepted on Linux: the guest control plane is proven (handshake, status, launch, shot, install); the shell window, audio and the acceptance rows still need the shell wiring and the non-nested GPU host ([M1 acceptance](../evidence/2026-12-01-m1-acceptance.md)). The Windows scope of the M1 feature set is closed by the `v0.1.0-alpha` acceptance ([alpha acceptance](../evidence/2026-12-07-windows-alpha-acceptance.md)); M1 on Linux stays paused ([ADR-0013](../adr/0013-windows-first-v0.1.0-alpha.md))** | after a non-nested KVM host with a GPU ([ADR-0011](../adr/0011-m1-scope-after-m0.md)); resumed after the alpha |
| M2 | [2026-12-01-m2-google-layer.md](2026-12-01-m2-google-layer.md) | Outline | after M5 or a real request |
| M3 | [2026-12-01-m3-per-app-windows.md](2026-12-01-m3-per-app-windows.md) | **Closed for Windows/WHPX:** Tasks 1-8 passed and the live single-window M1 regression passes on `efd9196` ([M3 acceptance](../evidence/2026-12-20-m3-acceptance.md)); Linux/KVM remains paused ([ADR-0011](../adr/0011-m1-scope-after-m0.md)) | M4 after a non-nested KVM host or Windows backend decision ([ADR-0011](../adr/0011-m1-scope-after-m0.md)) |
| M4 | [2026-12-01-m4-container-backend.md](2026-12-01-m4-container-backend.md) | Outline | after M3 |
| M5 | [2026-12-01-m5-distribution.md](2026-12-01-m5-distribution.md) | Outline | after M4 |

All six files exist. M0 and M1 are written down to the command level because both can be
worked without new information from an earlier milestone. M2-M5 stop at outline level on
purpose: their content depends on the M0 result (the Windows backend) and the M1 result
(window ownership), and detailed steps written before that would be fiction.

Execution order: **M0 → M1 → M3 → M4 → M5**. M2 is off the critical path (ADR-0003).

The first public alpha, `v0.1.0-alpha`, was built on **Windows first**, and it ended the M1 feature
set: [Windows plan](2026-12-07-windows-v0.1.0-alpha.md) ([ADR-0013](../adr/0013-windows-first-v0.1.0-alpha.md)).
M1 on Linux is paused until a non-nested KVM host with a GPU exists; its [handoff](2026-12-05-m1-handoff.md)
remains the archived resume point. The `v0.1.0-alpha` acceptance is the closure evidence for the M1 feature
set on Windows, so M1 gating for the next Windows milestone (M3) was satisfied; the M1 acceptance
table on Linux is a separate record and stays open.
M3 then closed for Windows/WHPX and shipped in the published [v0.2.0-alpha](https://github.com/rakamhndra/serapis/releases/tag/v0.2.0-alpha) release.

For current work, use the [live v0.6.0-alpha plan](2026-12-29-v0.6.0-alpha-native-ui.md); the
[M1 handoff](2026-12-05-m1-handoff.md) stays as an archived Linux resume reference only.

## M0 decision gates

M0 is a decision gate. Three decisions come out of it:

| Decision | Pass requirement | If it fails |
|---|---|---|
| Windows stays the v1 target | headless boot plus gfxstream to a window works on WHPX within 5 working days per item | the Windows backend moves to QEMU, or v1 ships Linux only and Windows becomes v1.5 |
| gfxstream stays on the main path | GLES app fps ≥ 15 and p95 latency ≤ 100 ms on KVM | fall back to virgl, then to software, and record it as a limitation |
| Five `hvc` channels | the guest sees `/dev/hvc0` to `/dev/hvc4` | one port with a 1-byte stream id; ADR-0004 is revised |

The gates were written before the measurements so the numbers could not be adjusted once
they were visible.

The 2026-12-03 result applied those rules and historically deferred the Windows backend to v1.5,
which made M1 Linux x64 only at that time ([ADR-0011](../adr/0011-m1-scope-after-m0.md)).
Windows later became the first alpha target ([ADR-0013](../adr/0013-windows-first-v0.1.0-alpha.md)),
and the published [v0.1.0-alpha](https://github.com/rakamhndra/serapis/releases/tag/v0.1.0-alpha)
and [v0.2.0-alpha](https://github.com/rakamhndra/serapis/releases/tag/v0.2.0-alpha) releases cover
Windows/WHPX, with M3 closed for Windows/WHPX. The boot, fps and latency gates are re-measured on a
non-nested KVM host with a GPU before Linux x64 M1 closes; the nested numbers stay in the M0 record.
The twenty-port console layout is [ADR-0010](../adr/0010-console-port-layout.md).

## Historical Linux reference (not current guidance)

The §0 checks for Linux passed during M0 on the local VirtualBox VM `serapis-m0-linux`
(`preflight-linux.sh` and `cargo xtask ci` exit `0`, with the limits of `--mem 2048` and no
Vulkan passthrough for Task 8). The VM lost `/dev/kvm` after Hyper-V was enabled, so M1 needs a
non-nested host. Task 1 (Linux crosvm build and CLI verification) is complete
([Linux evidence](../evidence/2026-12-01-m0-linux.md)).
These Linux start steps are kept as historical reference only; do not run them as current guidance.

On Windows, the M0 spike booted the guest to the framework before later boot work closed the path,
and gfxstream did not present updates; those measurements stay in the
[Windows evidence](../evidence/2026-12-01-m0-windows.md). The current Windows/WHPX result is
published in [v0.1.0-alpha](https://github.com/rakamhndra/serapis/releases/tag/v0.1.0-alpha) and
[v0.2.0-alpha](https://github.com/rakamhndra/serapis/releases/tag/v0.2.0-alpha), with M3 closed for
Windows/WHPX.

For the Linux host, the [M0 host guide](2026-12-01-m0-linux-host.md) lists the machine
requirements, the host options, and the bootstrap steps; `tools/m0/preflight-linux.sh`
checks all of them without changing the system.

The historical first steps were:

1. Recheck the §0 prerequisite tables of the M0 plan on the Linux host. Do not continue if
   `/dev/kvm` is missing. The current VM lost it after Hyper-V was enabled; M1 needs a
   non-nested host with a GPU. Windows Hypervisor Platform is now the verified Windows path in the
   published releases, while these Linux steps remain the Linux x64 M1 resume point.
2. Download `cvd-host_package.tar.gz` and the `aosp_cf_x86_64_phone-userdebug` image from
   <https://ci.android.com>, then record the build ID. This image is for local development
   only.
3. Run `cargo xtask ci` in the repository. If it all goes green, the scaffold is ready and
   later failures come from M0, not from the tooling.

The M0 plan starts by pinning crosvm and recording its flags rather than by running a VM.
That order is deliberate: every argument in the code is a hypothesis until
`crosvm run --help` confirms it.

## How to close a milestone

1. Run the gate in the milestone plan.
2. Write `docs/evidence/YYYY-MM-DD-mN-<topic>.md` with the raw numbers and the commands
   that produced them.
3. Update the status in `docs/design/` if a decision changed.
4. If a decision changed, write an ADR. Do not edit the old one quietly.
5. Commit the revised plan together with its evidence.
