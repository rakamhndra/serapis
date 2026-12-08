# Track B: `serapis init`

Date: 2026-12-08
Host: Windows 10 22H2.

## Result

`serapis init --vendor C:\Users\rakamhndra\cf-img --data-dir C:\Users\rakamhndra\serapis-init`
(a standard-library Rust port of `tools/m0/build_gpt_disk.py`, `serapis-hypervisor::gpt`) wrote:

- `kernel.bin` (22,897,664 B), `initramfs.img` (43,029,520 B), `bootconfig.txt` (4,759 B)
- `super.raw` (8,589,934,592 B)
- `gpt.raw` (12,884,901,888 B, 19 partitions)
- `session.json`

A second run reported `{"status":"already-initialized"}` and exited 0 (idempotent). `session start`
on that data dir booted the guest: `serial.log` shows `Run /init as init process`,
`init: init first stage started!`, and `vda: vda1 ... vda19`, so the GPT is valid. `session stop`
left no crosvm.

The default bootconfig now sets `androidboot.selinux=permissive`, which the guest agent needs for
its `/dev/hvc3` access.

## Gap

`serapis init` takes a local `--vendor` image directory. The remote download-and-verify channel
(`docs/reference/images.md`) is not built, so acceptance row 3 is partial.

## History

| Date | Change |
|---|---|
| 2026-12-08 | `serapis init` assembles the image set and GPT disk from a vendor dir; idempotent; the disk boots. |