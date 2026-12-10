# M1 agent image: a directory mode stopped the agent, and the shipped disk reaches `ready`

| Item | Value |
|---|---|
| date | 2026-12-10 |
| host (build) | GitHub Codespace, Ubuntu 24.04, `standardLinux32gb` |
| host (assembly) | Windows 10 Pro 22H2 (build 19045), Intel Core i5-8350U, 7.8 GB, Intel UHD 620; WHPX |
| image build ID | `16968706` |
| kernel banner | `Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761` |
| `mkfs.erofs` | `mkfs.erofs (erofs-utils) 1.8.2`, built `--with-selinux` |
| `avbtool` | `avbtool 1.3.0` |
| python (build host) | 3.14.2 |

## Why this run exists

`tools/m1/build-agent-image.sh` had only ever been exercised on one host. This run executed the
whole two-half procedure for real — Linux build, artifact download, Windows assembly — and
checked that the resulting `gpt-agent.raw` boots the guest to `status --json` = `ready`. It did
not, and the reason was a file mode rather than anything in the guest. The failure, its cause,
and the repair are below; the reported artifact is the repaired one.

## The artifact

`gpt-agent.raw` was assembled on Windows from the Linux half's artifacts by
`tools/m1/assemble_agent_disk.py`.

| Item | Value |
|---|---|
| `gpt-agent.raw` | 12,884,901,888 B, 19 partitions |
| `gpt-agent.raw` SHA-256 | `c6ca22f616944c8be1c78942f7c7cb86e28c512b3f404437e740ca7cd6e7f31e` |
| `system_new.img` | 955,084,800 B, `2b153574bb09310b8f49c639019383b8c49c6feedea6870ea00d42a550e98318` |
| `vbmeta_system.img` | 65,536 B, `22caa80813cf2305f03ed956af182bf3f29fbb32b5ed9a81cdf785a4f15fa46c` |
| `plat_file_contexts` | 50,849 B, `bc6f2ee366442c84221049130b8052578f1d9873cfac8d40f90efacd76521d96` |
| `serapis-agent-platform.apk` | 2,376,901 B, `fd23cfece37f56d10841a80fadab3c68e53e21550f80d3db996982f07e579981` |
| input `super.img` | 1,806,374,236 B, `f3089d952ac60defec0e51b06fce122b885d143b7f4cc5adc14bcd256cd75280` |

`artifacts.json` carries the same hashes; its own digest at the time of the run was
`42fbaccaab077c4432812e294b556fda736f6c536c68777c7dafd76e91cb5572` before the repair recorded
below, and the two artifact entries were updated with it. The manifest also gained a `caveats`
entry naming the repair, so an auditor reading the file sees it without needing this document.

## The failure: four boots that never handed over

The first assembled disk booted Android to `system_server` and died 89 s into the guest's uptime.
The supervisor's boot budget is 90 s (`crates/serapis-supervisor/src/run.rs`,
`boot_timeout: Duration::from_secs(90)`), so the fatal state was a timeout, but the timeout was
the symptom. The guest log repeated the same three lines on each of four boots:

```
W ziparchive: Unable to open '/system/priv-app/SerapisAgent/serapis-agent.apk': Permission denied
E system_server: Failed to open APK '/system/priv-app/SerapisAgent/serapis-agent.apk': I/O error
W PackageManager: Failed to parse /system/priv-app/SerapisAgent: Failed to parse /system/priv-app/SerapisAgent/serapis-agent.apk
```

The kernel was fine: `virtio_blk virtio0: [vda] 25165824 512-byte logical blocks` and all nineteen
partitions enumerated as `vda1` … `vda19`. Android was fine: `SurfaceFlinger: Boot is finished` and
`keystore2: wait_for_boot_completed done` appear in the same log. The agent simply never existed as
a package, so `BootReceiver` never ran, the `/dev/hvc3` handshake never happened, and the
supervisor could only conclude that boot had failed.

## Root cause: `install -D` inherited the build host's umask

Reading the mode of the injected path straight out of `system_new.img` — erofs metadata is never
compressed, so the inode is readable without mounting — gave this:

| Path | Mode | Owner |
|---|---|---|
| `/system/priv-app/SharedStorageBackup` (stock) | `0755` | `root:root` |
| `/system/priv-app/SerapisAgent/serapis-agent.apk` | `0644` | `root:root` |
| `/system/priv-app/SerapisAgent` (injected) | **`0754`** | `root:root` |

`0754` reads as `rwxr-xr--`. The APK's own mode was correct; its parent directory was not.
`system_server` runs as uid 1000, which is "other" for a `root:root` directory, and "other" had no
execute bit — so it could not traverse the directory at all, and the open failed with `EACCES`.

The builder creates that directory implicitly:

```bash
install -D -m 0644 "$APK" "$WORK/system_root/system/priv-app/SerapisAgent/serapis-agent.apk"
```

`install -D` creates missing parents with `0755 & ~umask`. The build host's umask carried `001`,
so the result was `0754`. `/system/etc/init` escaped the same fate only because the stock image
already contains it: `install -D` had nothing to create, so its mode survived.

This reproduces without a guest. Under `umask 001`, the shipped sequence and the fixed one differ
by one bit, and uid 1000 can tell the difference:

