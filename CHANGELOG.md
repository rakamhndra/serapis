# Changelog

All notable changes to this project are recorded in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html). `0.x` versions mean no API
is stable yet, and `-alpha` marks a build that runs but is not supported.

## 0.6.0-alpha - 2026-12-31

Prepared on 2026-12-31; not yet published as a release artifact.
The NSIS installer was built and exercised on a Windows 10 22H2/WHPX host, including live AOSP and phone runs.
The Linux relm4/GTK4 runtime, the stock channel image with the agent, and the Windows light theme remain unverified as recorded in the [release evidence](docs/evidence/2026-12-31-v0.6.0-alpha-release-evidence.md).

### Added

- **Toolkit-neutral shell controller (AGENTS, ADR-0039/0040):** extracted `wake`, `palette`, `launcher_state`, `hint`, `window.rs` controller and egui adapter seam, plus `single_instance` `LaunchApp` command.
- **Native Windows WinUI 3 shell (ADR-0039):** `windows-reactor 0.101.0` launcher with tray NotifyIcon, fixed 4:3 dark non-maximizable window with native title-bar Minimize to tray and Close that stops the session (no duplicated header buttons), one dynamic Start/Stop tray action, My Phone pairing/apps/shortcuts, APK install from a path or drop, AOSP image download progress and cancel, delayed hover hints, APK picker/drop, InfoBar errors, and self-contained Windows App SDK runtime build with Windows 10 delay-load link args.
- **Phone tools cleanup:** My Phone shows `Delete phone tools` once the configured phone tools are ready, asks for confirmation, removes the Serapis-managed tools folder and resets the phone tools state.
- **Shell event log:** `<data-dir>/shell.log` captures launcher events with a 4 MiB cap, rotates the previous file to `shell.log.1`, and joins the diagnostics bundle allow-list.
- **Native Win32 task windows:** task host windows created in `serapis-vmm-control` with close guard, icon/AUMID identity, headless scanout hiding, and controller tick loop.
- **AOSP background and identity (ADR-0041/0043):** honest `boot_completed` gate on `sys.boot_completed=1`, lazy shortcut launch IPC, `get_app_label` RPC and CLI `app label`, `app-icons` cache with ICO/PNG encoders, `scrcpy --list-apps` labels, `apk-info` phone APK label/icon extraction, `SCRCPY_ICON_DIR` per child, Start Menu shortcut icon paths and startup sync from cache.
- **Two-option installer (ADR-0042):** NSIS setup-mode page (AOSP recommended / ADB-scrcpy), `--setup-mode` and `--tray` shell flags, tray Run autostart entry, automatic HKCU `.apk` association when no non-Serapis default or `UserChoice` exists, and self-contained runtime payload staging in `xtask`.
- **Linux seam (ADR-0040):** `relm4 0.11.0`, `gtk4 0.11.5`, `libadwaita 0.9.2`, `tray-icon` ksni dependencies, minimal Adwaita launcher/tick wiring, and Ubuntu CI GTK4 dependency step.
- **Phase 0 research:** Windows-reactor, scrcpy identity, headless scanout, and AOSP startup tuning reports under `docs/research/`.

### Changed

- **Host UI stack:** removed egui/eframe, Material 3 Expressive renderer modules, Roboto, and Material Symbols assets; rewrote `DESIGN.md` as a native toolkit-neutral contract; raised workspace MSRV to 1.95.
- **Version:** workspace version bumped from `0.5.0-alpha` to `0.6.0-alpha`.

### Fixed

