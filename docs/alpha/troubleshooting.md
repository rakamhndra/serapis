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
| **Start Serapis** fails or reports a missing image/session config | the image was not initialized, or the session has no config | initialize with **Setup AOSP**, **Import image**, `launcher.ps1 -Vendor <image-dir>`, or `serapis init`; run `preflight-windows.ps1` manually to see any FAIL rows |
| the shell starts with no window after sign-in | the installer's Run entry starts `serapis-shell.exe --tray` on purpose | click the Serapis tray icon or **Open Launcher** in the tray menu, or open **Serapis** from the Start Menu |
| the launcher disappears after clicking the title-bar **Minimize** button | minimizing hides the launcher to the tray by design while the resident shell keeps running | click the Serapis tray icon or **Open Launcher** in the tray menu, or open **Serapis** from the Start Menu |
| no autostart toggle is visible in Settings | autostart is the per-user `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Serapis` value written by the installer; a Settings toggle is not implemented yet | disable Serapis in Windows Startup apps, delete that Run value, or uninstall |
| guest log contains `com.android.bluetooth` native `am_crash` | pre-existing guest-image noise with no SystemUI crash | ignore it for this alpha; see [limitations](limitations.md) |
| `crosvm.err.log` ends with a truncation marker | crosvm stderr reached the 8 MiB cap | expected; the log is at `<data-dir>\crosvm.err.log` and further output is discarded while the session continues |
| the launcher window is slow to close | closing stops the session through a bounded `session stop` before exiting, which can take up to 20 seconds | wait for the stop to finish; if the session is stuck, run `.\serapis.exe --data-dir .\data session stop` first |
| **Collect Diagnostics** reports a save error | the data directory is not writable or the sibling `serapis.exe` is missing | check folder permissions and re-extract or reinstall the package; the launcher shows the CLI error text |
| Windows SmartScreen blocks the installer | the alpha installer is unsigned | choose **More info** then **Run anyway** only if you trust the file; portable-zip users can keep using the zip |
| the installer says Serapis is still running | `serapis-shell.exe`, `crosvm.exe`, or `serapis-supervisor.exe` is still active | quit Serapis from the tray menu, stop the guest session, and rerun the installer; it does not force-kill processes |
| the `.apk` association did not change | another app owns the `.apk` default or Windows `UserChoice`, so Serapis left it unchanged | choose Serapis once via **Open with** → **Choose another app** → **Serapis**, or change it in Windows Default apps |
| double-clicking an APK shows an install blocker such as **Session required**, **ADB missing**, **Checking...**, or **No device** | the active mode is not ready to install: the AOSP session must be **Ready**, or My Phone needs ready ADB tools and a connected selected device | start the AOSP session, finish the phone tools check, or connect and select the phone, then double-click the APK again; the launcher shows the install result |
| uninstall kept the images after installing/upgrading | install and upgrade never touch `%LOCALAPPDATA%\Serapis` | rerun the uninstaller and tick **Also remove Serapis data and Android images** to delete the data directory |

The serial log is at `<data-dir>\serial.log`; the session state is at `<data-dir>\state.json`; the capped crosvm stderr log is at `<data-dir>\crosvm.err.log`, with the previous run kept as `<data-dir>\crosvm.err.log.1`; the capped launcher event log is at `<data-dir>\shell.log`, with the previous file kept as `<data-dir>\shell.log.1`.
