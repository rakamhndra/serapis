# Windows audio: default vhost-user virtio-snd path reaches WASAPI

| Item | Value |
|---|---|
| date | 2026-12-21 |
| OS / version | Windows 10 Pro 22H2, build 19045 |
| CPU / RAM / GPU | Intel Core i5-8350U (4c/8t) / 7.84 GiB / Intel UHD Graphics 620 |
| crosvm | `crosvm 0.1.0`, pin `80376d9`, patches `0001`-`0004` |
| crosvm.exe | 7,930,880 B, SHA-256 `6a5b29cb441ea8347496fdeb99901c2f5fb1eb7d0d4c8b424839bdacdc390129` |
| guest image | build `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug` |
| guest kernel | `Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761` |
| guest disk copy | `<session-dir>/gpt.raw`, copied from `gpt-agent.raw` |
| guest disk SHA-256 before | `6ad9dba6748e905dea086124478f5439e6840e7883a7b4c1960b8f33a9c96498` |
| guest disk SHA-256 after | `6ad9dba6748e905dea086124478f5439e6840e7883a7b4c1960b8f33a9c96498` |
| code under test | `origin/main` at `e74b044`, branch `docs/adr0028-windows-audio-spike` |
| audio probe | throwaway `AudioProbe.apk` built in `<temp-dir>`, not committed |

Paths are placeholders: `<repo>`, `<build-dir>`, `<session-dir>`, `<temp-dir>`, `<crosvm-dir>`, `<vendor-dir>`.

## Why this run exists

[ADR-0015](../adr/0015-windows-audio.md) recorded that `--virtio-snd` is refused on Windows and that the guest card state after `virtio_snd.ko` loads is not established.
Issue #5 stayed open on whether the default Windows path registers a sound card and whether playback reaches the host.
This run boots the pristine disk as a throwaway copy without any audio flag, reads the guest card and `/dev/snd` state from a probe app, plays a 5-second 48 kHz stereo S16 tone, and inspects the host `crosvm.err.log`.

## Method

- Created `<session-dir>` and copied `kernel.bin`, `initramfs.img`, `bootconfig.txt`, and `gpt-agent.raw` as `gpt.raw`.
- Verified the copy SHA-256 was `6ad9dba6748e905dea086124478f5439e6840e7883a7b4c1960b8f33a9c96498` before boot.
- Started the session with `SERAPIS_CROSVM=<build-dir>/issue16/crosvm.exe` and `serapis --data-dir <session-dir> session start --json`; the command returned `{"pid":2128,"state":"booting"}`.
- Polled `serapis --data-dir <session-dir> status --json` until `{"agent":{"agent_version":"0.1.0","boot_state":"ready"},"pid":2128,"state":"ready"}`.
- The crosvm command line contained no `--audio` and no `--virtio-snd`; it used `--gpu displays=[[mode=windowed[720,1280]]],backend=2d`.
- `serapis dev adb --json` returned `not implemented: Dev { command: Adb }`, so no adb shell or TCP address was available.
- Built a throwaway `AudioProbe.apk` in `<temp-dir>` with the installed build-tools 35.0.0 and platform 35, then installed it with `serapis app install <apk> --reinstall --json`.
- The probe reads `/proc/asound/cards`, lists `/dev/snd`, creates an `AudioTrack` with 48 kHz stereo `PCM_16BIT`, plays 240,000 frames (5 seconds) of a 440 Hz tone, and prints the result on its activity screen.
- Launched the probe with `serapis app launch dev.serapis.audioprobe --json` and captured the result with `serapis app shot dev.serapis.audioprobe --output <temp-dir>/audioprobe.png --json`.
- The initial launch ran behind the lock screen and still triggered WASAPI initialization; the probe was rebuilt with `showWhenLocked` so the final screen dump could be captured.

## Result: guest cards, nodes, and AudioTrack

The probe reported this `/proc/asound/cards` and `/dev/snd` state:

```text
proc_asound_cards:
card_count=16
first=0 [SoundCard    ]: virtio-snd - VirtIO SoundCard
second=1 [SoundCard_1  ]: virtio-snd - VirtIO SoundCard
last=15 [SoundCard_F  ]: virtio-snd - VirtIO SoundCard
dev_snd_count=33
snd[0]=controlC15
snd[1]=pcmC15D0p
snd[2]=controlC14
snd[3]=pcmC14D0p
snd_last=timer
```

The probe reported this `AudioTrack` result:

```text
track_state_before=1
min_buffer_bytes=32784
play_state=3
frames_written=240000
head_frames=240000
underrun_count=1
elapsed_ms=4949
sample_rate=48000 channels=2 encoding=PCM_16BIT
status=done
```

The guest therefore registers 16 `virtio-snd` cards and exposes `controlC*` and `pcmC*D0p` nodes before the probe plays.
The guest `AudioTrack` wrote and played all 240,000 frames and reported one guest-side underrun.

## Result: host `crosvm.err.log`

At device creation, crosvm logged 16 vhost-user sound devices, one per card:

