# Serapis alpha: limitations

These are accepted for the alpha and are stated in the UI rather than hidden.

| Limitation | Cause |
|---|---|
| No Google Play Services | GApps cannot be redistributed; the image is plain AOSP |
| Banking apps do not run | Play Integrity needs hardware attestation, which no VM has, including Microsoft's WSA |
| No Widevine L1 | per-device licence, proprietary |
| VPN apps are unsupported | they need TUN, which conflicts with user-mode NAT |
| x86_64 only | the ARM translator is proprietary |
| Snapshots only with software graphics | crosvm does not support snapshots with accelerated graphics ([ADR-0005](../../docs/adr/0005-snapshot-as-separate-mode.md)) |
| Windows guest network and `--shared-dir` | accepted for the Windows alpha ([ADR-0013](../adr/0013-windows-first-v0.1.0-alpha.md)) |
| Unsigned binaries | the alpha is unsigned; verify against `SHA256SUMS` |
| Needs the Visual C++ 2015-2022 x64 Redistributable | the zip does not bundle the runtime; without it Windows fails the binaries with `STATUS_DLL_NOT_FOUND`. The current artifact also ships a debug-linked `r8Brain.dll`, so a machine without the Visual C++ **debug** runtime cannot start `crosvm` at all until it is rebuilt ([clean-package run](../evidence/2026-12-15-windows-clean-package.md)) |
| No audio playback | crosvm creates virtio-snd PCI devices, and the guest kernel loads `virtio_snd.ko`, but the Windows crosvm refuses the `--virtio-snd` flag, so no host audio device is created and nothing reaches the host speakers ([ADR-0015](../adr/0015-windows-audio.md)) |
| SELinux is permissive | the guest agent's `/dev/hvc3` access has no sepolicy rule yet |
| A stock AOSP image never reaches `ready` | `boot_completed` is written by the guest agent, which the stock image does not contain; a session needs an agent-injected disk |

Not finished in this alpha: `app uninstall`, `app stop`, `app launch --wait-ready`, and audio
playback.
