# Scrcpy window identity and real phone app labels/icons

- Date: 2026-12-29
- Scope: Spike S2 for the v0.6.0-alpha native UI plan
- Question: How do ADB-scrcpy windows show only the real app name and icon, and where do real Android app labels and icons come from for phone apps?

## Summary

Scrcpy v5.1 and v5.2 have no `--window-icon` option, so the window icon comes from the `scrcpy.png` file in the directory named by the `SCRCPY_ICON_DIR` environment variable.
The window title is already controlled by `--window-title`, and the virtual display name is already controlled by `--vd-name`, so no new argv flags are needed.
Recommended identity path: spawn each scrcpy child with `SCRCPY_ICON_DIR` pointing at a per-package cache directory containing the app's `scrcpy.png`, and pass the real app label in the existing `--window-title` and sanitized `--vd-name` values.
Real phone labels are available from the already-required `scrcpy --list-apps` command, which calls Android `PackageManager.getApplicationLabel` on the device.
Real phone icons require pulling the package's base APK with `adb shell pm path` plus `adb pull` and parsing `AndroidManifest.xml` plus `resources.arsc` on the host; a stdlib prototype proved label and icon extraction on a generated APK, an existing local fixture, and the official F-Droid client APK.
Recommended implementation choice for the parser is a new approved crate such as `apk-info` (Apache-2.0, active) plus a small icon selector, or a deferred phone-icon feature if the user refuses a new crate; in-repo ZIP/DEFLATE/AXML/ARSC parsing is not worth the size.
The local AOSP VM path should stay on the guest agent: `AppIcon.kt` already renders real 96x96 BGRA icons through `PackageManager`, and the guest only needs to expose `getApplicationLabel` for labels.
Start Menu and Desktop `.lnk` shortcuts should point `IconLocation` at a Serapis-owned cached `.ico` under the app data directory, recorded or deterministically derived per package, and cleaned with the shortcut manifest.

## Verified facts: scrcpy v5.1 and v5.2

