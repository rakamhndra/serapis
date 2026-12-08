# Serapis alpha: troubleshooting

| Symptom | Cause | Fix |
|---|---|---|
| preflight fails `hypervisor (WHPX)` | the features are enabled but the machine has not rebooted | reboot, then re-run the preflight |
| preflight fails `cpu virtualization` | virtualization is off in firmware | enable VT-x/AMD-V in the UEFI settings |
| `crosvm` stops at `no enabled hypervisor` | WHPX is not running for this process | confirm `HypervisorPresent=True`; run from a normal (non-sandboxed) shell |
| `serapis init` says `no image to install from` | no `--vendor` directory | pass `--vendor <image-dir>` with the extracted image set |
| `session start` waits, status stays `booting` | the guest has not finished booting, or the guest agent is absent | check `data\serial.log`; a fresh `userdata` takes longer on the first boot |
| `session stop` leaves a `crosvm` | an older build killed only the primary process | use this build; stop kills the whole tree |
| `app shot` returns "too large for one frame" | the PNG exceeds the 1 MiB frame budget | capture a smaller surface, or wait for chunked screenshots |
| `session start` says the sensors script is missing | `sensors_host_win.py` is not next to `serapis.exe` | set `SERAPIS_SENSORS_HOST` to the script |

The serial log is at `<data-dir>\serial.log`; the session state is at `<data-dir>\state.json`.