- **Honest readiness and pending launch:** `boot_completed` waits for framework readiness and pending AOSP launch has a bounded timeout with no restart loop.
- **Tray independence:** `--tray` keeps the controller tick alive while the launcher window is hidden and restores it for Focus/Setup IPC, and the title-bar Minimize button hides the launcher to the tray while the resident core stays alive.
- **Launcher layout and chrome:** removed the duplicate Minimize and Close buttons from the launcher header so those controls live only in the native title bar, and removed the empty top gap above the Home, Settings, Setup, and Error content.
- **Launcher contract fixes:** title-bar close runs the session stop and exit path, My Phone tray stop always performs a real action, startup `--install-apk` waits for the phone device probe, phone status names the real ADB blocker, Linux adapter labels and quit path match the contract, and launcher app refresh runs only on entry to `Ready`.
- **Diagnostics and documentation:** `shell.log` joins the diagnostics allow-list, ADR-0024, ADR-0039, ADR-0040, and the alpha docs record the `shell.log`, close, tray, and 4:3 contract.
- **AOSP task windows:** the scanout lookup ignores the 15 hidden 1x1 placeholder windows, task titles start neutral (`Android app`) and switch to the cached real app label when it arrives, and the shell posts host-side unlock swipes after `Ready` so launches are not hidden behind the keyguard.
- **No child console windows:** the channel v2 downloader, supervisor, and shell child commands suppress console windows, so no console flashes during download, boot, APK install, or phone launches.
- **UI audit fixes:** launcher colours use the `palette::DARK` roles, InfoBar errors show a short cause with an action and the detail stays in `shell.log`, Escape closes errors and cancel confirmations, empty Home offers `Open setup`, `Delete image` is disabled without an image, the Tools folder has a permanent label with `Apply` and a delayed hint, Setup shows one `Cancel transfer` and disables `Continue` during download, progress bars carry accessible names, and Escape leaves Setup from the root pane.
- **Title-bar close queue:** `serapis-vmm-control` queues launcher title-bar close requests so the controller runs the session stop and exit path.
- **Documentation:** hardened plans, ADRs, references, alpha docs, and evidence index for v0.6.0-alpha.

## 0.5.0-alpha - 2026-12-25

