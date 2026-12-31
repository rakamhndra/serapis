# Evidence

One file per milestone or per decision. Files here hold **raw numbers** and the commands
that produced them, not a comfortable summary.

## Rules

1. **Every number comes with its command.** "fps 42" is not evidence; "42 fps from
   `dumpsys SurfaceFlinger --latency`, command in the block below" is evidence.
2. **Measure three times.** Report p50, p95, and max. A single number is an anecdote.
3. **Record the machine.** CPU, RAM, GPU, driver version, and OS version. Numbers from
   another machine must not be written as project numbers.
4. **Write down the failures.** An evidence file that holds only successes is a brochure.
5. **Large files stay out of git.** Raw artifacts (logs, PNGs, recordings) go to `run/`,
   which is ignored. Only markdown files and processing scripts are committed.
6. **No number changes after a gate is decided.** Revisions are marked in the history table
   of the evidence file, with date and reason.

## File table

| File | Milestone | Contents |
|---|---|---|
| `2026-12-01-m0-linux.md` | M0 | Cuttlefish baseline, argv replay, `adb`, `hvc`, gfxstream, latency |
| `2026-12-01-m0-windows.md` | M0 | crosvm build, WHPX boot, gfxstream A/B/C/D classification |
| `2026-12-01-m0-prerequisites.md` | M0 | environment prerequisites: host identity and §0 checks before task 1 |
| `2026-12-01-m0-decision.md` | M0 | gate verdict and its consequences |
| `2026-12-01-m1-window-spike.md` | M1 | window ownership prototype (ADR-0007) |
| `2026-12-01-m1-ci.md` | M1 | evidence of a red PR when the contract changes |
| `2026-12-01-m1-vmm-control.md` | M1 | pause and resume a live crosvm through the Rust wrapper |
| `2026-12-01-m1-supervisor-transport.md` | M1 | crosvm connects to host-bound Unix console sockets; handshake path |
| `2026-12-01-m1-supervisor-boot.md` | M1 | supervisor boots Android to `sys.boot_completed=1` (2D + sensors) |
| `2026-12-04-m1-agent-install-handshake.md` | M1 | offline agent install into the system image; handshake attempt and the tty framing problem |
| `2026-12-04-m1-control-plane.md` | M1 | CLI to supervisor to agent over the control socket; status verified, launch/shot guest-side failure |
| `2026-12-05-m1-devices.md` | M1 | audio, clipboard and file-path-check scaffolding; the in-guest audio test is deferred |
| `2026-12-05-m1-devbridge.md` | M1 | adb developer bridge state machine; the real `adb` session is deferred |
| `2026-12-01-m1-acceptance.md` | M1 | the acceptance run: control plane proven, the shell, audio and latency rows not accepted |
| `2026-12-05-m0-m1-review.md` | M0-M1 | OCR plus a manual re-check of the whole M0-M1 change set; the contract drift is corrected under ADR-0012 and the findings are fixed |
| `2026-12-07-windows-alpha-acceptance.md` | v0.1.0-alpha | the Windows alpha acceptance run; all 13 rows closed |
| `2026-12-07-windows-boot-spike.md` | v0.1.0-alpha | P0.5 boot spike: crosvm builds and runs, 2D window created; boot blocked on the GPT/composite disk |
| `2026-12-07-windows-w2-control-plane.md` | v0.1.0-alpha | Windows control plane: `run-mp`, named pipes as client, loopback TCP control socket, authenticated `GetStatus` round trip |
| `2026-12-07-windows-w3-session-window.md` | v0.1.0-alpha | Windows W3 session lifecycle, crosvm guest window creation (corrected 2026-12-14), restart, and Material You status shell; rows 4, 9, 10 recorded with the HWND caveat |
| `2026-12-08-recovery-poweroff.md` | v0.1.0-alpha | forced power-off recovery: `taskkill` on crosvm, status transition, screenshot, and clean stop |
| `2026-12-08-row-5-user-apk.md` | v0.1.0-alpha | arbitrary user APK built in a Codespace, installed on the agent guest, and launched |
| `2026-12-08-session-stop-race.md` | v0.1.0-alpha | intermittent `shutting_down` state after a clean stop: cause and fix |
| `2026-12-08-stability-run.md` | v0.1.0-alpha | one-hour stability run on the agent guest with twelve status samples and a clean stop |
| `2026-12-08-track-a-guest-agent.md` | v0.1.0-alpha | guest agent built, signed, injected, and verified with a real `serapis status` |
| `2026-12-08-track-b-init.md` | v0.1.0-alpha | `serapis init --vendor` assembles `kernel.bin`, `initramfs.img`, `super.raw`, and `gpt.raw` idempotently |
| `2026-12-08-track-d-app-surface.md` | v0.1.0-alpha | `app list`, `launch`, `shot`, and `install` over the control socket and `hvc3` |
| `2026-12-08-track-e-packaging.md` | v0.1.0-alpha | `cargo xtask package` portable alpha zip staging and contents |
| `2026-12-09-windows-audio.md` | v0.1.0-alpha | Windows audio gate G4: stock guest has no sound card and `--virtio-snd` fails; later Audio row closed by ADR-0028 |
| `2026-12-09-alpha-rebuild.md` | v0.1.0-alpha | the shipped artifact rebuilt from the release commit and re-exercised end to end |
| `2026-12-10-agent-image-build.md` | M1 | the two-half agent build run for real: a `0754` injected directory stopped the agent, the artifact was repaired and reaches `ready` |
| `2026-12-10-windows-2h-stability.md` | v0.1.0-alpha | two hours on the repaired agent disk: `ready` to `session stop` with no restart, plus launch/shot baseline |
| `2026-12-13-windows-session-start-inheritance.md` | v0.1.0-alpha | the detached supervisor no longer keeps a caller's redirected stdout/stderr open; before/after runs and a console run |
| `2026-12-14-windows-rust-sensors.md` | v0.1.0-alpha | the sensors responder is built into `serapis-supervisor.exe`; the package drops Python 3 and three runs boot, screenshot and stop without it |
| `2026-12-14-windows-audio-diagnosis.md` | v0.1.0-alpha | one boot with the printk ratelimit lifted: `dlkm_loader` loads `virtio_snd.ko` successfully; the guest's card state after the load is not established |
| `2026-12-14-windows-audio-card.md` | v0.1.0-alpha | after the module load the Android HAL loads and opens speaker/telephony outputs; a direct `/proc/asound/cards` read is not available on this image, so the kernel card state stays not established |
| `2026-12-14-windows-input-storm.md` | v0.1.0-alpha | three controlled runs show the `virtio-input` pipe-error storm is independent of GPU and display flags; the pin creates nonblocking input pipes and treats the no-data read as a fatal error |
| `2026-12-14-windows-adr-0007-spike.md` | M3 | the Windows window-ownership spike: path C has no frame source; path A's Win32 mechanics work, but the pinned build presents no guest window, so ADR-0007 stays Proposed |
| `2026-12-14-windows-crosvm-presenter.md` | M3 | the pinned Windows crosvm compiles only the 2D path: `3d`/`gfxstream` fail at rutabaga init and the PE has no Vulkan/D3D/DXGI/gfxstream-backend import, so no presenter exists |
| `2026-12-15-windows-crosvm-presenter-build-spike.md` | M3 | a `vulkan_display` build compiles on Windows but presents nothing (no `VulkanCreateParams`, no `show()`), and `gfxstream`/`gfxstream_display` fail at the build script and at link |
| `2026-12-15-windows-clean-package.md` | v0.1.0-alpha | the portable zip verified in a toolchain-free, Python-free environment: 11 checksums, preflight runtime/developer split, `ready`, 152 packages, 720x1080 shot, clean stop; the shipped `r8Brain.dll` needed the Visual C++ debug runtime and blocked a clean install |
| `2026-12-15-windows-r8brain-release-crt.md` | v0.1.0-alpha | `r8Brain.dll` rebuilt from `r8brain-free-src` `version-6.5` with `/MD` (70,656 B, no `ucrtbased`/`VCRUNTIME140D`), drop-in for `crosvm.exe`, MIT audit closed, clean-path session re-verified |
| `2026-12-15-windows-preflight-followups.md` | v0.1.0-alpha | the preflight requires the release CRT only and applies a 20 GB pre-install / 5 GB post-install disk floor; nine cases measured, including the launcher phase selection |
| `2026-12-15-app-stop.md` | M1 | `app stop` across the CLI, protocol and guest agent, proven on a rebuilt agent disk with `am force-stop` |
| `2026-12-16-windows-crosvm-2d-presenter.md` | M3 | a 2D CPU/GDI presenter shows a visible 720x1080 guest window; per-run p95 3.9-358.2 ms, resize flaky, keyboard not established; ADR-0007 stays Proposed |
| `2026-12-16-windows-crosvm-2d-presenter-followup.md` | M3 | split `copy_us`/`paint_us` shows the tail is the present path, not the guest copy; WndProc-side `StretchDIBits` gives idle p95 4.1-5.5 ms, non-black resize 3/3 and a guest keyboard counter 1-4; one host-busy run at 85 ms p95 is reported, ADR-0007 stays Proposed |
| `2026-12-17-m3-window-bridge.md` | M3 | Task 1 prototype: `0002` multi-display patch gives two visible `CROSVM_1` windows (720x1080, 536x960); guest sees displays 0 and 2 but `SecondaryDisplayPolicy` forces mirroring and `canHostTasks=false` on display 2, so `launchDisplayId=2` is refused; §5 answers recorded; fast-fail |
| `2026-12-18-m3-window-bridge-desktop-mode.md` | M3 | `on post-fs-data` sets `persist.wm.debug.desktop_mode_enforce_device_restrictions=0`: display 2 reports `canHostTasks=true` and Settings launches and displays, but WMShell's freeform desk creation on display 0 throws `unsupported windowingMode=5` and crash-loops SystemUI; windows show neither Settings nor home; fast-fail at the next layer; records the Android 17 image identity |
| `2026-12-18-m3-window-bridge-desktop-policy.md` | M3 | static RRO setting `config_isDesktopModeSupported=true` injected at `/system/overlay` with the property reverted: `Force enable mirroring` still fires and `canHostTasks` ends false because `PackagePartitions` marks the system partition `containsOverlay=false` and the overlay is never scanned; launch refused; fast-fail |
| `2026-12-18-m3-window-bridge-desktop-product-rro.md` | M3 | same RRO placed on the repacked `product_a` at `/product/overlay`: scanned by PackageManager, `canHostTasks` stays true, no `Force enable mirroring`, 0 SystemUI crashes, desk skipped as desktop ineligible, Settings launched and displayed; visual acceptance fast-fails because the guest keyguard re-showed and occluded both windows |
| `2026-12-18-m3-window-bridge-desktop-product-rro-unlocked.md` | M3 | same image with the probe's host-side swipe unlock and crosvm's `--input multi-touch[path=display]`: keyguard transitions `LOCKSCREEN -> GONE`, keyguardShowing=false, Settings displays on display 2 and the after captures show Settings in window #1 and launcher home in window #0; 0 SystemUI deaths, 1 pre-existing `com.android.bluetooth` `am_crash` line; vertical slice passes |
| `2026-12-18-m3-task-registry-windows.md` | M3 | Task 2 fixed scanout pool and task registry: three displays (guest ids 0, 2, 3), three shell-launched tasks (Settings, DeskClock, Gallery2) in three eframe task windows, three non-black captures; 0 SystemUI deaths and 1 pre-existing Bluetooth crash |
| `2026-12-19-m3-task3-focus-input.md` | M3 | Task 3 focus sync and per-display input: crosvm `0003`, three touch devices associated with displays 0, 2, 3, Win32 focus to guest `setFocusedRootTask`/`onResume`, keyboard delivered only to the focused fixture, touch delivered to displays 2 and 3; 0 SystemUI deaths |
| `2026-12-19-m3-task4-resize-dpi.md` | M3 | Task 4 live host resize and per-window DPI: `resizeTask`/`app resize`, two real Win32 snap cycles at 958x1041@458 with deterministic MoveWindow fallback, constant dp width 335, restore to 670x1200@320, task 15 isolation, Task 3 focus/key/touch invariants, 0 SystemUI deaths |
| `2026-12-19-m3-task5-close-task.md` | M3 | Task 5 close lifecycle: host `WM_CLOSE` and `app close` call `closeTask` with `clearResize` plus the `stopApp` path, closed tasks leave the active activity list and SurfaceFlinger, packages stay installed and relaunch on the freed display, the crosvm child hides without killing crosvm, siblings stay intact, focus hands off to Settings, 0 SystemUI deaths |
| `2026-12-19-m3-task6-taskbar-icons.md` | M3 | Task 6 taskbar identity and icons: three distinct `Serapis.App.<package>` AppUserModelIDs, 96x96 BGRA icons from guest `AdaptiveIconDrawable` renders, `ICON_BIG`/`ICON_SMALL` HICONs with three distinct pixel hashes on Settings/DeskClock/Gallery3d, taskbar capture with three separate buttons, GDI/USER handles released on close and across three cycles, Tasks 1-5 regression, 0 SystemUI deaths |
| `2026-12-19-m3-task7-stress-8win.md` | M3 | Task 7 stress test: eight windows for 30 minutes with flat `dumpsys SurfaceFlinger --list` layer counts (318 then 326/326, final 298), two close/reopen churns with no layer accumulation, 8 displays `[0,2,3,4,5,6,7,8]`, 8 touch devices, stable GDI/USER handles and process memory, focused key and resize churn, 0 SystemUI crashes and only pre-existing Bluetooth `am_crash` lines |
| `2026-12-20-m3-acceptance.md` | M3 | M3 acceptance: all five §4 gates mapped to Tasks 1-7 evidence and PRs #29-#35; live single-window M1 regression on `efd9196` with `gpt-agent.raw` `6ad9dba6...` (preflight, boot ready 39,652.3 ms, 153 packages, launch, 650,514 B 720x1080 shot, stop); Gate 1/Gate 2 wording calibrations and limits recorded |
| `2026-12-20-v0.2.0-alpha-package.md` | v0.2.0-alpha | portable zip package verification: `serapis-shell.exe` included, 16 checksummed files with 0 mismatches, `serapis 0.2.0-alpha`, packaged crosvm self-check, preflight 13 PASS/0 FAIL/0 WARN, and cleanup of the unpack directory |
| `2026-12-21-issue16-crosvm-virtio-input-stderr.md` | issue #16 | crosvm patch `0004` treats Windows non-blocking `virtio-input` `WouldBlock` reads as empty reads; focused tests pass; 60-second smoke has 0 `error receiving events` lines, 23,952 B `crosvm.err.log`, keyguard swipe unlocks, Settings displays, pristine disk unchanged |
| `2026-12-21-windows-nsis-installer.md` | ADR-0026 | per-user NSIS installer build with NSIS 3.10, PE/SHA-256 check, silent install/upgrade/uninstall smoke with preserved `%LOCALAPPDATA%\Serapis`, shortcut AUMID `Serapis.Launcher`, opt-in `.apk` association guard, and unchanged portable zip hash |
| `2026-12-21-guest-repack-desktop.md` | ADR-0025 | guest image repack provenance and desktop profile; pre-AVB `lz4hc,9` champion over `lz4hc,12`/`lz4`, seven verified debloat removals, baseline vs candidate boot/memory/app-list/screenshot/crash checks, `debug.sf.nobootanimation=1` rejected, zram inspection, cleanup |
| `2026-12-21-windows-audio-default-path.md` | ADR-0028 | no audio flag: 16 guest `virtio-snd` cards and 33 `/dev/snd` entries, 240,000-frame 48 kHz stereo S16 `AudioTrack` playback, host `win_audio` WASAPI init on Realtek in 1,055 ms, 0 host underruns and 0 `error receiving events`; audible output not verified; `audio-device-mode=one-global` creates 1 card |
| `2026-12-21-v0.3.0-alpha-package.md` | v0.3.0-alpha | portable zip 8,691,001 B (`631f4c4a...`) and NSIS setup 6,003,527 B (`fe4bd327...`); 16 checksum entries with 0 mismatches/unlisted; `serapis 0.3.0-alpha`; preflight 13 PASS; silent install/uninstall preserved throwaway data and confirmed `0.3.0-alpha`, shortcut AUMID, and opt-in `.apk` association |
| `2026-12-23-v0.4.0-alpha-package.md` | v0.4.0-alpha | published portable zip 9,777,383 B (`ae6fdfac...`) with 99 B sidecar and NSIS 3.10 setup 6,848,386 B (`1f6e1c33...`) with 105 B sidecar; 16 checksum entries with 0 mismatches/unlisted; `serapis 0.4.0-alpha`; preflight 13 PASS; PE icon/version and `WINDOWS_GUI` subsystem 2 shell; Release-CRT `r8Brain.dll`; anti-slop Delivery Gate audit; startup font fix; silent install/uninstall preserved throwaway data and removed shortcuts |
| `2026-12-24-v0.5-shortcut-pinning.md` | v0.5 | PR-14 live shortcut pinning: CLI `--launch-app`/`--backend`, manifest-tracked My Phone Start Menu/Desktop pin and unpin, Custom AOSP Start Menu sync and cleanup, safe env-based PowerShell `.lnk` writer smoke, 38 shortcut tests, 6 `shortcuts_win` tests, `cargo xtask ci` PASS, docs 151 valid, i18n 0 Indonesian |
| `2026-12-24-v0.5.0-alpha-package.md` | v0.5.0-alpha | published as `v0.5.0-alpha` at commit `6e13176` on 2026-12-25T05:09:29Z; rebased on `origin/main` `91cb4f4` (PR #66) and rebuilt: portable zip 10,048,926 B (`604a78e5...`) with 99 B sidecar and NSIS 3.10 setup 7,029,140 B (`2e125a82...`) with 105 B sidecar; 16 checksum entries with 0 mismatches/unlisted; `serapis 0.5.0-alpha`; preflight 13 PASS with 24 GiB floor; PE icon/version and `WINDOWS_GUI` subsystem 2 shell; Release-CRT `r8Brain.dll`; silent install/uninstall preserved throwaway data, confirmed shortcut AUMID and removed shortcuts; release-shell runtime smoke; PR #66 write-only status-message writes removed while logging and progress/cancel/result state stayed intact |

| `2026-12-30-v0.6.0-alpha-gate.md` | v0.6.0-alpha | release gate on Windows 10 22H2: `cargo xtask ci` pass, WinUI/tray/focus smoke, Win32 task host tests, blocked live VM/phone/installer/Linux rows and OCR tool failures recorded |
| `2026-12-31-v0.6.0-alpha-release-evidence.md` | v0.6.0-alpha | release candidate evidence: automated gate, NSIS installer `c84c6cb` 21,139,395 B (`9f9a20c5...`) silent install/uninstall, agent disk 12,884,901,888 B (`05e047f3...`) with 19/19 guest tests, A7 audit/re-audit/final smoke PASS, B1 AOSP (VLC 3.7.2, Firefox 125.3.0, 41.7 s honest ready), B2 RMX3263 (40 apps, real titles/icons), B3 literal APK double-click both modes after Serapis.APK association, B4 tray/minimize/close both modes, B5 console watcher 0 and `shell.log` rotation, Linux runtime and light theme left unverified |

Files are created when the milestone starts, not before. An empty file waiting to be filled
in is worse than no file: it looks like progress.

## Minimum format

An evidence file opens with an identity table, then one section per measurement:

    # <milestone>: <topic>

    | Item | Value |
    |---|---|
    | date | |
    | OS / version | |
    | CPU / RAM / GPU | |
    | driver version | |
    | crosvm commit | |
    | image build ID | |

    ## <measurement>

    Command: <exact command in a code block>

    Output: <exact output, cut only where it is irrelevant>

    | Metric | p50 | p95 | max |
    |---|---|---|---|
    | | | | |

The block above uses four-space indentation rather than a code fence, so this file does not
contain nested fences that confuse markdown parsers.
