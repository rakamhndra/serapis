# 0024 - Diagnostics bundle contract

- **Date:** 2026-12-20
- **Status:** Accepted
- **Decides:** the host-side `serapis logs collect` archive contract, allow-list, caps, redaction, summary, and failure behavior

## Context

The design document and M5 plan require a diagnostic bundle, and the bug report template asks for one, but the alpha has no bundle command.
The first useful version must work on a stopped session or a failed boot, when the supervisor and guest channels may not be reachable.
DSA (`thisisthepy/desktop-subsystem-for-android` at `2f80ee0`) proves the value of a streaming stored-ZIP bundle with caps, a summary, and partial-file cleanup in [`dsa/host/core/src/diagnostics.rs`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/core/src/diagnostics.rs).
The exact commit is `2f80ee004fd2f00ae6afa571a35924dcc463b0b4`, as recorded in the [post-alpha reference audit](../research/2026-12-20-post-alpha-reference-audit.md).
Serapis currently has no archive crate, no `unsafe` allowance in the CLI, and no guest-side collection RPC, so the first contract is host-only and uses only the standard library.

## Decision

1. `serapis logs collect [--output <path>] [--data-dir <path>]` is the host-side diagnostics command.
   `--data-dir` is the existing global option and selects the directory to inspect; `--output` selects the ZIP path; when `--output` is omitted, the archive is written to `serapis-diag-<UTC timestamp>.zip` in the current directory.
   The command never contacts the supervisor or guest, so it works when the session is stopped, failed to boot, or has no control endpoint.
2. The archive is a deterministic stored-ZIP (`method 0`) with standard CRC-32, local file headers, a central directory, and an EOCD record.
   Entry timestamps and flags are fixed, entries have no extra fields or data descriptors, and archive order is deterministic; the generation time appears only in `summary.txt`.
   The writer uses only the standard library, requires no new crate, and uses no `unsafe`.
3. Default caps are `64 MiB` per file, `4096` collected files, and `128 MiB` total stored bytes across collected files.
   Caps are enforced on the stored payload after redaction; `summary.txt` is generated metadata and is excluded from the caps.
   A capped file is truncated at a UTF-8 boundary and marked `truncated: true`; remaining candidates are skipped with a reason when the file or total cap is reached.
4. Root allow-list files are `crosvm.err.log`, `crosvm.err.log.1`, `shell.log`, `shell.log.1`, `serial.log`, `hvc0.log` through `hvc4.log`, `state.json`, `session.json`, and files matching `supervisor*.log`.
   `shell.log` is the launcher event log written by the shell log buffer, and `shell.log.1` is its bounded rotation archive.
   Under the safe subdirectories `logs`, `run`, and `out`, only regular `.log`, `.txt`, and `.json` files are collected, recursively; arbitrary root files, other top-level directories, symlinks, guest disk or image files (`*.raw`, `*.img`, `*.qcow2`, `*.vhdx`, `kernel.bin`, `initramfs.img`), keys, secrets, tokens, and control endpoint files such as `control.json` are never collected.
   Disallowed binary blobs are skipped and listed with a reason in `summary.txt`; an allow-listed text file that is not valid UTF-8 or contains NUL bytes is skipped as binary or non-UTF-8 and listed rather than silently redacted.
   Missing required root files (`crosvm.err.log`, `crosvm.err.log.1`, `state.json`, `session.json`, or `supervisor*.log`) and a missing data directory are listed in `summary.txt` instead of failing the command.
5. Collected UTF-8 text logs have exact local user profile or home path prefixes replaced with `<user-home>` and exact data-directory path prefixes replaced with `<data-dir>`.
   Matching is case-insensitive on Windows, covers backslash, forward-slash, and JSON-escaped backslash path forms, and applies the data-directory replacement before the home replacement so a data directory nested under the home directory keeps the more specific placeholder.
   Binary or non-UTF-8 files are never redacted and included; they are skipped and noted in `summary.txt`.
6. `summary.txt` is at the ZIP root and records the Serapis version, OS, architecture, UTC generation timestamp, effective caps, collected files with original and stored byte sizes and truncation flags, missing and skipped paths with reasons, and an explicit note that live guest collection (`logcat`, tombstones, and `dumpsys` over `hvc`) is deferred to a follow-up PR.
7. The archive is written to a temporary sibling (`.<name>.tmp-<pid>`) and renamed atomically only after a complete write.
   On any failure the partial temporary file is removed and an existing target is left untouched; the CLI reports a general failure (`exit 1`) without printing a partial archive path as success.
8. The behavioral reference is DSA commit `2f80ee004fd2f00ae6afa571a35924dcc463b0b4` (`dsa/host/cli/src/logs.rs` and `dsa/host/core/src/diagnostics.rs`, Apache-2.0).
   This implementation is original and does not copy DSA code, so `NOTICE` and `ATTRIBUTION.md` are unchanged; if code is ported later, both files and file headers must record the attribution.

## Alternatives

Adding a ZIP crate was rejected because the required stored-ZIP subset is small, the workspace must not gain a dependency for one command, and deterministic headers are easier to test directly.
DEFLATE compression was rejected to keep the writer dependency-free and to make stored sizes equal to readable payload sizes.
Collecting every file in the data directory was rejected because the data directory can contain multi-gigabyte guest disks, keys, and unrelated private files.
Failing when the data directory or logs are absent was rejected because a failed boot or stopped session is exactly when the bundle is most useful.
Live guest collection was deferred because it needs new agent RPC methods, privacy rules for guest paths, and channel timeout behavior; the summary states this boundary explicitly.

## Consequences

- `docs/reference/cli.md` records the `logs collect` row and its options.
- The archive contract is covered by unit and integration tests for stored-ZIP structure, CRC-32, allow-list skips, caps, redaction, missing directories, deterministic output, and atomic failure cleanup.
- No new Rust crate, external dependency, `unsafe` block, supervisor RPC, guest change, or image rebuild is introduced.
- A follow-up PR can add live guest collection over `hvc` with its own ADR or an amendment to this one.

## Amendment (2026-12-30)

- The root allow-list adds `shell.log` and `shell.log.1` so the launcher event log joins the bundle.
- The launcher writes `shell.log` with a 4 MiB cap and rotates the previous content to `shell.log.1`, which is the same bounded pattern used for `crosvm.err.log`.
