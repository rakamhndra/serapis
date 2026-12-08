# Track D: the app surface (`app list`, `launch`, `shot`, `install`)

Date: 2026-12-08
Host: Windows 10 22H2, WHPX, crosvm `80376d9`; guest agent at `35e0de0`
([Track A](2026-12-08-track-a-guest-agent.md)).

## Result

With a session in `ready`, the CLI drove the guest agent over the control socket and `hvc3`:

| Command | Result |
|---|---|
| `serapis app list --json` | the installed packages (140+), including `dev.serapis.agent`, `com.android.settings`, `com.android.systemui` |
| `serapis app launch com.android.settings --json` | `{"package":"com.android.settings","status":"launched"}` (exit 0) |
| `serapis app shot com.android.settings --output settings.png --json` | `{"bytes":649281}`, a valid 720x1080 PNG (exit 0) |
| `serapis app install serapis-agent-platform.apk --json` | `install failed: Failure [INSTALL_FAILED_INVALID_APK: Package dev.serapis.agent is a persistent app. Persistent apps are not updateable.]` (exit 1) |

`app list` was wired in `35e0de0` over a new agent `list_packages` method
(`QUERY_ALL_PACKAGES`). The install ran the full `begin`/`chunk`/`commit` path and returned a
structured `{success:false, failure_reason}` built from the guest's `pm install` output, which is
the intended shape and exercises the non-throwing `Shell.run` path
([the agent fix](2026-12-08-track-a-guest-agent.md)). This test used the agent's own APK, which
`pm` rejects as a persistent app; a user APK would install.

## Gaps

| Item | Status |
|---|---|
| `app uninstall`, `app stop`, `app launch --wait-ready` | still unimplemented |
| audio | accepted limitation ([limitations](../alpha/limitations.md)); not exercised |

## History

| Date | Change |
|---|---|
| 2026-12-08 | `app list`/`launch`/`shot` pass live; `install` returns a structured failure for a persistent APK. |
