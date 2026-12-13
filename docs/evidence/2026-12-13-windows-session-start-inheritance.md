# Windows alpha: `session start` no longer holds a caller's captured output open

| Item | Value |
|---|---|
| date | 2026-12-13 |
| OS / version | Windows 10 Pro 22H2, build 19045 |
| CPU / RAM / GPU | Intel Core i5-8350U (4c/8t) / 7.8 GB / Intel UHD Graphics 620 |
| driver version | 31.0.101.2141 |
| crosvm | `crosvm 0.1.0`, pin `80376d9` |
| image build ID | `16968706` (`CP2A.260605.016`) |
| guest disk | `gpt-agent.raw`, 12,884,901,888 B, SHA-256 `c6ca22f616944c8be1c78942f7c7cb86e28c512b3f404437e740ca7cd6e7f31e` |
| before `serapis.exe` | SHA-256 `d714ccc1ff1a99b6fb4b460d6d83d7d5dab11f13948630a68ae835b8fceec65e` (build of `2a1b12d`) |
| before `serapis-supervisor.exe` | SHA-256 `0b9ff60e6b902d956acd59ae637d29ea41061f6ec90605be423367f8c7912158` |
| after `serapis.exe` | SHA-256 `46ca013dc79f318dd1910553b2dfa16d28b1e297fd6b49fb47844df9ff679faa` (build of `9affe19`) |
| after `serapis-supervisor.exe` | SHA-256 `e3da6ab6aa143b2f321c5fb0f4be78930569d5564c6523ba9c89e24f21b58357` |

## Why this run exists

The alpha evidence recorded a harness failure: `session start` with its output redirected to a
file never returned, even though the supervisor and `crosvm` stayed alive and the state stayed
`ready` ([two-hour stability](2026-12-10-windows-2h-stability.md), "A harness failure on the first
attempt"). The cause is that `CreateProcessW` runs with `bInheritHandles = TRUE` and no
`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`; the detached supervisor inherited the caller's pipe, and a
caller that reads the output to EOF waited for the whole session
([issue #10](https://github.com/rakamhndra/serapis/issues/10)).

This file records the before/after runs of the caller-side symptom, and one console-attached run
to show the normal path still works.

## Method

Everything below ran on the Windows host with the packaged `crosvm.exe`; no WSL and no Linux step.
The data directory already held the repaired agent disk:

```powershell
serapis.exe --data-dir <data-dir> init --vendor <vendor-dir> --force --yes
Copy-Item <build-dir>\agent-build\gpt-agent.raw <data-dir>\gpt.raw -Force
```

The caller is a Python harness that starts the CLI with `stdout=subprocess.PIPE` and
`stderr=STDOUT`, reads the pipe to EOF on a daemon thread, and waits at most 20 s for EOF. It then
records `status --json`, runs `session stop`, and prints one JSON object. The thread matters: the
first attempt used `Popen.communicate(timeout=20)`, which raised on time but then hung in the
teardown while the supervisor still held the pipe. That is the same class of failure this evidence
is about, so the harness now never blocks on the pipe.

The two binaries of a run are selected with `SERAPIS_SUPERVISOR`, and `SERAPIS_CROSVM` and
`SERAPIS_SENSORS_HOST` point at the packaged crosvm and the repository sensors responder:

```powershell
$env:SERAPIS_CROSVM = "<crosvm-dir>\crosvm.exe"
$env:SERAPIS_SENSORS_HOST = "<repo>\tools\m0\sensors_host_win.py"
$env:SERAPIS_SUPERVISOR = "<before-or-after>\serapis-supervisor.exe"
python <build-dir>\session-start-evidence\harness.py `
    <before-or-after>\serapis.exe <data-dir> 20 <wait-ready>
```

`<wait-ready>` is `1` only for the fourth after-run; it polls `status --json` until `ready` (up to
120 s) before `session stop`.

## Result: before the fix (commit `2a1b12d`)

| Run | Outcome | Wall time | CLI exited | State at return | `session stop` | CLI exit code |
|---|---|---|---|---|---|---|
| 1 | timeout | 20.0 s | yes | `booting` | 0 | 0 |
| 2 | timeout | 20.0 s | yes | `booting` | 0 | 0 |
| 3 | timeout | 20.0 s | yes | `booting` | 0 | 0 |

The CLI process exited with code 0; the caller still had no EOF, because the supervisor held the
write end of the pipe. The guest was still booting at the 20 s mark, so the caller would have
waited for the whole session, exactly as the 2026-12-10 run did.

## Result: after the fix (branch `fix/session-start-handle-inheritance`)

| Run | Outcome | Wall time | CLI exited | State at return | `session stop` | CLI exit code |
|---|---|---|---|---|---|---|
| 1 | returned | 0.8 s | yes | `booting` | 0 | 0 |
| 2 | returned | 0.8 s | yes | `booting` | 0 | 0 |
| 3 | returned | 0.8 s | yes | `booting` | 0 | 0 |
| 4 (waits for `ready`) | returned | 0.8 s | yes | `booting` | 0 | 0 |

Run 4 continued after the caller returned: `status --json` reported `ready` with
`agent_version 0.1.0` and `boot_state ready` at 25.1 s, then `session stop` returned 0. The
caller no longer controls the session lifetime, and the session still reaches the same state as
the stability runs.

## Result: console-attached run (no redirect)

The after build was started from a console, not through the captured pipe:

```powershell
cmd /c start "" /wait <repo>\target\release\serapis.exe --data-dir <data-dir> session start
```

`session start` returned 0; `status --json` moved from `booting` to `ready` (the agent reported
`boot_state: ready`), and `session stop` printed `stopping`. No `crosvm` or
`serapis-supervisor` process was left afterwards. Clearing the standard-handle inheritance flag is
a no-op on a console, so this path is unchanged.

## What this proves, and what it does not

It proves that a caller that captures `session start` output now reaches EOF shortly after the CLI
exits, while the guest is still booting, and that the session continues to `ready` independently.
It also proves that a console-attached run still reaches `ready` and stops cleanly.

It does not measure frame rate or input latency, and it does not claim anything about Linux: the
Unix path keeps its existing process-group detach and was not changed. It covers the three
standard handles only; a future inheritable handle opened by the CLI is out of scope.

## History

| Date | Change |
|---|---|
| 2026-12-13 | Created: three before runs time out at 20 s with the CLI already exited; after the fix three runs return in 0.8 s and a fourth returns in 0.8 s and then reaches `ready` at 25.1 s; the console run reaches `ready`. The first harness attempt hung in `Popen.communicate` teardown and is recorded above. |
