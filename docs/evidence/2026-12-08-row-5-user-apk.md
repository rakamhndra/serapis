# Row 5: a user APK installs and runs

Date: 2026-12-08
Host: Windows 10 22H2 (build 19045), WHPX, crosvm `80376d9`; guest agent `0.1.0`.

## Build (GitHub Codespace)

A Codespace on `main` (`standardLinux32gb`, 4-core, Ubuntu 24.04) with JDK 17, Gradle 8.14.3,
Android SDK platform 35 and build-tools 35.0.0 built a tiny, dependency-free app:

- `dev.serapis.userapp`, one `Activity` that sets a `TextView` (no AndroidX, so the APK is small).
- `gradle --no-daemon assembleDebug` -> `BUILD SUCCESSFUL in 34s`,
  `app-debug.apk` (6,669 B).
- The APK was downloaded with `sftp`; the Codespace was deleted afterwards.

## Install and run (from the portable zip)

| Command | Result |
|---|---|
| `serapis app install userapp-debug.apk --json` | `{"success":true,"output":"Success","package_name":"dev.serapis.userapp"}` (exit 0) |
| `serapis app list --json` | the list now contains `dev.serapis.userapp` |
| `serapis app launch dev.serapis.userapp --json` | `{"package":"dev.serapis.userapp","status":"launched"}` (exit 0) |
| `serapis app shot dev.serapis.userapp --output userapp-shot.png --json` | `{"bytes":650049}`, a valid 720x1080 PNG |
| `serapis session stop` | `stopping`, then `state: stopped`; no `crosvm` remains |

This is the first *user* APK through the install path (Track D could only try the agent's own APK,
which `pm` rejects as a persistent app). **Row 5 passes.**

## History

| Date | Change |
|---|---|
| 2026-12-08 | A no-dependency user APK was built on a Codespace, installed, listed, launched and captured from the portable zip. |
