# Track B: `serapis init`

Date: 2026-12-08
Host: Windows 10 22H2.

Host-specific paths are shown as placeholders; they were elided on 2026-12-14.

## Result

`serapis init --vendor <vendor-dir> --data-dir <data-dir>`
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

## Channel download (row 3)

The official-channel path is built: `serapis init --channel <json-or-url>` reads the channel,
picks the newest entry, downloads the archive with `curl`, streams it through
`serapis_provision::verify_to` (size check before SHA-256), and extracts it under
`<data-dir>/images/<id>`.

The test served `image.zip` (the same `cf-img` set, 1,161,657,730 B) with
`python -m http.server 8765 --bind 127.0.0.1`. The channel entry used
`id = 8d3c9ac8fd7e8099a7f343e5491febc6d4ff57441f7e0df43e5d165be1bdf371` (SHA-256 of the zip),
`url = http://127.0.0.1:8765/image.zip`, and the matching size.

| Run | Command | Result |
|---|---|---|
| first | `serapis init --channel http://127.0.0.1:8765/channel.json` | exit 0; `kernel.bin`, `initramfs.img`, `bootconfig.txt`, `super.raw`, `gpt.raw` (19 partitions), `session.json`; image extracted to `images/<id>` with the `.serapis-channel` marker |
| second | the same command | exit 0, `{"status":"already-initialized"}`; no second download |
| wrong hash | `id = 0000…0000`, fresh data dir | exit 3, `SHA-256 mismatch`; `images` left empty (no `.part`, no archive, no extraction) |

`--vendor` and `--channel` are mutually exclusive (exit 2). A UTF-8 BOM on the channel JSON is
accepted, because a file written by Windows PowerShell starts with one.

## History

| Date | Change |
|---|---|
| 2026-12-08 | `serapis init` assembles the image set and GPT disk from a vendor dir; idempotent; the disk boots. |
| 2026-12-08 | `init --channel` downloads, verifies the size and SHA-256, and extracts; a wrong hash exits 3 and leaves nothing. |
