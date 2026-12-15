# Serapis alpha: quickstart

This is the first Windows x64 alpha of Serapis: run an Android APK as a desktop window, from a
real AOSP guest in a lightweight VM. It is **unsigned** and **early**.

## 1. Check the host

Run the preflight (it changes nothing):

```powershell
powershell -ExecutionPolicy Bypass -File preflight-windows.ps1
```

The alpha needs Windows 10 22H2+/11 x64, WHPX enabled, a DirectX 11 GPU, and the
**Microsoft Visual C++ 2015-2022 Redistributable (x64)**; the zip does not bundle the runtime.
No Python runtime is needed: the sensors responder is built into `serapis-supervisor.exe`.
The preflight prints `PASS` or `FAIL` for those required checks.
After `init`, pass `-DataDir .\data` when you run the preflight yourself: the free-disk floor is 20 GB before the install and 5 GB once the data directory is complete, and `launcher.ps1` selects the phase for you and stops if the preflight fails.
The tools it also looks for (`rustup`, `cargo`, `cmake`, `ninja`, `protoc`, `git`) and `ANDROID_HOME` are needed only to build from source or to run the developer examples; without them those rows print `WARN` and the check still exits 0.

## 2. Provide the guest image

The image is not bundled. Use the official channel when one is published, or put the extracted
image set (`boot.img`, `init_boot.img`, `vendor_boot.img`, `super.img`, the `vbmeta*.img` files)
in a directory and use that instead:

```powershell
$env:SERAPIS_CROSVM = ".\crosvm.exe"
.\serapis.exe --data-dir .\data init --channel https://<channel>/channel.json
# or, with an extracted image directory:
.\serapis.exe --data-dir .\data init --vendor <image-dir>
```

`--channel` downloads the newest entry, verifies its size and SHA-256, and extracts it. `init`
assembles `kernel.bin`, `initramfs.img`, `super.raw`, and a 12 GiB `gpt.raw`. It is safe to run
again: a correct install reports `already-initialized`, and a verified download is not repeated.

A stock AOSP image boots Android but the session never reaches `ready`: the guest agent that
signals boot completion is not in it, so use an agent-injected image (see
[limitations](limitations.md)).

## 3. Start a session

```powershell
powershell -ExecutionPolicy Bypass -File launcher.ps1
```

The alpha starts the guest VM, but the pinned crosvm build does not display the guest surface in a
visible host window. Use `serapis app shot <package> -o shot.png` to retrieve a guest screenshot;
window presentation is blocked pending the Windows ADR-0007 spike ([evidence](../evidence/2026-12-14-windows-adr-0007-spike.md)).
`launcher.ps1 -DataDir .\data` reuses the install.

## 4. Use the apps

```powershell
.\serapis.exe --data-dir .\data status --json
.\serapis.exe --data-dir .\data app list --json
.\serapis.exe --data-dir .\data app launch com.android.settings
.\serapis.exe --data-dir .\data app shot com.android.settings -o shot.png
.\serapis.exe --data-dir .\data session stop
```

See [limitations](limitations.md) and [troubleshooting](troubleshooting.md).
