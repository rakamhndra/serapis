# Serapis alpha: uninstall

The alpha is portable: it installs nothing system-wide.

1. Stop the session (closing `serapis-shell.exe` alone leaves it running):
   ```powershell
   .\serapis.exe --data-dir .\data session stop
   ```
2. Delete the extracted folder (the binaries including `serapis-shell.exe`, `crosvm.exe`, the runtime DLLs, and the launcher).
3. Delete the data directory you used (default `.\data`): it holds the image, `super.raw`, the 12 GiB `gpt.raw`, the session state, and the logs including `crosvm.err.log` and `crosvm.err.log.1`.

No registry keys, services, or drivers are installed.
