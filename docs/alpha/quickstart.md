# Serapis alpha: quickstart

This is the Windows x64 alpha of Serapis: run Android apps as native per-app windows from a real AOSP guest in a lightweight VM.
It is **unsigned** and **early**.

## 1. Check the host

The GUI launcher runs the preflight automatically and shows the parsed PASS, WARN, and FAIL rows.
Run the preflight manually only for CLI development or troubleshooting:

```powershell
powershell -ExecutionPolicy Bypass -File preflight-windows.ps1
```

The alpha needs Windows 10 22H2+/11 x64, WHPX enabled, a DirectX 11 GPU, and the **Microsoft Visual C++ 2015-2022 Redistributable (x64)**; the zip does not bundle the runtime.
No Python runtime is needed: the sensors responder is built into `serapis-supervisor.exe`.
The preflight prints `PASS` or `FAIL` for those required checks.
After `init`, pass `-DataDir .\data` when you run the preflight yourself: the free-disk floor is 20 GB before the install and 5 GB once the data directory is complete.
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
Use the official channel when one is published, or put the extracted image set (`boot.img`, `init_boot.img`, `vendor_boot.img`, `super.img`, the `vbmeta*.img` files) in a directory and use that instead:

```powershell
powershell -ExecutionPolicy Bypass -File launcher.ps1 -Vendor <image-dir>
```

For later runs without `-Vendor`, `launcher.ps1` opens the GUI launcher directly.
To download from a channel instead, set `$env:SERAPIS_CROSVM = ".\crosvm.exe"` and run `.\serapis.exe --data-dir .\data init --channel https://<channel>/channel.json`.
`init` assembles `kernel.bin`, `initramfs.img`, `super.raw`, and a 12 GiB `gpt.raw`.
It is safe to run again: a correct install reports `already-initialized`, and a verified download is not repeated.

A stock AOSP image boots Android but the session never reaches `ready`: the guest agent that signals boot completion is not in it, so use an agent-injected M3 image (see [limitations](limitations.md)).

## 3. Open the launcher

```powershell
powershell -ExecutionPolicy Bypass -File launcher.ps1
```

The GUI launcher shows the session status and preflight summary, and provides **Start Serapis**, **Stop**, **Collect Diagnostics**, **Open Data Folder**, the installed apps list with **Launch**, and the **Install APK** path or drag-and-drop row.
On first run without an image, use `launcher.ps1 -Vendor <image-dir>` or `serapis init` once; the GUI Start button reports the missing session config clearly.
The shell hosts per-app task windows: launch an app from the installed apps list, or pass `--launch <package>` when starting the shell directly.
Closing `serapis-shell.exe` leaves the guest session running; use **Stop** in the launcher or `serapis.exe --data-dir .\data session stop`.
`launcher.ps1 -DataDir .\data` reuses the install.

To open the shell directly, run `.\serapis-shell.exe --data-dir .\data` (optionally with `--launch com.android.settings`).
The guest's capped crosvm stderr log is `<data-dir>\crosvm.err.log` (8 MiB cap), with the previous run rotated to `<data-dir>\crosvm.err.log.1`.
The manual package-name and Screenshot controls remain under the collapsed **Developer** section.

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
