# Windows alpha acceptance

Date: 2026-12-07
Status: not run. This file holds the alpha acceptance results
([ADR-0013](../adr/0013-windows-first-v0.1.0-alpha.md),
[Windows plan](../plans/2026-12-07-windows-v0.1.0-alpha.md) section 7). Fill one row per run; do
not write "pass" without evidence for that row.

## Identity

| Item | Value |
|---|---|
| date | |
| OS / version | |
| CPU / RAM / GPU | |
| driver version | |
| crosvm commit | `80376d9` |
| image build ID | `16968706` (`CP2A.260605.016`) |

## The acceptance table

| # | Requirement | Result | Evidence |
|---|---|---|---|
| 1 | Prerequisites pass the preflight | | |
| 2 | Install from the portable zip plus launcher | | |
| 3 | `serapis init` downloads and verifies the image | | |
| 4 | `serapis session start` shows the home screen | | |
| 5 | `serapis app install <apk>` | | |
| 6 | `serapis app launch <pkg>` | | |
| 7 | `serapis app shot <pkg> -o shot.png` | | |
| 8 | Audio plays a 10-second clip, or a limitation | | |
| 9 | `serapis session stop` leaves no `crosvm` | | |
| 10 | Recovery after a forced power-off | | |
| 11 | One-hour stability run | | |
| 12 | Docs: quickstart, troubleshooting, limitations, uninstall | | |
| 13 | Release `v0.1.0-alpha` with checksums | | |

## Measurements

| Metric | Value |
|---|---|
| time until the window opens | |
| fps during `launchApp` | |
| p95 input to frame latency | |

## History

| Date | Change |
|---|---|
| 2026-12-07 | Created as the empty skeleton (Windows plan P0.7). |