```
$ ( umask 001; install -D -m 0644 serapis-agent.apk \
      old/system/priv-app/SerapisAgent/serapis-agent.apk )
$ stat -c '%a  %n' old/system/priv-app/SerapisAgent
754  old/system/priv-app/SerapisAgent
$ setpriv --reuid=1000 --regid=1000 --clear-groups \
      test -r old/system/priv-app/SerapisAgent/serapis-agent.apk
Permission denied (cannot traverse 0754)

$ ( umask 022
    install -d -m 0755 new/system/priv-app/SerapisAgent
    install -D -m 0644 serapis-agent.apk new/system/priv-app/SerapisAgent/serapis-agent.apk )
$ stat -c '%a  %n' new/system/priv-app/SerapisAgent
755  new/system/priv-app/SerapisAgent
$ setpriv --reuid=1000 --regid=1000 --clear-groups \
      test -r new/system/priv-app/SerapisAgent/serapis-agent.apk
readable
```

## Repairing the artifact, and why a rebuild was not the first move

The other ~955 MB of the image were already correct: extraction, injection, `mkfs.erofs` with the
pinned salt/UUID/mtime and the AVB chain all passed, and the APK recovered from the image hashed
to exactly the value the manifest recorded. Re-extracting the 700 MB tree to rebuild it would have
risked dropping extended attributes such as file capabilities, so the change was confined to the
one field that was wrong:

1. set the directory's `i_mode` from `040754` to `040755` (inode nid 21399328, the `u16` at
   inode offset 4) — one byte of a 12 GiB artifact;
2. truncate the image back to its recorded data size, 732,676,096 B, which removes the old
   hashtree and padding;
3. `avbtool add_hashtree_footer` with the manifest's parameters — partition `system`,
   955,084,800 B, sha256, salt `9c6ea506…20ab6`, rollback `1780617600`, `--do_not_generate_fec`;
4. rebuild `vbmeta_system.img` from the descriptors of `system_new.img`, `system_ext_a.img` and
   `product_a.img` with the AOSP `testkey_rsa4096.pem`, then pad it to the 64 KiB GPT slot.

Every byte outside that field is unchanged, so the result is what a rebuild would have produced had
the directory been `0755` the first time. Verification, resolving each descriptor beside the
vbmeta the way `avbtool` expects:

```
$ avbtool verify_image --image verify/vbmeta_system.img
vbmeta: Successfully verified SHA256_RSA4096 vbmeta struct
product: Successfully verified sha256 hashtree ... for image of 286564352 bytes
system: Successfully verified sha256 hashtree ... for image of 732676096 bytes
system_ext: Successfully verified blake2b-256 hashtree ... for image of 261111808 bytes
```

## Result

The repaired disk was assembled again and booted:

```
$ serapis.exe --data-dir <session-dir> status --json
15:27:23 state=booting
...
15:28:24 state=ready
{"agent":{"agent_version":"0.1.0","boot_state":"ready"},"pid":9356,"state":"ready","updated_ms":1796891303420}
```

`ready` arrived about 65 s after `session start`, inside the 90 s budget; the previous disk could
not have reached it at any point, because the agent was never installed. `session stop` exited 0
and left no `crosvm` or `serapis-supervisor` process behind. The Linux build host was deleted after
the artifacts were downloaded and verified.

## What changed in the repository

`tools/m1/build-agent-image.sh` now pins `umask 022`, creates both injection directories
explicitly, and pins their modes before copying into them:

```bash
umask 022
...
install -d -m 0755 "$WORK/system_root/system/priv-app/SerapisAgent"
install -d -m 0755 "$WORK/system_root/system/etc/init"
chmod 0755 "$WORK/system_root/system/priv-app/SerapisAgent" "$WORK/system_root/system/etc/init"
install -D -m 0644 "$APK" "$WORK/system_root/system/priv-app/SerapisAgent/serapis-agent.apk"
install -D -m 0644 "$REPO_ROOT/tools/m1/serapis-hvc.rc" \
    "$WORK/system_root/system/etc/init/serapis-hvc.rc"
```

The `chmod` is not redundant with `install -d`: `install -d` applies `-m` only to a directory it
creates, so an existing directory would keep whatever mode it already had. An `ocr review` pass
raised exactly that gap; pinning the mode makes the step independent of the state of the tree.

`umask 022` is set for the whole process, not just the injection. That is deliberate: the tree's
modes become guest-visible facts, and the artifacts leave the host for another machine, so neither
should inherit whatever the caller's shell happened to carry. A review pass noted the flip side —
a caller running with `077` will now get `0644` artifacts instead of `0600`. These files are public
build outputs, so the wider mode is the intended one.

`tools/m1/test_build_agent_image.py` reads the script and fails if the umask is not pinned, if any
`install -D` targets a directory that no earlier `install -d -m 0755` created, if that directory is
created with another mode, or if its mode is not pinned with `chmod 0755`. Run against the pre-fix
script it reports three violations:

```
$ python -m unittest discover -s tools/m1 -p "test_*.py"
...
$ python <checker> main:tools/m1/build-agent-image.sh
  - the script must pin the umask with `umask 022`
  - `install -D` writes into .../SerapisAgent/serapis-agent.apk but no
    `install -d -m 0755 .../SerapisAgent` creates it first
  - `install -D` writes into .../etc/init/serapis-hvc.rc but no
    `install -d -m 0755 .../etc/init` creates it first
count = 3
```

The text checker is a proxy for the real thing: it cannot prove a host's umask, only that the
script stopped depending on it. The behavioural demonstration above is the stronger evidence.

## History

| Date | Change |
|---|---|
| 2026-12-10 | First entry. Records the failure, the one-byte repair of the shipped artifact, and the source fix. |
