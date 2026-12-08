# Stability run: one hour on the agent guest (acceptance row 11)

Date: 2026-12-08
Host: Windows 10 22H2 (build 19045), WHPX, crosvm `80376d9`; guest agent at `35e0de0`.

## Method

`serapis session start` on the agent-injected disk (`gpt-agent.raw`), then twelve `status --json`
samples at five-minute intervals with the live crosvm process list, then a graceful `session stop`.

## Result

- Every sample reported `state: ready` and
  `agent: {"agent_version":"0.1.0","boot_state":"ready"}`.
- The supervisor pid (4548) and `updated_ms` (1796731708930) were **identical in all twelve
  samples**, so the session made no state transition: no watchdog restart, no link death, no
  boot-loop. That is the stability signal.
- The four crosvm processes kept the same PIDs (428, 6476, 7820, 5848) for the whole hour; only
  their working set grew slightly (the primary went from 3,126,096 K to 3,132,036 K).
- `session stop` returned `{"state":"stopping"}` and left no crosvm.

**Row 11 passes.**

## Note

The sample timestamps in the run log are identical because the batch file expanded `%TIME%` once
at parse time. The five-minute spacing is real: each sample is preceded by a 300-second wait, and
the crosvm working set grows between samples.

## History

| Date | Change |
|---|---|
| 2026-12-08 | One-hour run: the session stayed `ready` with no restart, and the stop left no crosvm. |
