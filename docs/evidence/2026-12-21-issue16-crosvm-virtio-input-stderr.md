# Windows: `virtio-input` non-blocking read fix for issue #16

| Item | Value |
|---|---|
| date | 2026-12-21 |
| OS / version | Windows 10 Pro 22H2, build 19045 |
| CPU / RAM | Intel Core i5-8350U (4c/8t) / 7.8 GB |
| GPU / driver | Intel UHD Graphics 620 / 31.0.101.2141 |
| crosvm | `crosvm 0.1.0`, pin `80376d9fc557e3d6a43de84f43a93e49e535d5dd` with patches `0001` through `0004` |
| guest kernel | `Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761` |
| image build ID | `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug` |
| guest disk | `gpt-agent.raw`, 12,884,901,888 B, SHA-256 `6ad9dba6748e905dea086124478f5439e6840e7883a7b4c1960b8f33a9c96498` |
| patch `0004` | `tools/crosvm/0004-windows-virtio-input-nonblocking-read.patch`, 3,413 B, SHA-256 `215da3ccaad022f5b69ddc0705eda85bc5639ac060b6ca63c2d550acd11ac4eb` |
| new `crosvm.exe` | 7,930,880 B, SHA-256 `6a5b29cb441ea8347496fdeb99901c2f5fb1eb7d0d4c8b424839bdacdc390129` |

Paths are placeholders: `<session-dir>` is the throwaway data directory, `<build-dir>` holds the new binary and output, and `<crosvm-dir>` is the pinned crosvm checkout.

## Why this run exists

Issue #16 reports the Windows `virtio-input` stderr flood at roughly 26,000 lines per second and about 2 GB in 30 minutes.
The controlled baseline is [2026-12-14-windows-input-storm.md](2026-12-14-windows-input-storm.md) Run D: 359,254,022 B of stderr and 2,100,830 `error receiving events` lines in 60.24 seconds, about 34,875 lines per second, with the first error at 2.09 seconds.

## Root cause and patch

`src/crosvm/sys/windows/broker.rs` creates every input event pipe with `StreamChannel::pair(BlockingMode::Nonblocking, FramingMode::Byte)`.
On Windows the crosvm named-pipe layer maps an empty non-blocking pipe's `ERROR_NO_DATA` to `std::io::ErrorKind::WouldBlock`.
`devices/src/virtio/input/event_source.rs` mapped every read error to `InputError::EventsReadError`, so `devices/src/virtio/input/mod.rs` logged `error receiving events` and continued the wait loop on every readiness wake-up.
Patch `0004` matches `WouldBlock` as an empty read (`Ok(0)`), retries `Interrupted`, and keeps every other read error as `InputError::EventsReadError`.
Two added unit tests cover `WouldBlock` returning zero events and a fatal read error still being reported.

## Patch verification

`git -C <crosvm-dir> apply --check` and `apply` passed in order for `0001`, `0002`, `0003`, and `0004` on a clean tree at pin `80376d9fc557e3d6a43de84f43a93e49e535d5dd`.
The patched tree then built in release mode with:

```text
cargo build --release --no-default-features --features audio,balloon,document-features,gpu,qcow,usb,libvda-stub,virtio_wl,whpx,composite-disk
```

`crosvm.exe version` printed `crosvm 0.1.0` and exited 0.
The focused unit test command was:

```text
cargo test -p devices --features test-util virtio::input
```

It passed 11 tests, 0 failed, 0 ignored; the two new tests were `would_block_read_returns_no_events` and `fatal_read_error_is_reported`.

## Bounded live smoke test

A temporary copy of the pristine `gpt-agent.raw` was made under `<session-dir>`, with the M3 kernel, initramfs, and bootconfig copied beside it.
The session was started through `serapis.exe --data-dir <session-dir> session start --json` with `SERAPIS_CROSVM=<build-dir>/issue16/crosvm.exe`.
After `ready`, the smoke harness posted a host-side swipe to the visible `CROSVM` window and waited for `FINISHED transition:.*from=LOCKSCREEN, to=GONE` in `hvc2.log`, then started `serapis-shell.exe --data-dir <session-dir> --launch com.android.settings` and waited for `Displayed com.android.settings/`.
The measured window was 60 seconds after `ready`; `crosvm.err.log` size and `error receiving events` lines were read at the end of that window.

```json
{
    "boot_ready_ms": 40529.9,
    "unlock_swipe": true,
    "unlocked": true,
    "settings_displayed": true,
    "screenshot_bytes": 667453,
    "window_seconds": 60,
    "crosvm_err_bytes": 23952,
    "error_receiving_events_lines": 0,
    "leftover_processes": 0,
    "session_dir_removed": true,
    "pristine_sha_unchanged": true,
    "error": null
}
```

| Metric | Before, pinned binary | After, patches `0001`-`0004` |
|---|---:|---:|
| measurement window | 60.24 s | 60 s after ready |
| `error receiving events` lines | 2,100,830 | 0 |
| stderr or `crosvm.err.log` bytes | 359,254,022 B | 23,952 B |
| error rate | 34,875 lines/s | 0 lines/s |
| boot to ready | not measured in the baseline run | 40,529.9 ms |
| host input proof | n/a | swipe unlocked keyguard; Settings displayed; 667,453 B screenshot |
| leftover `crosvm` or `serapis*` processes | n/a | 0 |

The 23,952 B remaining in `crosvm.err.log` is startup and runtime output with no `error receiving events` lines.
The session stopped cleanly with `serapis.exe --data-dir <session-dir> session stop --json`, the temporary `<session-dir>` was removed, and the pristine `gpt-agent.raw` SHA-256 remained `6ad9dba6748e905dea086124478f5439e6840e7883a7b4c1960b8f33a9c96498`.
The built binary is kept at `<build-dir>/issue16/` with the four runtime DLLs; `<crosvm-dir>` was reset to the clean pin and its `target/` directory was removed.

## Limits

- This is one bounded 60-second run on one Windows 10 host, not a long soak.
- Host input is proven by the keyguard swipe and the Settings launch plus screenshot, not by a full keyboard or multi-window input matrix.
- The patch changes no crate, lock file, command-line contract, or guest image.

## History

| Date | Change |
|---|---|
| 2026-12-21 | Initial evidence: patch `0004`, 11 focused tests passing, 60-second smoke with 0 error lines and pristine disk unchanged. |
