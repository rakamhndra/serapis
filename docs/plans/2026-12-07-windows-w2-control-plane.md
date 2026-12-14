# Windows plan W2: the control plane on Windows

**Status:** implemented (2026-12-07); see the
[evidence](../evidence/2026-12-07-windows-w2-control-plane.md). Phase W2 of the
[Windows plan](2026-12-07-windows-v0.1.0-alpha.md).

This phase ports the host control plane to Windows so the supervisor boots the guest on WHPX and
a `serapis status` call reaches a live supervisor over the control socket. The guest-control code
is proven on Linux (the M1 code in `crates/`); this phase is a port behind a small OS seam, not a
rewrite ([ADR-0014](../adr/0014-windows-transport.md), the Windows plan).

## 1. Goal and definition of done

Definition of done (the full round trip), all with evidence:

1. The supervisor boots the guest on WHPX: it spawns crosvm `run-mp`, connects the `hvc3`/`hvc4`
   named pipes as a client, and spawns the sensors responder.
2. The CLI reaches the supervisor over a loopback TCP control socket, authenticating with the
   session token first.
3. `serapis status --json` returns a live response from a booted guest.
4. [ADR-0014](../adr/0014-windows-transport.md) is accepted after a one-frame spike over each
   transport.

## 2. Locked decisions

| # | Decision | Source |
|---|---|---|
| 1 | Full round trip is the scope | the user |
| 2 | The Windows control socket authenticates with the session token first; the Unix control socket keeps its current, untokened behaviour | the user |
| 3 | The session token comes from the `getrandom` crate on both platforms; no clock or `/dev/urandom` fallback | the user |
| 4 | The Windows supervisor owns the whole boot, including the sensors responder | the user |
| 5 | The OS differences live in one transport seam, not inline `#[cfg]` branches or a separate binary | the user |
| 6 | The named-pipe client uses `tokio::net::windows::named_pipe::NamedPipeClient` (byte mode, read and write), so no FFI and no new dependency | the pinned tokio 1.54.1 |

## 3. Components

| Layer | Change |
|---|---|
| `serapis-hypervisor` | Add `ConsoleKind::NamedPipe` (emits `type=namedpipe,path=…`). `LaunchSpec::argv()` emits `run-mp` for `Backend::Whpx` and `run` for `Backend::Kvm`. |
| `serapis-supervisor` | New `src/transport.rs` (the OS seam); `bin/serapis-supervisor.rs` `serve()` becomes platform-agnostic; new `src/token.rs` (the `getrandom` token). |
| `serapis-cli` | `client.rs` gains a `#[cfg(windows)]` TCP path that sends the token first. The Unix path is unchanged. |
| docs | this spec; `docs/reference/crosvm-flags.md` (the outdated `run-mp` row); the Windows plan. |

## 4. Architecture: the transport seam

One contract, two phases, so both start orders fit:

```rust
pub struct Wired { rpc, events, clients, keepalive }   // handed to run()

/// Before spawning crosvm.
pub async fn prepare(root: &Path, opts: &TransportOpts) -> Result<Prepared, TransportError>;

/// After spawning crosvm.
pub async fn connect(prepared: Prepared) -> Result<Wired, TransportError>;
```

`serve()` is linear and platform-agnostic: parse args, mint the token, `prepare`, spawn crosvm,
`connect`, and `run(...)`. The sensor child process lives in `keepalive` and is killed when
`serve` returns, whichever way it returns.

| Phase | Unix | Windows |
|---|---|---|
| `prepare` | `mkfifo` the sensor channels, spawn `python3 sensors_host.py`, bind the `hvc3`/`hvc4` `UnixListener`, bind the `control.sock` `UnixListener` | spawn `python sensors_host_win.py` over two named pipes, bind a `127.0.0.1:0` TCP control listener |
| `connect` | accept `hvc3` and `hvc4` (15 s timeout) | connect the named-pipe clients `\\.\pipe\<session>-hvc3` and `...-hvc4` with retry until the 15 s budget expires |

> **Superseded detail (2026-12-14):** the Windows sensors responder is built into
> `serapis-supervisor.exe`; `sensors_host_win.py` is no longer spawned or shipped
> ([evidence](../evidence/2026-12-14-windows-rust-sensors.md)).

On Windows the control descriptor `<data-dir>/control.json` (`{ "port": N, "token": N }`) is
written after the TCP bind, and the CLI reads it instead of guessing a path.

## 5. Data flow: a live `status`

```text
CLI: read control.json -> TCP connect 127.0.0.1:port -> send u64 LE token
     -> send RpcRequest(GetStatus) -> read RpcResponse -> render
supervisor: accept -> read and check the token (a mismatch closes the connection)
     -> forward the request over hvc3 -> return the response
```

The token-first step is a raw 8 byte prefix, not a new [ADR-0012](../adr/0012-rpc-wire-format.md)
frame kind, and applies only to the Windows TCP socket. The Unix control socket keeps its current
behaviour: no token.

## 6. Error handling

- **Named-pipe connect.** Retry until crosvm creates the pipe or the 15 s budget expires; on
  expiry kill crosvm. This mirrors the Unix accept timeout.
- **Token mismatch.** Close the connection and log; never forward the request.
- **`getrandom` failure.** Propagate; there is no weaker fallback.
- **Control descriptor.** An unreadable or malformed `control.json` makes the CLI report a
  prerequisite error (exit code 3), the same as "cannot reach the supervisor".

## 7. Testing and evidence

Unit tests (no VM):

- `LaunchSpec::argv()`: `run-mp` plus `type=namedpipe` for `Backend::Whpx`, and the existing
  `run` output unchanged for `Backend::Kvm`.
- The control-descriptor round-trip (write and read `control.json`).
- The token-first check in the Windows control handler.
- The Windows CLI client against a loopback TCP test server (token-first, one round trip).

Live evidence (the [ADR-0014](../adr/0014-windows-transport.md) one-frame spike and the W2
evidence file):

- `crates/serapis-supervisor/tests/windows_roundtrip.rs`: the real Windows named pipes and
  loopback TCP control socket with an in-process fake guest; a `get_status` round trip returns a
  value. This is the ADR-0014 gate, so the ADR is Accepted.
- Start the supervisor on WHPX: it boots crosvm `run-mp`, connects the named-pipe `hvc3`/`hvc4`,
  and spawns the sensors responder. The guest reaches the framework.
- A `status` value from the **real** guest is blocked on the guest agent, which needs a Linux
  build host (the plan section 2); the fake-guest round trip stands in for it until then. Recorded
  in the evidence file.

## 8. Out of scope

- The Unix path stays byte-for-byte unchanged. M1 on Linux is paused and cannot be re-verified on
  this host.
- `session start/stop`, the window and input are W3.
- Doze/restart and `crosvm_control` stay unwired (the Windows plan section 6), so the supervisor
  keeps the existing `NoopControl`.
- Windows guest network, `--shared-dir`, snapshots and audio remain accepted limitations
  (the Windows plan section 9).
- `session start/stop` as a CLI command does not exist yet; the supervisor binary is launched
  directly for the W2 evidence.

## 9. Revision history

| Date | Change |
|---|---|
| 2026-12-07 | Created from the W2 brainstorm (full round trip, transport seam, Windows control socket token, `getrandom`, own the boot). |
