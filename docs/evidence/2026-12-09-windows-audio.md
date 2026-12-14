# Windows audio: the guest has no sound card (G4 fails)

Date: 2026-12-09
Host: Windows 10 Pro 22H2 (build 19045), WHPX; `HypervisorPresent=True`.
crosvm: packaged `crosvm 0.1.0`, pin `80376d9` (the binary in `dist/serapis-0.1.0-alpha-win-x64`).
Guest image: stock `aosp_cf_x86_64_phone-userdebug` set, sparse `super.img` 1,806,374,236 B
(sha256 `F3089D95...D75280`), assembled by `serapis init --vendor <image-dir>`.
Guest kernel: `Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761` (kleaf).
Code under test: the tree at this commit. This change is documentation only: it records the
measured state and decides that Windows audio stays unsupported
([ADR-0015](../adr/0015-windows-audio.md)); it changes no audio behaviour.

## Gate definitions

The audio work was planned with seven gates. Only the ones that need no guest experiment ran.

| # | Gate | Command or check | Pass criterion |
|---|---|---|---|
| G1 | argv shape | `cargo test -p serapis-hypervisor --test spec` | no `--virtio-snd` on WHPX; `backend=file` / `backend=null` on KVM |
| G2 | crosvm accepts the argv | `run-mp` with the real argv | boots instead of failing argument parsing |
| G3 | host speaker check | start-time check of the host playback endpoint | reports the device or `none` |
| G4 | device usable in the guest | boot, then inspect the kernel log | the guest registers a sound card |
| G5 | audible output | play a clip in the guest | a human hears it |
| G6 | no speaker at boot | start with the host speakers disabled | session still reaches `ready` |
| G7 | speakers lost mid-run | remove the host speakers while playing | session survives; outcome recorded |

## Results

| # | Result | Evidence |
|---|---|---|
| G1 | **not part of this change** | the spec tests live on a local branch, not in this pull request; this change is documentation plus two comments |
| G2 | **pass** | `run-mp` with the real argv boots; the broker logs `[Card 0] vhost-user snd device ready`; no audio error. The argv carries no audio flag, which is exactly what the supervisor builds at `origin/main`: it forwards `audio: args.audio`, and nothing ever sets that (the CLI sends no `--audio`), so the spec's `audio` is `None` and `argv()` emits no `--virtio-snd` |
| G3 | **out of scope** | the host-endpoint probe was removed from this change; it was exploratory code, not part of the fix |
| G4 | **fail** | see below: virtio-snd PCI function present, no ALSA card in the guest |
| G5 | **not run** | depends on G4 |
| G6 | **not run** | depends on G4 |
| G7 | **not run** | depends on G4 |

## The flag itself is refused

The same `run-mp` invocation was run twice, changing only the backend name:

| Run | `--virtio-snd` value | Result |
|---|---|---|
| 1 | `backend=winaudio` | `failed to create virtio device` / `snd device not supported on Windows`, exit `0xe0000097` |
| 2 | `backend=null` | the same two lines and the same exit code |

Both logs show `[Card 0] vhost-user snd device ready` from the broker before the device
creation failure, so the failure is in the virtio-snd device module, not in the broker's audio
worker. With no audio flag at all the same invocation boots.

## G4: the guest has no sound card

The virtio-snd PCI function is present. `serial.log`, first boot:

```
[0.564340] pci 0000:00:01.1: [1af4:1059] type 00 class 0x040100 conventional PCI endpoint
```

`1af4:1059` is virtio device type 25 (sound); the same `0x1040 + type` rule explains the other
ids in the log (`1042` block, `1043` console, `1044` rng, `1045` balloon, `1050` gpu, `1052`
input, `1053` vsock). Sixteen endpoints appear in the first boot.

The guest still reports no card:

```
[1.120277] Advanced Linux Sound Architecture Driver Initialized.
[1.329902] usbcore: registered new interface driver snd-usb-audio
[1.384386]   No soundcards found.
```

