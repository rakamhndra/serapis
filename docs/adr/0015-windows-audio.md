# 0015 - No audio flag is sent on Windows; the guest has no sound card

- **Date:** 2026-12-09
- **Status:** Accepted
- **Amends:** the audio row of [0013](0013-windows-first-v0.1.0-alpha.md) ("Windows audio is v1.5")
- **Related:** [0004](0004-hvc-control-channel.md), [0012](0012-rpc-wire-format.md), the
  [crosvm flag reference](../reference/crosvm-flags.md), the
  [audio evidence](../evidence/2026-12-09-windows-audio.md)

## Context

The alpha shipped without sound. The planned fix was one flag: crosvm's Windows build parses
`winaudio` as a `--virtio-snd backend=` value
(`devices/device_virtio_snd/src/sys/windows.rs:72` at pin `80376d9`). Earlier evidence read that
as proof that no audio backend needed writing: [open question 4](../research/2026-12-01-open-questions.md)
§4, last bullet, and the `CHANGELOG.md` "Windows audio is verified available" entry. The latter is
corrected in this change.

Two measurements contradict that.

1. **`--virtio-snd` is refused on Windows.** `run-mp` with the flag exits at device creation:
   `failed to create virtio device` / `snd device not supported on Windows`, `0xe0000097`
   (`ERROR_NOT_SUPPORTED`), before the kernel loads. This was run twice, once with
   `backend=winaudio` and once with `backend=null`, and both fail the same way, so it is the flag
   and not the backend name ([evidence](../evidence/2026-12-09-windows-audio.md#the-flag-itself-is-refused)).
   Without the flag the broker logs `[Card 0] vhost-user snd device ready` and the guest boots.
   Source: `devices/device_virtio_snd/src/lib.rs:73-77` answers
   `bail!("snd device not supported on Windows")` from the only path `--virtio-snd` takes.
2. **The guest has no sound card even without the flag.** The virtio-snd PCI function is present
   (`1af4:1059`, class `0x040100`, sixteen endpoints in the first boot), but the kernel reports
   `ALSA device list: No soundcards found` and binds no virtio-snd driver. The image ships
   `virtio_snd.ko` in `vendor_dlkm` and lists it in that partition's `modules.load`, yet
   `dlkm_loader` never announces loading it, and it suppressed 67 further lines with
   `printk: dlkm_loader: 67 output lines suppressed due to ratelimiting`. Whether the module was
   attempted and failed, or never attempted, is **not established**.

## Decision

1. **No audio flag is sent on Windows.** The pinned crosvm refuses `--virtio-snd` there, and the
   guest exposes no sound card regardless. This records the current state; it does not add a
   workaround.
2. **Windows audio stays unsupported** for this alpha. Gate G4 in the evidence fails, and G5-G7
   were not run because they depend on G4.
3. **The cause is not chosen here.** The options and their costs are listed below without a
   selection.
4. **No audio claim is made for Linux/KVM.** That path was not measured before or after this work.

## What is observed versus inferred

| Statement | Basis |
|---|---|
| `--virtio-snd` fails on Windows with `0xe0000097` | **observed**: runs on 2026-12-09 with the packaged crosvm |
| the broker creates `[Card 0] vhost-user snd device` with no audio flag | **observed**: same runs |
| the guest reports `No soundcards found` | **observed**: `serial.log` |
| `virtio_snd.ko` ships in `vendor_dlkm` and is listed in `modules.load` | **observed**: image inspection |
| the broker builds the device from the GPU split config | **from source, not tested**: `src/sys/windows/broker.rs:652-673`, `src/sys/windows.rs:731` |
| a session without `--gpu` would have no audio device | **from source, not tested** |

## Consequences

- The alpha limitations page keeps "no audio playback"; the README says audio is unsupported.
- `docs/reference/crosvm-flags.md` records that `--virtio-snd` must not be emitted on Windows.
- Nothing selects an audio mode from outside on either OS: the supervisor has no audio flag, and
  `session start` never sends one. The argv mapping in `LaunchSpec` is unchanged.
- A real fix needs a guest that exposes a sound card; that is image or kernel work, not Serapis
  argv. The r8brain licence audit in design §9.1 is still open for any path that ships the
  Windows audio DLLs.

## Options (no selection)

| Option | Cost | Licence impact |
|---|---|---|
| A. Build the guest kernel with `CONFIG_SND_VIRTIO=y` | high: Android 15/GKI build, tens of minutes to hours, needs a Linux host; outside this repo | GPL-2.0-only: sources must be published on distribution (design §9.3) |
| B. Make the shipped `virtio_snd.ko` actually load (vendor `dlkm_loader`/init change) | medium: no kernel build, but needs image config access; may fail if ALSA symbols are absent | GPL-2.0 (kernel side); no new component |
| C. Use a USB-audio gadget (`CONFIG_SND_USB_AUDIO` is `=y` in the GKI defconfig) | medium-high: needs a virtual USB audio device on the crosvm host side, which does not exist yet | GPL-2.0 already applies; host side stays BSD/Apache |
| D. Accept as an alpha limitation | none | none |
