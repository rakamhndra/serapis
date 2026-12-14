# Windows alpha: the sensors responder runs in `serapis-supervisor.exe`, with no Python

| Item | Value |
|---|---|
| date | 2026-12-14 |
| OS / version | Windows 10 Pro 22H2, build 19045 |
| CPU / RAM / GPU | Intel Core i5-8350U (4c/8t) / 7.8 GB / Intel UHD Graphics 620 |
| driver version | 31.0.101.2141 |
| crosvm | `crosvm 0.1.0`, pin `80376d9` |
| image build ID | `16968706` (`CP2A.260605.016`) |
| guest disk | `gpt-agent.raw`, 12,884,901,888 B, SHA-256 `c6ca22f616944c8be1c78942f7c7cb86e28c512b3f404437e740ca7cd6e7f31e` |
| package | `serapis-0.1.0-alpha-win-x64.zip`, SHA-256 `0be403297f25b86c4cb2ab08a9f3564cfb50c3358f524392f565db720add260a` |
| `serapis.exe` | SHA-256 `24648cbd6517d3f4a3359706b7746b89bf58dfe90fb305570ec5172d9120beed` |
| `serapis-supervisor.exe` | SHA-256 `887d4a5a36a3bdca0d17fbea3bf1d905a35ebdc3377e7efcc770a04f3227de0b` |
| build | branch `feat/windows-rust-sensors`, tree of `a01a7c9`; the Rust sources are those of `9f9bfd6` |

## Why this run exists

The Windows sensors responder used to be `tools/m0/sensors_host_win.py`, started by the supervisor
with the system Python 3. That made Python 3 a runtime prerequisite of the alpha: it had to be on
`PATH`, it appeared in the preflight, and it shipped inside the portable zip. The guest sub-HAL
(`android.hardware.sensors@2.1-impl.cuttlefish`) aborts unless the control channel answers
`list-sensors`, so losing the script or the interpreter stopped the boot.

