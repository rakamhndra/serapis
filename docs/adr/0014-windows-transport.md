# 0014 - Windows transport: named pipes for the guest consoles, loopback TCP for the control socket

- **Date:** 2026-12-07
- **Status:** Accepted (2026-12-07); the one-frame round trip over the Windows transport passes in `crates/serapis-supervisor/tests/windows_roundtrip.rs`
- **Related:** [0004](0004-hvc-control-channel.md), [0012](0012-rpc-wire-format.md), [0013](0013-windows-first-v0.1.0-alpha.md)

## Context

[ADR-0004](0004-hvc-control-channel.md) puts host-to-guest RPC on the virtio-console `hvc3` and
`hvc4` channels. On Linux the supervisor binds Unix stream sockets and crosvm connects to them
(`type=unix-stream`, `input-unix-stream`).

On Windows the pinned crosvm offers a different serial device set:

- `SerialType::UnixStream` is `#[cfg(unix)]`, so `type=unix-stream` does not exist on Windows.
- `type=namedpipe` maps to `SerialType::SystemSerialType`, which calls `create_server_pipe`:
  crosvm **creates a named-pipe server** and the host connects as a client.
- `type=file` is append-only and is not a live two-way stream.

The host control socket (CLI to supervisor) is a Unix domain socket today, and `std` has no Unix
socket on Windows.

## Decision

1. **Guest consoles use named pipes.** `hvc3` and `hvc4` are `type=namedpipe` with a
   per-session pipe name, for example `\\.\pipe\serapis-<session>-hvc3` and `...-hvc4`. crosvm is
   the server; the supervisor connects as a client after it spawns crosvm. One cloned pipe gives
   read and write on the same channel.
2. **The control socket uses loopback TCP.** The supervisor binds `127.0.0.1:<port>` (an
   OS-assigned free port recorded next to the session state), and the CLI connects and sends the
   session token first. [ADR-0004](0004-hvc-control-channel.md)'s loopback-only rule holds; a
   Windows named-pipe server would need a new dependency and `std` has no server API.
3. The [ADR-0012](0012-rpc-wire-format.md) frame format, the single session token, and the
   deadline rules are unchanged on both transports.

## Consequences

- The Windows start order is the reverse of Unix: Unix binds the listeners and then spawns crosvm
  (crosvm is the client); Windows spawns crosvm first and then connects to its pipes (crosvm is
  the server). The supervisor must branch on this.
- `serapis-supervisor` and `serapis-cli` gain `#[cfg(windows)]` paths; the Unix path stays.
- The named-pipe client opens the pipe path with `std::fs::OpenOptions`; the loopback TCP control
  socket uses `std::net`.
- The one-frame round trip over the Windows transport is `crates/serapis-supervisor/tests/windows_roundtrip.rs`: it uses the real named pipes and loopback TCP control socket with an in-process fake guest, and it passed on 2026-12-07. The Unix transport is unchanged and keeps its existing tests.
- crosvm's own control socket (`--socket`) is a filesystem path on Unix but a named pipe (`\\.\pipe\...`) on Windows; a path there fails with `failed to create control server ... os error 123`, so the supervisor gives it a pipe name.

## Rejected alternatives

| Alternative | Reason |
|---|---|
| `type=unix-stream` on Windows | does not exist on this crosvm pin |
| `type=file` for `hvc3`/`hvc4` | append-only, not a live two-way stream |
| A named pipe for the control socket | `std` has no server API; adds a dependency for little gain |
| vsock | [ADR-0004](0004-hvc-control-channel.md) rejects it on the mandatory path |
