# Post-v0.2.0-alpha reference audit

> **Status: historical and superseded (baseline `v0.2.0-alpha`).**
> The baseline statements and recommendations below are kept as the original 2026-12-20 record and must not be read as current project state.
> Features that shipped after that baseline include the launcher GUI, NSIS installer, diagnostics bundle, Windows audio path, guest image repack with desktop profile, dual local-VM/ADB-phone backends, shortcut pinning, and real app labels and icons.
> Later decisions are in [ADR-0038](../adr/0038-aosp-ci-mirror-vendor-zip-channel.md) through [ADR-0043](../adr/0043-app-label-icon-identity.md), and current work is tracked in [docs/plans](../plans/README.md).

Status: research complete, ready to use as design input.
Date: 2026-12-20.
Scope: read-only audit of three external Windows/Android projects against Serapis after `v0.2.0-alpha`.
Method: GitHub MCP over pinned commits, local workspace reads, and recorded M3 evidence; no external repository was cloned, no APK or blob was downloaded, no repository file was changed, and no VM was launched.

## Pinned revisions

| Repository | Revision | Default branch |
|---|---|---|
| `thisisthepy/desktop-subsystem-for-android` (DSA) | [`2f80ee004fd2f00ae6afa571a35924dcc463b0b4`](https://github.com/thisisthepy/desktop-subsystem-for-android/commit/2f80ee004fd2f00ae6afa571a35924dcc463b0b4) | `main` |
| `Ognisty321/WSA-AOSP` | [`e83a62593562ddfeb50f50484265ec1d63607506`](https://github.com/Ognisty321/WSA-AOSP/commit/e83a62593562ddfeb50f50484265ec1d63607506) | `main` |
| `wesmar/wsa-next` | [`99f7864b5e3d1f931b2bf7f8471f5cc279204fe7`](https://github.com/wesmar/wsa-next/commit/99f7864b5e3d1f931b2bf7f8471f5cc279204fe7) | `main` |

## Serapis baseline

- Version `0.2.0-alpha`, edition 2024, `rust-version = "1.85"`, resolver 3, Apache-2.0, workspace `crates/*` plus `xtask` (eight crates total): [`Cargo.toml`](../../Cargo.toml).
- Supervisor dependencies are limited to `getrandom`, the local protocol/core/hypervisor/vmm-control crates, `serde_json`, `thiserror`, and `tokio`; there is no archive, UI, or audio dependency yet: [`crates/serapis-supervisor/Cargo.toml`](../../crates/serapis-supervisor/Cargo.toml).
- M3 is closed for Windows/WHPX, M4 and M5 remain outlines, and the measured target host is an i5-8350U with 7.8 GiB RAM, Intel UHD 620, and Windows 10 22H2: [`docs/plans/README.md`](../plans/README.md), [`docs/evidence/2026-12-20-v0.2.0-alpha-package.md`](../evidence/2026-12-20-v0.2.0-alpha-package.md).
- Current distribution is an unsigned portable zip built by `cargo xtask package`, and the launcher is `launcher.ps1`, not a GUI: [`xtask/src/main.rs`](../../xtask/src/main.rs), [`tools/windows/launcher.ps1`](../../tools/windows/launcher.ps1).
- Current limitations include no Windows audio, SELinux Permissive, no Play Services, and no ARM translation: [`docs/alpha/limitations.md`](../alpha/limitations.md).

| Roadmap item | Current Serapis state | Primary gap shown by the references |
|---|---|---|
| Launcher GUI | PowerShell launcher; design only defines “Start Serapis” plus preflight status ([`docs/design/2026-12-07-material-you.md`](../design/2026-12-07-material-you.md)). | DSA and wsa-next both have native orchestration UIs or trays and first-run flows. |
| NSIS installer | Portable zip only; M5 says MSI or winget ([`docs/plans/2026-12-01-m5-distribution.md`](../plans/2026-12-01-m5-distribution.md)). | DSA and wsa-next provide installer lifecycle references, but both use MSI, not NSIS. |
| Lightweight AOSP repack | `tools/m1` repacks agent/RRO into pinned images with deterministic EROFS and AVB ([`tools/m1/AGENTS.md`](../../tools/m1/AGENTS.md)). | There is no app-removal, shrink, memory-tuning, or self-built image pipeline; DSA `make-image.py` is the closest reference. |
| Optional bootconfig root | Not implemented and not in the boot-property contract ([`docs/reference/boot-properties.md`](../reference/boot-properties.md)). | WSA-AOSP uses replaceable kernel/initrd root variants and root hiding, contrary to Serapis’s stated direction. |
| BYO ARM `bridge.img` | No ARM support; proprietary translators are explicitly excluded from v1. | DSA’s separate add-on disk and boot markers are the closest architectural analogue. |
| Diagnostics bundle | Defined in design and M5 outline, with no implemented bundle command ([`docs/design/2026-12-01-serapis-design.md`](../design/2026-12-01-serapis-design.md)). | DSA implements `dsa logs collect` with streaming, caps, and redaction. |
| Audio | Unsupported on Windows because pinned crosvm refuses `--virtio-snd` ([ADR-0015](../adr/0015-windows-audio.md)). | DSA implements a host/guest audio stream outside crosvm; it is not directly portable to Serapis’s `hvc` transport. |
| Accessibility | Host shell uses `egui` and `accesskit`; there is no Android-task UIA bridge ([ADR-0006](../adr/0006-shell-egui.md)). | DSA exposes Android task trees to UI Automation, demand-driven. |

## 1. License and attribution matrix

This is engineering guidance, not legal advice.
Unverified items are marked explicitly.

| Repository | Verified license status | Reuse and attribution | Avoid or verify before reuse |
|---|---|---|---|
| **DSA** (`thisisthepy/desktop-subsystem-for-android`) | Apache-2.0 [`LICENSE`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/LICENSE); README states Apache-2.0 and that each shipped third-party component keeps its own license ([`README.md:505-508`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/README.md#L505-L508)). | Apache-2.0 to Apache-2.0 is directly compatible; porting DSA’s own source into Serapis is permitted with NOTICE and ATTRIBUTION updates, preservation of notices, and marking modified files; Serapis already requires Apache-2.0 NOTICE and ATTRIBUTION discipline ([ADR-0002](../adr/0002-license-apache-2.0.md)). | DSA’s `third-party.toml` distinguishes permissive, weak-copyleft, and separate-program GPL components, and those obligations do not disappear because DSA’s own code is Apache-2.0 ([`dsa/third-party.toml:1-32`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/third-party.toml#L1-L32)); DSA’s Windows crate uses the `windows` and `windows-sys` crates, which Serapis’s `AGENTS.md` forbids, so direct Rust ports need raw `#[link]` Win32 FFI and must respect Serapis’s single-`unsafe`-crate rule; DSA’s image tool takes Google CI Cuttlefish inputs, and that provenance model must not be copied into Serapis’s official channel because Serapis’s image policy forbids relying on AOSP CI artifacts for distribution ([`docs/reference/images.md`](../reference/images.md)); whether DSA’s generated images are redistributable under those upstream terms was **not verified**. |
| **WSA-AOSP** (`Ognisty321/WSA-AOSP`) | **No repository LICENSE file verified**; the top-level tree at the pinned commit contains only `CHANGELOG.md`, `README.md`, and `assets/`, GitHub repository metadata returned no license, and README states the build system is not public and lists per-component licenses ([`README.md:260-295`](https://github.com/Ognisty321/WSA-AOSP/blob/e83a62593562ddfeb50f50484265ec1d63607506/README.md#L260-L295)). | **No code reuse**; use only as a product and behavior comparison and clean-room UX reference. | WSA-AOSP combines Microsoft’s proprietary WSA host and vendor files, GPL kernels and root components including SuSFS and root managers, and Google proprietary or emulator components ([`README.md:278-295`](https://github.com/Ognisty321/WSA-AOSP/blob/e83a62593562ddfeb50f50484265ec1d63607506/README.md#L278-L295)); its release GPL source tarballs were **not downloaded or inspected**; root-manager code and its SuSFS root-hiding technique are not compatible with Serapis’s permissive host and stated no-hiding direction. |
| **wsa-next** (`wesmar/wsa-next`) | MIT for its own code ([`LICENSE.md`](https://github.com/wesmar/wsa-next/blob/99f7864b5e3d1f931b2bf7f8471f5cc279204fe7/LICENSE.md)); README says `src/` and `android/` configuration, HALs, and scripts are MIT, AOSP patches stay Apache-2.0, bundled zstd is BSD, and puff is zlib ([`README.md:2360-2377`](https://github.com/wesmar/wsa-next/blob/99f7864b5e3d1f931b2bf7f8471f5cc279204fe7/README.md#L2360-L2377)). | MIT is compatible with Apache-2.0; copied code requires the MIT copyright and permission notice in Serapis’s NOTICE and ATTRIBUTION and source files, while AOSP patches remain Apache-2.0. | The MIT license does not cover Google Mobile Services, Google apps, Microsoft’s WSA package or vendor image, or the Linux kernel’s GPL-2.0 terms ([`README.md:2362-2377`](https://github.com/wesmar/wsa-next/blob/99f7864b5e3d1f931b2bf7f8471f5cc279204fe7/README.md#L2362-L2377)); the Windows signing script is private and absent from the repository ([`build_msi.ps1:37-46`](https://github.com/wesmar/wsa-next/blob/99f7864b5e3d1f931b2bf7f8471f5cc279204fe7/build_msi.ps1#L37-L46)); release binaries and Windows 10 legacy builds were **not verified**. |

**Unverified license question:** Slint’s current license terms were not reviewed in this audit.
Neither reference project uses Slint; ADR-0006 already selects `egui` for Serapis.
If Slint is proposed for a launcher, it requires an explicit ADR and license review.

## 2. File-level reference map

| Reference path or URL | What it provides | Serapis target | Reuse mode |
|---|---|---|---|
| DSA [`dsa/protocol/README.md:13-55`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/protocol/README.md#L13-L55), [`control.proto:24-98`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/protocol/control.proto#L24-L98), [`transport/`](https://github.com/thisisthepy/desktop-subsystem-for-android/tree/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/protocol/transport), [`schema/`](https://github.com/thisisthepy/desktop-subsystem-for-android/tree/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/protocol/schema), [`vectors/`](https://github.com/thisisthepy/desktop-subsystem-for-android/tree/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/protocol/vectors) | Single proto definition for Rust, Java, and C++; schema hash; versioned Hello; nonce/HMAC handshake; deterministic byte vectors; separate window-host and renderer protocols. | `serapis-agent-protocol`, `serapis-supervisor`, `guest/agent`; ADR-0012 evolution | Direct port is license-compatible; adopt the schema-hash and vector testing idea; do not copy the vsock transport because Serapis uses `hvc3` and `hvc4` by ADR-0004. |
| DSA Windows host [`README.md:190-288`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/platform/windows/README.md#L190-L288), [`README.md:407-447`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/platform/windows/README.md#L407-L447), [`src/`](https://github.com/thisisthepy/desktop-subsystem-for-android/tree/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/platform/windows/src) | HCS VM and Hyper-V sockets; `dsa-wm`; per-package `dsa-app-window.exe` copies for taskbar identity; per-user named pipe `\\.\pipe\dsa-wm-<session>`; GPU texture handoff and DirectComposition; renderer crash recovery. | `serapis-vmm-control`, `serapis-supervisor`, `serapis-shell`, future launcher | Clean-room for transport because HCS and HVSocket cannot replace crosvm and WHPX; per-app window-host isolation and same-user IPC are strong design references; specific Rust code needs FFI rewrite because of the `windows` crate. |
| DSA UIA files [`app_window/accessibility.rs:1-67`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/platform/windows/src/app_window/accessibility.rs#L1-L67), [`ui_automation.rs:1-100`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/platform/windows/src/ui_automation.rs#L1-L100), [`AccessibilityExport.kt:20-100`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/guest/agent/src/main/kotlin/io/github/thisisthepy/dsa/agent/accessibility/AccessibilityExport.kt#L20-L100), [`FocusTraceLog.kt`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/guest/agent/src/main/kotlin/io/github/thisisthepy/dsa/agent/accessibility/FocusTraceLog.kt) | Demand-driven UIA tree; Android accessibility nodes mapped to UIA control types and patterns; events; caption-button accessibility; 30-second idle stop; large-tree rejection; cross-process focus trace. | `guest/agent`, `serapis-agent-protocol`, `serapis-shell` or approved FFI crate | Apache-2.0 direct-port candidate after relocating COM and Win32 `unsafe` into an approved FFI crate and replacing `hvc` transport assumptions. |
| DSA diagnostics [`logs.rs`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/cli/src/logs.rs), [`diagnostics.rs:1-31`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/core/src/diagnostics.rs#L1-L31), [`windows/README.md:51-74`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/platform/windows/README.md#L51-L74) | Streaming stored ZIP; guest log, tombstones, ANR, dropbox, pstore, and dumpsys; host logs; 64 MiB per file, 4096 files, 60 s guest idle, and 10 min total; partial file removed on failure; `summary.txt`; per-user service log filtering. | `serapis-cli`, `serapis-supervisor` | Direct-port candidate with attribution; map guest collection to `hvc` instead of vsock. |
| DSA updates and installer [`update/`](https://github.com/thisisthepy/desktop-subsystem-for-android/tree/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/core/src/update), [`windows/README.md:119-189`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/platform/windows/README.md#L119-L189), [`installer/README.md`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/platform/windows/installer/README.md) | Signed image and program lists; SHA-256; supported Android floors and no downgrade; trial boot with timeout and rollback; stable and prerelease channels; quiet setup while Android is stopped; per-user data preservation; prerequisite remediation; repair, upgrade, and uninstall. | `xtask package`, future launcher and updater, [`docs/reference/images.md`](../reference/images.md) | Behavior and design reuse is strongest; code port is possible, but DSA uses WiX 5 and C# WPF setup UI, not the proposed NSIS stack. |
| DSA image repack and add-ons [`guest/image/README.md:4-31`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/guest/image/README.md#L4-L31), [`#L49-108`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/guest/image/README.md#L49-L108), [`addon_disk.rs`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/core/src/addon_disk.rs), [`dsa-arm-translation.rc`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/guest/image/dsa-arm-translation.rc) | Repack without building AOSP; remove launcher, SystemUI, keyboard, and unused apps; optional default apps; HAL APEX removal; zram and memory tuning; re-sign with project keys; add-ons live on a separate disk and are enabled per boot. | `tools/m1`, future image pipeline, BYO ARM contract | Use the technique, not DSA’s CI-artifact provenance; a separate add-on disk plus boot marker is the best reference for BYO `bridge.img`. |
| DSA audio [`guest/audio/README.md`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/guest/audio/README.md), [`core/audio.rs:1-62`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/core/src/audio.rs#L1-L62) | Guest audio HAL opens streams to host; fixed 48 kHz stereo 16-bit; 40 ms jitter buffer with 80 ms maximum; host device conversion; microphone path. | Future Windows audio architecture | Design reference; DSA uses vsock port 5568 and a host audio device, while Serapis must decide between a new crosvm patch and a guest-to-host bridge over `hvc` or a named pipe. |
| wsa-next packaging [`build.ps1:1-24`](https://github.com/wesmar/wsa-next/blob/99f7864b5e3d1f931b2bf7f8471f5cc279204fe7/build.ps1#L1-L24), [`build_msi.ps1:1-46`](https://github.com/wesmar/wsa-next/blob/99f7864b5e3d1f931b2bf7f8471f5cc279204fe7/build_msi.ps1#L1-L46), [`installer/msi-strings.json`](https://github.com/wesmar/wsa-next/blob/99f7864b5e3d1f931b2bf7f8471f5cc279204fe7/installer/msi-strings.json), [`src/install/`](https://github.com/wesmar/wsa-next/tree/99f7864b5e3d1f931b2bf7f8471f5cc279204fe7/src/install), [`src/core/`](https://github.com/wesmar/wsa-next/tree/99f7864b5e3d1f931b2bf7f8471f5cc279204fe7/src/core) | C++23 single-exe installer and host; PowerShell plus Windows Installer COM MSI builder; localized strings; setup wizard, repair, and remove; `.apk` association and thumbnail handler; manifest-based resumable updates; uninstall with keep-data or all-data choice. | Future launcher and installer, `xtask package`, updater | MIT ideas and code reuse with notice; it is MSI, not NSIS; Windows 11 is the main target and Windows 10 is a separate legacy build ([`README.md:41-59`](https://github.com/wesmar/wsa-next/blob/99f7864b5e3d1f931b2bf7f8471f5cc279204fe7/README.md#L41-L59)). |
| wsa-next UI, tray, and accessibility [`MainWindowAccess.cpp:1-169`](https://github.com/wesmar/wsa-next/blob/99f7864b5e3d1f931b2bf7f8471f5cc279204fe7/src/gui/MainWindowAccess.cpp#L1-L169), [`Accessibility.cpp:1-45`](https://github.com/wesmar/wsa-next/blob/99f7864b5e3d1f931b2bf7f8471f5cc279204fe7/src/gui/Accessibility.cpp#L1-L45), [`src/host/Tray.cpp`](https://github.com/wesmar/wsa-next/blob/99f7864b5e3d1f931b2bf7f8471f5cc279204fe7/src/host/Tray.cpp) | Native Direct2D main window; UIA provider for the installer’s own controls; status and progress announcements; tray host. | Future `serapis-launcher` host UI | MIT reference for launcher accessibility and tray UX; it does not bridge Android app accessibility trees. |
| WSA-AOSP [`README.md:53-59`](https://github.com/Ognisty321/WSA-AOSP/blob/e83a62593562ddfeb50f50484265ec1d63607506/README.md#L53-L59), [`#L80-106`](https://github.com/Ognisty321/WSA-AOSP/blob/e83a62593562ddfeb50f50484265ec1d63607506/README.md#L80-L106), [`#L189-227`](https://github.com/Ognisty321/WSA-AOSP/blob/e83a62593562ddfeb50f50484265ec1d63607506/README.md#L189-L227) | Behavior of WSA Tray and `wsapad.exe`; seven root options plus `NoRoot`; root switching by replacing `kernel` and `initrd.img`; SuSFS hiding; Play Integrity not certified. | Research notes for root and microG; future launcher tray UX | Behavior only; no source code exists in this repository to reuse, and WSA Tray or `wsapad` implementation and licensing could not be verified beyond README. |

**Packaging and CI finding:** wsa-next’s `.github/workflows/` at the pinned commit contains only [`remove-malware-comments.yml`](https://github.com/wesmar/wsa-next/tree/99f7864b5e3d1f931b2bf7f8471f5cc279204fe7/.github/workflows).
Packaging is driven by top-level `build.ps1` and `build_msi.ps1`, and signing is delegated to a private script not present in the repository, so wsa-next is not an example of a public CI release pipeline.

## 3. Top 5 post-v0.2.0-alpha recommendations

Ranked by expected user impact versus engineering cost on the recorded 8 GiB, Intel UHD 620, Windows 10 host.
Cost labels are coarse engineering estimates, not measurements.

| Rank | Feature | Cost | Impact | Decision |
|---:|---|---|---|---|
| 1 | **Launcher GUI** | Small to medium (roughly 2 to 4 days) | High | Replace `launcher.ps1` with a native first-run and control surface for preflight status, image import or download, start and stop, app list, diagnostics, and tray state; use `egui` and `accesskit` under ADR-0006 and do not introduce Slint without a new ADR and license review. |
| 2 | **Diagnostics bundle** | Small (roughly 2 to 3 days) | High for alpha support | Implement the already-designed bundle as a CLI command, streaming one ZIP and never retaining guest data longer than needed; follow DSA’s caps, `summary.txt`, per-user filtering, and partial-file cleanup. |
| 3 | **Lightweight AOSP repack** | Medium to large (roughly 1 to 2 weeks) | Very high on 8 GiB and for legal distribution | Extend `tools/m1` from agent and RRO injection into an in-house image pipeline that removes launcher, SystemUI, keyboard, and unused apps, tunes memory and zram, re-signs, and produces deterministic EROFS images; do not copy DSA’s AOSP-CI input provenance. |
| 4 | **NSIS installer** | Medium (roughly 4 to 6 days) | High for ordinary users | Add prerequisite checks, per-user setup, shortcuts, file associations, upgrade and uninstall with keep-or-delete-data, and signature checks; both references use MSI, so NSIS itself needs an ADR and behavior is the reusable part. |
| 5 | **Android accessibility bridge** | Medium to large (roughly 1 to 2 weeks) | High for screen-reader and automation users | Expose each Android task to Windows UI Automation only while a UIA client asks; DSA gives the complete demand-driven pattern, wsa-next only proves host-window UIA, and COM and Win32 code must stay inside an approved FFI boundary. |

### Why these five

1. **Launcher GUI** is the cheapest visible jump from a developer zip to a usable product.
   WSA-AOSP’s tray is a lightweight status, start, restart, stop, and Open surface ([`README.md:53-59`](https://github.com/Ognisty321/WSA-AOSP/blob/e83a62593562ddfeb50f50484265ec1d63607506/README.md#L53-L59)), and wsa-next’s native window and tray show the same pattern with keyboard and screen-reader support ([`MainWindowAccess.cpp`](https://github.com/wesmar/wsa-next/blob/99f7864b5e3d1f931b2bf7f8471f5cc279204fe7/src/gui/MainWindowAccess.cpp)).
   DSA’s `dsa-wm` plus Settings is a heavier, service-oriented model, and Serapis does not need to copy its HCS and admin architecture.
2. **Diagnostics bundle** has unusually high leverage because the design, M5 plan, and bug-report template already assume it, yet no command exists.
   DSA’s implementation is a concrete Apache-2.0 reference for streaming ZIP output, size and file caps, timeouts, partial cleanup, and a machine-readable summary of missing items ([`diagnostics.rs:1-31`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/core/src/diagnostics.rs#L1-L31), [`windows/README.md:51-74`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/platform/windows/README.md#L51-L74)).
3. **Lightweight repack** has the largest effect on the target hardware through smaller images, fewer background services, lower idle RAM, and faster boot.
   DSA’s `make-image.py` shows the exact class of work: remove launcher, SystemUI, keyboard, and unneeded apps; drop useless HAL APEXes; tune zram and page reporting; and re-sign ([`guest/image/README.md:49-108`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/guest/image/README.md#L49-L108)), but Serapis must feed it from a legally distributable AOSP build, not Google CI artifacts.
4. **NSIS installer** turns the portable zip into a real product.
   DSA’s installer README provides the strongest lifecycle checklist for prerequisites, per-user data, repair and upgrade, data-preserving uninstall, and license bundle generation, while wsa-next’s MSI adds concrete ideas for `.apk` association, a thumbnail handler, signed-input checks, atomic component switching, and keep-data or delete-all uninstall ([`build_msi.ps1:13-35`](https://github.com/wesmar/wsa-next/blob/99f7864b5e3d1f931b2bf7f8471f5cc279204fe7/build_msi.ps1#L13-L35)).
   Neither validates NSIS, and both should be treated as behavior references.
5. **Accessibility bridge** is more than launcher polish because it makes Android apps usable with Narrator, NVDA, and automation tools.
   DSA’s key performance decision is to do nothing until a client asks, watch continuously only for screen readers and focus listeners, snapshot other clients no more than every few seconds, and stop after idle ([`app_window/accessibility.rs:1-67`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/platform/windows/src/app_window/accessibility.rs#L1-L67)), which fits an 8 GiB host because idle cost is near zero.
   It needs new RPC methods and a Windows UIA provider, and under Serapis rules the COM and Win32 part belongs in an approved FFI crate, not in `serapis-shell` or `serapis-supervisor`.

### Deferred spikes, in order

- **Windows audio:** highest user pain and highest cost or risk; pinned crosvm refuses `--virtio-snd` on Windows ([ADR-0015](../adr/0015-windows-audio.md)), DSA proves a separate host and guest audio path with a 40 ms jitter buffer over a dedicated port ([`core/audio.rs:39-62`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/dsa/host/core/src/audio.rs#L39-L62)), and Serapis needs a new transport and FFI decision and probably a new crosvm patch or user-space audio host.
- **Optional root:** low mainstream impact and high security and license cost; WSA-AOSP’s seven root variants replace the kernel and initrd and use SuSFS to hide root ([`README.md:80-106`](https://github.com/Ognisty321/WSA-AOSP/blob/e83a62593562ddfeb50f50484265ec1d63607506/README.md#L80-L106), [`#L189-227`](https://github.com/Ognisty321/WSA-AOSP/blob/e83a62593562ddfeb50f50484265ec1d63607506/README.md#L189-L227)), which contradicts Serapis’s single-image, SELinux-enforcing, no-Play-Integrity-bypass direction.
  Serapis currently runs SELinux **Permissive** ([`docs/alpha/limitations.md`](../alpha/limitations.md)), and **ADR-0029 must address transitioning to Enforcing before enabling optional root**.
  DSA’s logged administrator-approved `sudo`-like root ([`README.md:156-160`](https://github.com/thisisthepy/desktop-subsystem-for-android/blob/2f80ee004fd2f00ae6afa571a35924dcc463b0b4/README.md#L156-L160)) and wsa-next’s Windows Hello-gated root are better security references, but a bootconfig toggle alone does not define approval or audit semantics.
- **BYO ARM `bridge.img`:** valuable for ARM-only APKs, but legal and performance risk is high on UHD 620; DSA’s separate add-on disk with per-boot enable props is the closest contract model, and WSA-AOSP’s bundled Berberis and Houdini and wsa-next’s ARM translation are not directly portable because Serapis must not redistribute proprietary translators.
- **microG and Google layer:** defer; Serapis’s M2 plan explicitly forbids Google binaries in releases and forbids faking `ro.build.fingerprint` for Play Integrity ([`docs/plans/2026-12-01-m2-google-layer.md`](../plans/2026-12-01-m2-google-layer.md)), while WSA-AOSP and wsa-next bundle or enable Google Play components, which is incompatible with Serapis’s current L1 rule; an ADR should record deferral and the post-M5 BYO boundary.

## 4. Recommended next ADRs

Next free number is **0023**; the current index ends at 0022 ([`docs/adr/README.md`](../adr/README.md)).
Per `AGENTS.md`, ADR, public-API, `LaunchSpec`, and profile changes and new Rust crates need explicit user approval.

| ADR | Proposed exact title | Must decide before Build Mode |
|---|---|---|
| **0023** | **Launcher toolkit and Slint license decision (egui vs Slint)** | Which toolkit and process own the launcher, whether ADR-0006’s `egui` decision continues, and, if Slint is proposed, its exact license terms and the required amendment to ADR-0006. |
| **0024** | **Diagnostics bundle contract** | Exact collected files, redaction of user paths and other users’ data, size and time limits, partial-failure behavior, and `summary.txt` semantics. |
| **0025** | **Official guest image repack, provenance, and filesystem (EROFS vs ext4)** | In-house or licensed AOSP input provenance, remove-app policy, signing keys and AVB, deterministic build contract, and an explicit EROFS-versus-ext4 spike result for the target image. |
| **0026** | **NSIS installer and Windows update lifecycle** | NSIS versus MSI, per-user versus per-machine install, service and UAC model, prerequisites, file associations, update source and signature, trial boot and rollback, uninstall data policy, and license bundle. |
| **0027** | **Android task UI Automation bridge** | New RPC methods, mapping rules, password redaction, idle-watch policy, node limits, and which approved crate owns the UIA COM and FFI code. |
| **0028** | **Windows audio transport and FFI boundary** | Whether to patch crosvm or add a user-space host audio path, transport over `hvc` or named pipe, Core Audio ownership, the required exception to Serapis’s single-`unsafe`-crate rule, and null or fallback behavior. |
| **0029** | **Optional root contract (`androidboot.serapis.root=0\|1`)** | Default-off behavior, boot-only semantics, approval and audit requirements, SELinux policy and transition from Permissive to Enforcing before optional root, whether root is hidden, no Play Integrity bypass, and GPL or separate-program handling. |
| **0030** | **BYO ARM translation image (`bridge.img`) contract** | Image format, mounting or attachment, enable property, signature and verification, ABI coverage, non-redistribution boundary, and performance acceptance on the UHD 620 host. |
| **0031** | **Google layer: microG source-build deferral and BYO boundary** | Reaffirm no Google binaries in releases, no fake fingerprint, whether microG is out of scope until after M5, and the user-supplied-only boundary. |

## 5. Local verification checklist: `/proc/config.gz` on the pristine M3 guest

Target image from M3 evidence: guest build `16968706` (`CP2A.260605.016`), kernel `6.12.74-android16-6-g3ec022196c4e-ab15076761`, and reference disk `gpt-agent.raw` with SHA-256 `6ad9dba6748e905dea086124478f5439e6840e7883a7b4c1960b8f33a9c96498` ([`docs/evidence/2026-12-20-m3-acceptance.md`](../evidence/2026-12-20-m3-acceptance.md)).

No check below launches `crosvm` or writes to the image.
Run them from the repository root in PowerShell and replace the placeholders with the actual paths used for the M3 run.

### A. Prove the image artifacts are unchanged before and after

```powershell
Get-FileHash <temp-dir>\kernel.bin -Algorithm SHA256
Get-FileHash <build-dir>\gpt-agent.raw -Algorithm SHA256
git status --short
```

Expected: `gpt-agent.raw` reports `6AD9DBA6748E905DEA086124478F5439E6840E7883A7B4C1960B8F33A9C96498`, the `kernel.bin` hash is recorded before and after, and `git status --short` prints nothing.

### B. Extract the embedded kernel config without booting

Use `extract-ikconfig` from the matching Linux 6.12 kernel source tree in WSL or a Linux shell:

```powershell
wsl bash -lc 'bash <kernel-src>/scripts/extract-ikconfig "$(wslpath "<temp-dir>/kernel.bin")" 2>/dev/null | grep -E "^CONFIG_(IKCONFIG|IKCONFIG_PROC|BINFMT_MISC|OVERLAY_FS|EROFS_FS)="'
```

Equivalent on a Linux host:

```bash
bash <kernel-src>/scripts/extract-ikconfig <temp-dir>/kernel.bin \
  | grep -E '^CONFIG_(IKCONFIG|IKCONFIG_PROC|BINFMT_MISC|OVERLAY_FS|EROFS_FS)='
```

Interpretation:

- `CONFIG_IKCONFIG=y` and `CONFIG_IKCONFIG_PROC=y` are required for `/proc/config.gz` to exist, and `IKCONFIG_PROC` is the decisive option.
- Record the exact values of `CONFIG_BINFMT_MISC`, `CONFIG_OVERLAY_FS`, and `CONFIG_EROFS_FS`.
- `=y` means built in, `=m` means a module that must also be present and loaded at runtime, and config alone does not prove runtime availability.
- If `extract-ikconfig` prints nothing or says no configuration was found, the kernel has no embedded config and `/proc/config.gz` cannot be verified from this image; do not modify or rebuild the image as part of this check.

### C. Re-check artifact hashes

```powershell
Get-FileHash <temp-dir>\kernel.bin -Algorithm SHA256
Get-FileHash <build-dir>\gpt-agent.raw -Algorithm SHA256
git status --short
```

Expected: both hashes match step A and the working tree is clean.

### D. Optional runtime cross-check only if the session already exposes `adb`

This does not modify the guest image either, but it requires a developer build or session with adb access and is not needed for the non-booting proof above.

```powershell
adb shell 'ls -l /proc/config.gz && zcat /proc/config.gz | grep -E "^CONFIG_(BINFMT_MISC|OVERLAY_FS|EROFS_FS)="'
adb shell 'grep -E "binfmt_misc|overlay|erofs" /proc/filesystems; lsmod | grep -E "overlay|erofs"'
```

**Not verified in this audit:** runtime `/proc/config.gz` contents, WSA-AOSP release source archives, wsa-next release binaries and the Windows 10 legacy package, the wsa-next private signing script, DSA generated image redistribution terms, and Slint licensing.
No VM was launched to perform the runtime check.

## Revision history

| Date | Change | Reason |
|---|---|---|
| 2026-12-20 | Initial audit | Records the post-`v0.2.0-alpha` comparison of DSA, WSA-AOSP, and wsa-next against Serapis. |
