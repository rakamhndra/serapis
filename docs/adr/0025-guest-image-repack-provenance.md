# 0025 - Official guest image repack, provenance, and filesystem

- **Date:** 2026-12-21
- **Status:** Proposed; runtime compression and debloat spike is pending
- **Decides:** input provenance for official images, EROFS retention, deterministic repack flags, opt-in desktop debloat profile, and low-risk image tuning

## Context

The M3 Windows image is a repacked pinned AOSP Cuttlefish set produced by `tools/m1/build-agent-image.sh` and `tools/m1/assemble_agent_disk.py`.
The repack injects the platform-signed guest agent and the `SerapisDesktopMode` RRO into `system_a` and `product_a`, repacks both as deterministic EROFS images, re-signs `vbmeta_system.img` with the AOSP test key, and writes the result outside the repository.
The current M3 artifacts are `system_new.img` 955,084,800 B, `product_new.img` 292,118,528 B, and `vbmeta_system.img` 65,536 B, with `mkfs.erofs 1.9.4` using `lz4hc,9`, block size `4096`, `-T 0 --all-time -U clear` and label `system`.
[`docs/reference/images.md`](../reference/images.md) already states that the official channel may only carry AOSP builds made in-house, with GPL-2.0 kernel sources and build scripts published, while third-party AOSP CI artifacts are local-development-only and Google-signed or GApps builds never enter the official channel.
The [post-alpha reference audit](../research/2026-12-20-post-alpha-reference-audit.md) names DSA's `make-image.py` as a behavior reference for app removal, HAL APEX reduction, zram and memory tuning, but DSA takes Google CI Cuttlefish inputs; that provenance must not be copied into Serapis's official channel.
`tools/m1` currently has no app-removal policy, no declared profile, no tuning metadata, and no manifest field that distinguishes distributable self-built inputs from local or CI development images.

## Decision

1. **Provenance is mandatory and explicit.** `build-agent-image.sh` and `write_manifest.py` require `--source-origin` with one of `self-built-aosp`, `local-user-supplied`, or `aosp-ci-development-only`.
   `self-built-aosp` also requires `--aosp-tag` and `--build-recipe`.
   The manifest records `provenance.source_origin`, `aosp_tag`, `build_recipe`, and `distribution_eligible`, where `distribution_eligible` is true only for `self-built-aosp` with both required fields present.
   Local and CI-origin outputs remain usable for development but are explicitly non-distributable.
   The official channel accepts only `self-built-aosp` outputs built from the published AOSP tag and published recipe; DSA's Google CI Cuttlefish provenance is rejected for official distribution.
2. **Retain EROFS and reject ext4 for the read-only system/product partitions.** The M3 guest kernel has `CONFIG_EROFS_FS=y`, EROFS is already boot-proven on the Windows/WHPX target, and read-only partitions do not need ext4 writability or filesystem resizing.
   No ext4 repack path is added in this PR.
3. **Keep the deterministic EROFS contract.** Both partition repacks pin `LC_ALL=C`, `TZ=UTC`, `umask 022`, `-b 4096`, `-T 0`, `--all-time`, `-U clear`, explicit `--file-contexts`, fixed AVB `--salt`, and the existing label rule (`-L system` for `system_new.img`, no `-L` for `product_new.img`).
   The allowed `mkfs.erofs` compression values are `lz4`, `lz4hc,9`, and `lz4hc,12`, with `lz4hc,9` as the default.
   The manifest records the compression string and deterministic environment; a pre-AVB compression and debloat runtime spike is pending and will select the final compression level before ADR-0025 becomes Accepted.
4. **Add an opt-in declarative desktop debloat profile.** `--profile` is optional in `build-agent-image.sh`; when omitted, legacy M3 behavior is unchanged.
   The profile is `tools/m1/desktop-profile.json`, validated and applied by `tools/m1/image_profile.py` after agent/RRO injection and before `mkfs.erofs`, only to the extracted scratch trees.
   The initial profile is conservative: its `remove` and `remove_apex` lists are empty, and it is the guard rail for future verified entries.
   Allow-list entries are package names plus explicit partition-relative paths strictly below `system_root/` or `product_root/`; absolute paths, `..`, symlinks, and escapes are rejected or skipped, and duplicate or empty entries are rejected.
   The strict deny-list prevents removal of `dev.serapis.agent`, `dev.serapis.overlay.desktopmode`, `com.android.settings`, `com.android.systemui`, `com.android.webview`, `com.android.packageinstaller`, `com.android.permissioncontroller`, `com.android.launcher3` and legacy launcher fallbacks, core telephony/input packages, and `com.android.bluetooth`.
   The deny paths protect the injected agent directory, `serapis-hvc.rc`, the privapp allowlist, and `/product/overlay/SerapisDesktopMode`.
   Allow-list packages or paths that collide with the deny-list or a deny-path prefix are rejected.
   The pristine `gpt-agent.raw`, vendor image set, and artifacts are never modified by profile application.
5. **Limit tuning to low-risk image metadata.** The profile allowlist currently permits only `debug.sf.nobootanimation=1` through `tuning.properties`, and records `zram` and `ro.lmk.*` as inspection-only spike topics.
   Tuning is recorded in `artifacts.json`; `zram` sizing, LMK thresholds, and background-process limits require measured spike evidence and their own decision before joining the allowlist.
   No `LaunchSpec`, profile, boot-property contract, RPC, Rust crate, or crosvm change is made.
6. **Keep signing material local-only.** The AOSP testkey remains for local development and evidence; publishing an official channel image requires project-approved signing material and is outside this PR.
7. **Verification before acceptance.** Focused standard-library tests cover profile validation/application, deny collisions, deterministic flags, legacy behavior without `--profile`, and manifest provenance/profile fields.
   The pre-AVB spike remains pending: it must measure `lz4` versus `lz4hc,9` versus `lz4hc,12`, verify boot-to-ready, idle guest/host memory, app-list delta, `WindowBridge` 2-window launch, Settings/Gallery2/DeskClock launches, 0 SystemUI crashes, and clean `crosvm.err.log` on a temporary disk copy before debloat entries are added and the ADR moves to Accepted.

## Alternatives

- Accepting Google CI Cuttlefish images or copying DSA's provenance was rejected because it conflicts with the official-image license boundary in `docs/reference/images.md`.
- Migrating the read-only partitions to ext4 was rejected because EROFS is already verified by the guest kernel and M3 boot path and does not need writable filesystem features.
- Making debloat the default on every build was rejected to preserve the existing M3 rebuild path and its deterministic artifacts.
- Auto-removing packages by directory heuristics was rejected because Android package names and directory names differ; profile entries must carry verified package/path pairs.
- Changing zram or LMK values without spike measurements was rejected as an unmeasured tuning risk.

## Consequences

- `tools/m1/build-agent-image.sh` requires `--source-origin` and accepts `--profile`, `--compression`, `--aosp-tag`, and `--build-recipe`.
- `tools/m1/image_profile.py` and `tools/m1/desktop-profile.json` define the guard rails for debloat and tuning; the initial profile removes nothing.
- `artifacts.json` schema 1 gains `provenance` and optional `image_profile` blocks, plus the deterministic EROFS environment.
- Existing local M3 build commands must add `--source-origin`; adding `--profile` is opt-in.
- `docs/reference/images.md`, `tools/m1/README.md`, and `tools/m1/AGENTS.md` document the provenance and profile rules.
- Follow-up spike evidence will choose the final compression value, populate verified allow-list entries, decide whether tuning properties beyond `debug.sf.nobootanimation` ship, and update this ADR's status to Accepted.
