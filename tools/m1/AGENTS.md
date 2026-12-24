# tools/m1/AGENTS.md

Image repack tools: put the platform-signed guest agent and the desktop-mode RRO into the pinned AOSP images without `lpunpack`, `lpmake` or an in-guest install.

## Commands

```bash
# Linux half (WSL or Codespace), run as root from the repo root:
sudo tools/m1/build-agent-image.sh --vendor <vendor-dir> --apk <build-dir>/serapis-agent-platform.apk \
    --key external/avb/test/data/testkey_rsa4096.pem --salt <hex> --rollback <decimal> \
    --source-origin local-user-supplied \
    --profile tools/m1/desktop-profile.json \
    --out <build-dir>/artifacts --work <temp-dir>
```

```powershell
# Windows half:
python tools\m1\assemble_agent_disk.py --artifacts <build-dir>\artifacts --vendor <vendor-dir> `
    --work <build-dir>\work --out <build-dir>\gpt-agent.raw
python -m unittest discover -s tools/m1 -v
```

Full procedure, flags and hashes: `tools/m1/README.md`.

## Traps

- Android 17 never scans `/system/overlay` (`PackagePartitions` marks system `containsOverlay=false`); overlays go in `product_a` at `/product/overlay` and the system partition cannot carry them.
- `erofs-utils` 1.9.4 is required for `mkfs.erofs -T 0 --all-time -U clear`; older versions fail the script's own `--help` probe.
  These flags plus `-L system` and `avbtool --salt` are the reproducibility contract.
- `vbmeta_system.img` descriptors are re-signed in the same run; `make_vbmeta_image` output is padded to 65536 bytes.
  The RSA signature is randomised, so audit a rebuild with `avbtool info_image`, not the file hash.
- Read the LP metadata offset and `system_a` offset with `lp_tool.py`/the script; never hard-code an offset that moves with the image set.
- A repacked partition must be a single linear extent in the LP metadata; the script refuses `product_a is not a single linear extent`.
- `assemble_agent_disk.py` runs on Windows and refuses `--work` or `--out` inside the repo or `--vendor`, or on any input path.
  Never point `--out` at `super.raw` or `artifacts/`.
- Copy `artifacts/*` and the resulting `gpt-agent.raw` off the build location before deleting scratch or a Codespace.
  Keep exactly one 12.88 GB `gpt-agent.raw`; delete a throwaway copy after comparing its hash.
- Extract with a loop mount plus `cp -a`; `fsck.erofs --extract` drops `security.selinux`.
- `mkfs.erofs` must run as root or the extracted tree loses its owners.
- `--source-origin` is required: `self-built-aosp` with `--aosp-tag` and `--build-recipe`, or `aosp-ci-mirror` with numeric `--build-id` plus complete HTTPS `--aosp-target`, `--upstream-url`, and GPL-2.0 `--kernel-source`, is `distribution_eligible`; local and AOSP CI development inputs are development-only.
- `--profile` is opt-in and runs after agent/RRO injection and before `mkfs.erofs`; the profile deny-list protects the agent, desktop overlay, injected paths, Settings, SystemUI, WebView, PackageInstaller, PermissionController, launcher, telephony/input stubs and Bluetooth.
- Allowed compression values are `lz4`, `lz4hc,9` (default), and `lz4hc,12`; keep `LC_ALL=C`, `TZ=UTC`, `umask 022`, `-T 0 --all-time -U clear` and the label/contexts rules unchanged.
