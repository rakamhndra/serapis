# 0013 - Windows is the v0.1.0-alpha target

- **Date:** 2026-12-07
- **Status:** Accepted
- **Amends:** [0011](0011-m1-scope-after-m0.md), which scoped M1 to Linux x64 and put Windows at v1.5
- **Related:** [0004](0004-hvc-control-channel.md), [0006](0006-shell-egui.md), [0007](0007-window-ownership.md), [0008](0008-network-mechanism.md), [0012](0012-rpc-wire-format.md), the [Windows plan](../plans/2026-12-07-windows-v0.1.0-alpha.md)

## Context

ADR-0011 scoped M1 to Linux x64 because the M0 gate failed on boot time, gfxstream fps and
Windows, and because the nested VirtualBox VM lost `/dev/kvm` when Hyper-V was enabled. It put
Windows at v1.5 after M1.

Three facts changed:

1. M1 is not accepted and cannot close: its remaining gates need a non-nested KVM host with a
   GPU, and there is no such host. The nested `serapis-m0-linux` VM is gone from the development
   machine.
2. A Windows host is available, with the Windows Hypervisor Platform enabled
   (`HypervisorPresent=True`).
3. M0 already booted the Android framework on WHPX with `--gpu backend=2d`, even though it did
   not reach `sys.boot_completed` and gfxstream was not built.

The first public alpha, `v0.1.0-alpha`, ends the M1 feature set. The user decided to build it on
Windows first, so the milestone can progress without the missing Linux host.

## Decision

1. **Windows x64 is the platform for `v0.1.0-alpha`.** It ends the M1 feature set; Linux resumes
   afterwards, when a non-nested KVM host with a GPU exists.
2. **The 2D/software backend is the alpha display path.** gfxstream on Windows is a stretch goal
   and is never an alpha gate.
3. **Guest network, Windows `--shared-dir`, and Windows snapshots are accepted limitations for
   alpha** ([ADR-0008](0008-network-mechanism.md), design section 10), shown in the UI.
4. **Packaging is a portable zip plus a launcher.**
5. **Every host UI surface uses Material You** (Material Design 3): the shell window, settings,
   and the launcher.
6. **M1 on Linux pauses.** Its proven slice (the guest control plane) is the reference for the
   Windows port.
7. **Preparation first.** No product implementation starts until the Phase 0 gate in the
   [Windows plan](../plans/2026-12-07-windows-v0.1.0-alpha.md) passes: the host is provisioned,
   crosvm is built for Windows, the transport and display ADRs are accepted, and the feasibility
   spike returns go.

## Consequences

- ADR-0011's Linux-only scope is amended: the first accepted platform becomes Windows.
- The host control plane is unix-only today (`serapis-supervisor` binary, `serapis-cli` client,
  `serapis-vmm-control` FFI), so it gains a `#[cfg(windows)]` sibling.
- The M1 acceptance table is replaced for the alpha by the Windows acceptance table in the
  Windows plan.
- The Windows graphics and `boot_completed` risks are closed by the 2D path and a crosvm build
  without `net`/`slirp`, or written as limitations.
- The guest agent and the image tooling still need a Linux build host; that host must be named now
  that the old VM is gone.

## Rejected alternatives

| Alternative | Reason |
|---|---|
| Wait for a Linux KVM host with a GPU | no host in sight; the milestone would stall |
| Keep Windows at v1.5 after M1 | M1 cannot close without the host; reordering unblocks progress |
| Make gfxstream on WHPX the alpha gate | unproven on WHPX; the 2D backend already booted the framework |
| An MSI installer for alpha | a portable zip plus launcher ships and tests faster |
