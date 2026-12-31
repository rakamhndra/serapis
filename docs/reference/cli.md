# Command line interface

The CLI surface is fixed early because it is a contract with two audiences at once: the user
typing and the CI scripts calling it. The subcommand structure follows Waydroid, which
separates the Android lifecycle (`container`) from the display lifecycle (`session`). That
separation matters for Serapis because the two can fail independently.

## 1. Command shape

```
serapis <group> <command> [options]
```

| Group | Command | Meaning |
|---|---|---|
| `init` | `init` | prepare directories, download or verify the image, write configuration |
| `status` | `status` | session state: stopped, booting, ready, doze, failed |
| `session` | `start [--displays <N>]`, `stop` | VM and window lifecycle; `--displays` allocates 1-16 guest scanouts |
| `container` | `start`, `stop`, `restart` | Android lifecycle inside the VM, without touching the window |
| `app` | `list`, `install`, `uninstall`, `launch`, `focus`, `resize`, `close`, `icon`, `label`, `stop`, `shot` | application operations |
| `log` | `log` | stream `logcat` or the supervisor log |
| `logs` | `collect [--output <path>]` | collect a host diagnostics bundle without contacting the VM |
| `prop` | `prop` | read the active `androidboot.serapis_*` properties |
| `image` | `list`, `verify`, `prune` | manage local images |

## 2. Commands marked developer

The following commands exist because the first audience is developers (ADR-0003). All of them
must be finished in M1, not M3.

| Command | Meaning |
|---|---|
| `serapis app install <apk> --reinstall` | reinstall without rebooting the guest |
| `serapis app shot <pkg> -o file.png` | capture the screen of a specific app |
| `serapis app launch <pkg> [--display <id>] --wait-ready` | launch the app, optionally on a display id (default 0); `--wait-ready` is still a stub |
| `serapis app focus [task_id]` | focus a task, or query the current focused task when the id is omitted |
| `serapis app resize <task_id> --width <px> --height <px> --dpi <dpi>` | resize a task's display and density, returning the applied `ResizeState` |
| `serapis app close <task_id>` | close a task by clearing its display overrides and stopping the app, leaving the package installed |
| `serapis app icon <pkg> -o file.bmp` | write the guest-rendered 96x96 app icon as a 32-bit BMP |
| `serapis app label <pkg> [--json]` | print the application label Android's `PackageManager` reports for the package |
| `serapis app stop <pkg>` | stop the app's task and processes, leaving the package installed |
| `serapis log --follow --level warn` | stream logs without opening the UI |
| `serapis status --json` | machine output, for scripts |
| `serapis dev adb` | print the active `adb connect` address |
| `serapis dev stats [--json]` | print the guest's SurfaceFlinger layer count and available memory (`RuntimeStats`) |

`--json` on every command with structured output is a requirement, not an addition. CI must
not be asked to parse text meant for humans.

Implementation status (2026-12-30): `app stop` exists end to end, from the CLI over `stopApp` to
`am force-stop` in the guest. `app launch --wait-ready` and `app uninstall` remain stubs; `container`,
`log`, `prop`, `image`, and `dev adb` are also not wired yet.
Since 2026-12-17 `app launch` accepts `--display <id>` for the M3 Task 1 prototype
([ADR-0016](../adr/0016-m3-window-bridge-prototype.md)).
Since 2026-12-18 `session start` accepts `--displays <N>`, default 1, bounded to 16, and values above 1 require `--gpu guest` ([ADR-0017](../adr/0017-m3-host-task-windows.md)).
Each extra display gets a distinct initial window size so the shell can map scanouts to tasks without another crosvm patch.
Since 2026-12-19 `app resize` maps to `resizeTask` for per-window resize and DPI ([ADR-0019](../adr/0019-m3-resize-and-per-window-dpi.md)).
Since 2026-12-19 `app close` maps to `closeTask`, which clears the task display's forced overrides and stops the app through the `stopApp` path ([ADR-0020](../adr/0020-m3-close-task.md)).
Since 2026-12-19 `app icon` maps to `getAppIcon`, which returns the guest-rendered 96x96 BGRA icon for a package ([ADR-0021](../adr/0021-m3-taskbar-icons.md)).
Since 2026-12-30 `app label` maps to `get_app_label`, which returns the label that Android's `PackageManager` reports for the package ([ADR-0043](../adr/0043-app-label-icon-identity.md)).
Since 2026-12-19 `dev stats` maps to `getRuntimeStats`, which returns the SurfaceFlinger layer count and guest available memory ([ADR-0022](../adr/0022-m3-runtime-stats.md)).

## 3. Global options

| Option | Default | Meaning |
|---|---|---|
| `--profile <name>` | `phone` | device profile from `profiles/` |
| `--data-dir <path>` | per OS, see below | image and state location |
| `--log-level <level>` | `info` | `error`, `warn`, `info`, `debug`, `trace` |
| `--no-window` | off | run without a window, for tests |
| `--gpu <mode>` | `host` | `host`, `guest`, `none` |
| `--control <path>` | `<data-dir>/control.sock` (Unix) or `<data-dir>/control.json` (Windows, [ADR-0014](../adr/0014-windows-transport.md)) | supervisor control endpoint, for scripts that start the supervisor themselves |

