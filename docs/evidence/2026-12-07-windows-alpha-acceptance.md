# Windows alpha acceptance

Date: 2026-12-07, filled 2026-12-08
Status: all 13 rows are closed. Rows 1-12 have evidence from the development host (row 8 is an
accepted limitation), and row 13 was published on 2026-12-09 after the artifact was rebuilt from
the release commit and re-exercised ([rebuild](2026-12-09-alpha-rebuild.md)). Row 2 has not been
re-run on a clean Windows host with no build toolchain, so that part of its pass criterion is still
open; the table says so.
This file holds the alpha acceptance results
([ADR-0013](../adr/0013-windows-first-v0.1.0-alpha.md),
[Windows plan](../plans/2026-12-07-windows-v0.1.0-alpha.md) section 7). Fill one row per run; do
not write "pass" without evidence for that row.

## Identity

| Item | Value |
|---|---|
| date | 2026-12-08 |
| OS / version | Windows 10 Pro 22H2, build 19045 |
| CPU / RAM / GPU | Intel Core i5-8350U (4c/8t) / 7.8 GB / Intel UHD Graphics 620 |
| driver version | 31.0.101.2141 |
| crosvm commit | `80376d9` |
| image build ID | `16968706` (`CP2A.260605.016`) |

## The acceptance table

| # | Requirement | Result | Evidence |
|---|---|---|---|
| 1 | Prerequisites pass the preflight | pass | [Track E](2026-12-08-track-e-packaging.md): the packaged `preflight-windows.ps1` reports 13 `PASS` lines and `preflight OK` (OS, WHPX, CPU, disk, toolchain, Python 3, Android SDK) |
| 2 | Install from the portable zip plus launcher | pass on the development host; clean-machine test not run | [Track E](2026-12-08-track-e-packaging.md): a fresh extract (checksums verified), `init`, `launcher.ps1`, `status` = `ready`, `app list`/`app shot`, clean `stop`; the zip now ships crosvm's runtime DLLs. This does **not** prove "one zip, no manual steps" on a clean Windows host: a machine with none of the build toolchain, and without Python 3, has not been tested ([Track E "Not yet run"](2026-12-08-track-e-packaging.md), [CHANGELOG known issues](../../CHANGELOG.md)) |
| 3 | `serapis init` downloads and verifies the image | pass | [Track B](2026-12-08-track-b-init.md): `init --channel` downloads, verifies the size and SHA-256, extracts, and is idempotent; a wrong hash exits 3 and leaves nothing |
| 4 | `serapis session start` shows the home screen | **not established** | Track A reaches `ready` and `app shot` captures guest pixels, but that is not evidence of a visible host window. The 2026-12-14 Windows ADR-0007 spike enumerated the HWNDs and captured the desktop: the pinned crosvm creates a 1x1 hidden window pool and never presents the guest ([spike](2026-12-14-windows-adr-0007-spike.md)) |
| 5 | `serapis app install <apk>` | pass | [user APK](2026-12-08-row-5-user-apk.md): a no-dependency APK built on a Codespace installs (`{"success":true}`), lists, launches, and captures |
| 6 | `serapis app launch <pkg>` | pass | [Track D](2026-12-08-track-d-app-surface.md): `app launch com.android.settings` -> `launched` |
| 7 | `serapis app shot <pkg> -o shot.png` | pass | [Track D](2026-12-08-track-d-app-surface.md): a valid 720x1080 PNG |
| 8 | Audio plays a 10-second clip, or a limitation | accepted limitation | [audio evidence](2026-12-09-windows-audio.md): G4 fails, the guest registers no sound card (`No soundcards found`), so nothing reaches the host; G5 is not run ([ADR-0015](../adr/0015-windows-audio.md)) |
| 9 | `serapis session stop` leaves no `crosvm` | pass | [Track A](2026-12-08-track-a-guest-agent.md): the graceful stop leaves no crosvm; [stop race fix](2026-12-08-session-stop-race.md): the record is now cleared only after the supervisor exits |
| 10 | Recovery after a forced power-off | pass | [recovery run](2026-12-08-recovery-poweroff.md): after killing every crosvm process the supervisor restarted the guest and `status` returned to `ready` in ~23 s; `app shot` worked afterwards |
| 11 | One-hour stability run | pass | [stability run](2026-12-08-stability-run.md): `ready` for an hour with no restart (constant `updated_ms` and crosvm PIDs); a second, two-hour run on the repaired agent disk is in [the 2-hour stability evidence](2026-12-10-windows-2h-stability.md) |
| 12 | Docs: quickstart, troubleshooting, limitations, uninstall | pass | [Track E](2026-12-08-track-e-packaging.md): `docs/alpha/` (quickstart, troubleshooting, limitations, uninstall), shipped in the zip |
| 13 | Release `v0.1.0-alpha` with checksums | pass | [rebuild](2026-12-09-alpha-rebuild.md): `serapis-0.1.0-alpha-win-x64.zip` (5,933,206 B, SHA-256 `9480e8bc…2932c6`) is on the [v0.1.0-alpha release](https://github.com/rakamhndra/Serapis/releases/tag/v0.1.0-alpha) with `SHA256SUMS`; a rebuild from the tagged commit reproduces the code bytes, differing only in the PE timestamp and build-id |

## Measurements

| Metric | Value |
|---|---|
| time until a visible guest window opens | not established: the earlier 1.6 s is `session start` to the first `crosvm` process, not a window; the 2026-12-14 spike found no visible guest HWND ([spike](2026-12-14-windows-adr-0007-spike.md)) |
| fps during `launchApp` | not measured: the 2D software backend exposes no frame counter |
| p95 input to frame latency | not measured: the alpha has no host input path; crosvm's window captures the keyboard and mouse directly |
| `app launch` CLI latency | p50 416.4 ms, p95 842.6 ms, max 842.6 ms (`n=3`; the first sample includes the cold launch) |
| `app shot` CLI latency | p50 1089.6 ms, p95 1333.9 ms, max 1333.9 ms (`n=3`; 651,329-byte PNG) |

## History

| Date | Change |
|---|---|
| 2026-12-07 | Created as the empty skeleton (Windows plan P0.7). |
| 2026-12-08 | Rows 1 and 2: preflight passes and the portable zip installs and runs end to end; row 3: `init --channel` downloads and verifies; row 5: a user APK installs and runs; row 8: audio recorded as an accepted limitation; row 9: a stop state-write race fixed; row 10: a forced power-off recovers to `ready`. |
| 2026-12-09 | Row 13: the artifact was rebuilt from the release commit (the first zip predated the stop fix), re-exercised end to end, and published as `v0.1.0-alpha`. |
| 2026-12-10 | Row 2 now says the clean-machine test was not run; row 11 links a two-hour run; the Measurements table is filled from that run. |
| 2026-12-14 | Row 4 changed from pass to not established, and the window timing was corrected: the prior 1.6 s measured process creation, not a visible guest window ([ADR-0007 spike](2026-12-14-windows-adr-0007-spike.md)). |
