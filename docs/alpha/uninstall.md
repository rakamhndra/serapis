# Serapis alpha: uninstall

The alpha is portable: it installs nothing system-wide.

1. Stop the session:
   ```powershell
   .\serapis.exe --data-dir .\data session stop
   ```
2. Delete the extracted folder (the binaries, `crosvm.exe`, the launcher).
3. Delete the data directory you used (default `.\data`): it holds the image, `super.raw`, the
   12 GiB `gpt.raw`, and the session state.

No registry keys, services, or drivers are installed.