On Windows/WHPX, `host` is refused before launch because the pinned crosvm has no host graphics presenter
([ADR-0007](../adr/0007-window-ownership.md)); Windows runs the 2D CPU/GDI presenter in `guest` mode, and `guest` and `none` remain valid.

The default data location follows each OS convention, not a single hidden folder at the
project root:

| OS | Location |
|---|---|
| Linux | `$XDG_DATA_HOME/serapis` or `~/.local/share/serapis` |
| Windows | `%LOCALAPPDATA%\Serapis` |

### 3.1 `init` options

| Option | Meaning |
|---|---|
| `--vendor <dir>` | use an already extracted image directory (`boot.img`, `vendor_boot.img`, `super.img`, `vbmeta*.img`) |
| `--channel <json-or-url>` | read the channel, download the newest entry with `curl`, verify the size and SHA-256, then extract it under `<data-dir>/images/<id>` |
| `--force --yes` | erase the generated artifacts and set up again |

`--vendor` and `--channel` are mutually exclusive. The channel entry `id` is the SHA-256 of the
archive, so `init` reuses an already verified `<data-dir>/images/<id>` instead of downloading it
again. Extraction accepts exactly the nine root vendor entries (`boot.img`, `init_boot.img`,
`vendor_boot.img`, `super.img`, `vbmeta.img`, `vbmeta_system.img`, `vbmeta_vendor_dlkm.img`,
`vbmeta_system_dlkm.img`, `android-info.txt`), rejects traversal, links, and extra entries, and
assembles the generated artifacts through the same safe staging and rollback path as Setup AOSP.
The verified `images/<id>.zip` archive stays on disk. A download that fails verification leaves no
file behind ([images](images.md) §3). An HTTPS URL is required, except a loopback HTTP address used
by local tests.

### 3.2 `logs collect` options

`serapis logs collect` writes a host diagnostics bundle without contacting the supervisor or guest.
It works when the session is stopped or failed to boot.
`--data-dir` selects the directory to inspect, `--output` selects the ZIP path, and without
`--output` the file is `serapis-diag-<timestamp>.zip` in the current directory.
The archive contract, caps, redaction, and allow-list are in [ADR-0024](../adr/0024-diagnostics-bundle-contract.md).

### 3.3 `serapis-shell` launcher flags

`serapis-shell.exe` accepts these launcher flags in addition to `--data-dir`.

| Option | Meaning |
|---|---|
| `--setup` | open Setup instead of the home view |
| `--setup-mode <mode>` | preselect `custom_aosp` or `my_phone` in Setup; requires `--setup` and may appear once |
| `--tray` | start tray-resident without opening the launcher window; cannot be combined with `--setup`, `--setup-mode`, `--install-apk`, `--launch`, or `--launch-app` |
| `--install-apk <path>` | install the APK into the active mode and show the result in the launcher |
| `--launch <package>` | launch a package after the session starts |
| `--launch-app <package>` | launch a pinned app through `--backend <mode>`; cannot be combined with `--launch`, `--setup`, or `--install-apk` |
| `--backend <mode>` | required with `--launch-app`; `custom_aosp` or `my_phone` |

The installer starts Setup with `serapis-shell.exe --setup --setup-mode <mode>` and registers autostart as `serapis-shell.exe --tray` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
On installs and upgrades where no non-Serapis `.apk` default or Windows `UserChoice` exists, the installer associates `.apk` with `serapis-shell.exe --install-apk "%1"` under `HKCU\Software\Classes` without overwriting an existing choice.
The portable zip writes no autostart entry and starts the same shell through `launcher.ps1` or `serapis-shell.exe` directly.

## 4. Idempotence

`serapis init` must be safe to run repeatedly. Running `init` on a correct installation must
not download the image again, must not overwrite user data, and must exit with code `0`.

`serapis init --force` is the only way to erase and set up again, and it must ask for
confirmation unless `--yes` is given.

## 5. Exit codes

| Code | Meaning |
|---|---|
| `0` | success |
| `1` | general error |
| `2` | bad usage (invalid arguments) |
| `3` | prerequisite not met (virtualization off, image missing) |
| `4` | guest failed to boot |
| `5` | operation refused because the mode is incompatible (for example snapshot in host graphics mode) |

Code `5` exists so scripts can tell "cannot" apart from "failed".

## 6. Sources

- Waydroid, `tools/helpers/arguments.py`, subcommand structure `init`, `status`, `session`,
  `container`, `app`, `prop`:
  <https://github.com/waydroid/waydroid/blob/main/tools/helpers/arguments.py>
- Android Emulator, explicit loopback port pattern (`-grpc localhost:8556`):
  <https://developer.android.com/studio/run/emulator-commandline>
