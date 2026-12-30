# Serapis alpha: uninstall

## Installed copy (per-user NSIS installer)

The installer places program files in `%LOCALAPPDATA%\Programs\Serapis\` and does not require administrator rights.

1. Quit Serapis from the tray menu (closing the launcher window stops Serapis and exits, minimizing only hides it to the tray, and the installer's `serapis-shell.exe --tray` Run entry restarts it at sign-in) and stop the guest session if it is still running:
   ```powershell
   & "$env:LOCALAPPDATA\Programs\Serapis\serapis.exe" --data-dir "$env:LOCALAPPDATA\Serapis" session stop
   ```
   The uninstaller also attempts this stop and refuses to remove binaries while Serapis is still running; it does not force-kill processes.
2. Open **Settings > Apps > Installed apps > Serapis** (or **Add or remove programs**) and choose **Uninstall**.
3. The uninstaller removes program files, the **Serapis** Start Menu folder and legacy `Serapis.lnk` shortcut, the per-user uninstall entry, the `HKCU\Software\Serapis` key (including `SetupMode`), the `Serapis` value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, and only Serapis-owned `.apk` association keys under `HKCU\Software\Classes`.
Removing that Run value stops the tray autostart at the next sign-in; Settings has no autostart toggle yet.
4. The uninstaller keeps `%LOCALAPPDATA%\Serapis\` by default, including the image, `super.raw`, the 12 GiB `gpt.raw`, `state.json`, and the logs.
   To delete it during uninstall, tick **Also remove Serapis data and Android images** (unchecked by default).
   You can also delete `%LOCALAPPDATA%\Serapis\` manually after uninstalling.

Upgrades install over the same per-user directory and preserve all data, images, logs, and `state.json`.
No services, drivers, HKLM keys, or administrator-only files are installed.

## Portable zip

The portable zip still installs nothing system-wide.

1. Close Serapis (closing the launcher or using **Quit** in the tray stops the guest session) or stop it explicitly:
   ```powershell
   .\serapis.exe --data-dir .\data session stop
   ```
2. Delete the extracted folder (the binaries including `serapis-shell.exe`, `crosvm.exe`, the runtime DLLs, and the launcher).
3. Delete the data directory you used (default `.\data`): it holds the image, `super.raw`, the 12 GiB `gpt.raw`, the session state, and the logs including `crosvm.err.log`, `crosvm.err.log.1`, `shell.log`, and `shell.log.1`.

The portable zip writes no registry keys, services, drivers, or Run autostart entry.
