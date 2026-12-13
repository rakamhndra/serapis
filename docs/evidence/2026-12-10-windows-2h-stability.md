# Windows alpha: a two-hour stability run on the agent disk

| Item | Value |
|---|---|
| date | 2026-12-10 (run completed 2026-12-11 00:52 +07) |
| run window | 2026-12-10 22:49 to 2026-12-11 00:52 (+07) |
| OS / version | Windows 10 Pro 22H2, build 19045 |
| CPU / RAM / GPU | Intel Core i5-8350U (4c/8t) / 7.8 GB / Intel UHD Graphics 620 |
| driver version | 31.0.101.2141 |
| crosvm commit | `80376d9` (`crosvm 0.1.0`) |
| image build ID | `16968706` (`CP2A.260605.016`) |
| guest disk | `gpt-agent.raw`, 12,884,901,888 B, SHA-256 `c6ca22f616944c8be1c78942f7c7cb86e28c512b3f404437e740ca7cd6e7f31e` |
| `serapis.exe` | SHA-256 `4bceec4336b54ef060375540d0346688a0a7703b8619d9301116f70c13cb63fa` |
| `serapis-supervisor.exe` | SHA-256 `1fda1a03c4d5b8bdfdacda0f567823f0306eb8621802da8b02f78d101a6b4d0d` |
| `crosvm.exe` | SHA-256 `17fa937823f1d21fb2dd91cbc2cc7c6c54952f73c34f8d10edb0a0031a05c4a4` |

The binaries are the local `dist/serapis-0.1.0-alpha-win-x64` build, which reports
`serapis 0.1.0-alpha`. `dist/` is generated and does not record its source commit, so the hashes
above identify the exact files that ran rather than a commit. They differ from the published zip
where the MSVC linker wrote a different PE timestamp and build-id, which the
[rebuild evidence](2026-12-09-alpha-rebuild.md) already explains.

## Why this run exists

The alpha acceptance row 11 recorded a one-hour run. The [M3 entry requirements](../plans/2026-12-01-m3-per-app-windows.md)
ask for two hours without a forced restart, and the acceptance table still had no baseline
measurements for launch and capture. This run closes both: it keeps one session live for at least
7,200 s after `ready`, polls the lifecycle file and the process list every 60 s, and records
`app launch` and `app shot` latency.

It is also the first stability run on the repaired agent disk. The earlier disk could not reach
`ready` at all because a `0754` directory stopped `system_server` from installing the agent
([agent image build](2026-12-10-agent-image-build.md)).

## Method

Everything below ran on the Windows host with the packaged binaries; no WSL and no Linux step.

```powershell
# 1. assemble kernel.bin, initramfs.img and session.json from the image set
serapis.exe --data-dir <session-dir> init --vendor <vendor-dir> --force --yes

# 2. boot the permanent agent disk instead of the stock disk init produced
Copy-Item <build-dir>\agent-build\gpt-agent.raw <session-dir>\gpt.raw -Force

# 3. start the session and wait for the lifecycle file
serapis.exe --data-dir <session-dir> session start
serapis.exe --data-dir <session-dir> status --json
```

The poll loop read `status --json` and the `crosvm` / `serapis-supervisor` process lists every
60 s. A change in the `crosvm` PID set, a `failed` state, or a non-`ready` state would have been
counted as a restart or a crash. The baseline was measured three times per command, as
[the evidence rules](README.md) require.

## Result

| Metric | Value |
|---|---|
| `session start` to the first `crosvm` process (the window) | 1.6 s |
| `session start` to `ready` | 46.4 s |
| two-hour window (first `ready` to the end of the poll loop) | 7,216.6 s |
| polls | 120, every 60 s (observed gap 60.0-60.6 s) |
| `ready` polls | 120 / 120 |
| `crosvm` PID set | 2744, 3348, 7896, 9336, unchanged at every poll |
| supervisor PID | 3336, unchanged at every poll |
| `updated_ms` | 1796917929688, unchanged at every poll |
| restarts / supervisor changes / crashes | 0 / 0 / 0 |
| `session stop` | exit 0 |
| leftover `crosvm` / `serapis-supervisor` | none |

The first poll is at t+16.9 s, not t+0, because the three launch and three shot samples ran first;
the rest follow at 60 s. Representative rows from `poll.csv` (UTC; the host is UTC+07):

```text
timestamp,elapsed_s,state,updated_ms,crosvm_pids,supervisor_pids
2026-12-10T15:52:27.6435806Z,16.9,ready,1796917929688,2744+3348+7896+9336,3336
2026-12-10T16:51:55.6973522Z,3585,ready,1796917929688,2744+3348+7896+9336,3336
2026-12-10T17:52:26.8088373Z,7216.1,ready,1796917929688,2744+3348+7896+9336,3336
```

The unchanged PID set across 120 polls is stronger than a sample: a restart would have produced a
new `crosvm` PID, and the supervisor only writes `state.json` when the state changes, so the
constant `updated_ms` means it never re-entered `ready`.

## Measurements

| Metric | p50 | p95 | max | n |
|---|---|---|---|---|
| `app launch com.android.settings` (CLI round trip, ms) | 416.4 | 842.6 | 842.6 | 3 |
| `app shot com.android.settings` (CLI round trip, ms) | 1089.6 | 1333.9 | 1333.9 | 3 |

Command, repeated three times with a 2 s gap between samples:

```powershell
serapis.exe --data-dir <session-dir> app launch com.android.settings --json
serapis.exe --data-dir <session-dir> app shot com.android.settings -o <build-dir>\stability-2h\shot-N.png --json
```

The launch samples in order were 842.6, 198.9 and 416.4 ms; the first one includes the cold start
of Settings, so the samples are shown rather than hidden behind the median. The shot samples were
1333.9, 864.5 and 1089.6 ms, and every shot was a 651,329-byte PNG. The CLI prints its own output
path, which is why the command above uses `<build-dir>`.

The two-hour window is measured from the first `ready`, not from `session start`, so boot time is
not counted as stability time.

## A harness failure on the first attempt

The first attempt did not produce this file. Its `session start` call redirected the CLI's output
to a file (`& serapis.exe ... session start *>> run.log`) and never returned, even though the guest
reached `ready`. The stream-redirected call waited indefinitely, while a process-only wait returned
in about one second. The CLI detaches the supervisor, and a detached process can keep an inherited
console or redirection handle open; that matches the observed hang.

The VM itself was healthy the whole time: the same supervisor and `crosvm` PIDs were alive and the
state file stayed `ready` for 2 h 13 min before that harness was stopped. This is a scripting/CI
footgun, not a guest defect: a CI job that captures `session start` output would hang the same way.
No runtime code changed in this work; it is recorded here because the evidence rules ask for the
failures too.

## What this proves, and what it does not

It proves the supervisor, the Windows transport, the guest agent and the 2D display path stayed up
for two hours on the repaired disk, with no forced restart and no process left behind after
`session stop`. It does not measure frame rate or input-to-frame latency: the 2D backend exposes no
frame counter, and the alpha has no host input path because crosvm's window captures the keyboard
and mouse directly ([W3](../plans/2026-12-07-windows-w3-session-window.md)).

## History

| Date | Change |
|---|---|
| 2026-12-10 | First attempt: the redirected `session start` hung the harness; the VM stayed `ready` for 2 h 13 min before the harness was stopped. |
| 2026-12-11 | Completed run: 120 `ready` polls over 7,216.6 s, 0 restarts, clean `session stop`. |
