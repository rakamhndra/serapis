# 0038 - AOSP CI mirror vendor zip channel

- **Date:** 2026-12-24
- **Status:** Accepted
- **Decides:** the two-origin Channel v2 provenance policy (`self-built-aosp` and `aosp-ci-mirror`), mirror provenance fields, GPL-2.0 kernel source obligation, GitHub Releases flat vendor `.zip` boundary, and 403/404 unavailable mapping
- **Related:** [0025](0025-guest-image-repack-provenance.md), [0034](0034-unified-setup-nsis-channel-v2.md), and [0037](0037-scrcpy-multi-window-orchestrator.md)

## Context

Channel v2 accepted only `self-built-aosp` manifests, so an AOSP CI vendor image archive could not be distributed truthfully even when its build identity and corresponding kernel source were published.
The project needs a second official origin for standard AOSP CI vendor image `.zip` archives hosted as GitHub Release assets in the dedicated `rakamhndra/serapis-images` repository under the existing `https://github.com/rakamhndra/serapis-images/releases/latest/download/channel-v2.json` endpoint.
GitHub Releases replaced the earlier Cloudflare R2 plan because R2 requires an international payment card, while public GitHub Releases provide a 2 GiB per-file limit and zero bandwidth charge.
The GPL-2.0 kernel in the guest image requires a published corresponding source reference, and unsigned manifest metadata still relies on the trusted channel endpoint rather than a signature.
Users also need honest failures when the manifest or image is absent instead of generic download or invalid-channel text.
ADR numbers 0027, 0029, 0030, and 0031 remain reserved and are not reused here.

## Decision

1. Channel v2 accepts two provenance origins: `self-built-aosp` with its existing tag and recipe rules unchanged, and `aosp-ci-mirror`.
   Any other origin remains rejected as untrusted.
2. A manifest with `provenance.origin == "aosp-ci-mirror"` must carry non-empty `aosp_build_id` containing digits only, non-empty `aosp_target`, an HTTPS `upstream_url`, and an HTTPS `kernel_source` reference to the published GPL-2.0 kernel source; `ci_branch` is optional.
   Missing or invalid mirror provenance is rejected with named errors, and non-HTTPS provenance URLs are rejected.
3. Mirror images are standard vendor image `.zip` archives stored as GitHub Release assets in `rakamhndra/serapis-images` behind the existing `DEFAULT_CHANNEL_V2_MANIFEST_URL`.
   The manifest remains schema version 2 with an HTTPS archive `url`, 64-character SHA-256 digest, and positive `size`.
   No 7-Zip packaging, release-asset upload, or automatic `gpt.raw` assembly is part of this contract change.
4. Manifest fetch HTTP 403 and 404 map to named unavailable errors, and image download HTTP 403 and 404 keep `HttpStatus` cleanup of partial files while mapping to an honest `Image unavailable` label.
   Manifest unavailability maps to `Channel unavailable`.
   Existing HTTPS transport via system `curl` with argv only, Range resume on 206, restart on 200, and 4xx `.part` cleanup stay unchanged.
5. Provenance tooling accepts `--source-origin aosp-ci-mirror` and adds `--aosp-target`, `--upstream-url`, and `--kernel-source`.
   Mirror output requires an explicit numeric `--build-id` and sets `distribution_eligible: true` only when the required mirror fields are complete and HTTPS-valid.
6. No new Rust crates, no `unsafe`, no RPC methods, no profile or `LaunchSpec` changes, and no release-branch changes are made.

## Alternatives

- **Keep `self-built-aosp` as the only origin.**
  Rejected because a mirrored AOSP CI vendor image with published build identity and GPL-2.0 source cannot be described truthfully as self-built.
- **Treat any AOSP CI provenance as eligible without required fields.**
  Rejected because build identity, target, upstream artifact, and kernel source are needed to audit redistribution obligations.
- **Accept insecure HTTP upstream or kernel source references.**
  Rejected because provenance must remain verifiable and the manifest channel is HTTPS-only.
- **Map 403 and 404 to generic download failures.**
  Rejected because unavailable channel metadata and unavailable images are different, actionable states.
- **Package mirror archives as 7-Zip or assemble `gpt.raw` automatically.**
  Rejected for this change; the boundary is a flat standard vendor `.zip` archive and the existing GUI download and import flow.

## Consequences

- Channel v2 manifests can describe both `self-built-aosp` and `aosp-ci-mirror` images with truthful provenance.
- `aosp-ci-mirror` distribution depends on the published GPL-2.0 kernel source referenced by `kernel_source`.
- The launcher shows `Channel unavailable` for manifest 403/404 and `Image unavailable` for image 403/404 without changing Range resume or cleanup behavior.
- `tools/m1/build-agent-image.sh` and `tools/m1/write_manifest.py` forward and record the mirror provenance flags and compute `distribution_eligible` from completeness and HTTPS validity.
- ADR-0025 and ADR-0034 are amended by this decision, and ADR numbers 0027, 0029, 0030, and 0031 remain reserved.