```text
[2026-12-21T09:29:38.233846600+00:00 INFO  device_virtio_snd::vhost_user::sys::windows] [Card 0] vhost-user snd device ready, starting run loop...
[2026-12-21T09:29:38.246740500+00:00 INFO  device_virtio_snd::vhost_user::sys::windows] [Card 15] vhost-user snd device ready, starting run loop...
```

The first guest playback triggered `win_audio` initialization on the host output device:

```text
[2026-12-21T09:51:24.120488400+00:00 INFO  win_audio::win_audio_impl] Render guest frame rate: 48000
[2026-12-21T09:51:24.131677700+00:00 INFO  win_audio::win_audio_impl] Creating audio client: Realtek HD Audio 2nd output (Realtek High Definition Audio)
[2026-12-21T09:51:24.192745500+00:00 INFO  win_audio::win_audio_impl::wave_format] Audio Engine Mix Format Used:
wFormatTag: 65534,
nChannels: 2,
nSamplesPerSec: 48000,
nAvgBytesPerSec: 384000,
nBlockAlign: 8,
wBitsPerSample: 32,
cbSize: 22
Samples: 32,
dwChannelMask: 3,
SubFormat: 3-0-16-[128, 0, 0, 170, 0, 56, 155, 113]
[2026-12-21T09:51:25.014225300+00:00 INFO  win_audio::win_audio_impl] IAudioClient initializing with GUID: "800477e1-ecfc-4544-a2fc-2a3c51cc38f2"
[2026-12-21T09:51:25.173037300+00:00 WARN  win_audio::win_audio_impl] Rendering: Guest period size: `1024` not divisible by shared audio engine period size: `480`. Audio glitches may occur if sample rate conversion isn't on.
[2026-12-21T09:51:25.175990700+00:00 INFO  win_audio::win_audio_impl] DeviceRenderer took 1055ms to initialize audio.
```

The first playback initialized the host renderer in 1,055 ms; later probe launches sent audio through the already-active host stream and produced no second `DeviceRenderer` initialization line.
The host log counters were:

| Pattern | Count |
|---|---:|
| `vhost-user snd device ready` | 16 |
| `Render guest frame rate: 48000` | 1 |
| `Audio Engine Mix Format Used` | 1 |
| `DeviceRenderer took` | 1 |
| `[Card 0] Underrun` | 0 |
| `NoopStream` | 0 |
| `error receiving events` | 0 |
| `snd device not supported on Windows` | 0 |

## Audible confirmation

Human-audible output was **not** observed by this automated run.
The evidence is limited to guest `AudioTrack` completion, the guest card and PCM node state, and host `win_audio` WASAPI initialization and log counters.
No listener confirmed sound from the physical speakers.

## Optional `audio-device-mode=one-global` check

A direct `crosvm.exe run-mp` with `--gpu displays=[[mode=windowed[720,1280]]],backend=2d,audio-device-mode=one-global` was started for 8 seconds and then killed.
The run produced 81 stderr lines and exactly one card-ready line:

```text
[2026-12-21T10:34:54.743784500+00:00 INFO  device_virtio_snd::vhost_user::sys::windows] [Card 0] vhost-user snd device ready, starting run loop...
```

`audio-device-mode=one-global` is accepted by the parser and collapses device creation from 16 cards to 1.
This check did not run a full guest boot or playback under the one-global configuration.

## What this establishes

- The default Windows path creates 16 vhost-user sound devices with no `--virtio-snd` flag.
- The guest registers 16 `virtio-snd` ALSA cards and exposes 33 `/dev/snd` entries including playback PCM nodes.
- The guest `AudioTrack` plays 240,000 frames of 48 kHz stereo S16 audio.
- `win_audio` initializes a WASAPI shared-mode renderer on `Realtek HD Audio 2nd output` and takes 1,055 ms for the first init.
- The host log contains 0 `[Card 0] Underrun`, 0 `NoopStream`, and 0 `error receiving events` lines.
- Patch `0004` remains clean on this run: the `virtio-input` error-receiving message does not appear.

## What this does not establish

- Human-audible sound, because no listener was present.
- Microphone or capture behavior, which is outside this playback-only spike.
- Long-run underrun, drift, or device-change behavior.
- Playback under `audio-device-mode=one-global`, which only passed device creation here.
- A no-sound-card Windows host fallback; the ThinkPad run had a Realtek output device.

## Cleanup

`serapis --data-dir <session-dir> session stop --json` returned `{"state":"stopping"}`, then status returned `{"state":"stopped"}`.
No `crosvm`, `serapis-supervisor`, `serapis-shell`, or `serapis` processes remained.
`<session-dir>`, `<temp-dir>/audioprobe`, and the throwaway probe files were removed after capturing the results above.
The pristine `gpt-agent.raw` SHA-256 remained `6ad9dba6748e905dea086124478f5439e6840e7883a7b4c1960b8f33a9c96498`.
No `crosvm` rebuild, `crosvm` patch, guest image change, or production Rust change was made.

## History

| Date | Change |
|---|---|
| 2026-12-21 | Created: default Windows audio path reaches 16 guest `virtio-snd` cards and a host WASAPI renderer without `--virtio-snd`; audible output not verified; `audio-device-mode=one-global` creates 1 card. |
