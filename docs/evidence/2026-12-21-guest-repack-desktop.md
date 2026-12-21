# Windows: guest image repack provenance, EROFS compression, and desktop profile (ADR-0025)

| Item | Value |
|---|---|
| date | 2026-12-21 |
| host | Windows 10 Pro 22H2 (build 19045), Intel Core i5-8350U (4c/8t), 7.84 GiB RAM, Intel UHD Graphics 620; WHPX |
| driver version | 31.0.101.2141 |
| guest image | build `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug`, Android 17 |
| guest kernel | `Linux version 6.12.74-android16-6-g3ec022196c4e-ab15076761` |
| crosvm | pin `80376d9fc557e3d6a43de84f43a93e49e535d5dd` with patches `0001` through `0004`; SHA-256 `6a5b29cb441ea8347496fdeb99901c2f5fb1eb7d0d4c8b424839bdacdc390129` |
| profile | `tools/m1/desktop-profile.json`, SHA-256 `ba68c97fd9bff23c0554c5d9189a715384d5c364aedb671ad5cd9f089a6d7862` |
| candidate disk | full `gpt.raw` copy SHA-256 `829a0dd438e7014d0c68e489f5ca2f43d3827aa159c2cd6366f0a5ad485bce31` |
| baseline `system_new.img` | 955,084,800 B, SHA-256 `a70b41a15ad298e899132789b4989f07ffd0d686e90119a5318c726c66c0e8d5` |
| baseline `product_new.img` | 292,118,528 B, SHA-256 `6985bf73ecb6c8eee84747357f75cecde01af3323deccbccee8c1dd24d3f3fad` |
| baseline `vbmeta_system.img` | 65,536 B, SHA-256 `bbd2417d6017a6438e9f4643c7aec54434e1c915440a90efca5ac1cc121fb7cb` |
| pristine `gpt-agent.raw` | 12,884,901,888 B, SHA-256 `6ad9dba6748e905dea086124478f5439e6840e7883a7b4c1960b8f33a9c96498` (unchanged before/after) |

Paths are placeholders: `<build-dir>`, `<session-dir>`, `<temp-dir>`, `<vendor-dir>`.

## Scope and safety

The spike ran on temporary scratch copies only.
No file in `<build-dir>/m3-task7/` was modified, the pristine `gpt-agent.raw` stayed read-only and hash-verified before and after, and all temporary disk copies, extracted trees, artifacts, and session directories were deleted after measurements.
Free space on `C:` was 55.29 GiB before the run, above the 25 GiB floor.

## Spike A: pre-AVB EROFS compression matrix

Command pattern (run as root on the same extracted `system_root` and `product_root` trees; `LC_ALL=C TZ=UTC umask 022`, `-b 4096 -T 0 --all-time -U clear`, system `-L system`, product without `-L`):

```text
mkfs.erofs -b 4096 -z <compression> -T 0 --all-time -U clear [-L system] \
    --file-contexts=<contexts> <out>.img <root>
```

| Partition | Compression | Pre-AVB bytes | Seconds |
|---|---|---:|---:|
| system | `lz4hc,9` | 732,790,784 | 8.253 |
| system | `lz4hc,12` | 731,897,856 | 20.238 |
| system | `lz4` | 787,337,216 | 3.690 |
| product | `lz4hc,9` | 286,564,352 | 2.032 |
| product | `lz4hc,12` | 286,302,208 | 6.658 |
| product | `lz4` | 308,953,088 | 0.581 |

The current `lz4hc,9` output exactly matched the baseline AVB descriptor image sizes (732,790,784 B system and 286,564,352 B product).
`lz4hc,12` saved 892,928 B on system (0.122%) and 262,144 B on product (0.0915%), 1,155,072 B combined (0.113% of 1,019,355,136 B), below the >=2% decision gate.
`lz4` increased system by 54,546,432 B (7.44%) and product by 22,388,736 B (7.81%).
**Winner: `lz4hc,9` retained.** Scratch `.img` outputs were deleted immediately after each measurement.

