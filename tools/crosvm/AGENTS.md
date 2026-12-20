# tools/crosvm/AGENTS.md

Out-of-tree patches applied to the pinned crosvm tree; crosvm sources here are BSD-3-Clause, not Apache-2.0.

## Commands

```text
git -C <crosvm-dir> checkout 80376d9fc557e3d6a43de84f43a93e49e535d5dd
git -C <crosvm-dir> apply --check <repo>/tools/crosvm/0001-windows-2d-presenter-followup.patch
git -C <crosvm-dir> apply <repo>/tools/crosvm/0001-windows-2d-presenter-followup.patch
git -C <crosvm-dir> apply --check <repo>/tools/crosvm/0002-windows-multi-display.patch
git -C <crosvm-dir> apply <repo>/tools/crosvm/0002-windows-multi-display.patch
git -C <crosvm-dir> apply --check <repo>/tools/crosvm/0003-windows-per-scanout-touch-device.patch
git -C <crosvm-dir> apply <repo>/tools/crosvm/0003-windows-per-scanout-touch-device.patch
git -C <crosvm-dir> apply --check <repo>/tools/crosvm/0004-windows-virtio-input-nonblocking-read.patch
git -C <crosvm-dir> apply <repo>/tools/crosvm/0004-windows-virtio-input-nonblocking-read.patch
git -C <crosvm-dir> status --porcelain
```

Build in `<crosvm-dir>` with the command in `tools/crosvm/README.md`; copy `crosvm.exe` plus the four DLLs beside it to `<build-dir>`, then reset the tree and delete `<crosvm-dir>/target/`.

## Traps

- Pin `80376d9`: `0001` is self-contained and `0002` and `0003` are deltas applied in order on top of it.
- A clean `git status --porcelain` after `--check` proves the check did not mutate the tree.
- Only the `2d` backend initialises on Windows; `3d` and `gfxstream` fail at rutabaga init and no Vulkan/D3D/DXGI runtime is imported.
- The build uses `-Dclippy::undocumented_unsafe_blocks`: every `unsafe` block and lifetime extension carries a `// SAFETY:` comment.
- The present thread makes no GDI calls; `SurfaceWin` paints only on the WndProc thread.
- Patches add no crate and do not change `Cargo.toml` or the lock file.
- `crosvm.exe` hashes are toolchain-dependent; record the two numbers from `tools/crosvm/README.md`, never leave the binary in the repo.
- A new patch or a re-pin needs explicit user approval and a new ADR reference.
