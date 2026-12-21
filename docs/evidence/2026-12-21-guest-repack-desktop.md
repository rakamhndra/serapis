# Windows: guest image repack provenance and desktop profile (ADR-0025)

| Item | Value |
|---|---|
| date | 2026-12-21 |
| host | Windows 10 Pro 22H2 (build 19045), Intel Core i5-8350U (4c/8t), 7.84 GiB RAM, Intel UHD Graphics 620; WHPX |
| driver version | 31.0.101.2141 |
| guest image | build `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug`, Android 17 |
| guest kernel | `Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761` |
| crosvm | pin `80376d9fc557e3d6a43de84f43a93e49e535d5dd` with patches `0001` through `0004` (runtime spike not run in this PR) |
| profile | `tools/m1/desktop-profile.json`, SHA-256 `2d4c529d8b5d42775b9e34647dbccd4f27ea9013f6f4531c73193627f271a0a8` |
| baseline `system_new.img` | 955,084,800 B, SHA-256 `a70b41a15ad298e899132789b4989f07ffd0d686e90119a5318c726c66c0e8d5` |
| baseline `product_new.img` | 292,118,528 B, SHA-256 `6985bf73ecb6c8eee84747357f75cecde01af3323deccbccee8c1dd24d3f3fad` |
| baseline `vbmeta_system.img` | 65,536 B, SHA-256 `bbd2417d6017a6438e9f4643c7aec54434e1c915440a90efca5ac1cc121fb7cb` |
| pristine `gpt-agent.raw` | 12,884,901,888 B, SHA-256 `6ad9dba6748e905dea086124478f5439e6840e7883a7b4c1960b8f33a9c96498` (not modified) |

Paths are placeholders: `<build-dir>`, `<session-dir>`, `<temp-dir>`, `<vendor-dir>`.

## Scope of this evidence file

This PR lands the ADR-0025 tooling and guard rails: mandatory `source_origin` provenance, deterministic `mkfs.erofs` environment and compression selector, the opt-in declarative desktop profile, and manifest recording.
The runtime compression/debloat spike is **deferred**; no VM was booted, no image was repacked, no `<build-dir>` file was modified, and no throwaway disk copy was created in this PR.

## Read-only baseline measurements

Measured from the existing `<build-dir>/m3-task7/artifacts` directory without writing to it:

| File | Bytes |
|---|---:|
| `artifacts/system_new.img` | 955,084,800 |
| `artifacts/product_new.img` | 292,118,528 |
| `artifacts/vbmeta_system.img` | 65,536 |
| `artifacts/artifacts.json` | 3,459 |
| `artifacts/plat_file_contexts` | 50,849 |
| `gpt-agent.raw` | 12,884,901,888 |

Baseline `artifacts.json` determinism records `mkfs.erofs (erofs-utils) 1.9.4`, compression `lz4hc,9`, block size `4096`, mtime `0`, `all_time: true`, UUID cleared, and label `system`.
Because AVB pads both repacked images to their partition sizes, the final artifact byte counts above are not the pre-AVB EROFS sizes; the pending spike must compare pre-AVB `mkfs.erofs` outputs.

## Tooling checks performed

```text
Command: python -m unittest discover -s tools/m1 -v
Result: 104 tests, OK

Command: python tools/m1/image_profile.py validate --profile tools/m1/desktop-profile.json
Output: profile OK: desktop sha256=2d4c529d8b5d42775b9e34647dbccd4f27ea9013f6f4531c73193627f271a0a8
```

The initial window `desktop-profile.json` removes no packages (`remove` and `remove_apex` are empty), denies the required protected packages and injected paths, and contains only `debug.sf.nobootanimation=1` as an applied tuning property with `zram` and `ro.lmk.*` marked as inspection-only.

## Pending runtime spike

The following checks remain pending and are the acceptance gate for changing ADR-0025 from Proposed to Accepted:

- Compare pre-AVB `mkfs.erofs` sizes and build times for `lz4`, `lz4hc,9`, and `lz4hc,12` on the same extracted tree.
- Boot a temporary copy of the disk to measure boot-to-ready, idle guest/host memory, and `crosvm.err.log` cleanliness.
- Compare `app list` before and after adding verified allow-list entries, keeping every deny-list package present.
- Re-run `WindowBridge`, Settings, Gallery2, and DeskClock launches and confirm 0 SystemUI crashes and 0 `error receiving events` lines with patch `0004`.
- Confirm the pristine `gpt-agent.raw` SHA-256 stays `6ad9dba6...c96498` and delete the throwaway copy afterward.

## History

| Date | Change |
|---|---|
| 2026-12-21 | Initial tooling evidence: provenance/profile guard rails and deterministic EROFS contract verified by unit tests; runtime spike deferred. |