The final profile candidate's pre-AVB outputs were 727,785,472 B system and 286,097,408 B product, with `vbmeta_system.img` 65,536 B; `avbtool verify_image` passed and the assembled candidate disk was 12,884,901,888 B.

## Spike B: desktop profile, verified removals, and runtime checks

Exact package-to-path mapping was verified with `aapt2 dump packagename` against the extracted M3 trees.
The initial profile was conservative and removed nothing; the final profile adds only these seven verified removals:

| Package | Partition-relative paths |
|---|---|
| `com.android.dreams.basic` | `system_root/system/app/BasicDreams` |
| `com.android.dreams.phototable` | `product_root/app/PhotoTable` |
| `com.android.printspooler` | `system_root/system/app/PrintSpooler` |
| `com.android.printservice.recommendation` | `system_root/system/app/PrintRecommendationService` |
| `com.android.wallpaperbackup` | `system_root/system/app/WallpaperBackup` |
| `com.android.bips` | `system_root/system/priv-app/BuiltInPrintService` |
| `com.android.wallpaper.livepicker` | `system_root/system/priv-app/LiveWallpapersPicker` |

`com.android.bluetooth` was not removed and remains in `deny_packages`.

### Boot-to-ready

Three cold runs were taken for the final removals-only candidate; five cold runs were taken for baseline because host timing varied, and all samples are reported.

| Sample | Baseline boot-to-ready ms | Final candidate boot-to-ready ms |
|---|---:|---:|
| 1 | 42,194.9 | 39,853.8 |
| 2 | 45,433.5 | 39,540.3 |
| 3 | 50,568.2 | 39,683.3 |
| 4 | 52,661.8 | not run |
| 5 | 40,603.7 | not run |
| median | 45,433.5 | 39,683.3 |

The final candidate median is 12.65% lower than baseline median (39,683.3 ms versus 45,433.5 ms); no boot regression gate is violated.

A first candidate also applied the low-risk tuning property `debug.sf.nobootanimation=1`.
It was rejected after five measured runs regressed boot-to-ready to 67,716.4 / 70,552.8 / 56,554.3 / 64,044.6 / 53,953.8 ms (median 64,044.6 ms versus baseline 45,433.5 ms).
The property was removed from `tuning.properties` and the final profile applies no tuning properties; the final candidate was rebuilt and measured without it.

### Idle memory (60 s post-ready)

Host memory is the sum of `crosvm` and `serapis-supervisor` processes; guest memory is `serapis dev stats --json` `mem_avail_kb`.

| Measure | Baseline | Final candidate | Delta |
|---|---:|---:|---:|
| host working set | 4,367,626,240 B | 4,367,392,768 B | -233,472 B (-0.005%) |
| host private bytes | 143,794,176 B | 142,385,152 B | -1,409,024 B (-0.98%) |
| guest `mem_avail_kb` | 1,626,364 | 1,688,036 | +61,672 (+3.79%) |
| guest `surface_layers` | 67 | 67 | 0 |

### App-list delta

`serapis app list --json` returned 153 packages baseline and 146 final candidate.
Baseline minus candidate is exactly the seven allow-listed packages: `com.android.bips`, `com.android.dreams.basic`, `com.android.dreams.phototable`, `com.android.printservice.recommendation`, `com.android.printspooler`, `com.android.wallpaper.livepicker`, `com.android.wallpaperbackup`.
Candidate minus baseline is empty; every deny-list package present on baseline remains present on the candidate.

### Core app screenshots

All three packages launched and stopped with exit 0; screenshots are 720x1080 non-black captures.

| Package | Baseline PNG bytes | Baseline non-black | Candidate PNG bytes | Candidate non-black |
|---|---:|---:|---:|---:|
| `com.android.settings` | 651,039 | 0.9991 | 649,251 | 0.9991 |
| `com.android.gallery3d` | 651,709 | 0.9991 | 650,958 | 0.9991 |
| `com.android.deskclock` | 651,709 | 0.9991 | 650,958 | 0.9991 |

