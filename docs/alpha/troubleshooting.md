# Serapis alpha: troubleshooting

| Symptom | Cause | Fix |
|---|---|---|
| preflight fails `hypervisor (WHPX)` | the features are enabled but the machine has not rebooted | reboot, then re-run the preflight |
| preflight fails `cpu virtualization` | virtualization is off in firmware | enable VT-x/AMD-V in the UEFI settings |
| `crosvm` stops at `no enabled hypervisor` | WHPX is not running for this process | confirm `HypervisorPresent=True`; run from a normal (non-sandboxed) shell |
| `serapis init` says `no image to install from` | no `--vendor` directory or `--channel` | pass `--vendor <image-dir>`, or `--channel <channel.json-or-url>` |
| `serapis init --channel` says `SHA-256 mismatch` | the archive does not match the channel `id` | fix the channel entry, or ask the publisher; nothing is extracted |
| `session start` waits, status stays `booting` | the guest has not finished booting, or the guest agent is absent | check `data\serial.log`; a fresh `userdata` takes longer on the first boot |
| `session stop` leaves a `crosvm` | an older build killed only the primary process | use this build; stop kills the whole tree |
| `app shot` returns "too large for one frame" | the PNG exceeds the 1 MiB frame budget | capture a smaller surface, or wait for chunked screenshots |
| `session start` says the sensors script is missing | an older build still launched `sensors_host_win.py` | upgrade to this build; the Windows sensors responder is built into `serapis-supervisor.exe` and needs no Python script |
| `session start` hangs when a script captures its output | an older build let the detached supervisor inherit the caller's pipe, so the script kept waiting for EOF | use this build; the supervisor no longer inherits the CLI's standard handles ([evidence](../evidence/2026-12-13-windows-session-start-inheritance.md)) |
| `session start` says host GPU mode cannot start | the pinned Windows crosvm has no display presenter; `backend=gfxstream` fails at rutabaga init | use `guest` or `none`, or a crosvm built with a presenter ([ADR-0007](../adr/0007-window-ownership.md)) |
| `crosvm.err.log` ends with a truncation marker | crosvm stderr reached the 8 MiB cap | expected; the log is at `<data-dir>\crosvm.err.log` and further output is discarded while the session continues |

The serial log is at `<data-dir>\serial.log`; the session state is at `<data-dir>\state.json`; the capped crosvm stderr log is at `<data-dir>\crosvm.err.log`, with the previous run kept as `<data-dir>\crosvm.err.log.1`.
