# tools/m1/AGENTS.md

Image repack tools: put the platform-signed guest agent and the desktop-mode RRO into the pinned AOSP images without `lpunpack`, `lpmake` or an in-guest install.

## Commands

```bash
# Linux half (WSL or Codespace), run as root from the repo root:
sudo tools/m1/build-agent-image.sh --vendor <vendor-dir> --apk <build-dir>/serapis-agent-platform.apk \
    --key external/avb/test/data/testkey_rsa4096.pem --salt <hex> --rollback <decimal> \
    --out <build-dir>/artifacts --work <temp-dir>
```

```powershell
# Windows half:
python tools\m1\assemble_agent_disk.py --artifacts <build-dir>\artifacts --vendor <vendor-dir> `
    --work <build-dir>\work --out <build-dir>\gpt-agent.raw
python -m unittest discover -s tools/m1 -t . -p "test_*.py"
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
