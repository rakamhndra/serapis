# Serapis alpha: limitations

These are accepted for the alpha and are stated in the UI rather than hidden.

| Limitation | Cause |
|---|---|
| No Google Play Services | GApps cannot be redistributed; the image is plain AOSP |
| Banking apps do not run | Play Integrity needs hardware attestation, which no VM has, including Microsoft's WSA |
| No Widevine L1 | per-device licence, proprietary |
| VPN apps are unsupported | they need TUN, which conflicts with user-mode NAT |
| x86_64 only | the ARM translator is proprietary |
| Snapshots only with software graphics | crosvm does not support snapshots with accelerated graphics ([ADR-0005](../adr/0005-snapshot-as-separate-mode.md)) |
| Windows guest network and `--shared-dir` | accepted for the Windows alpha ([ADR-0013](../adr/0013-windows-first-v0.1.0-alpha.md)) |
| Unsigned binaries | the alpha is unsigned; verify against `SHA256SUMS` |
| Needs the Visual C++ 2015-2022 x64 Redistributable | the zip does not bundle the runtime; without it Windows fails the binaries with `STATUS_DLL_NOT_FOUND` |
| No audio playback | crosvm creates virtio-snd PCI devices, and the guest kernel loads `virtio_snd.ko`, but the Windows crosvm refuses the `--virtio-snd` flag, so no host audio device is created and nothing reaches the host speakers ([ADR-0015](../adr/0015-windows-audio.md)) |
| SELinux is permissive | the guest agent's `/dev/hvc3` access has no sepolicy rule yet |
| A stock AOSP image never reaches `ready` | `boot_completed` is written by the guest agent, which the stock image does not contain; a session needs an agent-injected disk |
| `com.android.bluetooth` native `am_crash` | pre-existing guest-image noise (1-7 lines per run, no SystemUI crash); left as a known alpha limitation |
| Single-monitor presenter and no IME | accepted Windows 2D presenter limits ([ADR-0007](../adr/0007-window-ownership.md)) |
| Fixed scanout pool at VM start | the M3 shell allocates displays at session start with no display hot-add ([ADR-0017](../adr/0017-m3-host-task-windows.md)) |
| External CLI `app launch` is not adopted by the shell | per-app tasks are launched from `serapis-shell.exe` or its `--launch` flag ([ADR-0017](../adr/0017-m3-host-task-windows.md)) |

Not finished in this alpha: `app uninstall`, `app launch --wait-ready`, and audio playback.