Published on 2026-12-25 as the latest Windows x64 pre-release ([v0.5.0-alpha](https://github.com/rakamhndra/serapis/releases/tag/v0.5.0-alpha), commit `6e13176`, PRs #60-#66).

### Added

- **AOSP CI mirror channel (ADR-0038):** Channel v2 accepts `aosp-ci-mirror` alongside `self-built-aosp` with mirror provenance validation, maps manifest and image HTTP 403/404 to `Channel unavailable` and `Image unavailable`, and adds mirror provenance flags and eligibility checks in `tools/m1` ([#66](https://github.com/rakamhndra/serapis/pull/66), [ADR-0038](docs/adr/0038-aosp-ci-mirror-vendor-zip-channel.md)).
- **One-click Setup AOSP:** Setup AOSP downloads and verifies the vendor archive from GitHub Releases in `rakamhndra/serapis-images` via `https://github.com/rakamhndra/serapis-images/releases/latest/download/channel-v2.json`, preflights disk space, safely extracts the exact nine vendor entries into same-volume staging, assembles `kernel.bin`, `initramfs.img`, `bootconfig.txt`, `super.raw`, `gpt.raw`, and `session.json` with live phase progress and cancellation, commits with rollback/recovery, and keeps the verified `images/<sha>.zip` archive. Import image reuses the same pipeline, and the pre-install preflight floor rises to 24 GiB ([#66](https://github.com/rakamhndra/serapis/pull/66)).
- **Emerald M3 Expressive launcher (#60):** emerald and mint Stitch M3 Expressive landscape bento layout for Home and Settings, with [ADR-0032](docs/adr/0032-dual-backend-local-vm-and-adb-phone.md) recording the dual Custom AOSP and My Phone backends ([#60](https://github.com/rakamhndra/serapis/pull/60)).
- **One-click phone tools and image import (#61):** one-click `scrcpy-win64-v5.1.zip` download with SHA-256 verification and `Locate folder`, Channel v2 download progress, and local `Import image` ([#61](https://github.com/rakamhndra/serapis/pull/61)).
- **Live ADB and Material Symbols (#62):** Material Symbols Rounded font, live `adb_client.rs` device and app listing, Wired and Wireless connection modes, M3 audio volume slider, Home and Settings cleanup, and responsive snap layouts ([#62](https://github.com/rakamhndra/serapis/pull/62)).
- **Unlimited phone windows and launcher polish (#63):** [ADR-0037](docs/adr/0037-scrcpy-multi-window-orchestrator.md) unlimited `scrcpy 5.1+` window orchestrator, official M3 Expressive motion tokens, M3 Error dialog, APK `Browse`, built-in channel default, and app search ([#63](https://github.com/rakamhndra/serapis/pull/63)).
- **Live shortcut pinning and launch (#64):** live Windows `.lnk` Start Menu and Desktop pinning, automatic Custom AOSP Start Menu sync, and CLI `--launch-app` with `--backend` selection ([#64](https://github.com/rakamhndra/serapis/pull/64)).

### Changed

- **Channel v2 default endpoint:** `DEFAULT_CHANNEL_V2_MANIFEST_URL` now points to GitHub Releases at `https://github.com/rakamhndra/serapis-images/releases/latest/download/channel-v2.json`, and the manifest and vendor archive are published in `rakamhndra/serapis-images` ([#66](https://github.com/rakamhndra/serapis/pull/66), [ADR-0038](docs/adr/0038-aosp-ci-mirror-vendor-zip-channel.md)).
- **Release version:** workspace version bumped from `0.4.0-alpha` to `0.5.0-alpha`; the packaged README, preflight header, and PE version metadata follow the workspace version ([#65](https://github.com/rakamhndra/serapis/pull/65)).
- **Evidence:** added [v0.5.0-alpha package evidence](docs/evidence/2026-12-24-v0.5.0-alpha-package.md) for the portable zip, NSIS 3.10 installer, and smoke checks ([#65](https://github.com/rakamhndra/serapis/pull/65)).

### Fixed

- **Inherited launcher status note:** removed the write-only launcher status-message field and its unused writes in `crates/serapis-shell/src/window.rs`, with no visible behavior change ([#65](https://github.com/rakamhndra/serapis/pull/65)).
- **Deterministic disk-floor boundary test:** extracted the pure disk-space comparison so the cross-platform `image_setup` boundary test uses explicit required and available bytes instead of racing live free space (`0c48e00`).

## 0.4.0-alpha - 2026-12-23

Published on 2026-12-23 as the latest Windows x64 pre-release ([v0.4.0-alpha](https://github.com/rakamhndra/serapis/releases/tag/v0.4.0-alpha), tag `f67dbc3`, commit `6a52093`).

### Added

- **Brand assets and Windows PE resources (#50):** final Serapis logo SVG assets, the generated `serapis.ico` and `serapis-icon-64.rgba` assets, and Windows PE icon and version resources built with `winresource 0.1.34` ([#50](https://github.com/rakamhndra/serapis/pull/50)).
- **Material 3 Expressive design foundation (#51):** root `DESIGN.md`, static Roboto v2.138 fonts under `assets/fonts/`, and Nile Teal, Saffron, and warm-paper theme tokens in `serapis-shell` ([#51](https://github.com/rakamhndra/serapis/pull/51)).
- **Brand PNG assets:** uploaded `serapis-lockup-background.png`, `serapis-lockup.png`, `serapis-symbol-background.png`, and `serapis-symbol.png` in `assets/brand/`, documented with dimensions, byte sizes, and SHA-256 hashes.
- **Shell stabilization and UX (#52):** [ADR-0033](docs/adr/0033-shell-console-logs-single-instance.md), release-only Windows console suppression, the bounded in-app Logs pane with `Show logs`, std-only loopback single-instance forwarding, and `.apk` install deduplication ([#52](https://github.com/rakamhndra/serapis/pull/52)).
- **Launcher GUI (#53):** Material 3 Expressive Home and Settings navigation, a branded hero status surface, a Roboto header with the embedded icon, and concise labels in `serapis-shell` ([#53](https://github.com/rakamhndra/serapis/pull/53)).
- **Unified setup and slim installer (#54):** [ADR-0034](docs/adr/0034-unified-setup-nsis-channel-v2.md), the slim 3-page NSIS installer, `--setup` dual mode cards for `Custom AOSP` and `My Phone`, the Settings mode switcher, allowlisted Delete Image, and channel v2 manifest and Range resume ([#54](https://github.com/rakamhndra/serapis/pull/54)).
- **BYO Phone tool boundary (#55):** [ADR-0035](docs/adr/0035-byo-phone-tool-boundary-and-pairing.md), user-supplied `adb >= 37.0.4` and `scrcpy >= 5.1` that are never bundled, `phone_tools.rs` version and pairing validators, and read-only tool status in `My Phone` mode ([#55](https://github.com/rakamhndra/serapis/pull/55)).
- **Shortcut ownership and cleanup (#56):** [ADR-0036](docs/adr/0036-shortcut-ownership-and-cleanup.md), manifest-tracked shortcut planners, safe manifest-owned cleanup, and Start Menu folder alignment in the NSIS installer ([#56](https://github.com/rakamhndra/serapis/pull/56)).

### Changed

- **Documentation sync (#53):** `README.md`, `assets/brand/README.md`, and `CHANGELOG.md` were synced with the M3 Expressive Launcher GUI and release docs ([#53](https://github.com/rakamhndra/serapis/pull/53)).

### Fixed

- **Release shell first-frame fonts:** install and bind the named Roboto families before the first egui pass so the release GUI does not panic on its first heading; covered by a theme regression test.
- **Installer NSIS 3.10 fixes (#58):** order `Function .onInit` after the optional `.apk` section so `${SEC_APK}` resolves, and embed `0.4.0-alpha` setup PE version metadata through `VIProductVersion` and `VIAddVersionKey` ([#58](https://github.com/rakamhndra/serapis/pull/58)).

## 0.3.0-alpha - 2026-12-21

Published on 2026-12-21 as a Windows x64 pre-release ([v0.3.0-alpha](https://github.com/rakamhndra/serapis/releases/tag/v0.3.0-alpha)).

### Added

- **Launcher GUI (ADR-0023):** the `egui`/`accesskit` Launcher GUI MVP inside `serapis-shell` ([ADR-0023](docs/adr/0023-launcher-gui-egui-shell.md)).
- **Diagnostics bundle (ADR-0024):** `serapis logs collect` writes a deterministic stored-ZIP diagnostics bundle with caps, redaction, and a summary ([ADR-0024](docs/adr/0024-diagnostics-bundle-contract.md)).
- **Windows installer (ADR-0026):** the per-user NSIS 3.10 installer `serapis-*-win-x64-setup.exe`, with the `Serapis.Launcher` AUMID and opt-in HKCU `.apk` association ([ADR-0026](docs/adr/0026-per-user-nsis-windows-installer.md), [evidence](docs/evidence/2026-12-21-windows-nsis-installer.md)).
- **Windows playback-only audio (ADR-0028, #5):** crosvm's automatic `vhost-user virtio-snd` + `win_audio`/WASAPI path plays 48 kHz stereo S16 PCM; WHPX `AudioMode::Default` emits no `--virtio-snd`, while explicit `AudioMode::Null` is rejected before launch, and Linux/KVM keeps `backend=file`/`backend=null` ([ADR-0028](docs/adr/0028-windows-audio-transport.md), [evidence](docs/evidence/2026-12-21-windows-audio-default-path.md)). Automated evidence verifies guest cards, `AudioTrack` completion, and host WASAPI initialization; human-audible confirmation is pending, and microphone/capture, volume UI, and device picker remain deferred.

### Changed

- **Desktop guest image repack (ADR-0025):** guest repack provenance, deterministic EROFS with `lz4hc,9`, and seven verified safe debloat removals, with median boot reduced by 12.65% ([ADR-0025](docs/adr/0025-guest-image-repack-provenance.md), [evidence](docs/evidence/2026-12-21-guest-repack-desktop.md)).
- **Windows audio status:** Windows audio moved from unsupported to playback-only; the v0.2.0-alpha no-audio limitation no longer applies ([ADR-0028](docs/adr/0028-windows-audio-transport.md)).

### Fixed

- **Windows `virtio-input` stderr flood (#16):** crosvm patch `0004` treats Windows non-blocking `virtio-input` `WouldBlock` reads as empty reads instead of `EventsReadError` ([evidence](docs/evidence/2026-12-21-issue16-crosvm-virtio-input-stderr.md)).

## [0.2.0-alpha] - 2026-12-20

### Added

- The portable `serapis-0.2.0-alpha-win-x64.zip` builds and ships `serapis-shell.exe` beside `serapis.exe` and `serapis-supervisor.exe`, plus the patched crosvm (`0001`-`0003`), `libslirp-0.dll`, `r8Brain.dll`, the launcher, preflight, docs, licence files, and a `SHA256SUMS` that covers every packed file.
- M3 per-app windows is accepted for Windows/WHPX on `main` with all five exit gates met and a passing live single-window M1 regression on `efd9196` ([acceptance](docs/evidence/2026-12-20-m3-acceptance.md)); this package includes M3, the `v0.1.0-alpha` zip does not, and Linux/KVM stays paused ([ADR-0011](docs/adr/0011-m1-scope-after-m0.md)).
- `serapis app stop <pkg>`: the CLI sends `stopApp` to the guest, which runs `am force-stop` after
  checking that the package is installed. The request carries both `package_name` (the control-api
  field) and `package`, so an image built before the rename still answers. The package stays
  installed, so `app list` keeps reporting it
  ([evidence](docs/evidence/2026-12-15-app-stop.md)).
- [ADR-0015](docs/adr/0015-windows-audio.md) and the audio gate evidence: `--virtio-snd` is
  refused on Windows (`snd device not supported on Windows`), so no host audio device is created.
  The guest's card state is not established: the `No soundcards found` line predates
  `vendor_dlkm`, where `virtio_snd.ko` loads. Audio stays unsupported; the options and their costs
  are recorded without a selection ([evidence](docs/evidence/2026-12-09-windows-audio.md),
  [diagnosis](docs/evidence/2026-12-14-windows-audio-diagnosis.md)).
- The Windows ADR-0007 spike and its harness: path C fast-failed because crosvm exports no
  surface, path A's Win32 mechanics were measured through
  `crates/serapis-vmm-control/src/win32_window.rs` and
  `crates/serapis-vmm-control/examples/adr0007_reparent.rs`, and ADR-0007 stays Proposed because
  the pinned build presents no guest window
  ([evidence](docs/evidence/2026-12-14-windows-adr-0007-spike.md)).
- Execution plans in `docs/plans/`: an index, milestone closing rules, and the M0 gate written
  before measurement. M0 and M1 are complete down to the command level; M2-M5 are outlined with
  gates.
- Rust workspace skeleton: `crates/serapis-hypervisor` (`LaunchSpec`, argv invariants, A/B/C/D
  hypothesis classification, the `serapis-m0` binary), `crates/serapis-agent-protocol` (`hvc`
  frame codec), and `xtask` (`docs`, `fmt`, `ci`).
- [ADR-0006](docs/adr/0006-shell-egui.md): the Shell uses egui/`eframe`, not Tauri.
- [ADR-0007](docs/adr/0007-window-ownership.md): guest window ownership, decided through a
  spike in M1 (status Proposed).
- `docs/evidence/README.md`: evidence rules and the evidence file format.
- `.github/workflows/ci.yml`: `fmt`, `clippy -D warnings`, and tests on Ubuntu and Windows.
- `rust-toolchain.toml` (Rust 1.100.0) as the only source of the toolchain version.
- [Closing of five open questions](docs/research/2026-12-01-open-questions.md): answers with the
  evidence quality marked apart for verified, derived, estimated, and no evidence yet.
- Prior art research on nine Android projects (`docs/research/2026-12-01-prior-art.md`):
  Cuttlefish, Waydroid, redroid, Anbox, Android Emulator, WSA, Android-x86, scrcpy, and AVD
  image licensing. Holds an 18 item takeaway list with cost, risk, and milestone.
- Reference contracts in `docs/reference/`: boot properties and `hvc` channels, the CLI surface,
  control API vocabulary, and images and distribution channels.
- Device profiles in `profiles/`: `phone`, `tablet`, `desktop`, `snapshot`.
- [ADR-0004](docs/adr/0004-hvc-control-channel.md): the control channel uses virtio-console,
  not vsock.
- [ADR-0005](docs/adr/0005-snapshot-as-separate-mode.md): snapshot as a separate mode.
- Derived requirements R14-R17.
- [ADR-0003](docs/adr/0003-developer-first.md): the first user is a developer.
- Design document §9.10: definition and three options for the BYO-Play path.
- Decision: **BYO-Play is not in v1** (purely Google-free); the BYO-Play script option is
  reviewed after M5.
- `tools/m0/build_gpt_disk.py`: a standard-library raw GPT disk builder for the Windows direct
  boot, with tests. It runs on Windows with no WSL and no `sgdisk`, and replaces the desktop-only
  `sgdisk` script.
- The host control plane runs on Windows (W2): `serapis-hypervisor` gains `ConsoleKind::NamedPipe`
  and the `run-mp` runner for the WHPX backend; `serapis-supervisor` gains a transport seam, a
  `getrandom` session token, and a platform-agnostic binary; `serapis-cli` reaches the supervisor
  over a loopback TCP control socket that authenticates with the token. The Unix control path is
  unchanged ([ADR-0014](docs/adr/0014-windows-transport.md)).
- The session lifecycle and shell run on Windows (W3): `serapis session start/stop` and
  `serapis status` drive a `state.json` lifecycle file; the supervisor restarts crosvm on a link
  death or a watchdog restart; `serapis-hypervisor` emits crosvm's window and input-capture flags;
  and `serapis-shell` is a Material You status and controls window. Rows 9 and 10 of the alpha
  acceptance pass live; row 4 (a visible guest window) is **not established**
  ([W3 evidence](docs/evidence/2026-12-07-windows-w3-session-window.md),
  [spike](docs/evidence/2026-12-14-windows-adr-0007-spike.md)).

### Changed

- `serapis --version` and the package name report `0.2.0-alpha`.
- `launcher.ps1` waits for the session to reach `ready` and then opens `serapis-shell.exe` against the same data directory.
- Alpha quickstart, limitations, troubleshooting, and uninstall docs describe per-app windows, the bounded crosvm log, the M3 image component hashes, and the pre-existing Bluetooth crash.
- Active design, plan and README wording now names the measured Android 17 guest and GKI 6.12 kernel; historical evidence and research notes stay unchanged.
- The Windows preflight separates required runtime checks (OS, WHPX, CPU virtualization, 20 GB disk,
  and the Visual C++ 2015-2022 x64 runtime) from developer checks (Rust, CMake, Ninja, protoc, git,
  and the Android SDK): the developer rows print `WARN` and no longer change the exit code, so a
  machine with no toolchain passes ([clean-package run](docs/evidence/2026-12-15-windows-clean-package.md)).
- The portable alpha documents the Microsoft Visual C++ 2015-2022 (x64) Redistributable as a
  prerequisite; the runtime is not bundled in the zip
  ([clean-package run](docs/evidence/2026-12-15-windows-clean-package.md)).
- Windows host graphics is unavailable on the pinned crosvm: `--gpu` parses `2d`, `3d`, and
  `gfxstream`, but only `2d` initializes; `3d` and `gfxstream` exit with
  `invalid rutabaga build parameters`, and the binary imports no gfxstream/Vulkan/D3D/DXGI runtime.
  `GpuMode::Host` therefore cannot run on Windows until crosvm is rebuilt with a presenter
  ([evidence](docs/evidence/2026-12-14-windows-crosvm-presenter.md),
  [ADR-0007](docs/adr/0007-window-ownership.md)).
- A Windows/WHPX launch spec that selects host GPU mode is rejected before crosvm starts with a
  message that points to ADR-0007, instead of failing later at rutabaga init.
- The guest audio diagnosis settles Issue #5's open question: with the printk ratelimit off,
  `dlkm_loader` loads `virtio_snd.ko` at 6.26-6.82 s and exits 0, so the earlier silence was a
  suppressed success, not a failed load. `No soundcards found` is an ALSA late-init snapshot from
  before `vendor_dlkm` loads, so the guest's final card state is not established
  ([evidence](docs/evidence/2026-12-14-windows-audio-diagnosis.md),
  [ADR-0015](docs/adr/0015-windows-audio.md)). A follow-up boot shows the guest AIDL audio HAL
  loading the primary interface and opening speaker/telephony outputs, but `/proc/asound/cards` is
  not available on Windows, so the kernel card state stays not established
  ([evidence](docs/evidence/2026-12-14-windows-audio-card.md)).
- The Windows sensors responder is part of `serapis-supervisor.exe` and no longer a Python 3
  script: `sensors_host_win.py` is gone, the portable zip does not ship it, and the preflight
  drops its Python check ([evidence](docs/evidence/2026-12-14-windows-rust-sensors.md)). The Unix
  FIFO responder is unchanged.
- Windows audio is **unsupported**: crosvm creates virtio-snd PCI devices and the guest kernel
  loads `virtio_snd.ko`, but the pinned crosvm refuses `--virtio-snd`, so no host audio device is
  created and nothing reaches the host speakers
  ([ADR-0015](docs/adr/0015-windows-audio.md), [evidence](docs/evidence/2026-12-09-windows-audio.md),
  [diagnosis](docs/evidence/2026-12-14-windows-audio-diagnosis.md)). The earlier claim that
  `win_audio` made audio available was wrong.
- The basis for banning redistribution of AOSP CI artifacts is restated as a GPL kernel
  obligation, not an unproven terms-of-service provision.
- r8brain (the audio resampler DLL) enters the §9.1 license matrix for audit before M5.
- The host-guest control channel moves from vsock to `hvc3`; VMM control uses `crosvm_control`.
  vsock assumes `/dev/vhost-vsock` on the host and is not available on Windows.
- Snapshot leaves M1 and the startup path. The target "resume < 3 seconds" is replaced by
  "cold boot < 15 seconds", which must be measured.
- D8 is clarified: prebuilt AOSP images are for local development only, not distribution.
- §9.9 is set: Apache-2.0 license, free monetization, developer as first user.
- M2 (Google layer) leaves the critical path; the execution order becomes M0 → M1 → M3 → M4 → M5.
- M1 gains a developer bridge: `adb` over loopback, `logcat` streaming, fast reinstall, and a
  CLI for install/launch/screenshot.

### Fixed

- The portable package checksum manifest now includes the `docs/` files, so every packed file is verifiable.
- crosvm stderr is drained on a background thread into `<data-dir>/crosvm.err.log`, capped at 8 MiB with one truncation marker; each restart keeps the previous log as `crosvm.err.log.1`, output past the cap is discarded so a noisy crosvm cannot fill the disk, and log failures are reported without stopping supervision.
- The Windows preflight no longer requires the Visual C++ **debug** runtime (`ucrtbased.dll`,
  `vcruntime140d.dll`); it checks `vcruntime140.dll` and `vcruntime140_1.dll`, which is what the
  release-CRT `r8Brain.dll` and `crosvm.exe` import
  ([evidence](docs/evidence/2026-12-15-windows-preflight-followups.md)).
- The preflight disk floor is phase-aware: 20 GB before `init` writes the image set and 5 GB once
  the data directory is complete (the same four files `init` checks), so a second `launcher.ps1`
  run no longer reports a false required failure; the probe measures the target volume (`-DataDir`
  or the per-user default), fails instead of guessing when that volume is ambiguous, and `launcher.ps1`
  stops when the preflight fails instead of running `init` on a full volume
  ([evidence](docs/evidence/2026-12-15-windows-preflight-followups.md)).
- The Windows package shipped a debug-built `r8Brain.dll` that imported `ucrtbased.dll` and
  `VCRUNTIME140D.dll`; it is rebuilt from `r8brain-free-src` `version-6.5` with the Release CRT and
  stays a drop-in for the unchanged `crosvm.exe`
  ([evidence](docs/evidence/2026-12-15-windows-r8brain-release-crt.md)).
- A rejected launch now names the problem instead of a Rust enum: `Violation` implements
  `Display`, so `--audio default` on Windows reports the `--virtio-snd` refusal and ADR-0015
  rather than `invalid launch spec: [AudioNeedsUnix]`.
- `session start` no longer keeps a caller's redirected stdout or stderr open after the CLI
  exits. The detached supervisor inherited every inheritable handle from the CLI, so a harness
  that read the output to EOF waited for the whole session
  ([issue #10](https://github.com/rakamhndra/serapis/issues/10),
  [evidence](docs/evidence/2026-12-13-windows-session-start-inheritance.md)).
- The WHPX boot reaches `sys.boot_completed=1`. The blocker was a missing `frp` partition, which
  `PersistentDataBlockService` opens at boot; its absence timed the service out, `system_server`
  was killed, and `zygote` appeared to crash-loop
  ([spike evidence](docs/evidence/2026-12-07-windows-boot-spike.md)).
- crosvm's `--socket` takes a named pipe on Windows, not a file path; a path fails with
  `failed to create control server ... os error 123`
  ([crosvm-flags](docs/reference/crosvm-flags.md)).

## [0.1.0-alpha] - 2026-12-09

The first release you can run. It is **Windows x64 only**, **unsigned**, and it runs a real AOSP
guest with no Play Services.

### What this release gives you

- Install an APK, launch it in the guest, and retrieve a screenshot: `serapis app install`,
  `app launch`, `app list`, `app shot`. Screenshots come back as a 720x1080 PNG. The pinned Windows
  crosvm does not present guest pixels in a visible host window; this is recorded as not established
  in the [alpha acceptance](docs/evidence/2026-12-07-windows-alpha-acceptance.md) and
  [ADR-0007 spike](docs/evidence/2026-12-14-windows-adr-0007-spike.md).
- A session you can stop and recover. `serapis session stop` leaves no `crosvm` process behind,
  and after the VM is killed the supervisor restarts it and returns to `ready` on its own.
- `serapis init` downloads an image from a channel or assembles one from a vendor directory,
  checks the SHA-256, and is safe to re-run.
- A portable zip with a preflight check and a launcher, so nothing needs installing:
  `serapis-0.1.0-alpha-win-x64.zip`.

### Not in this release

- **Audio.** The guest runs without sound; there is no Windows audio backend yet.
- **Play Services, ARM, Widevine, VPN apps.** The image is plain AOSP and x86_64 only.
- **Windows guest network and `--shared-dir`.** Accepted for the alpha.
- `app uninstall`, `app stop` and `app launch --wait-ready` are not finished.

An unsigned, early build: verify the download against `SHA256SUMS` before running it. The full
list is in [the alpha limitations](docs/alpha/limitations.md).

### Added

- One portable Windows package: `serapis.exe`, `serapis-supervisor.exe`, the pinned `crosvm.exe`
  with the runtime DLLs it loads, the sensors responder, a launcher, a read-only preflight, the
  licence files, the alpha user docs, and `SHA256SUMS` (`cargo xtask package`).
- `serapis init --channel <url>` downloads the newest channel entry, verifies its size and
  SHA-256, and extracts it; `--vendor <dir>` assembles a disk from an image directory.
- `serapis app list` over a new `list_packages` agent method.
- The session lifecycle and the Material You controls window (`serapis-shell`).
- A Windows host guide and `tools/windows/preflight-windows.ps1`, which changes nothing.

### Changed

- `serapis --version` now reports `0.1.0-alpha`, matching the tag and the artifact name.
- The guest boots with `androidboot.selinux=permissive` so the agent can open `/dev/hvc3`.

### Fixed

- `session stop` could leave `shutting_down` on disk after the supervisor had exited; the CLI now
  waits for it to exit before it forgets the record.
- The portable zip did not ship `libslirp-0.dll` and `r8Brain.dll`, so `crosvm` failed to start
  with `STATUS_DLL_NOT_FOUND`; `xtask package` copies them and starts the packaged binary once.
- A graceful stop left crosvm's multiprocess workers running; the supervisor now kills the whole
  process tree.
- The guest agent could die silently when it opened `hvc` too early; it retries with a bound.

### Known issues

- Snapshots only work in software-graphics mode.

## [0.1.0] - 2026-12-01

First release: a **design document**, not software. There is no application to run yet; this
release sets the specification and the project governance.

### Added

- Full technical specification (`docs/design/2026-12-01-serapis-design.md`):
  - three-process architecture with a narrow protocol (Section 1)
  - M0-M5 roadmap with kill criteria set in advance (Section 2)
  - supervisor state machine and data flow (Section 3)
  - error handling and observability (Section 4)
  - six-layer test strategy, GPU probe ladder, six-category fault injection (Section 5)
  - derived requirements R1-R13 (Section 6, 9.8)
  - license matrix, risk zones, legal decisions L1-L8, distribution, update policy (Section 9)
- Project identity: README, logo (lockup + symbol), palette `#FFFFFF` / `#3DDC84`.
- CC BY 3.0 attribution for the Android robot head in the logo.
- Apache-2.0 license and NOTICE file.
- Standard repository layout: issue and pull request templates, CODE_OF_CONDUCT, SECURITY,
  CONTRIBUTING, and CHANGELOG.
- Architecture decision records (ADR) with their index.
- `tools/check_docs` validates relative links, asset presence, SVG validity, and file encoding.
  Runs in CI on every push and pull request.

### Decisions

- Approach C chosen: one lightweight VM (crosvm + gfxstream) for Windows and Linux, not a
  framework reimplementation.
- Apache-2.0 chosen over MIT and GPL-3.0
  ([ADR-0002](docs/adr/0002-license-apache-2.0.md)).
- The logo uses the Android robot head under CC BY 3.0, with attribution and trademark limits
  stated explicitly.

[0.4.0-alpha]: https://github.com/rakamhndra/serapis/releases/tag/v0.4.0-alpha
[0.3.0-alpha]: https://github.com/rakamhndra/serapis/releases/tag/v0.3.0-alpha
[0.2.0-alpha]: https://github.com/rakamhndra/serapis/releases/tag/v0.2.0-alpha
[0.1.0-alpha]: https://github.com/rakamhndra/serapis/compare/v0.1.0...v0.1.0-alpha
[0.1.0]: https://github.com/rakamhndra/serapis/releases/tag/v0.1.0
