# M1 tools: put the guest agent into the Android images

These tools change the AOSP images the supervisor boots, without `lpunpack`, `lpmake` or an
in-guest install. They were written and used on 2026-12-04/05; the evidence is
[the handshake](../../docs/evidence/2026-12-04-m1-agent-install-handshake.md) and
[the control plane](../../docs/evidence/2026-12-04-m1-control-plane.md). For the remaining M1
work, see [the handoff](../../docs/plans/2026-12-05-m1-handoff.md).

## Reproducible agent image: two halves

The procedure is split because the 12 GiB disk is assembled on Windows and the Linux helper does
not need to move it:

```
Linux / Codespace                                  Windows
tools/m1/build-agent-image.sh                      python tools/m1/assemble_agent_disk.py
  expand super.img                                   verify artifacts.json
  extract system_a, inject the agent                 expand cf-img/super.img -> super.raw
  mkfs.erofs (deterministic)                         find system_a in the LP metadata
  avbtool --salt (deterministic)                     write system_new.img at that offset
  -> system_new.img                                  swap vbmeta_system.img
  -> vbmeta_system.img                               run build_gpt_disk.py
  -> artifacts.json                                  -> gpt-agent.raw
```

`tools/m1/build-agent-image.sh` stops at the artifacts. That keeps a Codespace inside its 32 GiB
disk: the Linux side needs about 14 GiB (`super.raw` 8 GiB, extracted tree and new image ~2 GiB,
toolchain ~4 GiB), while the 12 GiB disk is built where it already has room.

### Linux half

```bash
sudo tools/m1/build-agent-image.sh \
    --vendor /path/to/cf-img \
    --apk serapis-agent-platform.apk \
    --key external/avb/test/data/testkey_rsa4096.pem \
    --salt 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --rollback 1780617600 \
    --source-origin local-user-supplied \
    --out /path/to/artifacts \
    --work /path/to/work            # optional; defaults to a temp dir and is deleted
```

`--source-origin` is required: `self-built-aosp` (also requires `--aosp-tag` and `--build-recipe`), `aosp-ci-mirror` (also requires numeric `--build-id`), `local-user-supplied`, or `aosp-ci-development-only`.
Both `self-built-aosp` and `aosp-ci-mirror` can set `distribution_eligible` to true; mirror builds also need `--aosp-target`, `--upstream-url`, and `--kernel-source` with HTTPS URLs, while local and AOSP CI development inputs remain development-only under `docs/reference/images.md`.

`--salt` and `--rollback` are required. `avbtool` defaults the salt to `/dev/urandom`, so without
it every run produces a different image; the rollback index has no discoverable default and must
match the stock image. Read both from the image set:

```bash
avbtool info_image --image cf-img/vbmeta_system.img
```

The output names the algorithm, the salt and the rollback index of every descriptor; copy the
`Salt` value into `--salt` and the `Rollback Index` into `--rollback`.

The script checks its inputs before doing any work: it needs erofs-utils >= 1.7 (probed through
`mkfs.erofs --help`), a 4096-bit AVB key, a 64-hex-character `--salt`, a decimal `--rollback`,
`system_ext_a` and `product_a` in the LP metadata, and `vbmeta_system.img` in the vendor set for
the stock descriptors. It also refuses an `--out` or `--work` that resolves inside `--vendor`, so
the image set cannot be overwritten.

Free space is sized from the raw size declared in the sparse header (about 4.8 times the sparse
file for the pinned set), not from the sparse file itself: the scratch volume also holds the
extracted partitions and the `cp -a` tree. The signed `vbmeta_system.img` is verified with
`avbtool verify_image` before hand-off, and an image that outgrew its partition is refused.

The script always repacks `product_a` into `product_new.img` from the extracted tree and `product_file_contexts`, and re-signs its hashtree descriptor in `vbmeta_system.img`.
`--overlay-apk APK` installs the APK at `/product/overlay/SerapisDesktopMode/SerapisDesktopMode.apk` in that `product_a` tree before the repack.
`assemble_agent_disk.py` writes `product_new.img` into the `product_a` extent of `super.raw` when the manifest lists it.
Android 17 only scans overlay folders on vendor, odm, oem, product and system_ext, so the system partition cannot carry an overlay APK.

`--file-contexts` is optional: when omitted, the contexts file inside the extracted `system_a` is
copied into `--out` as `plat_file_contexts`, so the hash recorded in the manifest still matches a
file that survives the run.