- Latest official release on 2026-12-29 is scrcpy v5.2; tag v5.1 also exists ([releases](https://github.com/Genymobile/scrcpy/releases), [v5.2 tag](https://github.com/Genymobile/scrcpy/releases/tag/v5.2)).
- Official Windows release `scrcpy-win64-v5.2.zip` was extracted to `<temp-dir>/spike-scrcpy` and `scrcpy.exe --help` and `--version` were captured there without a device attached.
- The v5.2 help option list contains `--window-title=text`, `--vd-name=name`, `--new-display`, `--flex-display`, `--no-window-aspect-ratio-lock`, `--start-app=name`, `--no-vd-system-decorations`, `--display-ime-policy=value`, `--keep-active`, `--no-audio`, `--no-clipboard-autosync`, `--list-apps`, `--no-terminal-title`, `--window-borderless`, and `--background-color`; it contains no `--window-icon` option.
- The v5.1 and v5.2 CLI sources both define `SCRCPY_ICON_DIR` in the environment variable table and neither defines a `window-icon` option ([v5.1 cli.c](https://github.com/Genymobile/scrcpy/blob/v5.1/app/src/cli.c#L1260-L1268), [v5.2 cli.c](https://github.com/Genymobile/scrcpy/blob/v5.2/app/src/cli.c#L1261-L1279)).
- `SCRCPY_ICON_DIR` is documented in `--help` under "Environment variables: Path to the icon directory" and in [cli.c](https://github.com/Genymobile/scrcpy/blob/v5.2/app/src/cli.c#L1261-L1279).
- `icon.c` resolves an icon path by checking `SCRCPY_ICON_DIR` first and joining it with `/` and the filename (`sc_file_build_path`), before falling back to the executable directory in portable builds or the installed hicolor directory ([icon.c](https://github.com/Genymobile/scrcpy/blob/v5.2/app/src/icon.c#L23-L57), [file.c](https://github.com/Genymobile/scrcpy/blob/v5.2/app/src/util/file.c#L8-L24)).
- `icon.c` is byte-identical between tags v5.1 and v5.2 (same SHA-256), so the mechanism works across the supported scrcpy range.
- `screen.c` creates the window with `--window-title` (defaulting to the device name), then loads `SC_ICON_FILENAME_SCRCPY` (`"scrcpy.png"`) with `sc_icon_load` and applies it with `SDL_SetWindowIcon` ([screen.c](https://github.com/Genymobile/scrcpy/blob/v5.2/app/src/screen.c#L588-L709), [icon.h](https://github.com/Genymobile/scrcpy/blob/v5.2/app/src/icon.h#L8-L15)).
- If `scrcpy.png` cannot be loaded, scrcpy logs `Could not load icon` without setting a window icon; the Windows fallback to the scrcpy executable icon is not verified here.
- Without `--window-title`, scrcpy uses the device name for the title and also writes a terminal title prefixed `scrcpy - ` unless `--no-terminal-title` is set ([scrcpy.c](https://github.com/Genymobile/scrcpy/blob/v5.2/app/src/scrcpy.c#L281-L290), [scrcpy.c](https://github.com/Genymobile/scrcpy/blob/v5.2/app/src/scrcpy.c#L548-L557)); Serapis already suppresses this console with `CREATE_NO_WINDOW` and null stdio.
- The virtual display is named `scrcpy` by default and `--vd-name` changes that name ([virtual-display.md](https://github.com/Genymobile/scrcpy/blob/v5.2/doc/virtual-display.md#L132-L141), [NewDisplayCapture.java](https://github.com/Genymobile/scrcpy/blob/v5.2/server/src/main/java/com/genymobile/scrcpy/video/NewDisplayCapture.java#L255-L260)).
- `--no-vd-system-decorations` disables the virtual display system decorations and any default launcher UI in the virtual display ([virtual-display.md](https://github.com/Genymobile/scrcpy/blob/v5.2/doc/virtual-display.md#L78-L91)); Serapis already passes it.
- Reading the v5.2 client and server sources, the visible branding sources are the window title fallback, the `scrcpy.png` window icon, the default `scrcpy` virtual display name, and the hidden terminal title; no scrcpy notification or foreground-service class was found in the v5.2 server source tree.
- The brief splash seen when Android starts the target app is the Android 12+ system splash screen showing the app's own icon and theme, not scrcpy branding ([Android splash screens](https://developer.android.com/develop/ui/views/launch/splash-screen)).
- A pixel-level visual check of a live Android 17 phone window was not possible because no device is attached on this host (`adb devices -l` is empty).

## Verified facts: current Serapis code (read-only)

- `crates/serapis-shell/src/scrcpy_runner.rs` `build_scrcpy_args` already emits `--window-title=<sanitized-label>` and `--vd-name=<sanitized-label>` and spawns scrcpy with null stdio and `CREATE_NO_WINDOW` ([scrcpy_runner.rs](../../crates/serapis-shell/src/scrcpy_runner.rs)).
- `adb_client.rs` `parse_pm_packages` derives labels from the package tail through `display_label` and lists packages with `adb -s <serial> shell pm list packages -3` ([adb_client.rs](../../crates/serapis-shell/src/adb_client.rs#L148-L216)).
- No phone icon fetch exists; `serapis-vmm-control/src/win32_window.rs` already owns window icon FFI (`set_window_icon`, `windows_for_process`, `set_app_user_model_id`) but its comments assume same-process windows ([win32_window.rs](../../crates/serapis-vmm-control/src/win32_window.rs#L1511-L1690)).
- `shortcuts_win.rs` writes `.lnk` files with `WScript.Shell` and always sets `$shortcut.IconLocation = ($env:SERAPIS_SHORTCUT_TARGET + ',0')` ([shortcuts_win.rs](../../crates/serapis-shell/src/shortcuts_win.rs#L572-L582)).
- `shortcuts.rs` manifest schema version 1 stores `owner`, `location`, `package`, `label`, `filename`, and `aumid` per entry and validates them ([shortcuts.rs](../../crates/serapis-shell/src/shortcuts.rs#L99-L108)).
- `guest/agent` `AppIcon.kt` renders `PackageManager.getApplicationIcon(packageName)` into 96x96 BGRA through a generic `Drawable` path ([AppIcon.kt](../../guest/agent/src/main/java/dev/serapis/agent/AppIcon.kt#L33-L77)).
- `guest/agent` `listPackages` currently returns package names only, so local-VM labels are still shown through the package-tail heuristic ([Commands.kt](../../guest/agent/src/main/java/dev/serapis/agent/Commands.kt#L198-L205)).

## Mechanism comparison for retitle/re-icon after spawn

| Option | How it works | Tradeoffs | Verdict |
|---|---|---|---|
| Native scrcpy mechanisms | Set `SCRCPY_ICON_DIR` on `Command::env`, keep `--window-title` and `--vd-name`, cache `scrcpy.png` per package | Works in v5.1/v5.2, race-free, per-child, no new FFI/unsafe; requires producing a PNG icon and a fallback icon when extraction fails | Recommended |
| Win32 post-spawn on scrcpy window | Poll `windows_for_process(child_pid)`, then `WM_SETICON` with `set_window_icon` and optionally `SetWindowTextW` | Window is created hidden and shown on first frame; cross-process `WM_SETICON` with a caller-owned `HICON`, its lifetime, and the existing same-process contract are unverified; adds race and more FFI | Fallback only if scrcpy drops `SCRCPY_ICON_DIR` |
| External wrapper that edits scrcpy resources | Patch or wrap the scrcpy binary or rename the icon file in its install directory | Mutates user-supplied tools, breaks on upgrade, violates BYO tool boundary | Ruled out |

- Microsoft documents `WM_SETICON` as associating a large or small icon with a window ([WM_SETICON](https://learn.microsoft.com/en-us/windows/win32/winmsg/wm-seticon)) and `SetWindowTextW` as changing a title bar, with a warning that controls in another application need `WM_SETTEXT` ([SetWindowTextW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowtextw)).
- Those Win32 calls are not needed for title because `--window-title` is native and verified, and are not needed for icon because `SCRCPY_ICON_DIR` is native and verified.

## Exact scrcpy spawn changes and identity contract

- Keep the existing argv from `build_scrcpy_args` unchanged; do not emit `--window-icon` because it does not exist in scrcpy v5.1 or v5.2.
- For each launch with a cached app icon, add `SCRCPY_ICON_DIR=<data-dir>/phone-icons/<package>` to the child environment; put the app icon at `<data-dir>/phone-icons/<package>/scrcpy.png`.
- Optionally copy the app icon to `disconnected.png` in the same directory so disconnect state does not fall back to scrcpy assets.
- Validate `<package>` with the existing package validator before constructing the directory; create the directory with owner-only normal permissions and never derive it from an unvalidated label.
- When no real icon is available, write a neutral fallback `scrcpy.png` into the directory (or a shared fallback directory) so scrcpy never silently keeps its brand icon.
- Pass the real app label into the existing `--window-title` and `--vd-name` sanitizers; keep the current length caps and fallback to `Serapis` when empty.
- Keep `Serapis.App.<package>` as the AppUserModelID for taskbar grouping, and set the same app image as the window icon and the shortcut icon.
- Source of labels: `adb -s <serial> shell pm list packages -3` still provides the package list; match packages against `scrcpy --list-apps` output to get real labels, and keep `display_label` only as fallback for non-launchable or missing entries.
- `scrcpy --list-apps` exists in v5.1 ([cli.c](https://github.com/Genymobile/scrcpy/blob/v5.1/app/src/cli.c#L498-L505)) and v5.2 ([device.md](https://github.com/Genymobile/scrcpy/blob/v5.2/doc/device.md#L153-L159)).
- `scrcpy --list-apps` prints `List of apps:` followed by lines with a leading `*` for system or `-` for non-system apps, a name padded to 30 columns, and the package name; names 30 characters or longer put the package on a continuation line indented with 30 spaces ([LogUtils.java](https://github.com/Genymobile/scrcpy/blob/v5.2/server/src/main/java/com/genymobile/scrcpy/util/LogUtils.java#L285-L335)).
- The scrcpy server obtains each name from `pm.getApplicationLabel(appInfo).toString()` on the device ([Device.java](https://github.com/Genymobile/scrcpy/blob/v5.2/server/src/main/java/com/genymobile/scrcpy/device/Device.java#L266-L270)); Android documents `getApplicationLabel` as the label to use for an application ([PackageManager](https://developer.android.com/reference/android/content/pm/PackageManager#getApplicationLabel(android.content.pm.ApplicationInfo))).
- `scrcpy --list-apps` lists only enabled apps with a launch intent (via `getLaunchableApps`), so packages without a launchable activity keep the heuristic label ([Device.java](https://github.com/Genymobile/scrcpy/blob/v5.2/server/src/main/java/com/genymobile/scrcpy/device/Device.java#L235-L270)).

## Real phone icons: ADB and APK parsing

- Android `pm list packages` exposes package names only; `pm path <package>` prints `package:<sourceDir>` plus one `package:<split>` line per split, per AOSP `PackageManagerShellCommand.displayPackageFilePath` ([PackageManagerShellCommand.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/core/java/com/android/server/pm/PackageManagerShellCommand.java)).
- The AOSP `PackageManagerShellCommand` source has no command that resolves an app label or icon; `pm dump-package` delegates to binder dump output, which is not a stable label/icon API.
- Android documents `PackageManager.getApplicationIcon` as returning the icon associated with an application ([PackageManager](https://developer.android.com/reference/android/content/pm/PackageManager#getApplicationIcon(android.content.pm.ApplicationInfo))); scrcpy's own server calls `getApplicationLabel` on-device, and its `--list-apps` path does not carry icons to the host.
- Host path: run `adb -s <serial> shell pm path <package>`, stream or pull the listed APK with `adb -s <serial> pull <remote> <temp-file>`, parse `AndroidManifest.xml` and `resources.arsc`, resolve `application android:label` and `android:icon`, and extract a raster icon variant from the APK.
- The base APK is listed first by `pm path` and contains the manifest and resources table; split APK configs may carry density resources, so the parser must tolerate missing raster entries or pull all listed split paths.
- The manifest label can be a literal string or a resource reference that chains through aliases; resource references are 32-bit `0xPPTTEEEE` ids into `resources.arsc`.
- For adaptive icons the manifest entry can resolve to an XML adaptive icon in a v26 configuration plus raster PNG/WebP fallbacks in the same resource entry across density configurations; choose the highest-density raster fallback.
- `aapt2 dump badging <apk>` prints manifest-derived label and icon path, but on the F-Droid real APK it printed the adaptive XML path rather than a usable raster, and aapt2 is an Android SDK build-tool not bundled by Serapis ([aapt2 dump](https://developer.android.com/tools/aapt2#dump)).
- Converting extracted WebP/PNG and adaptive/vector-only icons into PNG and ICO needs decoding and scaling; the prototype only wrapped an extracted PNG in an ICO container, and WebP/vector-only handling remains open.

## Prototype result (throwaway, under `<temp-dir>/spike-scrcpy`)

- `proto_extract.py` is a clearly marked Python stdlib prototype that builds a tiny APK with local `<android-sdk>/build-tools/35.0.0/aapt2.exe` against `<android-sdk>/platforms/android-35/android.jar`, then parses AXML and ARSC and wraps the chosen PNG in a PNG-compressed ICO container.
- Generated fixture result: extracted label `Serapis Prototype App` and icon `res/mipmap-hdpi-v4/ic_launcher.png` (72x72 PNG, 100 bytes), matching `aapt2 dump badging` label and producing a 122-byte `prototype-icon.ico` with valid ICO header `00 00 01 00`.
- Existing local fixture `test3-fixture-two.apk` result: extracted label `Serapis Input Fixture`, matching `aapt2 dump badging`; the fixture has no icon attribute, so icon extraction returned none as expected.
- Official F-Droid client APK `org.fdroid.fdroid_2000051.apk` (2.0.1, downloaded from `https://f-droid.org/repo/`) result: resolved label `F-Droid` through an alias chain and selected the 640-dpi PNG `res/o-.png` from the adaptive icon entry that `aapt2` reported as `res/BW.xml`, proving raster fallback selection on a real open-source APK (12.5 MB download, temp only).
- Prototype limits: it does not handle split-APK resource merging, locale/config selection beyond first value, WebP decode, vector drawable rendering, ZIP64/malformed input hardening, or Windows shortcut creation with the generated ICO.

## Parser options and crate evaluation

| Option | Size/weight | License and maintenance | Assessment |
|---|---|---|---|
| `scrcpy --list-apps` for labels | Zero new code size; already-required user-supplied tool | Not linked or redistributed per ADR-0035 | Best label source on phone; no icons |
| New crate `apk-info` + small icon selector | 111,591 bytes crate; 7 direct deps (apk-info-axml, apk-info-xml, apk-info-zip, log, serde, serde_json, thiserror) | Apache-2.0; last update 2026-11-05; 7,192 downloads | Recommended if user approves new crate; robust AXML/ARSC/zip reader; icon extraction still own code; direct deps mostly already allowed |
| New crate `apk-info-axml` + `apk-info-zip` | 86,421 bytes AXML/ARSC crate; pulls apk-info-xml, bitflags, log, thiserror, winnow | Apache-2.0; last update 2026-11-05 | Narrower alternative to `apk-info`; no all-in-one APK helper |
| New crate `rusty-axml` | 134,607 bytes; deps byteorder, quick-xml, thiserror, zip | Apache-2.0; last update 2025-07-29 | AXML only; labels/icons still need ARSC and icon code |
| New crate `resand` | 54,622 bytes; optional derive | Apache-2.0; last update 2026-05-09 | AXML/ARSC read+write; needs zip/deflate too |
| Older crates `abxml` / `arsc` | 3.5 MB / 10,344 bytes | MIT/Apache-2.0 (2019) / MIT (2022) | Stale, no recent maintenance; not recommended |
| In-repo minimal parser | Large code surface; no zip/deflate/PNG in `std` | Repo-owned | Ruled out for production; prototype was ~180 lines Python but relies on `zipfile`/`zlib` stdlib |
| External `aapt2` invocation | Depends on user-installed Android SDK build-tools | Apache-2.0 tool, not bundled by Serapis | Optional fallback for label if present; not a reliable dependency; icon still needs raster handling |

- One F-Droid client APK (`org.fdroid.fdroid_2000051.apk`, 2.0.1) was downloaded from the official F-Droid repository for the real-world prototype check only; the crate sizes, licenses, and update dates below were read from the crates.io API on 2026-12-29 ([apk-info](https://crates.io/crates/apk-info), [apk-info-axml](https://crates.io/crates/apk-info-axml), [rusty-axml](https://crates.io/crates/rusty-axml), [resand](https://crates.io/crates/resand), [abxml](https://crates.io/crates/abxml), [arsc](https://crates.io/crates/arsc)).
- AGENTS.md requires explicit user approval before a new Rust crate and a row in [docs/reference/dependencies.md](../reference/dependencies.md) before `Cargo.toml` uses it; the report does not add any crate.
- Existing Serapis licenses are Apache-2.0, and `apk-info`'s Apache-2.0 license is compatible; transitive dependencies still need review before approval.
- For split APKs, pulling all `pm path` entries and preferring the base APK's resources table before falling back to density splits is the safe plan; complexity here is why a maintained parser is preferable.

## Local AOSP VM path

- The guest agent is already a system app running in Android and can call `PackageManager.getApplicationLabel` and `getApplicationIcon` directly, avoiding ADB pull and APK parsing entirely.
- `AppIcon.kt` already caches and renders 96x96 BGRA icons for `getAppIcon`; add a label RPC (for example `getAppLabel`) or extend `listPackages` to return labels, then use it in the launcher and Start Menu sync.
- Adding a guest RPC method requires the normal per-method CLI counterpart and documentation rows in [control-api.md](../reference/control-api.md) and [cli.md](../reference/cli.md).

## Start Menu and `.lnk` icon storage

- Store cached per-app icons under the Serapis data directory, not in the repo, for example `<data-dir>/phone-icons/<package>/scrcpy.png` and `<data-dir>/phone-icons/<package>/icon.ico`.
- Add an `icon` field to shortcut manifest entries (schema version bump) or derive the `.ico` path deterministically from the validated package, and record ownership so cleanup removes only icons no remaining entry references.
- Update the `.lnk` writer to pass an `SERAPIS_SHORTCUT_ICON` environment variable and set `$shortcut.IconLocation = ($env:SERAPIS_SHORTCUT_ICON + ',0')`, falling back to the current target executable `,0` when no cached icon exists.
- Microsoft documents `IShellLinkW::SetIconLocation` as setting the icon path and index on a shell link ([SetIconLocation](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ishelllinkw-seticonlocation)); Windows PowerShell `WScript.Shell` `IconLocation` is the current writer's equivalent.
- The window image and the Start Menu shortcut should use the same app icon, so the launcher's app list, taskbar window, and pinned `.lnk` all carry the same identity.
- Cache invalidation: key by package and refresh the cached PNG/ICO when the package list or APK version changes, and delete the package directory when the last manifest entry for that package is removed.
- PNG-in-ICO rendering by the Windows shell for non-256 sizes is not verified on this host; prefer a 256x256 icon or convert through a verified decoder before setting `IconLocation`.

## Required ADR amendments

- [ADR-0035](../adr/0035-byo-phone-tool-boundary-and-pairing.md): document the verified v5.1+ environment variable `SCRCPY_ICON_DIR` and per-app `scrcpy.png`, state that `--window-icon` does not exist, and record the window title/vd-name branding contract.
- [ADR-0037](../adr/0037-scrcpy-multi-window-orchestrator.md): add child environment setup for `SCRCPY_ICON_DIR`, define label source precedence (real label, then heuristic fallback), and update the orchestrator test contract to assert the env var and icon directory validation.
- [ADR-0036](../adr/0036-shortcut-ownership-and-cleanup.md): if shortcut entries gain an `icon` field, bump the manifest schema, define icon ownership cleanup, and amend the `.lnk` writer contract for `IconLocation`.
- Any new parser crate needs its own dependency approval and a row in [docs/reference/dependencies.md](../reference/dependencies.md) before `Cargo.toml` changes.

## Verified versus uncertain

- Verified: scrcpy v5.1/v5.2 CLI help and source for `SCRCPY_ICON_DIR`, `scrcpy.png`, `--window-title`, `--vd-name`, `--list-apps`, and absence of `--window-icon`.
- Verified: scrcpy `--list-apps` label source is Android `PackageManager.getApplicationLabel`, and output format in `LogUtils.java`.
- Verified: AOSP `pm path` output format includes base and split paths, and `pm` has no app-label command in `PackageManagerShellCommand`.
- Verified: stdlib Python prototype extracts labels/icons from generated, fixture, and real F-Droid APK files; local AOSP VM icons come from PackageManager in the guest agent.
- Uncertain: live Windows window icon appearance when `SCRCPY_ICON_DIR` is set, cross-process `WM_SETICON` reliability, PNG-in-ICO rendering for all sizes, WebP decode path, split-APK icon resolution, and adaptive/vector-only icons without raster fallbacks.
- Uncertain: whether any OEM Android build adds extra `scrcpy` branding in recents or notifications beyond the v5.2 source behavior; live device verification is required before release.
