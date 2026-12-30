# 0035 - BYO Phone tool boundary, version detection, and wireless pairing validators

- **Date:** 2026-12-23
- **Status:** Accepted; tool download boundary amended for v0.5 by [0032](0032-dual-backend-local-vm-and-adb-phone.md); app branding environment and icon contract amended by [0043](0043-app-label-icon-identity.md)
- **Decides:** the external `adb` and `scrcpy` trust boundary, minimum versions, verified scrcpy v5.1 virtual-display flags, pairing input validators, and read-only status reporting for My Phone mode
- **Related:** [0032](0032-dual-backend-local-vm-and-adb-phone.md), [0034](0034-unified-setup-nsis-channel-v2.md), [0023](0023-launcher-gui-egui-shell.md), [0043](0043-app-label-icon-identity.md), and `DESIGN.md`

## Context

My Phone mode lets a user bring their own Android phone instead of running the local custom AOSP VM.
Serapis must not bundle, download, or install Android platform-tools or scrcpy because those tools carry the Android SDK License Agreement and separate upstream distribution terms.
Users supply their own `adb >= 37.0.4` and `scrcpy >= 5.1`, and the alpha can only report honest tool status and validate pairing input before v0.5 adds command execution.
The pinned scrcpy v5.1 virtual-display flags also need a written contract so v0.5 does not pass flags that do not exist or regress known phone-specific failures.

## Decision

1. Serapis never bundles, downloads, installs, or redistributes `adb` or `scrcpy`.
   The user supplies `adb >= 37.0.4` (`MIN_ADB_VERSION`) and `scrcpy >= 5.1` (`MIN_SCRCPY_VERSION`) on `PATH` or through an explicit path passed to the probe helper.
   Probes run only `Command::new(exe).arg("--version")` with argv and zero shell interpolation, make no network calls, and map missing, failed, or old tools without panicking.
2. The verified scrcpy v5.1 virtual-display contract for v0.5 is:
   - Do not pass `--window-size-unit=physical`; that flag does not exist in v5.1 and physical pixels are the default per issue `#7122`.
   - Valid v5.1 flags are `--new-display`, `--flex-display`, `--no-window-aspect-ratio-lock`, `--start-app=<pkg>`, `--no-vd-system-decorations`, `--display-ime-policy=local`, `--vd-name=<name>`, and `--keep-active`.
   - `--no-vd-system-decorations` also mitigates issue `#7208`, where Xiaomi HyperOS Android 17 throws a `SecurityException` for virtual-display system decorations.
   - Issue `#7084` is a Windows Defender attack surface reduction caveat: managed hosts may flag `adb` or `scrcpy` child-process behavior, so Serapis documents it and does not disable Defender or change security policy.
   - scrcpy v5.1 and v5.2 have no `--window-icon` option and Serapis never emits one.
   - The verified window branding contract sets `SCRCPY_ICON_DIR` to a per-package directory containing `scrcpy.png`, passes the sanitized real app label in `--window-title` and `--vd-name`, and suppresses scrcpy's own title, display name, and icon; see [0043](0043-app-label-icon-identity.md).
3. The pairing contract for v0.5 is USB detection with `adb devices -l`, manual wireless pairing with `adb pair host:port code` followed by `adb connect host:port`, and deferred mDNS or QR discovery using `_adb-tls-pairing._tcp` and `_adb-tls-connect._tcp`.
   This PR implements only pure validators: `parse_host_port` accepts IPv4, bracketed IPv6, and hostnames with ports in `1..=65535`, and `validate_pairing_code` requires exactly six ASCII digits.
   Execution of `adb pair`, `adb connect`, mDNS discovery, or QR scanning stays deferred to v0.5, and My Phone mode shows no enabled Connect control.
4. My Phone mode reports cached read-only tool status off the render loop.
   Status labels are `ADB ready`, `ADB missing`, `ADB outdated`, `scrcpy ready`, `scrcpy missing`, `scrcpy outdated`, and `Tool check failed`; every label is 1 to 4 words and registered in `UI_LABELS`.
   A manual `Refresh tools` action runs the probe on a worker thread and updates the cached state without blocking the UI.
5. No Rust crates, binaries, or unsafe code are added.

## Alternatives

- **Bundle `adb` and `scrcpy` inside the installer.**
  Rejected because Android SDK License Agreement redistribution and upstream release terms are outside this project's Apache-2.0 distribution.
- **Run tool probing on the UI thread.**
  Rejected because process startup can stall the window; worker probes keep rendering responsive.
- **Add a fake Connect button now.**
  Rejected under the zero placebo controls rule; v0.5 adds the real pairing flow with a real action.
- **Depend on a new networking or mDNS crate for discovery.**
  Rejected for this PR because discovery is deferred and the current boundary needs only `std` parsing and probes.

## Consequences

- My Phone mode shows honest `adb` and `scrcpy` readiness without bundling tools or shipping dead Connect controls.
- Version parser and pairing validator tests run on Windows and Linux without a phone or installed toolchain.
- v0.5 can build on the verified flag list, version thresholds, and validators without changing the trust boundary.
- Managed-host Defender ASR behavior remains a documented environment caveat rather than an app workaround.