`--profile FILE` is opt-in and applies the declarative desktop profile to the extracted `system_root` and `product_root` trees after agent/RRO injection and before `mkfs.erofs`.
The initial `tools/m1/desktop-profile.json` removes the seven spike-verified desktop-safe packages (`BasicDreams`, `PhotoTable`, `PrintSpooler`, `PrintRecommendationService`, `WallpaperBackup`, `BuiltInPrintService`, `LiveWallpapersPicker`); its strict deny-list protects the agent, desktop-mode overlay, injected init/permission paths, Settings, SystemUI, WebView, PackageInstaller, PermissionController, launcher fallbacks, core telephony/input packages, and Bluetooth.
Allow-list entries must name a package plus partition-relative paths strictly below `system_root/` or `product_root/`; absolute paths, `..`, symlinks, escapes, empty entries, duplicates, and deny-list collisions are rejected or skipped.
The applier writes a report that records removed, missing, skipped, and applied tuning entries, and the manifest records the profile SHA-256 plus those results.
Tuning is allowlisted separately; the initial desktop profile applies no tuning properties after the spike rejected `debug.sf.nobootanimation=1` for regressing boot-to-ready, and `zram`/`ro.lmk.*` remain inspection-only metadata.

`--compression` selects `lz4`, `lz4hc,9` (default), or `lz4hc,12`; the script rejects any other value and records it in the manifest.
The deterministic environment pins `LC_ALL=C`, `TZ=UTC`, and `umask 022` in addition to the `mkfs.erofs` and `avbtool` flags below.

The optional `--build-id`, `--ci-branch`, and `--kernel-version` flags record where the image set came from; `aosp-ci-mirror` additionally uses `--aosp-target`, `--upstream-url`, and `--kernel-source`.
When they are absent the manifest writes `null`, and the kernel banner is still read from `cf-img` when the file `kernel_version.txt` exists.
The required `--source-origin` and its optional `--aosp-tag`/`--build-recipe` or `--aosp-target`/`--upstream-url`/`--kernel-source` mirror fields are recorded under `provenance` in `artifacts.json`.
For `aosp-ci-mirror`, `artifacts.json` records `aosp_build_id`, `aosp_target`, `upstream_url`, `kernel_source`, and optional `ci_branch`; `distribution_eligible` is true only when all required mirror fields are complete and the URLs use HTTPS.

Determinism comes from documented flags:

| Tool | Flag | Where it comes from |
|---|---|---|
| `mkfs.erofs` | `-T 0` | "a UNIX timestamp for image creation time for reproducible builds" (`mkfs.erofs.1`) |
| `mkfs.erofs` | `--all-time` | "set all files to the fixed timestamp", the documented default with `-T`, stated explicitly |
| `mkfs.erofs` | `-U clear` | "clear the file system UUID" (`mkfs.erofs.1`) |
| `mkfs.erofs` | `-L system` | kept on purpose: the guest looks the partition up by label |
| `mkfs.erofs` | `-z lz4\|lz4hc,9\|lz4hc,12` | selected compression; changed only through `--compression` and recorded in the manifest |
| environment | `LC_ALL=C`, `TZ=UTC`, `umask 022` | keeps locale, timezone, and copied-tree modes pinned |
| `avbtool` | `--salt <hex>` | the `add_hashtree_footer` path reads `/dev/urandom` when `--salt` is absent (`avbtool.py`) |

**One known non-determinism:** `vbmeta_system.img` is signed, and the RSA padding is randomised, so the file hash can differ between runs with identical inputs.
Audit a rebuild with `avbtool info_image` (descriptors, salt, rollback index), not by comparing the file hash.
The manifest records this under `caveats`.

`artifacts.json` records the input `super.img` hash, the SHA-256 of both outputs, the tool versions, the deterministic parameters, the guest provenance, and the required `source_origin` provenance block.
Pass `--build-id`, `--ci-branch` and `--kernel-version` if you have them; otherwise they are written as `null` rather than guessed.

### Windows half

```powershell
python tools\m1\assemble_agent_disk.py `
    --artifacts D:\images\agent-artifacts `
    --vendor    D:\images\cf-img `
    --work      D:\images\agent-build `
    --out       D:\images\agent-build\gpt-agent.raw
```

