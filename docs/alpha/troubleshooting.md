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
| `session start` says host GPU mode cannot start | Windows host GPU mode remains unsupported; the patched Windows crosvm uses the 2D presenter in guest mode | use `guest` or `none`; the launcher's init config uses `guest` |
| `launcher.ps1` exits before the GUI opens | `serapis-shell.exe` is missing beside the script, or `init --vendor` failed | re-extract the package; check the `serapis init` error shown before the launcher window |
| the GUI Start button says no session config or a prerequisite failed | the image was not initialized, or preflight still has a FAIL row | initialize with `launcher.ps1 -Vendor <image-dir>` or `serapis init`; fix the failed preflight row and click Recheck |
| guest log contains `com.android.bluetooth` native `am_crash` | pre-existing guest-image noise with no SystemUI crash | ignore it for this alpha; see [limitations](limitations.md) |
| `crosvm.err.log` ends with a truncation marker | crosvm stderr reached the 8 MiB cap | expected; the log is at `<data-dir>\crosvm.err.log` and further output is discarded while the session continues |
| closing `serapis-shell.exe` did not stop the guest | closing the shell leaves the session running by design | use **Stop** in the launcher, or run `.\serapis.exe --data-dir .\data session stop` |
| **Collect Diagnostics** reports a save error | the data directory is not writable or the sibling `serapis.exe` is missing | check folder permissions and re-extract or reinstall the package; the launcher shows the CLI error text |
| Windows SmartScreen blocks the installer | the alpha installer is unsigned | choose **More info** then **Run anyway** only if you trust the file; portable-zip users can keep using the zip |
| the installer says Serapis is still running | `serapis-shell.exe`, `crosvm.exe`, or `serapis-supervisor.exe` is still active | close the Serapis window, stop the session, and rerun the installer; it does not force-kill processes |
| the `.apk` association did not change | another app owns the `.apk` default or Windows `UserChoice` | keep the existing association or change it in Windows Default apps; Serapis never overwrites a non-Serapis default |
| double-clicking an APK only fills in the launcher path | the association runs `serapis-shell.exe --install-apk "%1"`, which prefills the Install APK field | start or confirm the session is ready, then click **Install APK** |
| uninstall kept the images after installing/upgrading | install and upgrade never touch `%LOCALAPPDATA%\Serapis` | rerun the uninstaller and tick **Also remove Serapis data and Android images** to delete the data directory |

The serial log is at `<data-dir>\serial.log`; the session state is at `<data-dir>\state.json`; the capped crosvm stderr log is at `<data-dir>\crosvm.err.log`, with the previous run kept as `<data-dir>\crosvm.err.log.1`.
