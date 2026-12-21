# 0028 - Windows audio reuses crosvm's vhost-user virtio-snd and win_audio; no second transport or unsafe crate

- **Date:** 2026-12-21
- **Status:** Accepted
- **Supersedes:** the Windows audio transport and flag decision in [0015](0015-windows-audio.md); the factual record in 0015 stays unchanged
- **Related:** Issue #5, [0004](0004-hvc-control-channel.md), [0015](0015-windows-audio.md), the [default-path evidence](../evidence/2026-12-21-windows-audio-default-path.md), and the [post-alpha reference audit](../research/2026-12-20-post-alpha-reference-audit.md)

## Context

The Windows alpha ships no audio because ADR-0015 measured that `--virtio-snd` fails on Windows and because the guest card state after `virtio_snd.ko` loads was not established.
The source at crosvm pin `80376d9` explains the refusal: `--virtio-snd` creates the in-process `VirtioSndModule`, whose Windows branch returns `snd device not supported on Windows` (`devices/device_virtio_snd/src/lib.rs:73-77`) before backend selection.

A separate Windows path already exists in the same pin.
The broker creates vhost-user sound split configs (`src/crosvm/sys/windows/broker.rs:652-696`, `1585-1635`) with backend `winaudio`, starts the vhost-user sound worker (`devices/device_virtio_snd/src/vhost_user/sys/windows.rs:109-148`), and creates the frontend from `snd_split_configs` (`src/crosvm/sys/windows.rs:448-469`, `730-764`).
That path uses the `win_audio` workspace crate, which talks to Windows Core Audio through WASAPI shared mode with `AUTOCONVERTPCM`, uses r8Brain for sample-rate conversion, and falls back to `NoopStream` when renderer creation fails.
The Windows build command already enables the `audio` feature, so this path is present without a new feature flag.

The spike on the ThinkPad X280 proves the default path works without an audio flag.
With no `--audio` and no `--virtio-snd`, the broker created 16 vhost-user sound devices, the guest registered 16 `virtio-snd` cards and 33 `/dev/snd` entries, and a probe `AudioTrack` played 240,000 frames of 48 kHz stereo S16 audio.
The first playback initialized a WASAPI shared-mode renderer on `Realtek HD Audio 2nd output` in 1,055 ms, with 0 host `[Card 0] Underrun`, 0 `NoopStream`, and 0 `error receiving events` lines.
Human-audible confirmation was not observed by the automated run; that limit stays recorded while this ADR is accepted on the guest-state, `AudioTrack`, and host WASAPI evidence.

The DSA reference (`thisisthepy/desktop-subsystem-for-android` at `2f80ee0`) uses a custom guest AIDL Audio HAL, shared-memory queues, audio policy and SELinux changes, and a dedicated vsock port.
Serapis forbids vsock on the required path, keeps `hvc` channels as the control transport, and currently repacks only `system_a` and `product_a`; copying DSA would add a second audio stack instead of using the one already in crosvm.

## Decision

1. The Windows host audio transport stays inside pinned crosvm: the broker-created vhost-user `virtio-snd` device with the `winaudio` backend and `win_audio`.
   Serapis adds no audio daemon, named-pipe audio protocol, or custom Android Audio HAL.
2. Serapis never sends `--virtio-snd` on Windows.
   In the Build change, WHPX `AudioMode::Default` emits no audio flag and relies on crosvm's automatic vhost-user sound device; explicit WHPX `AudioMode::Null` is rejected before launch.
   Linux/KVM keeps `Default` as `backend=file` and `Null` as `backend=null`.
3. The first supported scope is playback-only: guest 48 kHz stereo S16 PCM, with host-side conversion to the Windows mix format.
   Microphone capture and input streams stay deferred; the Windows generic configuration already sets input sound devices to 0.
4. The null fallback is crosvm's existing `win_audio` `NoopStream` fallback on renderer creation failure.
   A Windows host with no playback device must still boot and must not fail the session.
5. Serapis makes no FFI exception.
   COM and WASAPI `unsafe` code stays in crosvm's BSD-3-Clause `win_audio` crate; Serapis keeps zero `windows`/`windows-sys` dependencies and `serapis-vmm-control` as the only `unsafe` crate.
   r8Brain stays the MIT-licensed `r8Brain.dll` already shipped and recorded in `NOTICE`; no new licence or dependency is introduced.
6. No crosvm patch `0005` is authorized by this ADR.
   A patch is considered only if later evidence shows a host-side blocker; it requires explicit approval, must add no crate, and must apply the existing Release-CRT `r8Brain.dll` replacement when rebuilding.
7. `audio-device-mode=one-global` is not required for the first Build change.
   The spike shows it is accepted and creates one card instead of 16; adopting it is a separate follow-up if the default 16-card fan-out causes cost or confusion.
8. The Build change is accepted on the automated evidence: guest card and node state, `AudioTrack` completion, and host WASAPI initialization.
   Human-audible confirmation was not observed in the automated spike and remains an explicit review limit; `audio-device-mode=one-global` playback remains a follow-up.

## Alternatives

- **Patch crosvm `0005` to make `--virtio-snd` work first.**
  Rejected because WASAPI, `win_audio`, the vhost-user backend, and the automatic broker device already work at pin `80376d9`.
  A rebuild would add a carried BSD patch, a new binary hash, and a repeated prebuilt `r8Brain.dll` replacement for no proven benefit.
- **Add a DSA-style guest-to-host audio stream.**
  Rejected because it requires a custom Audio HAL, policy and SELinux changes, a new host transport, a jitter buffer, and likely a new `unsafe` boundary.
  It would duplicate the crosvm virtio-snd path the guest already registers and uses.
- **Keep audio unsupported.**
  Rejected because the spike establishes guest card registration, `/dev/snd` nodes, `AudioTrack` playback, and host WASAPI initialization on the target host.
- **Treat playback-only as a transport choice.**
  The MVP is a scope slice on the existing crosvm path, not a third architecture.

## Consequences

- The Build change is limited to `serapis-hypervisor` gating and argv mapping, its tests, and the audio reference docs; no crate, dependency, image, or crosvm binary changes are required.
- WHPX `Default` becomes usable through crosvm's automatic sound device, while explicit WHPX `Null` fails before launch instead of letting crosvm abort.
- Linux/KVM audio argv stays unchanged.
- The default Windows configuration creates 16 sound cards because GPU audio mode is `PerSurface` with 16 scanouts; `audio-device-mode=one-global` creates one card, but playback under that mode remains a follow-up.
- Windows audio remains playback-only; capture, volume UI, device choice, and per-app routing are out of scope.
- The evidence records log and guest-state results only; it does not claim human-audible output, and that confirmation remains unobserved.
- No new `unsafe`, `windows` crate, or crosvm patch is introduced.
