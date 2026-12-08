# Track A: the guest agent is built, injected and verified

Date: 2026-12-08
Goal: build the Kotlin guest agent on a Linux host, inject it into the Android image, and prove a
real `serapis status` from the guest (Windows alpha Track A,
[remaining-alpha](../plans/2026-12-07-windows-remaining-alpha.md)).

## Build host

A GitHub Codespace on `main` (`standardLinux32gb`, 4-core, Ubuntu 24.04.5), deleted after the run.
Toolchain installed there: JDK 17, Gradle 8.14.3, Android SDK platform 35 + build-tools 35.0.0,
`erofs-utils` 1.7.1 (`mkfs.erofs`), `avbtool` 1.3.0.

## Agent build and signing

`gradle --no-daemon assembleDebug` produced `serapis-agent-debug.apk` (2,370,449 B), signed with the
AOSP platform key (`apksigner`, signer `CN=Android`) to `serapis-agent-platform.apk`
(2,376,901 B). The APK carries the 2026-12-08 fixes (non-throwing `Shell.run`, device-protected
staging, the `hvc3` open retry).

## Offline injection

- `super.img` (sparse, 1,806,374,236 B) expanded with `simg2img` to `super.raw`
  (8,589,934,592 B).
- LP metadata (`tools/m1/lp_tool.py --list`): `system_a` at sector 573440, 1,865,400 sectors
  (955,084,800 B).
- Extracted `system_a`, `system_ext_a`, `product_a`; loop-mounted `system_a` and copied the tree
  with `cp -a` (labels preserved); added
  `/system/priv-app/SerapisAgent/serapis-agent.apk` and
  `/system/etc/init/serapis-hvc.rc` (chmod 0666 `/dev/hvc3`, `/dev/hvc4`).
- `mkfs.erofs -b 4096 -zlz4hc,9 --file-contexts ...` produced `system_new.img` (732,815,360 B);
  `avbtool add_hashtree_footer` padded it to 955,084,800 B (the partition size); `avbtool
  make_vbmeta_image` re-signed `vbmeta_system` with the AOSP test AVB key
  (sha1 `2597c218aae470a130f61162feaae70afd97f011`), rollback index 1780617600, padded to 65,536 B.

## Local assembly and boot

Windows 10 22H2, WHPX, crosvm `80376d9` from `src/crosvm/target/release/crosvm.exe`.

- `system_new.img` written into the local `super.raw` at sector 573440; `cf-img/vbmeta_system.img`
  replaced with the re-signed one.
- `tools/m0/build_gpt_disk.py` built `gpt-agent.raw` (12,884,901,888 B, 19 partitions, including
  `frp`).
- The initramfs gained `androidboot.selinux=permissive`
  (`tools/m1/inject_initrd.py`), needed for the agent's `/dev/hvc3` access.

## Result

```
$ serapis --data-dir <data> status --json
{"agent":{"agent_version":"0.1.0","boot_state":"ready"},"pid":5512,"state":"ready"}
```

The guest booted, the agent answered the handshake and `get_status`.
`serapis app shot com.android.settings --output shot.png --json` returned `{"bytes":649087}` and a
valid 720x1080 PNG.

## Gaps found

| Item | Status |
|---|---|
| `serapis app list --json` | not implemented (`App { command: List }`) |
| `serapis session stop` (graceful, state ready) | **fixed 2026-12-08**: the supervisor now `taskkill /T /F`s the crosvm process tree instead of `Child::kill`ing only the primary; re-tested live and no crosvm remains after a graceful stop (row 9) |
| `androidboot.selinux=permissive` | required for the agent; the default bootconfig does not set it |

## History

| Date | Change |
|---|---|
| 2026-12-08 | Agent built on a Codespace, injected, and verified against the real guest; `status` and `app shot` pass. |
