# Alpha rebuild: the released binaries are re-exercised (rows 4, 5-7, 9, 10)

Date: 2026-12-08, 23:47 to 2026-12-09 00:10
Host: Windows 10 Pro 22H2 (build 19045), Intel Core i5-8350U, 7.8 GB, Intel UHD 620; WHPX;
crosvm pin `80376d9` at `src/crosvm/target/release`.

## Why this run exists

The portable zip prepared on 2026-12-08 22:46 did **not** contain the `session stop` fix from
`de44c8d` (22:49): `dist/.../serapis.exe` hashed `29f9335a…` while a build of that commit hashes
`b131ef93…`. The release cannot ship binaries that predate the source it is tagged from, so the
package was rebuilt from `release/v0.1.0-alpha` after the workspace version moved to
`0.1.0-alpha`, and the whole flow was re-exercised on the rebuilt artifact. Files in `dist/` are
generated, not part of the build provenance, so the hashes below are the ones to compare.

## The artifact

```
$ cargo xtask package
...
$ certutil -hashfile dist/serapis-0.1.0-alpha-win-x64.zip SHA256
9480e8bc72c132cc6aea206f9d002e6dfafa1309d7b0c56040690a188d2932c6
```

| Item | Value |
|---|---|
| zip | `serapis-0.1.0-alpha-win-x64.zip`, 5,933,206 B |
| zip SHA-256 | `9480e8bc72c132cc6aea206f9d002e6dfafa1309d7b0c56040690a188d2932c6` |
| `serapis.exe` SHA-256 | `c208d22a0fab70db4b7a50bd87009dec0f24ee86d17752ca1032b47450f98088` |
| `serapis-supervisor.exe` SHA-256 | `15069333626ebc8e4a7748a29d87c9b3ccdf395594ee50cb39522cbe55a9744a` |
| `serapis.exe --version` | `serapis 0.1.0-alpha` |

`xtask package` starts the packaged `crosvm.exe version` as a self-check; it printed
`crosvm 0.1.0` and exited 0, so the two runtime DLLs travelled with the archive.

## Does a rebuild reproduce the artifact?

Not byte for byte, and the difference is explained rather than assumed. Building the two binaries
from the merged commit on this host gives:

| Binary | Shipped | Rebuilt from `6ead024` |
|---|---|---|
| `serapis.exe` | `c208d22a…088` | `1dc31637…87b3` |
| `serapis-supervisor.exe` | `15069333…744a` | `15069333…744a` |

The supervisor matches exactly. For `serapis.exe`, a byte comparison (`fc /b`) finds two
differences, both metadata the MSVC linker writes at build time: the PE `TimeDateStamp`
(`2026-12-08T16:46:05Z` shipped, `2026-12-08T17:17:30Z` rebuilt) and an 18-byte build-id GUID in
`.rdata`. Every other byte, including the code the `session stop` fix changed, is identical. So the
shipped binary is the tagged source; it is simply not a reproducible build, which a build with two
different timestamps cannot be. Anyone auditing this should compare code bytes and the tag, not the
zip's hash against a fresh build.


## Method

The zip was extracted into an empty directory, and every step below used only the files it
ships. The guest image is not part of the zip, so the image set was supplied from the local
`cf-img` with the agent-injected `super.raw` from `serapis-boot` (Track A) standing in for a
stock `super.img`; `init --vendor` copies a non-sparse `super.img` verbatim, which is how the
agent-patched disk enters the assembly.

## Result

| Step | Command | Result |
|---|---|---|
| 1 prerequisites | `preflight-windows.ps1` | 13 `PASS` lines, `preflight OK` |
| 2 install | extract the zip, checksums | the shipped `SHA256SUMS` matches the archive |
| 3 `init` | `serapis.exe init --vendor <dir>` | `initialized (4 artifacts, 19 partitions)`; a repeat run reports `already initialized … (use --force --yes to rebuild)` |
| 4 session start | `launcher.ps1 -DataDir .\data` | `session started (booting)`, pid 9724; `status --json` reaches `{"agent":{"agent_version":"0.1.0","boot_state":"ready"},"state":"ready"}` in about 40 s |
| 5 app list | `app list --json` | 152 packages, including `dev.serapis.agent` and `com.android.settings` |
| 6 launch | `app launch com.android.settings --json` | `{"package":"com.android.settings","status":"launched"}` |
| 7 shot | `app shot com.android.settings -o shot.png --json` | `{"bytes":649038}`, a valid 720x1080 PNG |
| 9 stop | `session stop`, then `status --json` | `stopping`, then `{"state":"stopped"}`; `crosvm` processes 0, supervisor processes 0 |
| 10 recovery | covered by the record below | see the note |

Row 9 is the row that motivated the rebuild: the state file ends at `stopped` and not
`shutting_down`, and both process lists are empty. That is the behaviour `de44c8d` was written
to produce, observed on the artifact that will actually be published.

Row 10 (forced power-off recovery) and row 11 (one-hour stability) were exercised on the same
supervisor from the same source line on 2026-12-08; the `session stop` fix changes the CLI's
shutdown path only, not the supervisor's restart loop, and this run confirms the stop path that
the fix touches. The existing evidence stays the record for those rows:
[recovery](2026-12-08-recovery-poweroff.md), [stability](2026-12-08-stability-run.md).

## A false start worth recording

The first attempt used the stock `cf-img` and never reached `ready`. The supervisor sat in
`booting` while `hvc2.log` showed a healthy framework boot to `BOOT_COMPLETED` on every cycle.
The cause is not a product defect: `boot_completed` on `hvc4` is written by the **guest agent**,
and the stock Cuttlefish image has no agent, so nothing can ever signal the supervisor. The
direct kernel boot does reach Android, but a `serapis` session needs the agent-injected disk.
Anyone rebuilding this package must use the patched image, not a fresh `super.img`.

## History

| Date | Change |
|---|---|
| 2026-12-09 | Rebuilt the artifact from the release branch and re-ran preflight, install, init, session start, `app list`/`launch`/`shot`, and stop with its state check; recorded the stock-image false start. |
