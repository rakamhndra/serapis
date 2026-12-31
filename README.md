<p align="center">
  <img src="assets/brand/serapis-lockup-background.png" width="512" alt="Serapis">
</p>

<p align="center"><strong>Android Compatibility Layer for Windows and Linux</strong></p>

<p align="center">
  <a href="LICENSE"><img alt="License: Apache 2.0" src="https://img.shields.io/badge/license-Apache--2.0-blue"></a>
  <a href="https://github.com/rakamhndra/serapis/releases/tag/v0.6.0-alpha"><img alt="Release: v0.6.0-alpha" src="https://img.shields.io/badge/release-v0.6.0--alpha-blueviolet"></a>
  <a href="#platforms"><img alt="Platforms: Windows, Linux" src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux-lightgrey"></a>
</p>

<p align="center">Runs Android apps as native windows on Windows 10/11 and Linux x64, from one codebase.</p>

> [!IMPORTANT]
> **Project stage: `v0.6.0-alpha` is prepared on `feat/v0.6.0-alpha-native-ui` and awaits user approval before merge, tag, and publish; `v0.5.0-alpha` (`6e13176`) remains the latest published Windows x64 pre-release.**
> The [v0.6.0-alpha release candidate](https://github.com/rakamhndra/serapis/releases/tag/v0.6.0-alpha) replaces the egui launcher with a native WinUI 3 shell on Windows and a relm4/GTK4/libadwaita seam on Linux ([ADR-0039](docs/adr/0039-windows-winui3-shell.md), [ADR-0040](docs/adr/0040-linux-relm4-gtk4-ui.md)), adds the two-option NSIS installer, tray-resident lazy AOSP start, honest `boot_completed` readiness, real app labels and icons, and the live A7/B1-B5 verification recorded in the [release evidence](docs/evidence/2026-12-31-v0.6.0-alpha-release-evidence.md); the [v0.5.0-alpha release page](https://github.com/rakamhndra/serapis/releases/tag/v0.5.0-alpha) remains the latest published build with the emerald launcher, live ADB pairing/apps, scrcpy 5.1+ windows, live shortcut pinning, and one-click Setup AOSP via GitHub Releases Channel v2 ([ADR-0038](docs/adr/0038-aosp-ci-mirror-vendor-zip-channel.md)).
> The release candidate still has no Linux runtime acceptance, the default Setup AOSP channel image is the stock AOSP CI image without the agent, and the WinUI shell has no light theme yet; see the [v0.6.0-alpha plan](docs/plans/2026-12-29-v0.6.0-alpha-native-ui.md).
> It has **Windows playback-only audio**: crosvm's automatic vhost-user `virtio-snd` + `win_audio`/WASAPI path plays 48 kHz stereo S16 PCM, the launcher Audio tile controls the Windows master playback volume, and microphone/capture and device picker are not implemented ([ADR-0028](docs/adr/0028-windows-audio-transport.md)).
> The alpha also has no Play Services and no ARM, and it needs a WHPX-capable Windows 10 22H2+ or Windows 11 host (with no Python runtime requirement).
> Start with the [quickstart](docs/alpha/quickstart.md) and read the [limitations](docs/alpha/limitations.md) first.
>
> Linux x64 remains at M1: the guest control plane is proven, but the shell, audio, and acceptance rows are not accepted and the work is paused until a non-nested KVM host with a GPU exists ([ADR-0011](docs/adr/0011-m1-scope-after-m0.md)).
> Task status and open gates are tracked in [docs/plans/](docs/plans/).

## Contents

- [What Serapis is](#what-serapis-is)
- [Platforms](#platforms)
- [Why not "Wine for Android"](#why-not-wine-for-android)
- [Architecture](#architecture)
- [Principles](#principles)
- [Roadmap](#roadmap)
- [What we do not build](#what-we-do-not-build)
- [Accepted limitations](#accepted-limitations)
- [Repository layout](#repository-layout)
- [Documentation](#documentation)
- [Contributing](#contributing)
- [Security](#security)
- [License](#license)
- [Attribution](#attribution)

## What Serapis is

Serapis runs an APK as a desktop application: one window, a taskbar icon, mouse and
keyboard input, audio, clipboard, and file access, without opening a full Android emulator.

The first audience is **developers** who want to test their APK outside an emulator.
Ordinary users follow once v1 is stable ([ADR-0003](docs/adr/0003-developer-first.md)).

The guest is **real AOSP** inside a lightweight VM, not a reimplementation. The next
section explains why.

## Platforms

- **Windows x64:** `v0.6.0-alpha` supports Windows 10 22H2+ and Windows 11 hosts with WHPX and the Microsoft Visual C++ 2015-2022 x64 Redistributable; no Python runtime is required.
- **Linux x64:** the M1 guest control plane is proven, but the shell, audio, and acceptance rows are paused until a non-nested KVM host with a GPU exists ([ADR-0011](docs/adr/0011-m1-scope-after-m0.md)); the v0.6.0-alpha branch adds a relm4/GTK4/libadwaita UI seam and CI compile gate without runtime acceptance yet ([ADR-0040](docs/adr/0040-linux-relm4-gtk4-ui.md)).

## Why not "Wine for Android"

Wine exists because Win32 is a narrow, stable, documented API contract. A Windows
application talks to a limited set of DLLs.

Android has no contract like that. An application talks to the whole OS:

| Layer | What it covers |
|---|---|
| Java/Kotlin (DEX) | the `android.*` framework, thousands of classes, different in every release |
| IPC | Binder plus dozens of system services |
| Native | `.so` files linked against **bionic libc**, not glibc |
| Graphics/audio | SurfaceFlinger, gralloc, EGL/GLES, AAudio |
| Services | Google Play Services, FCM, Play Integrity |

Reimplementing all of it amounts to rebuilding Android, and the result still could not run
commercial apps, because Play Services cannot be imitated.

So Serapis takes the proven route: **run real Android, as fast as possible.** What we build
is the integration layer: windows, input, audio, files, network, and lifecycle management.

## Architecture

```
        HOST (Windows 10/11 / Linux)                    GUEST (Android 17 x86_64)
┌──────────────────────────────────┐        ┌──────────────────────────────────┐
│  Shell / UI                      │        │  Guest Agent      SurfaceFlinger │
│      │                           │        │      │                   │       │
│  VM Supervisor ──── hvc RPC ──────┼────────┼──────┘                   │       │
│      │                           │        │                          │       │
│      └──── crosvm (KVM / WHPX) ──┼────────┼── gfxstream ─────────────┘       │
└──────────────────────────────────┘        └──────────────────────────────────┘
             │                                                │
        host GPU ◀──────────── shared memory ──────────────────┘
```

| Component | Role |
|---|---|
| **Shell** | app list, launcher, settings, window management |
| **VM Supervisor** | wraps crosvm; the hypervisor backend is swappable (KVM / WHPX / QEMU) |
| **Guest Agent** | a system app inside AOSP; launch, resize, clipboard, intents |
| **gfxstream** | renders the guest straight to the host GPU, with no video encode |
| **virtio-fs / snd / input / NAT** | files (`virtio-fs`, Linux only on the pinned crosvm), audio (Linux: `--virtio-snd` backend; Windows: crosvm's automatic vhost-user `virtio-snd` + `win_audio`/WASAPI playback only, [ADR-0028](docs/adr/0028-windows-audio-transport.md)), input, network (decided in M0) |
| **hvc0-hvc4** | virtio-console channels: kernel log, logcat, RPC, events (twenty ports in total, [ADR-0010](docs/adr/0010-console-port-layout.md)) |

The control channel uses a multiplexed virtio-console rather than vsock. vsock in crosvm
assumes `/dev/vhost-vsock` on the host, and Windows does not have it
([ADR-0004](docs/adr/0004-hvc-control-channel.md)).

The full design, including the state machine and data flow, is in the
[design document](docs/design/2026-12-01-serapis-design.md).

## Principles

1. **Narrow protocol over layered FFI.** Host and guest talk over schema-checked RPC, so
   most of the code can be tested without a VM.
2. **The VM must never freeze the host UI.** Every call has a timeout, and a failure
   produces a clear message rather than a spinner that never ends.
3. **Reuse rather than rebuild.** crosvm (BSD-3), gfxstream (Apache-2.0), AOSP (per file).
   We write no hypervisor and no GPU driver.
4. **Highest risk first.** Graphics on Windows is the one thing that can cancel the
   project, so it is the first job rather than the last.
5. **No telemetry.**
6. **Measure, do not assume.** A number like "3 second resume" only appears after it has
   been measured. If a primary source says a feature is unsupported, it stays out of the
   plan until there is evidence otherwise.

## Roadmap

| M | Name | Evidence |
|---|---|---|
| **M0** | Feasibility spike | the Android home screen appears in a host window |
| **M1** | Single-window MVP | Windows M1 feature set closed by `v0.1.0-alpha` and superseded by M3 in `v0.2.0-alpha`; Linux x64 M1 remains unaccepted |
| **M2** | Google layer (optional) | the Play Store can install one app |
| **M3** | Per-app windows | 3 apps = 3 native windows, snappable |
| **M4** | Container backend on Linux | the same apps, lower CPU overhead |
| **M5** | Distribution | the installer works on a clean machine |

**M3** is complete for Windows/WHPX and shipped in [`v0.2.0-alpha`](https://github.com/rakamhndra/serapis/releases/tag/v0.2.0-alpha); the latest published Windows x64 pre-release is [`v0.5.0-alpha`](https://github.com/rakamhndra/serapis/releases/tag/v0.5.0-alpha), which adds the emerald launcher, live ADB and scrcpy phone windows, live shortcut pinning, and one-click Setup AOSP via GitHub Releases Channel v2 ([M3 acceptance](docs/evidence/2026-12-20-m3-acceptance.md)); the `v0.1.0-alpha` zip predates M3, and Linux/KVM stays paused ([ADR-0011](docs/adr/0011-m1-scope-after-m0.md)).
The `v0.6.0-alpha` release candidate moves the host UI to native WinUI 3 on Windows and a relm4/GTK4/libadwaita seam on Linux, awaits user approval before tag and publish, and tracks its gates in [docs/plans/2026-12-29-v0.6.0-alpha-native-ui.md](docs/plans/2026-12-29-v0.6.0-alpha-native-ui.md).

**Execution order:** M0 → M1 → M3 → M4 → M5. M2 (Google layer) is off the critical path,
because developers test their own APK and do not need the Play Store.

The first public alpha, `v0.1.0-alpha`, was built on **Windows first** and ended the M1 feature set
([ADR-0013](docs/adr/0013-windows-first-v0.1.0-alpha.md), [Windows plan](docs/plans/2026-12-07-windows-v0.1.0-alpha.md)).
M1 on Linux is paused until a non-nested KVM host with a GPU exists.

M0 has **kill criteria** fixed in advance: if crosvm/WHPX cannot boot within five working
days, the Windows backend moves to QEMU; if gfxstream cannot be embedded, v1 ships
Linux-only. The initial nested-host M0 result deferred Windows to v1.5, which is historical context
in [design §2](docs/design/2026-12-01-serapis-design.md) and
[ADR-0011](docs/adr/0011-m1-scope-after-m0.md); [ADR-0013](docs/adr/0013-windows-first-v0.1.0-alpha.md)
later made Windows the first alpha target, and `v0.5.0-alpha` now ships M3 per-app windows with the Launcher GUI on Windows/WHPX.

Runnable plans live in [docs/plans/](docs/plans/). The current work is the [v0.6.0-alpha native UI plan](docs/plans/2026-12-29-v0.6.0-alpha-native-ui.md); the M0-M5 milestone plans are historical reference, with M0 and M1 written down to the command and M2-M5 kept as outlines with gates fixed in advance. The Linux x64 M1 resume point remains the
[M1 handoff](docs/plans/2026-12-05-m1-handoff.md), while post-M3 work is tracked in [docs/plans/](docs/plans/).

## What we do not build

Our own hypervisor · our own GPU driver · an ARM→x86 translator · a framework
reimplementation · redistribution of the Play Store or GApps · ARM64 Windows support in v1.

## Accepted limitations

| Limitation | Cause |
|---|---|
| v1 ships without Play Services | GApps cannot be redistributed; the v1 image is plain AOSP (§9.10) |
| Banking apps do not run | Play Integrity needs hardware attestation, which no VM has, including Microsoft's official WSA |
| Widevine L1 is unavailable | per-device licence, proprietary |
| VPN apps are unsupported | they need TUN, which conflicts with user-mode NAT |
| v1 is x86_64 only | the ARM translator is proprietary |
| Snapshots only in software-graphics mode | crosvm and Cuttlefish do not support snapshots with accelerated graphics ([ADR-0005](docs/adr/0005-snapshot-as-separate-mode.md)) |

These limits are stated in the UI and the FAQ, so users do not have to discover them.

## Repository layout

```
DESIGN.md         native host UI design contract
assets/brand/     identity assets (SVG + PNG)
crates/           Rust workspace: hypervisor, agent protocol, supervisor, CLI, shell, and supporting crates across M1-M3
guest/            Guest Agent (Kotlin) and M3 window bridge across M1-M3
xtask/            development commands (docs, fmt, ci, vm-test, package)
docs/design/      technical specification
docs/plans/       per-milestone plans; M0 and M1 down to the command
docs/evidence/    raw numbers and gate verdicts
docs/adr/         architecture decision records
docs/reference/   contracts: boot properties, CLI, control API, images
docs/research/    evidence and prior art that changed a decision
profiles/         device profiles (phone, tablet, desktop, snapshot)
tools/            documentation checks, M0-M3 probes, and M1 image tools
```

Crates that exist today: `serapis-hypervisor` (the `LaunchSpec` model, the GPT and image
builders, and the M0 hypothesis classifier), `serapis-agent-protocol` (the `hvc` frame and RPC
codec), `serapis-core` (profiles and the supervisor state machine), `serapis-supervisor`,
`serapis-cli`, `serapis-shell` (native WinUI 3 launcher and toolkit-neutral controller), `serapis-provision` (Channel v2
manifest validation, mirror provenance, verified downloads, and SHA-256 digests), `serapis-vmm-control`, and `xtask`. The guest agent is Kotlin under
`guest/agent`. The M1 and M3 details are in the [M1 plan](docs/plans/2026-12-01-m1-single-window.md)
and [M3 plan](docs/plans/2026-12-01-m3-per-app-windows.md).

## Documentation

| Document | Contents |
|---|---|
| [Design direction](DESIGN.md) | native host UI design contract and anti-slop delivery gate |
| [Technical design](docs/design/2026-12-01-serapis-design.md) | architecture, roadmap, test strategy, licence and distribution |
| [Per-milestone plans](docs/plans/) | current v0.6.0-alpha plan plus historical M0-M5 steps and gates |
| [ADRs](docs/adr/) | the decisions taken so far |
| [Reference contracts](docs/reference/) | boot properties, CLI, control API, images and channels |
| [Evidence](docs/evidence/) | raw numbers and gate verdicts |
| [Device profiles](profiles/) | phone, tablet, desktop, snapshot |
| [Alpha user docs](docs/alpha/) | quickstart, troubleshooting, limitations, uninstall |
| [Prior-art research](docs/research/2026-12-01-prior-art.md) | what we took from nine Android projects |
| [Attribution](ATTRIBUTION.md) | CC BY 3.0 for the Bugdroid head, trademark limits |
| [Changelog](CHANGELOG.md) | change history |

## Contributing

The project is an active Windows x64 pre-release, with `v0.6.0-alpha` native UI release candidate open for approval and `v0.5.0-alpha` as the latest published build. The most useful contributions right now are testing on Windows 10/11 with WHPX and clear bug reports, Linux x64 backend work, and fixes for the remaining alpha limitations listed in [docs/alpha/limitations.md](docs/alpha/limitations.md).

Read [CONTRIBUTING.md](CONTRIBUTING.md) before opening an issue or pull request. All
participation falls under the [Code of Conduct](CODE_OF_CONDUCT.md).

## Security

Serapis runs untrusted code and shares the host filesystem into it. Report vulnerabilities
through [SECURITY.md](SECURITY.md), not a public issue.

## Project decisions

| Decision | Value |
|---|---|
| Licence | **Apache-2.0** ([ADR-0002](docs/adr/0002-license-apache-2.0.md)) |
| Monetisation | **free**, with no paid tier |
| First users | **developers**, then ordinary users ([ADR-0003](docs/adr/0003-developer-first.md)) |
| BYO-Play route | **A for v1**, plain and Google-free; option B is reviewed after M5 |

## License

[Apache License 2.0](LICENSE). See also [NOTICE](NOTICE).

Why we chose it, against the two alternatives that come up most often:

| | Apache-2.0 (chosen) | MIT | GPL-3.0 |
|---|---|---|---|
| Explicit patent grant | ✅ §3 | ❌ | ✅ (implicit) |
| Trademark clause | ✅ §6 | ❌ | ❌ |
| Can be embedded in a commercial product | ✅ | ✅ | ❌ |
| Compatible with our dependencies | ✅ BSD-3, Apache-2.0, MIT | ✅ | ✅ but it forces them |

This project touches graphics, codecs, and virtualisation, which are areas with real
patent exposure. MIT grants no patent rights at all. GPL-3.0 stops distributions and
commercial products from adopting it. Apache-2.0 gives both without that cost.

One caveat: the Linux kernel's copyleft obligation (GPL-2.0-only) still applies whatever
licence the project uses, and we meet it by publishing the source and the build scripts
(design §9.3).

## Attribution

The Serapis logo contains the Android robot head, used under **CC BY 3.0**. Full
attribution, the changes we made, and the trademark limits are in
[ATTRIBUTION.md](ATTRIBUTION.md).