The script refuses to run when `--work` or `--out` is inside the repository or inside the vendor
image set, and refuses an `--out` that resolves to its own scratch `super.raw`, to anything in
`--artifacts`, or to anything in the work overlay: the GPT builder truncates `--out` before it
reads those files, so each of those choices would destroy an input. It requires both
`system_new.img` and `vbmeta_system.img` in the manifest rather than trusting whatever keys are
present, verifies each artifact against `artifacts.json`, reads the `system_a` offset from the LP
metadata (it is never hard-coded), and fails if the offset disagrees with the manifest.

`super.img` is preferred over a `super.raw` in `--vendor`, because `artifacts.json` only records a
hash for the sparse file; a leftover `super.raw` from an earlier extraction therefore cannot
silently shadow the verified input.

### Required checklist

1. `gh codespace cp -e 'remote:.../artifacts/*' -r local-artifacts/`
2. Run the Windows half; it verifies SHA-256 against `artifacts.json` before writing anything.
3. Store `gpt-agent.raw` in a personal location **outside** the repository.
4. Only then delete the Codespace.

Deleting first has cost the project once already: the only Track A image was built in a Codespace
that was deleted afterwards, so the image had to be rebuilt from scratch to test audio.

## Tests

`tools/m1` has standard-library tests for the sparse expansion, the manifest, the artifact and offset checks, the vbmeta slot, and the desktop profile validator/applier.
Run them from the repository root:

    python -m unittest discover -s tools/m1 -v

## `lp_tool.py`

Reads the Android super (LP) metadata and extracts a logical partition. `lpunpack` is not
packaged, so this parses the geometry and the primary metadata directly. The pinned image has
two geometry copies before the metadata, so the metadata base is `0x3000`.

    python3 tools/m1/lp_tool.py super.raw --list
    python3 tools/m1/lp_tool.py super.raw --extract system_a --out system_a.img

## `expand_super.py`

Expands an Android sparse image to raw using only the standard library, so the Linux half does
not need `simg2img`. It mirrors `serapis_hypervisor::image::expand_sparse`, which the same
conversion goes through on the Windows side.

    python3 tools/m1/expand_super.py super.img super.raw

## `inject_initrd.py`

Adds a file to the initramfs (`--add NAME=PATH`) and/or a line to its bootconfig
(`--bootconfig-add LINE`). It rebuilds the cpio, re-gzips it, and re-appends the bootconfig
with the padding and checksum recomputed for the new length.

    python3 tools/m1/inject_initrd.py \
        --initramfs initramfs.img \
        --add "serapis-agent.apk=serapis-agent-platform.apk" \
        --bootconfig-add androidboot.selinux=permissive \
        --out initramfs-agent.img

## Build and sign the agent

The agent is the Gradle project in `guest/agent`. Build the debug APK, then sign it with the
AOSP test platform key, so PackageManager gives it the `android.uid.system` uid (the manifest
also declares `android:sharedUserId="android.uid.system"`).

    cd guest/agent
    gradle -q assembleDebug
    apk=build/outputs/apk/debug/serapis-agent-debug.apk

    curl -fsSL -o platform.pk8 \
        https://raw.githubusercontent.com/aosp-mirror/platform_build/master/target/product/security/platform.pk8
    curl -fsSL -o platform.x509.pem \
        https://raw.githubusercontent.com/aosp-mirror/platform_build/master/target/product/security/platform.x509.pem
    apksigner sign --key platform.pk8 --cert platform.x509.pem \
        --out serapis-agent-platform.apk "$apk"

The pipeline below expects that signed file.

## Notes that cost time

| Finding | Rule |
|---|---|
| `fsck.erofs --extract` drops `security.selinux` | copy the tree with `cp -a` from a loop mount |
| `mkfs.erofs` must run as root | the tree keeps its owners only then |
| `android:sharedUserId` on `<application>` is ignored | it belongs on `<manifest>` |
| `make_vbmeta_image` writes a short file | pad it to 65536 bytes before the composite |
| the transfer console port is not a free port | the guest reserves `hvc16`; the agent uses `hvc3`/`hvc4` |
| a virtio-console port is a tty | the agent holds its fds open in raw mode (`stty raw`) |
| `avbtool` salts with `/dev/urandom` | always pass `--salt <hex>` for a reproducible image |
| the LP metadata offset changes with the image set | read it, never hard-code it |
| a privileged permission stops `system_server` at boot | install a `privapp-permissions` allowlist entry for it (`tools/m1/privapp-permissions-serapis.xml`) |