### Crash and crosvm log checks

| Check | Baseline | Final candidate |
|---|---:|---:|
| `hvc2.log` bytes | 4,838,406 | 4,771,357 |
| `am_crash` lines | 3 (`com.android.bluetooth` only) | 3 (`com.android.bluetooth` only) |
| SystemUI crash lines | 0 | 0 |
| SystemUI fatal lines | 0 | 0 |
| `crosvm.err.log` bytes | 19,673 | 19,658 |
| `error receiving events` lines | 0 | 0 |

### WindowBridge two-window check

`tools/m3/window-bridge-probe.ps1` ran against the final candidate disk copy with `-DisplayId 2 -LaunchPackage com.android.settings`.
It produced two visible `CROSVM_1` windows: 900x1350 (window #0, non-black 0.5112 before / 0.5112 after) and 670x1200 (window #1, non-black 0.5743 before / 0.5740 after).
One host swipe unlocked the keyguard, Settings launched on display 2 as task 11, `WINDOWBRIDGE: launched display=2 package=com.android.settings task=11` was logged, `error` was null, `leftover_after_stop` was 0, and the probe session directory was removed.
The probe's copied `hvc2.log` had 0 `am_crash`/`am_anr` lines and 0 SystemUI crash lines.

### Baseline zram and `ro.lmk.*` inspection

Read-only hvc0/hvc2 log inspection from baseline and candidate boots showed zram was already active:
Baseline boot kernel log had `[3.428439] zram: Added device: zram0`, `zram0: detected capacity change from 0 to 4563984`, and `Adding 2281988k swap on /dev/block/zram0. Priority:-2`.
Candidate boot kernel log had `zram: Added device: zram0`, `zram0: detected capacity change from 0 to 4563976`, and `Adding 2281984k swap on /dev/block/zram0. Priority:-2`.
No zram sizing change was applied because the guest already configures about 2.18 GiB of swap at boot.

`ro.lmk.*` property names appear in `/system/etc/selinux/plat_property_contexts`, and hvc2 logs show `ActivityManager: Connection with lmkd established`, but no explicit `ro.lmk.*` override values are present in the extracted `system`/`product` `build.prop` files.
`serapis dev adb` returned `not implemented: Dev { command: Adb }`, so a live guest `/proc/swaps`, `/sys/block/zram0/*`, or `getprop` dump could not be queried from the host; zram runtime facts above come from the kernel and logcat console logs, and no `ro.lmk.*` tuning was applied.

## Cleanup

All session directories, copied disks, candidate disks, extracted trees, artifacts, temporary APK inspection copies, and WSL scratch trees created for the spike were removed; 0 `crosvm`/`serapis*` processes remained.
The pristine `gpt-agent.raw` SHA-256 re-checked as `6ad9dba6748e905dea086124478f5439e6840e7883a7b4c1960b8f33a9c96498`, and the final unit test run passed 104 tests.

## Limits

- The live property dump for `ro.lmk.*` and `/proc/swaps` is blocked by the unimplemented `serapis dev adb` command; no tuning change depends on it.
- Boot-to-ready varies with host activity; five baseline and three final candidate runs are reported rather than a single sample.
- The spike used one Windows 10 host and one temporary disk copy per run; it did not test a second machine or a 30-minute soak.

## History

| Date | Change |
|---|---|
| 2026-12-21 | Initial tooling evidence: provenance/profile guard rails and deterministic EROFS contract verified by unit tests; runtime spike deferred. |
| 2026-12-21 | Spike executed: `lz4hc,9` retained, seven debloat removals verified, tuning property `debug.sf.nobootanimation=1` rejected after boot regression, runtime checks and cleanup recorded; ADR-0025 promoted to Accepted. |
