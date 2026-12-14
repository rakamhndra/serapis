# Windows: the guest audio HAL after `virtio_snd.ko` (Issue #5)

| Item | Value |
|---|---|
| date | 2026-12-14 |
| OS / version | Windows 10 Pro 22H2, build 19045 |
| CPU / RAM | Intel Core i5-8350U (4c/8t) / 7.8 GB |
| crosvm | `crosvm 0.1.0`, pin `80376d9`, the `v0.1.0-alpha` package binary |
| guest kernel | `Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761` |
| image build ID | `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug` |
| guest disk | agent disk, 12,884,901,888 B, SHA-256 `c6ca22f616944c8be1c78942f7c7cb86e28c512b3f404437e740ca7cd6e7f31e` |
| code under test | branch `fix/windows-host-gpu-validation`; this run changes no product code |

Paths are placeholders: `<session-dir>` is the throwaway data directory, `<alpha-package>` the
unpacked alpha package, and `<agent-disk>` the agent disk copy.

## Why this run exists

The earlier audio diagnosis proved that `virtio_snd.ko` loads, but it had no in-guest
`/proc/asound/cards` read and no evidence about the Android audio HAL. Issue #5 therefore still
asked whether a sound card exists after the module load, and whether the guest reaches an output
path at all.

This run boots the agent disk with the printk rate limit lifted and records the guest kernel log and
logcat. It also tries two guest-console paths for a direct `/proc/asound/cards` read; both fail, and
that limitation is recorded instead of being hidden.

## Method

The argv came from `serapis-supervisor --print-argv` with the real kernel, initramfs and agent disk.
The only changes were:

- `printk.devkmsg=on` on the kernel command line, so `dlkm_loader` output is visible;
- `backend=2d`, matching the normal alpha session;
- a 60 s run, stopped with `taskkill /PID <pid> /T /F` in a `finally` block.

`hvc0.log` (kernel console) and `hvc2.log` (logcat plus kernel log) were kept. The temporary session
directory was removed after the logs were copied.

Two console fallbacks were tried and did not produce a shell:

- `hvc0` as a two-way named pipe with `androidboot.console=hvc0`: the pipe connected and carried
  kernel output, but the commands were never echoed and no prompt appeared.
- the 8250 serial as a named pipe with `console=ttyS0 androidboot.console=ttyS0`: the guard read
  kernel output, but host writes returned `EINVAL`, so the pipe is not a usable shell input.

The direct `/proc/asound/cards` read is therefore **not established**.

## Result: the module loads and the Android HAL opens an output

The pre-module snapshot is unchanged:

```text
[    1.2] ALSA device list:
[    1.2]   No soundcards found.
```

The loader then reports the module this run is about:

```text
17:00:36.441 dlkm_loader: Loading module /vendor/lib/modules/virtio_snd.ko with args ''
17:00:36.934 dlkm_loader: Loaded kernel module /vendor/lib/modules/virtio_snd.ko
```

No `virtio_snd`, `snd`, `card`, or ALSA line follows the load. The Android audio stack does load:

```text
17:00:41.966 AHAL_Main: Init for Audio AIDL HAL
17:00:42.771 AudioFlinger: loadHwModule() Loaded primary audio interface, handle 10
17:00:42.921 AudioFlinger: openOutput() ... Device AUDIO_DEVICE_OUT_SPEAKER,
             SamplingRate 48000, Format 0x000001, Channels 0x3, flags 0x2
17:00:42.947 AHAL_Module: openOutputStream: default: port config id 15,
             buffer size 4096 frames
17:00:43.073 AudioFlinger: openOutput() ... Device AUDIO_DEVICE_OUT_SPEAKER,
             SamplingRate 44100, Format 0x1d000000, Channels 0x1, flags 0x31
17:00:43.080 AudioFlinger: openOutput() ... Device AUDIO_DEVICE_OUT_TELEPHONY_TX
```

The same sequence appears again in the 16:57 boot with the console property on `ttyS0`
(16:57:58-59). The guest reaches a HAL output path; it does not crash on audio.

## What this establishes

1. `virtio_snd.ko` loads successfully (559 ms in this run, consistent with the earlier 559 ms
   measurement).
2. The Android AIDL audio HAL initializes, `AudioFlinger` loads the primary interface, and it opens
   speaker and telephony output streams with non-zero buffer sizes.
3. No ALSA card registration line follows the module load in the captured kernel log.
4. Host audio is still unavailable: the Windows crosvm refuses `--virtio-snd`, so nothing reaches
   the host speakers (ADR-0015).

## What is not established

- Whether `/proc/asound/cards` lists a card after the load. The direct read is not available on this
  Windows image because no guest shell path responded.
- Whether the `default` HAL is backed by that virtio-snd card or is the AOSP reference HAL's stub.
  The HAL logs alone do not distinguish the two.
- Why the console paths did not yield a shell. The `hvc0` pipe is two-way but Android init did not
  expose a prompt; the 8250 named pipe rejected host writes with `EINVAL`.
- Audible output. No host audio backend exists on this pin.

The absence of an ALSA registration line is **not** proof that no card exists; the earlier
diagnosis already showed that the ALSA core does not log card registration in this image.

## Issue #5 answer

The supported update is narrower than "a card exists":

- the module load is confirmed again;
- the guest audio HAL loads and opens a speaker output, so the guest side is not blocked at HAL
  load;
- the kernel card state is still **not established** without `/proc/asound/cards`, and the host
  audio path remains unsupported.

That is the claim recorded on Issue #5.

## History

| Date | Change |
|---|---|
| 2026-12-14 | Created: `virtio_snd.ko` loads at 36.441-36.934 s; `AudioFlinger` loads the primary HAL and opens speaker/telephony outputs at 42.9-43.1 s; no ALSA card line follows; `/proc/asound/cards` is not readable because no guest shell path responded. |
