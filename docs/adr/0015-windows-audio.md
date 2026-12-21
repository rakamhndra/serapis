# 0015 - No audio flag is sent on Windows; the guest's card state is not established

- **Date:** 2026-12-09
- **Status:** Superseded by [ADR-0028](0028-windows-audio-transport.md)
- **Amends:** the audio row of [0013](0013-windows-first-v0.1.0-alpha.md) ("Windows audio is v1.5")
- **Related:** [0004](0004-hvc-control-channel.md), [0012](0012-rpc-wire-format.md), the
  [crosvm flag reference](../reference/crosvm-flags.md), the
  [audio evidence](../evidence/2026-12-09-windows-audio.md), and the
  [ratelimit-free load diagnosis](../evidence/2026-12-14-windows-audio-diagnosis.md)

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
2. **The guest reports no sound card at the ALSA late-init snapshot.** The virtio-snd PCI
   function is present (`1af4:1059`, class `0x040100`, sixteen functions in the first boot), and
   the kernel prints `ALSA device list: No soundcards found` at 1.29 s. That snapshot comes from
   `sound/last.c`, a `late_initcall_sync` that runs before `vendor_dlkm` is mounted, so it describes
   the built-in cards only. A later boot with the printk ratelimit lifted shows `dlkm_loader`
   loading `vendor_dlkm`'s `virtio_snd.ko` at 6.26-6.82 s (`Loaded kernel module`) and the loader
   exits 0 ([evidence](../evidence/2026-12-14-windows-audio-diagnosis.md)). Whether a sound card
   is registered after that load is **not established**: the ALSA core logs nothing on card
   registration, and that run took no in-guest `/proc/asound/cards` read. A follow-up boot shows the
   Android AIDL audio HAL loading the primary interface and opening speaker/telephony outputs, but
   it still has no direct card read ([evidence](../evidence/2026-12-14-windows-audio-card.md)).

## Decision

1. **No audio flag is sent on Windows.** The pinned crosvm refuses `--virtio-snd` there, so no
   host audio device can be created; the guest's final card state is not established. This records
   the current state; it does not add a workaround.
2. **Windows audio stays unsupported** for this alpha. The Windows crosvm refuses `--virtio-snd`
   regardless of the guest image, so no host audio device can be created. Gate G4 in the evidence
   is **not established** by the old ALSA line; it now needs an in-guest card read after the module
   load. G5-G7 were not run because they depend on G4.
3. **The cause is not chosen here.** The options and their costs are listed below without a
   selection.
4. **No audio claim is made for Linux/KVM.** That path was not measured before or after this work.

## What is observed versus inferred

| Statement | Basis |
|---|---|
| `--virtio-snd` fails on Windows with `0xe0000097` | **observed**: runs on 2026-12-09 with the packaged crosvm |
| the broker creates `[Card 0] vhost-user snd device` with no audio flag | **observed**: same runs |
| the guest prints `No soundcards found` at 1.29 s | **observed**: `serial.log`; it is the ALSA late-init snapshot, before `vendor_dlkm` |
| `dlkm_loader` attempts and loads `virtio_snd.ko` at 6.26-6.82 s, then exits 0 | **observed**: boot with `printk.devkmsg=on` ([evidence](../evidence/2026-12-14-windows-audio-diagnosis.md)) |
| a sound card is registered after that load | **not established**: no `/proc/asound/cards` read, and ALSA prints nothing on registration |
| `virtio_snd.ko` ships in `vendor_dlkm` and is listed in `modules.load` | **observed**: image inspection |
| the broker builds the device from the GPU split config | **from source, not tested**: `src/sys/windows/broker.rs:652-673`, `src/sys/windows.rs:731` |
| a session without `--gpu` would have no audio device | **from source, not tested** |

## Consequences

- The alpha limitations page keeps "no audio playback"; the README says audio is unsupported.
- The earlier reading "the guest has no sound card" is corrected: the only ALSA line is a
  late-init snapshot taken before `vendor_dlkm` loads, so it cannot carry that claim. The open
  question is whether the loaded driver registers a card, not whether it loads.
- `docs/reference/crosvm-flags.md` records that `--virtio-snd` must not be emitted on Windows.
- Nothing selects an audio mode from outside on either OS: the supervisor has no audio flag, and
  `session start` never sends one. The argv mapping in `LaunchSpec` is unchanged.
- A real fix needs a guest that exposes a sound card; that is image or kernel work, not Serapis
  argv. The r8brain licence audit is **closed**: the library is MIT (`version-6.5`, commit
  `3c930bf`), the shipped DLL is rebuilt with the Release CRT, and the obligation is recorded in
  `NOTICE` ([evidence](../evidence/2026-12-15-windows-r8brain-release-crt.md)).

## Options (no selection)

| Option | Cost | Licence impact |
|---|---|---|
| A. Build the guest kernel with `CONFIG_SND_VIRTIO=y` | high: Android 15/GKI build, tens of minutes to hours, needs a Linux host; outside this repo | GPL-2.0-only: sources must be published on distribution (design §9.3) |
| B. Make the shipped `virtio_snd.ko` actually load (vendor `dlkm_loader`/init change) | medium: no kernel build, but needs image config access; may fail if ALSA symbols are absent | GPL-2.0 (kernel side); no new component |
| C. Use a USB-audio gadget (`CONFIG_SND_USB_AUDIO` is `=y` in the GKI defconfig) | medium-high: needs a virtual USB audio device on the crosvm host side, which does not exist yet | GPL-2.0 already applies; host side stays BSD/Apache |
| D. Accept as an alpha limitation | none | none |

The 2026-12-14 diagnosis changes the starting point of B: `virtio_snd.ko` already loads. If the
next in-guest check shows no card, B becomes "make the loaded module register a card" rather than
"make the module load".
