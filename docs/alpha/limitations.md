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
| Windows audio is playback-only | crosvm's automatic vhost-user `virtio-snd` + `win_audio`/WASAPI path plays 48 kHz stereo S16 PCM; microphone/capture and device picker are not implemented. Automated evidence verifies guest cards, `AudioTrack` completion, and host WASAPI initialization, but human-audible confirmation was not observed ([ADR-0028](../adr/0028-windows-audio-transport.md), [evidence](../evidence/2026-12-21-windows-audio-default-path.md)) |
| SELinux is permissive | the guest agent's `/dev/hvc3` access has no sepolicy rule yet |
| A stock AOSP image never reaches `ready` | `boot_completed` is written by the guest agent, which the stock image does not contain; a session needs an agent-injected disk |
| `com.android.bluetooth` native `am_crash` | pre-existing guest-image noise (1-7 lines per run, no SystemUI crash); left as a known alpha limitation |
| Single-monitor presenter and no IME | accepted Windows 2D presenter limits ([ADR-0007](../adr/0007-window-ownership.md)) |
| Fixed scanout pool at VM start | the M3 shell allocates displays at session start with no display hot-add ([ADR-0017](../adr/0017-m3-host-task-windows.md)) |
| External CLI `app launch` is not adopted by the shell | per-app tasks are launched from `serapis-shell.exe` or its `--launch` flag ([ADR-0017](../adr/0017-m3-host-task-windows.md)) |
| AOSP starts lazily on the first app launch | the tray-resident shell keeps sign-in light; the first AOSP app or shortcut launch waits for a cold guest boot while cached shortcuts stay listed ([ADR-0041](../adr/0041-tray-resident-shell-and-lazy-aosp.md)) |
| Linux runtime is not verified | the relm4/GTK4/libadwaita shell seam compiles in CI, but no non-nested KVM/GPU host has run it and the Linux M1 acceptance rows remain paused ([ADR-0040](../adr/0040-linux-relm4-gtk4-ui.md), [ADR-0011](../adr/0011-m1-scope-after-m0.md)) |
| No live VM evidence for the v0.6.0-alpha UI changes | the WinUI 3 shell, honest framework-ready `boot_completed`, headless scanout hiding, app identity cache, and two-option installer are covered by host-side tests and research spikes, but no live VM or phone run is recorded for this release yet |
| No Settings autostart toggle | the installer writes the per-user `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Serapis` entry for `serapis-shell.exe --tray`; disable it in Windows Startup apps or remove that value, or uninstall |
| My Phone controls are not yet ported to the WinUI 3 shell | the WinUI shell currently exposes AOSP home and Settings surfaces and the device-mode choice; phone pairing, phone app windows, and manual pin/unpin controls from the earlier launcher are not available yet |
| Phone icons that are WebP or adaptive/vector-only use the neutral fallback | phone APK extraction uses the highest-density raster PNG and writes the neutral emerald icon for WebP, XML adaptive, vector-only, or missing icons ([ADR-0043](../adr/0043-app-label-icon-identity.md)) |
| Live phone identity extraction is not verified on this host | no Android phone was attached during v0.6.0-alpha development, so live APK pull, label extraction, and icon cache behavior remain unverified on a real device ([ADR-0043](../adr/0043-app-label-icon-identity.md)) |

Not finished in this alpha: `app uninstall`, `app launch --wait-ready`, audio capture or microphone support, and the My Phone pairing and pinning controls in the WinUI 3 shell.
