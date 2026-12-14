# Windows: the `virtio-input` pipe-error storm

| Item | Value |
|---|---|
| date | 2026-12-14 |
| OS / version | Windows 10 Pro 22H2, build 19045 |
| CPU / RAM | Intel Core i5-8350U (4c/8t) / 7.8 GB |
| GPU / driver | Intel UHD Graphics 620 / 31.0.101.2141 |
| crosvm | `crosvm 0.1.0`, pin `80376d9`, the `v0.1.0-alpha` package binary |
| guest kernel | `Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761` |
| image build ID | `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug` |
| guest disk | agent disk, 12,884,901,888 B, SHA-256 `c6ca22f616944c8be1c78942f7c7cb86e28c512b3f404437e740ca7cd6e7f31e` |
| code under test | branch `fix/windows-host-gpu-validation`; this run changes no product code |

Paths are placeholders: `<session-dir>` is the throwaway data directory, `<alpha-package>` the
unpacked alpha package, and `<agent-disk>` the agent disk copy. Nothing here is a Serapis code path.

## Why this run exists

An earlier 100 s `backend=2d` run wrote 555.3 MB to stderr, dominated by

```text
ERROR devices::virtio::input] error receiving events: failed to read events from the source:
The pipe is being closed. (os error 232)
```

That observation did not say whether the guest input pipe is disconnected, whether the host can drain
it, or whether the error is a crosvm read-loop defect. This run measures the storm under three
configurations and reads the source at the pin.

## Method

`serapis-supervisor --print-argv` produced the argv with the real kernel, initramfs and agent disk;
only `--gpu` and the two display-input flags were removed for the controls. `crosvm.exe` ran
directly, with stderr read per chunk by a temporary harness that counted
`error receiving events`, kept the first 2 MB for inspection, and stopped the whole process tree with
`taskkill /PID <pid> /T /F` in a `finally` block. The temporary session directory was removed after
the logs were collected.

| Run | Configuration | Duration | stderr | `error receiving events` | First error | Rate |
|---|---|---:|---:|---:|---:|---:|
| A | `--gpu ...backend=2d`, `--display-window-keyboard`, `--display-window-mouse` | 25.17 s | 112,675,784 B | 658,852 | 2.15 s | 26,176/s |
| B | no `--gpu`, no display-input flags | 25.15 s | 106,334,067 B | 621,807 | 2.04 s | 24,725/s |
| C | `--gpu ...backend=2d`, no display-input flags | 20.15 s | 90,078,303 B | 526,701 | 2.23 s | 26,145/s |
| D | A plus `printk.devkmsg=on`, 60 s audio boot | 60.24 s | 359,254,022 B | 2,100,830 | 2.09 s | 34,875/s |

The exact line is identical in every run:

```text
ERROR devices::virtio::input] error receiving events: failed to read events from the source:
The pipe is being closed. (os error 232)
```

## The sequence in Run A

```text
16:50:01.384709 INFO  gpu_display::gpu_display_win::window_procedure_thread] WndProc thread entering message loop
16:50:01.385195 INFO  devices::virtio::vhost_user_backend::gpu::sys::windows] vhost-user gpu device ready, starting run loop...
16:50:02.993003 ERROR devices::virtio::input] error receiving events: ... The pipe is being closed. (os error 232)
16:50:03.012687 INFO  gpu_display::gpu_display_win::window_message_dispatcher] Importing Event device (Keyboard) (ID: 1)
```

The first error arrives 19 ms **before** the keyboard event device is imported. The import does not
stop the storm: the rate stays flat until the process is killed.

Run B has no GPU device, so the window-procedure thread is torn down before the guest probes input:

```text
16:51:11.872087 INFO  ... WndProc thread is still in message loop before dropping. Signaling shutting down
16:51:11.881999 INFO  ... WndProc thread exiting message loop normally
16:51:13.423217 ERROR devices::virtio::input] error receiving events: ...
```

Run C keeps the GPU and window thread but removes both display-input flags; the storm is the same.
The trigger is therefore not the display-input flags and not the GPU mode.

## Source at the pin

- `src/crosvm/sys/windows/broker.rs:1716-1741` creates each input device pair with
  `StreamChannel::pair(BlockingMode::Nonblocking, FramingMode::Byte)`.
- `devices/src/virtio/input/event_source.rs:69-73` reads the source and maps **any** read error to
  `InputError::EventsReadError`.
- `devices/src/virtio/input/mod.rs:512` logs that error and continues the wait loop.
- On Windows, `ERROR_NO_DATA` is 232 and its message is "The pipe is being closed"; a nonblocking
  pipe with no bytes can return this condition. The input loop treats it as a fatal read error on
  every poll instead of waiting for the next event.

This explains why the same line appears with and without a GPU: the pipe is created nonblocking and
the guest driver starts reading it; the host read returns no-data, the error is logged, and the wait
context reports the same state again.

## What this establishes

1. The storm is reproducible with the pinned binary and the real agent disk, without Serapis code.
2. It is not caused by `backend=2d`, by the display-input flags, or by the absence of a GPU: A, B and
   C all produce it at roughly the same rate.
3. The guest still boots and the session remains usable; the impact is stderr volume, log noise and
   possible disk exhaustion, not an immediate crash.
4. The pinned input loop has no `WouldBlock`/no-data path. The message "The pipe is being closed" is
   therefore not proof that the peer closed.

## What is not established

- Whether a blocking pipe or a `WouldBlock`-aware read eliminates the storm. That needs a crosvm patch
  and rebuild; this branch does not rebuild crosvm.
- Whether a genuine peer close is also reported by the same line in other configurations.
- The exact `StreamChannel` call that maps the Windows error to `WouldBlock`; the source at the pin is
  cited, not instrumented at runtime.
- The host disk threshold at which the log fills the volume.

## Verdict

This is a crosvm defect on the Windows pin, not a Serapis defect. The workable responses are to filter
or cap crosvm stderr, or to use a crosvm with a fixed input read loop. The new issue carries the
measured runs, the sequence and the source citations.

## History

| Date | Change |
|---|---|
| 2026-12-14 | Created: three controlled runs plus one 60 s audio boot; the storm is independent of GPU and display flags, and the first error precedes the keyboard event-device import. Source at the pin creates nonblocking input pipes and maps every read error to a fatal `EventsReadError`. |
