# M5 plan: distribution

> **Status: outline.** The content of M5 depends on the backend that passes M1 and on
> license decisions that have not been made yet (r8brain, self-built image).

**Goal:** users install Serapis on a clean machine without an Android SDK, without a
compiler, and without undocumented manual steps, on Windows 10/11 x64 and Linux x64.

**Estimated duration:** 3-4 weeks, part time.

---

## 1. Entry requirements

| Requirement | Reason |
|---|---|
| M1 passes on the target OS | do not distribute something unproven |
| A self-built image is available | AOSP CI artifacts may not be distributed (GPL-2.0 kernel) |
| The r8brain license audit is done | the DLL ships in the release package |
| `NOTICE` and `ATTRIBUTION` are complete | Apache-2.0 and CC BY 3.0 obligations |

## 2. What gets built

| Component | Responsibility |
|---|---|
| Image builder | builds the image from source, signs it, publishes a SHA-256 manifest |
| Release channels | `stable` and `beta`, with a verifiable JSON manifest |
| Windows installer | Per-user NSIS installer reusing the portable zip staging, plus the portable ZIP, without WebView2 (ADR-0006, ADR-0026) |
| Linux packages | `.deb`, `.rpm`, Flatpak; runtime dependencies documented |
| Updates | check the manifest, download a delta if there is one, verify the signature |
| Diagnostics | `serapis log --bundle`, which collects data without personal information |

## 3. Task list

| # | Task | Estimate | Completion evidence |
|---|---|---|---|
| 1 | Reproducible image build | 1 wk | two builds produce the same SHA-256 |
| 2 | Release manifest plus signature | 4 days | a forged manifest is rejected by the client |
| 3 | Windows installer (per-user NSIS plus portable ZIP) | 4 days | installed on a clean Windows VM |
| 4 | Linux packages (.deb/.rpm/Flatpak) | 1 wk | installed in a clean distro container |
| 5 | `serapis update check` plus verification | 4 days | an old version rejects an unsigned manifest |
| 6 | `serapis log --bundle` | 3 days | the bundle contains no user paths |
| 7 | Install test on 4 clean machines (2 OSes × 2 distros/editions) | 1 wk | evidence table |
| 8 | M5 acceptance and v1.0.0 release | 3 days | tag plus release notes |

## 4. Exit requirements

| Gate | Requirement |
|---|---|
| Clean machine | installation succeeds without a compiler, SDK, or extra WebView |
| Verification | image and manifest are verified with SHA-256 before running |
| License | `NOTICE` names crosvm, gfxstream, r8brain, and Bugdroid (CC BY 3.0) |
| Updates | a manifest without a valid signature is rejected with a clear message |
| Diagnostics | the log bundle opens on another machine without personal data |

## 5. Risks

| Risk | Impact | Mitigation |
|---|---|---|
| r8brain may not be distributed | Windows audio has to be rebuilt | audit before task 1; use an alternative resampler if needed |
| The self-built image is not reproducible yet | the manifest means nothing | proven in task 1, not assumed |
| The Flatpak sandbox blocks `/dev/kvm` | the Flatpak package does not work | test in task 4; if it fails, Flatpak is not released and that is written down |
| Large download size | users will not install it | delta updates in task 5 |

## 6. Revision history

| Date | Change | Reason |
|---|---|---|
| 2026-12-01 | Initial outline | sets the distribution gates before the first build |
| 2026-12-21 | Windows installer row and task now name the per-user NSIS installer plus portable ZIP | ADR-0026 replaces the MSI/winget direction |
