# Windows W2: the control plane

Date: 2026-12-07
Host: Windows 10 22H2 (build 19045), WHPX on, crosvm 0.1.0 from pin `80376d9`.
Spec: [the W2 design](../plans/2026-12-07-windows-w2-control-plane.md).

## Summary

The host control plane is ported to Windows behind one transport seam. The supervisor spawns
crosvm `run-mp`, connects the `hvc3`/`hvc4` named pipes as a client, and serves a loopback TCP
control socket that authenticates the client with the session token. A `GetStatus` round trip
passes end to end over the real Windows transport. A full `status` against the real guest is
blocked on the guest agent, see below.

## What is proven

| Item | Evidence |
|---|---|
| `run-mp` for the WHPX backend | `serapis-hypervisor` `whpx_uses_the_multiprocess_runner`; the live run below logs `run-mp` |
| `type=namedpipe` consoles | `a_named_pipe_console_emits_the_namedpipe_form` |
| The transport seam connects crosvm's pipes | the live run: crosvm starts, the guest boots to the framework, and the supervisor reads the events stream until the boot timeout |
| The control endpoint and the token gate | `windows_roundtrip.rs` (below) and `serapis-core` `control::tests` |
| A `status` round trip over the real Windows transport | `crates/serapis-supervisor/tests/windows_roundtrip.rs`: real named pipes and loopback TCP, an in-process fake guest; `get_status` returns `"ready"` |
| The Windows CLI client sends the token first | `crates/serapis-cli/tests/client_windows.rs` |
| The token is a CSPRNG value | `serapis-supervisor` `token::tests::two_tokens_differ` (`getrandom`) |
| No regression on Unix | the Unix transport is unchanged; `cargo xtask ci` is green |

## The end-to-end round trip

`windows_roundtrip.rs` creates the two pipe servers the way crosvm does (crosvm is the server on
Windows), calls the real `transport::prepare` and `transport::connect`, runs the real
`run()` loop, and drives a real `get_status` from the client, which reads `control.json`,
connects to `127.0.0.1:port`, sends the token, and reads the response. The only simulated part is
crosvm and the guest, which speak the [ADR-0012](../adr/0012-rpc-wire-format.md) frames. This is
the [ADR-0014](../adr/0014-windows-transport.md) one-frame gate over the Windows transport, so the
ADR is now Accepted.

## Live run against the real guest

The supervisor was run against the real guest with `--crosvm crosvm.exe`, the self-built GPT disk,
`--gpu-argument backend=2d`, and `--sensors`:

| Observation | Result |
|---|---|
| control endpoint written | `control.json` created next to the session state |
| crosvm spawned | `run-mp`, guest kernel loaded, 2D GPU window created |
| guest boot | hvc0 reaches the framework (`init` to 82 s, the same non-gating `vendor.threadnetwork_hal` loop from M0) |
| named pipes connected | the supervisor reads the `hvc4` events stream without an accept timeout |
| boot handshake | **times out**: there is no guest agent in the image, so no `boot_completed` arrives |

## Bug found live

crosvm's own control socket (`--socket`) is a **named pipe** on Windows, not a file path. The
first run passed `C:\...\crosvm.sock` and crosvm exited with `failed to create control server ...
os error 123`; the supervisor now gives it `\\.\pipe\<session>-crosvm`. Recorded in
[crosvm-flags.md](../reference/crosvm-flags.md).

## Blocker: the guest agent

A `status` value needs the guest agent: it writes `boot_completed` on `hvc4`, runs the token
handshake on `hvc3`, and answers `get_status`. The agent is a Gradle project
(`guest/agent`) that must be signed with the platform key and injected into the system image with
Linux tooling (`mkfs.erofs`, `avbtool`), which the M1 evidence used on a Linux build host. That
host is gone (the Windows plan section 2 records this), and this machine has no `gradle`. The
full round trip is therefore proven against a fake guest, not the real one.

## Next

- Name a Linux build host, build the agent APK, and inject it into `super.raw` (the M1
  `tools/m1/lp_tool.py` path), then run a real `serapis status`.
- W3: `session start/stop`, the window and input.

## History

| Date | Change |
|---|---|
| 2026-12-07 | W2 ported: the transport seam, `run-mp`/named pipes, the TCP control socket with the token, and the Windows client. The round trip passes against a fake guest; the real-guest `status` is blocked on the agent build host. |
