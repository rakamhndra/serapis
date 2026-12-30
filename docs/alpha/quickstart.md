# Serapis alpha: quickstart

This is the Windows x64 alpha of Serapis: run Android apps as native per-app windows from a real AOSP guest in a lightweight VM.
It is **unsigned** and **early**.

## 0. Install

Choose either the per-user installer (`serapis-<version>-win-x64-setup.exe`) or the portable zip (`serapis-<version>-win-x64.zip`).

The installer is per-user and needs no administrator rights.
It installs program files to `%LOCALAPPDATA%\Programs\Serapis\`, creates a Start Menu shortcut named **Serapis**, and writes only `HKCU` registry keys.
Interactive installs also ask one setup choice, **AOSP (recommended)** or **ADB-scrcpy**, and the Finish page launches Setup with that mode; silent `/S` installs default to AOSP and launch nothing.
The installer writes the per-user Run entry `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Serapis` as `serapis-shell.exe --tray`, so the shell starts in the tray at sign-in; there is no Settings toggle for autostart yet.
Your Android images, session state, and logs stay in `%LOCALAPPDATA%\Serapis\` and are preserved across upgrades.
The installer is unsigned, so Windows SmartScreen may show an unknown-publisher warning; choose **More info** then **Run anyway** only if you trust the downloaded file.
On installs and upgrades where no non-Serapis `.apk` default or Windows `UserChoice` exists, the installer registers `.apk` under `HKCU\Software\Classes` and opens APKs with `serapis-shell.exe --install-apk "%1"` without asking; an existing non-Serapis `.apk` default or `UserChoice` is left unchanged.
If Windows keeps another app as the default, choose Serapis once via **Open with** → **Choose another app** → **Serapis**.
Uninstalling keeps your data unless you tick **Also remove Serapis data and Android images**.
The portable zip still works without installation, writes no Run entry, and starts the same shell; see [uninstall](uninstall.md) for both paths.

## 1. Check the host

The shell starts the preflight check in the background; run the preflight manually to see the parsed PASS, WARN, and FAIL rows:

```powershell
powershell -ExecutionPolicy Bypass -File preflight-windows.ps1
```

The alpha needs Windows 10 22H2+/11 x64, WHPX enabled, and the **Microsoft Visual C++ 2015-2022 Redistributable (x64)**; neither the zip nor the installer bundles the Visual C++ runtime.
The Windows crosvm uses a 2D CPU/GDI presenter in guest mode, so no DirectX 11 GPU is required; host GPU mode remains unsupported on Windows ([ADR-0007](../adr/0007-window-ownership.md)).
The Windows App SDK runtime used by the WinUI 3 shell ships self-contained beside `serapis-shell.exe` in both packages.
No Python runtime is needed: the sensors responder is built into `serapis-supervisor.exe`.
The preflight prints `PASS` or `FAIL` for OS version and architecture, WHPX, CPU virtualization, disk space, the Visual C++ runtime, and the WinUI runtime.
After `init`, pass `-DataDir .\data` when you run the preflight yourself: the free-disk floor is `24 GiB` before the install (`25,633,523,412` B exact clean-start Setup AOSP floor) and 5 GB once the data directory is complete.
The tools it also looks for (`rustup`, `cargo`, `cmake`, `ninja`, `protoc`, `git`) and `ANDROID_HOME` are needed only to build from source or to run the developer examples; without them those rows print `WARN` and the check still exits 0.

## 2. Provide the guest image

The guest image is **not** bundled in the executable zip.
The M3 image set uses the repacked `super.img` that contains `system_new.img` and `product_new.img`, with the re-signed `vbmeta_system.img`.
The M3 build artifacts are identified by these SHA-256 hashes:

| Artifact | Bytes | SHA-256 |
|---|---:|---|
| `product_new.img` | 292,118,528 | `6985bf73ecb6c8eee84747357f75cecde01af3323deccbccee8c1dd24d3f3fad` |
| `system_new.img` | 955,084,800 | `a70b41a15ad298e899132789b4989f07ffd0d686e90119a5318c726c66c0e8d5` |
| `vbmeta_system.img` | 65,536 | `bbd2417d6017a6438e9f4643c7aec54434e1c915440a90efca5ac1cc121fb7cb` |
| `gpt-agent.raw` (reference boot disk) | 12,884,901,888 | `6ad9dba6748e905dea086124478f5439e6840e7883a7b4c1960b8f33a9c96498` |

`gpt-agent.raw` is the M3 acceptance reference disk, not a zip payload and not a substitute for `serapis init`.
In the GUI launcher, choose **AOSP** in Setup and use one-click **Setup AOSP**, which downloads and verifies the GitHub Releases Channel v2 manifest (`https://github.com/rakamhndra/serapis-images/releases/latest/download/channel-v2.json`), safely extracts the nine vendor entries, and assembles the local VM disk.
The installer's **ADB-scrcpy** choice maps to the **My Phone** mode in Setup.
Alternatively, put the extracted image set (`boot.img`, `init_boot.img`, `vendor_boot.img`, `super.img`, the `vbmeta*.img` files) in a directory and use that instead:

```powershell
powershell -ExecutionPolicy Bypass -File launcher.ps1 -Vendor <image-dir>
```