The responder is now part of `serapis-supervisor.exe` (`serapis_supervisor::sensors`, written with
Tokio's named-pipe client, no `unsafe`, no new crates). This file records the packaged artifact, the
preflight, and three boot runs in which the responder is the only thing serving `hvc18`/`hvc19`.

## Method

The package was built and unpacked outside the repository:

```powershell
$env:SERAPIS_CROSVM = "<crosvm-dir>\crosvm.exe"
cargo xtask package
tar -xf dist\serapis-0.1.0-alpha-win-x64.zip -C <build-dir>\rust-sensors-evidence
```

The unpacked directory holds no `.py` file and the packaged `README.txt` no longer mentions Python.
The preflight was run from the unpacked directory:

```powershell
powershell -ExecutionPolicy Bypass -File <pkg-dir>\preflight-windows.ps1
```

The data directory was initialized from a vendor image directory and the agent disk was copied in;
the executable under test is the packaged one:

```powershell
serapis.exe --data-dir <data-dir> init --vendor <vendor-dir> --force --yes
Copy-Item <build-dir>\agent-build\gpt-agent.raw <data-dir>\gpt.raw -Force
```

Each run clears `SERAPIS_CROSVM`, `SERAPIS_SUPERVISOR`, and `SERAPIS_SENSORS_HOST`, starts the
session, polls `status --json` every 500 ms until `ready` while sampling for a Python process, takes
`app shot com.android.settings`, and stops the session:

```powershell
Remove-Item Env:SERAPIS_CROSVM, Env:SERAPIS_SUPERVISOR, Env:SERAPIS_SENSORS_HOST
serapis.exe --data-dir <data-dir> session start --json
serapis.exe --data-dir <data-dir> status --json          # polled until "state":"ready"
Get-Process python,python3,pythonw                          # sampled on every poll
serapis.exe --data-dir <data-dir> app shot com.android.settings -o <build-dir>\shot.png --json
serapis.exe --data-dir <data-dir> session stop
```

## Artifact

`SHA256SUMS` in the unpacked package lists eleven files; the two Serapis binaries and crosvm are:

```
887d4a5a36a3bdca0d17fbea3bf1d905a35ebdc3377e7efcc770a04f3227de0b  serapis-supervisor.exe
24648cbd6517d3f4a3359706b7746b89bf58dfe90fb305570ec5172d9120beed  serapis.exe
17fa937823f1d21fb2dd91cbc2cc7c6c54952f73c34f8d10edb0a0031a05c4a4  crosvm.exe
```

The responder lives in the supervisor binary, not in a script:

```
$ wsl -d Ubuntu -- grep -a -o -m 1 serapis-sensors-control <pkg-dir>/serapis-supervisor.exe
serapis-sensors-control
```

`preflight-windows.ps1` prints twelve `PASS` lines and no Python row:

```
PASS os                         Windows build 19045
PASS hypervisor (WHPX)          HypervisorPresent=True
PASS cpu virtualization         VirtualizationFirmwareEnabled=False, HypervisorPresent=True
PASS disk free >= 20 GB         22 GB free on C:
PASS tool: rustup               <path>\rustup.exe
PASS tool: cargo                <path>\cargo.exe
PASS tool: cmake                <path>\cmake.exe
PASS tool: ninja                <path>\ninja.exe
PASS tool: protoc               <path>\protoc.exe
PASS tool: git                  <path>\git.exe
PASS ANDROID_HOME               <path>\android-sdk
PASS build-tools 35             <path>\android-sdk\build-tools
preflight OK
```

## Result: three boot runs with the packaged build

| Run | `session start` | State | Time to `ready` | Python processes | `app shot` | PNG | `session stop` | Leftover processes |
|---|---|---|---|---|---|---|---|---|
| 1 | exit 0, 0.76 s | `ready` | 28.65 s | max 0 | exit 0 | 670,487 B, 720x1080 | 0 | 0 |
| 2 | exit 0, 0.76 s | `ready` | 28.35 s | max 0 | exit 0 | 670,594 B, 720x1080 | 0 | 0 |
| 3 | exit 0, 0.76 s | `ready` | 29.13 s | max 0 | exit 0 | 670,594 B, 720x1080 | 0 | 0 |

`status --json` at `ready` reported the agent, not just the guest:

```json
{"agent":{"agent_version":"0.1.0","boot_state":"ready"},"pid":9780,"state":"ready","updated_ms":1797221337963}
```

The first boot after the disk copy took 37.7 s to `ready`, while the 12.9 GB image was still cold
on the host; the three runs above booted the same image again and are the steady-state numbers.

No `python`, `python3`, or `pythonw` process existed in any sample, and no `crosvm` or
`serapis-supervisor` process was left after `session stop`.

The guest kernel log shows the sensors HAL active and `system_server` resolving it, which is the
path that aborts when the control channel does not answer:

```
[   10.828347] servicemanager: Caller(pid=638,uid=1000,sid=u:r:hal_sensors_default:s0) Found android.hardware.sensors.ISensors/default in device VINTF manifest.
[   18.364192] servicemanager: Caller(pid=882,uid=1000,sid=u:r:system_server:s0) Found android.hardware.sensors.ISensors/default in device VINTF manifest.
```

## What this proves, and what it does not

It proves that the packaged Windows alpha boots to `ready` and serves `app shot` with an empty
`SERAPIS_SENSORS_HOST`, with the responder inside `serapis-supervisor.exe` and no Python runtime on
the host, and that the session stops without leftovers.

It does not claim anything about the Unix path: the FIFO + `tools/m0/sensors_host.py` path was not
changed and is not exercised here. It does not test guest sensor data (the responder reports a zero
mask on purpose) and it does not measure boot latency against the Python responder beyond run 1's
first-boot number.

## History

| Date | Change |
|---|---|
| 2026-12-14 | Created: package built without `sensors_host_win.py`, preflight passes without a Python check, three runs reach `ready` in 28.4-29.1 s, zero Python processes sampled, `app shot` returns a 720x1080 PNG, and `session stop` leaves nothing behind. |
