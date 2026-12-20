# Plan M2: Google layer (optional)

> **Status: outline.** M2 is not on the critical path (ADR-0003, D9). This plan is written so
> the legal and technical limits are not rediscovered when a real request arrives. The numbers
> and commands here are **not verified** and must be checked when M2 starts.

**Goal:** users who need the Play Store can install it themselves, without Serapis distributing
a single byte owned by Google.

**Estimated duration:** 2-3 weeks, part-time.

---

## 1. Entry requirements

| Requirement | Reason |
|---|---|
| M5 is complete **or** there is a user request recorded in an issue | M2 is not on the critical path |
| A legal auditor has read §9.10 of the design document | the main risk of M2 is legal, not technical |
| The AOSP image can boot from an own build | without it, M2 rides on artifacts that may not be distributed |

## 2. Limits that must not be violated

| Limit | Consequence if violated |
|---|---|
| No GApps, Play Services, or Play Store in Serapis release artifacts | the project becomes a distributor of copyrighted material |
| No links to proprietary APKs in the repo, documentation, or installer | the project distributes them too |
| No fake `ro.build.fingerprint` to pass Play Integrity | a false security claim; not a feature, a disguise |
| Support in the form of a **BYO guide** (bring your own), not a download | keeps the legal distance clear |

## 3. Task list

| # | Task | Estimate | Completion evidence |
|---|---|---|---|
| 1 | Own image build path (Android 17, target `serapis_x86_64`) | 1 wk | own-built image boots in M1 |
| 2 | `serapis image import <zip>` with signature verification | 3 days | an unsigned zip is rejected |
| 3 | A `google` profile that enables one additional partition | 3 days | other profiles are unaffected |
| 4 | BYO guide: a document explaining how users build/provide it themselves | 3 days | the guide is tested by one person outside the project |
| 5 | A check that `ro.build.fingerprint` is not faked | 1 day | a test reads the guest property and rejects a changed value |
| 6 | Test one app that needs Play Services | 2 days | the result is recorded, including if it fails |

## 4. Exit requirements

| Gate | Requirement |
|---|---|
| Legal | no Google files in release artifacts; checked with the archive table of contents |
| Technical | the Play Store can install one application in the `google` profile |
| Isolation | the `phone` and `tablet` profiles do not change behavior |
| Documentation | the BYO guide exists and does not link third-party downloads |

## 5. Risk

| Risk | Impact | Mitigation |
|---|---|---|
| The legal audit concludes BYO is still risky | M2 is cancelled | the decision is made before task 1, not after |
| Play Integrity rejects all non-certified devices | banking apps still do not run | already accepted in design document §2; there is no mitigation |
| The own image build is not stable yet | M2 is delayed | M2 waits until the own build is adequate |

## 6. Revision history

| Date | Change | Reason |
|---|---|---|
| 2026-12-01 | Initial outline | records the legal limits before any request |