For later runs without `-Vendor`, `launcher.ps1` opens the GUI launcher directly.
To download from a channel from the CLI instead, set `$env:SERAPIS_CROSVM = ".\crosvm.exe"` and run `.\serapis.exe --data-dir .\data init --channel https://<channel>/channel.json`.
`init` safely extracts the nine vendor entries and assembles `kernel.bin`, `initramfs.img`, `bootconfig.txt`, `super.raw`, a 12 GiB `gpt.raw`, and `session.json` through the same staging and rollback path as Setup AOSP.
It is safe to run again: a correct install reports `already-initialized`, and a verified download is not repeated.

A stock AOSP image boots Android but the session never reaches `ready`: the guest agent that signals boot completion is not in it, so use an agent-injected M3 image (see [limitations](limitations.md)).

## 3. Open the launcher

From the installed copy, the shell starts in the tray at sign-in and **Serapis** from the Start Menu opens the launcher window; minimizing the launcher from the title bar hides it back to the tray while the resident shell keeps running.
Closing the launcher window stops Serapis and exits the process.
The tray menu offers **Open Launcher**, one dynamic **Start Serapis** or **Stop Serapis** action, and **Quit**; **Quit** stops Serapis and exits the process.
From the portable zip, run:

```powershell
powershell -ExecutionPolicy Bypass -File launcher.ps1
```

The launcher window is fixed at a 4:3 aspect ratio and has **Home** and **Settings** tabs.
**Home** shows the session status, **Start Serapis** and **Stop**, the installed apps list with **Refresh apps** and **Launch**, and the **APK** row with **Browse** and **Install APK** plus drag-and-drop.
**Settings** holds the device mode, **Collect Diagnostics**, **Open Data Folder**, and **Delete image**; the preflight rows are printed by `preflight-windows.ps1`, not in the WinUI shell.
The tray-resident shell starts AOSP lazily on the first app or shortcut launch, listing cached shortcuts immediately while the guest boots ([ADR-0041](../adr/0041-tray-resident-shell-and-lazy-aosp.md)).
On first run without an image, use **Setup AOSP** or **Import image** in Setup, or `serapis init --vendor <image-dir>` once / `launcher.ps1 -Vendor <image-dir>` from the portable zip for a local directory; the **Start Serapis** action reports a missing image or session config as an error.
Double-clicking an APK, dropping it on the launcher, or passing `--install-apk <path>` installs it into the active mode without another click and shows the result in the launcher: **APK installed** on success, or an error explaining the blocker (for example **Session required**, **ADB missing**, **Checking...**, or **No device**).
The shell hosts per-app task windows: launch an app from the installed apps list, or pass `--launch <package>` when starting the shell directly.
Closing the launcher from the title-bar Close button or Alt+F4, or choosing **Quit** in the tray, stops the guest session and exits; use **Stop** in the launcher or the tray **Stop Serapis** action to stop the session while keeping the shell running, or run `serapis.exe --data-dir <data-dir> session stop`.
`launcher.ps1 -DataDir .\data` reuses the portable install, and the installed copy uses `%LOCALAPPDATA%\Serapis` by default.

To open the shell directly, run `.\serapis-shell.exe --data-dir .\data` (optionally with `--launch com.android.settings`).
The installer starts Setup with `--setup --setup-mode custom_aosp` or `my_phone`, and the tray autostart entry runs `serapis-shell.exe --tray`.
In Custom AOSP mode, refreshing installed apps syncs owned Start Menu shortcuts under `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Serapis\`; deleting the image or leaving Custom AOSP removes only those owned entries ([ADR-0036](../adr/0036-shortcut-ownership-and-cleanup.md)).
Shortcuts use real labels and cached icons from `<data-dir>\app-icons\<package>\icon.ico` when the guest or APK provides one, and fall back to a neutral emerald icon when no icon can be extracted ([ADR-0043](../adr/0043-app-label-icon-identity.md)).
The My Phone screen exposes phone tools setup, wired and wireless ADB pairing, the device list, the phone app list with launch and manual Start Menu/Desktop shortcut buttons, active phone windows, and APK install.
Once the configured phone tools are ready, **Setup phone tools** becomes **Delete phone tools**; deleting asks for confirmation, removes the Serapis-managed tools folder, and returns the phone tools state to not set up.
Pinned shortcuts target `serapis-shell.exe` with `--backend <custom_aosp|my_phone> --launch-app <package>`, carry the `Serapis.App.<package>` AppUserModelID, and launch the app through that backend when clicked.
Pass `--backend <custom_aosp|my_phone> --launch-app <package>` directly to open the shell on a pinned app; `--launch-app` cannot be combined with `--launch`, `--setup`, or `--install-apk`, and `--backend` requires `--launch-app`.

The guest's capped crosvm stderr log is `<data-dir>\crosvm.err.log` (8 MiB cap), with the previous run rotated to `<data-dir>\crosvm.err.log.1`.
The launcher's capped shell event log is `<data-dir>\shell.log` (4 MiB cap), with the previous file rotated to `<data-dir>\shell.log.1`.

## 4. Use the apps

```powershell
.\serapis.exe --data-dir .\data status --json
.\serapis.exe --data-dir .\data app list --json
.\serapis-shell.exe --data-dir .\data --launch com.android.settings
.\serapis.exe --data-dir .\data app launch com.android.settings
.\serapis.exe --data-dir .\data app shot com.android.settings -o shot.png
.\serapis.exe --data-dir .\data session stop
```

CLI `app launch` does not adopt the task into the shell; launch apps from `serapis-shell.exe` or `--launch` for per-app windows.
See [limitations](limitations.md) and [troubleshooting](troubleshooting.md).
