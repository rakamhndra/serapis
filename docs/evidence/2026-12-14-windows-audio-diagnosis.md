# Windows audio: `dlkm_loader` loads `virtio_snd.ko` (Issue #5)

| Item | Value |
|---|---|
| date | 2026-12-14 |
| OS / version | Windows 10 Pro 22H2, build 19045 |
| CPU / RAM / GPU | Intel Core i5-8350U (4c/8t) / 7.8 GB / Intel UHD Graphics 620 |
| driver version | 31.0.101.2141 |
| crosvm | `crosvm 0.1.0`, pin `80376d9` |
| image build ID | `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug` |
| guest kernel | `Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761` |
| guest disk | `gpt-agent.raw`, 12,884,901,888 B, SHA-256 `c6ca22f616944c8be1c78942f7c7cb86e28c512b3f404437e740ca7cd6e7f31e` (copied; the source disk was not written) |
| session dir | built with `serapis init --vendor <vendor-dir>`, then the agent disk copied in as `gpt.raw` |
| code under test | branch `fix/windows-audio-diagnosis-and-violation-display`; this run changes no product code |

## Why this run exists

[Issue #5](https://github.com/rakamhndra/serapis/issues/5) left one question open: the image
ships `virtio_snd.ko` in `vendor_dlkm` and lists it in `modules.load`, but the boot log never
announced loading it and said `printk: dlkm_loader: 67 output lines suppressed due to
ratelimiting`. That could mean the loader tried and failed, or that it never tried. The two
answers lead to different options.

This file records one boot with the printk ratelimit lifted and decides which of the two it is.

## Method

The launch arguments were taken from the supervisor itself, without starting a guest:

```powershell
serapis-supervisor.exe --crosvm <session-dir>\missing-crosvm.exe `
    --root <session-dir> --kernel <session-dir>\kernel.bin --initrd <session-dir>\initramfs.img `
    --block <session-dir>\gpt.raw --mem 3072 --session audio-diag --profile phone --sensors `
    --gpu-argument 'displays=[[mode=windowed[720,1280]]],backend=2d' --print-argv
```

The supervisor printed the argv and then failed to spawn the dummy path, which is the expected
outcome and never reaches the guest. Only the `--params` value was edited; everything else was
used as printed:

```
console=hvc0 androidboot.serapis_profile=phone androidboot.serapis_gpu_mode=guest
  -> console=hvc0 androidboot.serapis_profile=phone androidboot.serapis_gpu_mode=guest
     printk.devkmsg=on printk_ratelimit=0
```

`crosvm.exe` was then started once with that argv, ran for 45 s, and was stopped with
`taskkill /PID <pid> /T /F` (the same tree kill `session stop` uses). `hvc0.log` (console),
`serial.log` (early console), and `hvc2.log` (logcat) were kept.

Two notes on the run:

- The first launch died at argument parsing with `Unrecognized argument: run-mp`, because the
  saved argv file carried a UTF-8 BOM. No guest started. The file was re-read as UTF-8 with BOM
  and the second launch is the one recorded here.
- The kernel rejects one of the two requested parameters: `printk_ratelimit=0` is not a kernel
  parameter in 6.12 and is passed to user space (`Unknown kernel command line parameters
  "printk_ratelimit=0"`). The effective one is `printk.devkmsg=on`: `dlkm_loader` writes its
  progress through `/dev/kmsg`, and turning `devkmsg` on removes the rate limit for those
  writes. `printk_ratelimit=0` was kept in the command line only to match the request.

## Result: the module is loaded, and the load succeeds

The guest sees the virtio-snd PCI functions (16 of them, `1af4:1059`, class `0x040100`):

```
[    0.521412] pci 0000:00:01.1: [1af4:1059] type 00 class 0x040100 conventional PCI endpoint
[    0.528955] pci 0000:00:01.2: [1af4:1059] type 00 class 0x040100 conventional PCI endpoint
...
[    0.965155] pci 0000:00:1f.0: [1af4:1059] type 00 class 0x040100 conventional PCI endpoint
```

No line in any of the three logs contains `suppressed` or `ratelimiting`. The vendor loader
prints the full sequence, including the module this run was about:

```
[    6.260551] dlkm_loader: Loading module /vendor/lib/modules/virtio_snd.ko with args ''
[    6.819840] dlkm_loader: Loaded kernel module /vendor/lib/modules/virtio_snd.ko
```

The load took 559 ms and reported success. Shortly after, the loader records its total and
exits cleanly:

```
[    6.820944] dlkm_loader: module load count is 34
[   10.663495] init: Service 'vendor.dlkm_loader' (pid 409) exited with status 0 oneshot service took 7.475000 seconds in background
```

No `virtio_snd`, `snd`, or ALSA message follows the load. That is not an error: the ALSA core
prints nothing when a card registers. The only ALSA summary in the logs is the late-init
snapshot, and it happens before the module exists:

```
[    1.293865] ALSA device list:
[    1.294448]   No soundcards found.
[    6.260551] dlkm_loader: Loading module /vendor/lib/modules/virtio_snd.ko with args ''
```

Nearly 5 s separate the snapshot from the load: 4.97 s to the `Loading` line and 5.53 s to the
`Loaded` line. `sound/last.c` runs that summary from a `late_initcall_sync`, before
the `vendor_dlkm` partition is mounted, so it describes the kernel's built-in cards only.

## Classification

Using the four categories agreed for this diagnosis:

| Category | Verdict |
|---|---|
| 1. Tried and failed — load error (missing symbol, `modprobe`/`init_module` error) | **No.** `finit_module` returned success: `Loaded kernel module /vendor/lib/modules/virtio_snd.ko`. |
| 2. Tried and failed — probe error | **Not observed.** No driver or ALSA error line appears after the load. |
| 3. Never attempted | **No.** The loader announces the attempt and the load at 6.26-6.82 s with ratelimiting off. |
| 4. Attempted without failure | **Yes.** The module is attempted and loaded; no failure is recorded, and no card registration is visible in these logs. |

So the ratelimit hid a **successful load**, not a failure. "Tried and failed" and "never
attempted" are both ruled out for the load step.

## What this proves, and what it does not

It proves that, on this image and kernel, `dlkm_loader` does attempt `virtio_snd.ko`, that
`init_module` succeeds, and that the earlier `No soundcards found` line is a pre-module snapshot
rather than the final state. That much corrects the open question in Issue #5 and the wording in
[ADR-0015](../adr/0015-windows-audio.md).

It does **not** prove that a sound card exists after the load. The run has no in-guest
`/proc/asound/cards` read, and the ALSA core does not log card registration. Whether the driver
probes the 16 PCI functions and registers a card, or declines silently, is still open; the
absence of any error is consistent with either a successful bind or a probe that never ran. That
check needs a second boot with the guest reachable (`/proc/asound/cards`, or `dmesg` after the
load), and it is the next step recorded on the issue.

It also says nothing about audible output: `--virtio-snd` is refused by the Windows crosvm
(ADR-0015), and this run sends no audio flag to the host.

## History

| Date | Change |
|---|---|
| 2026-12-14 | Created: one boot with `printk.devkmsg=on`; `dlkm_loader` loads `virtio_snd.ko` in 559 ms and exits 0, with no suppressed lines. Classification: attempted without failure; card registration after the load is not established. |