The Android audio stack starts regardless: `hvc2.log` shows `audioserver` starting,
`AudioFlinger` loading the `primary` and `r_submix` HALs, and `openOutput()` on
`AUDIO_DEVICE_OUT_SPEAKER`.

## Why the driver is not bound: not established

| Check | Result |
|---|---|
| `initramfs.img` modules (19 total) | sound-related: **none** |
| `virtio_snd.ko` in `super.img` | **present**, in `vendor_dlkm`, listed in that partition's `modules.load` |
| `snd-aloop.ko` | present but listed in `modules.blocklist` (Cuttlefish blocks it on purpose) |
| `snd.ko`, `snd_pcm.ko`, `snd_timer.ko`, `snd_compress.ko` as module names | not found |
| `modules.dep` entry for `virtio_snd` | not found |
| `dlkm_loader` lines mentioning `virtio_snd` | none; the log says `67 output lines suppressed due to ratelimiting` |
| `virtio_snd` / `snd_virtio` in `serial.log`, `hvc0.log`, `hvc2.log` | 0 occurrences |

So the module ships but nothing announces binding it. The evidence cannot tell whether
`dlkm_loader` tried and failed (the ratelimit hides 67 lines) or never tried. The comment shipped
next to `modules.load` states Cuttlefish's intent:

```
# Cuttlefish assumes /dev/snd/pcmC0D0p, the first ALSA playback device, ...
# represents a virtio-snd playback device.
```

## Source review (not tested on this run)

| Statement | Source |
|---|---|
| The broker builds the audio device from the GPU split config | `src/sys/windows/broker.rs:652-673` builds the split configs; `src/sys/windows.rs:731` creates the vhost-user snd device |
| `--virtio-snd` is refused on Windows | `devices/device_virtio_snd/src/lib.rs:73-77` |
| A launch without `--gpu` would have no broker audio device | inferred from the two functions above; **not tested** |
| The GKI x86_64 defconfig does not enable `CONFIG_SND_VIRTIO` | `kernel/common` `android16-6.12` `arch/x86/configs/gki_defconfig`; `sound/virtio/Kconfig` declares the symbol with no default |

The last row does not explain this image's failure by itself: the image ships `virtio_snd.ko`,
so it was built with the symbol at least as `m`.

## What was exercised

| Step | Result |
|---|---|
| backup `super.img`, `vbmeta_system.img` | sha256 verified, copies match source |
| `serapis init --vendor <image-dir>` | exit 0, 54 s, `(4 artifacts, 19 partitions)`, `super.raw` 8,589,934,592 B, `gpt.raw` 12,884,901,888 B |
| `session start` | `session started (booting), pid 4696` |
| guest boot | `vda1..vda19`; logcat reaches `sys.boot_completed=1` and `BOOT_COMPLETED` |
| session state | the stock image has no guest agent, so the session ends `failed` (four boot attempts in the restart loop); this is the recorded stock-image behaviour, not an audio defect |
| `session stop` | `{"state":"stopped"}`, no `crosvm` or `serapis-supervisor` left |

## Limits of this record

This proves that, on this build and image, Windows audio cannot be heard and the guest exposes no
sound card. It does not prove that no Windows audio path can ever work, and it does not settle
whether the missing driver is a kernel configuration problem, an image-module problem, or both.
Options A-D are listed in [ADR-0015](../adr/0015-windows-audio.md#options-no-selection) without a
selection.

## History

| Date | Change |
|---|---|
| 2026-12-09 | G1, G2 pass; G4 fails; G5-G7 not run. `--virtio-snd` measured to fail on Windows; the guest registers no sound card. |
| 2026-12-14 | G4's basis is corrected: the `No soundcards found` line is the ALSA late-init snapshot, taken before `vendor_dlkm` loads. A boot with the ratelimit lifted shows `virtio_snd.ko` loading successfully and `dlkm_loader` exiting 0 ([diagnosis](2026-12-14-windows-audio-diagnosis.md)). The 2026-12-09 numbers stay as recorded; whether a card registers after the load is not established. |
