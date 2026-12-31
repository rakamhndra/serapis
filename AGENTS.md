# AGENTS.md

Serapis runs an Android 17 guest (`CP2A.260605.016`) on pinned crosvm `80376d9` with WHPX on Windows 10/11 x64.

## Commands

```text
cargo xtask ci          # fmt --check, clippy, test, docs, language
cargo xtask fmt
python -m tools.check_docs
python -m tools.i18n_audit
python -m unittest discover -s tools/m1 -t . -p "test_*.py"
git diff --check
```

`cargo xtask vm-test` needs a KVM host and does not run on Windows.
The shell on Windows is `cmd.exe`, not bash.
Run the gates before every commit; review the branch diff with `ocr_review`.

## Layout

| Crate or directory | What it owns |
|---|---|
| `crates/serapis-cli` | command surface, control-socket client, RPC request builders |
| `crates/serapis-agent-protocol` | frames, RPC envelope, task and window state parsers |
| `crates/serapis-supervisor` | VM lifecycle, control socket, agent bridge |
| `crates/serapis-shell` | native WinUI 3 shell, toolkit-neutral controller, Win32 task windows |
| `crates/serapis-vmm-control` | the only `unsafe` crate: Win32 FFI and crosvm control |
| `crates/serapis-core`, `serapis-hypervisor`, `serapis-provision` | profiles, boot, image handling |
| `guest/agent` | Android system app answering RPC on `hvc3` (see `guest/agent/AGENTS.md`) |
| `tools/m1` | deterministic image repack and disk assembly (see `tools/m1/AGENTS.md`) |
| `tools/m3` | WHPX probes and their input fixtures |
| `tools/crosvm` | out-of-tree crosvm patches (see `tools/crosvm/AGENTS.md`) |
| `docs/adr` | decisions and contract changes; read before changing an interface |
| `docs/reference` | control API, CLI, images and dependencies kept in sync with code |

## Rules

- English only in every file, comment, commit and PR.
- One logical sentence per line in Markdown; LF endings only; no tabs.
- Conventional Commits with DCO: `git commit -s`.
- Never write local usernames, profile paths or build directories into repo files, commits or PRs; use `<repo>`, `<build-dir>`, `<session-dir>`, `<temp-dir>`, `<crosvm-dir>`, `<vendor-dir>`.
- Workspace `unsafe_code = "deny"`: only `crates/serapis-vmm-control/src/win32_window.rs` may use `unsafe`, and every `unsafe` block needs a `// SAFETY:` comment.
- Keep Win32 FFI as raw `#[link]` extern declarations; do not add a `windows` or `windows-sys` crate.
- Every RPC method needs a CLI counterpart and a row in `docs/reference/control-api.md` and `docs/reference/cli.md`.
- A new crate needs a row in `docs/reference/dependencies.md` before `Cargo.toml` uses it.
- Get explicit user approval before a new Rust crate, a new crosvm patch, a `profiles/` or `LaunchSpec` change, a public API or ADR change, or a temporary GitHub Codespace.
- Keep Markdown links relative and valid; `python -m tools.check_docs` checks them.
- Task status, evidence and revision history live in `docs/plans/` and `docs/evidence/`; do not copy ADR prose there, link it.
