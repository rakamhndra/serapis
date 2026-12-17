# M3 Task 1: WindowBridge prototype shows two host windows but the guest mirrors the second scanout and refuses task launch

| Item | Value |
|---|---|
| date | 2026-12-17 |
| OS / version | Windows 10 Pro 22H2, build 19045 |
| CPU / RAM / GPU | Intel Core i5-8350U (4c/8t) / 7.8 GB / Intel UHD Graphics 620 |
| driver version | 31.0.101.2141 |
| crosvm | pin `80376d9fc557e3d6a43de84f43a93e49e535d5dd`, compiled with `0001` and `0002` |
| crosvm.exe | 7,949,824 B, SHA-256 `905b4b571965f404695a32acf7cfb29b854216962aea2c49cd70614c4cb63928` |
| patches | `0001` 22,092 B, `0002` 4,951 B (`+3/-71`, 3 files) |
| guest image | build `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug` |
| agent APK | 2,389,189 B, SHA-256 `d4327f39943d2593582abab3c97a99f0728e397649a7b2e05823c967af6e545d` |
| `system_new.img` | 955,084,800 B, SHA-256 `1be0ea9ae43b36cfe04b54e83f1276a0473c4bdb09ebaed9535b4dd8b4522a48` |
| `vbmeta_system.img` | 65,536 B, SHA-256 `6411ef6b356a05630d807c3ead8e4553727e58aaec3ff53e57e54e0843bcd407` |
| `gpt-agent.raw` | 12,884,901,888 B, SHA-256 `0237421af2052ef1b656ebf67bf092f902cf24a6864e69d5b5b6a633cf5bc157` |
| input `super.img` | 1,806,374,236 B, SHA-256 `f3089d952ac60defec0e51b06fce122b885d143b7f4cc5adc14bcd256cd75280` |

Paths are placeholders: `<crosvm-dir>`, `<repo>`, `<temp-dir>`, `<session-dir>`, `<vendor-dir>`.

## Verdict

The host side of the multi-surface path works and the guest sees two displays, but Task 1's vertical slice does not complete on this image.

Two visible `CROSVM_1` windows appear with distinct client sizes (720x1080 and 536x960) and both are non-black.

The guest `DisplayManager` reports two displays, id 0 and id 2 (not id 1), with the sizes 720x1080 and 536x960.

A launch targeted at display 2 is refused by `ActivityTaskManager` with `Permission Denial: starting Intent ... with launchDisplayId=2`, preceded by `ActivityTaskManager: Launch on display check: activity launch is not allowed on a display that cannot host tasks`.

The refusal is a platform policy, not a missing permission: `SecondaryDisplayPolicy` forces the secure setting `mirror_built_in_display` to 1 because `DesktopModeHelper.isDesktopModeSupportedOnInternalDisplay` is false on this phone image, and `DisplayManagerService` then calls `LogicalDisplay.setCanHostTasksLocked(false)` for display 2.

This is the Task 1 fast-fail condition (`setLaunchDisplayId` refused) and the remaining work stops here with the layer recorded.

## What changed

| Layer | Change |
|---|---|
| `tools/crosvm/0002-windows-multi-display.patch` | removes the Windows `num_displays > 1` guard in `src/crosvm/cmdline.rs`, enables the multi-display tests on Windows in `src/crosvm/gpu_config.rs`, and carries the `surface.rs` rustfmt fixes from `0001` |
| `crates/serapis-cli` | `app launch` gains `--display <id>`; `launch_request` adds `display_id` only when asked |
| `crates/serapis-hypervisor/tests/spec.rs` | new test: a two-display `backend=2d` argument validates on WHPX and is emitted verbatim |
| `crates/serapis-vmm-control/src/win32_window.rs` | stale ADR-0007 "Proposed" doc comment updated |
| `guest/agent` | `WindowBridge.kt` (display discovery, display-targeted launch, hand-over and mirror probes), optional `display_id` in `Commands.kt`, `Shell.kt` routing, `INTERNAL_SYSTEM_WINDOW` permission |
| `tools/m3/window-bridge-probe.ps1` | probe that starts the supervisor directly with the two-display `--gpu-argument`, enumerates and captures `CROSVM_1` windows and samples memory |
| `docs/adr/0016-m3-window-bridge-prototype.md` | the display-targeting contract and the prototype scope |
| `docs/reference/control-api.md`, `docs/reference/cli.md` | `display_id?` and `--display <id>` rows |

No `LaunchSpec`, `profiles/` or `session start` change was made; the prototype used the existing `--gpu-argument` path.

## Build

```text
Command: cargo build --release --no-default-features --features \
    audio,balloon,document-features,gpu,qcow,usb,libvda-stub,virtio_wl,whpx,composite-disk
Output: Finished `release` profile [optimized] target(s) in 13m 11s; BUILD_EXIT=0

Command: cargo check -p gpu_display
Output: Finished `dev` profile [unoptimized + debuginfo] target(s); one pre-existing warning in vm_control

Command: cargo fmt --all --check
Output: exit 1, listing only pre-existing untouched files hypervisor/src/haxm.rs,
        hypervisor/src/x86_64.rs, x86_64/src/acpi.rs and x86_64/src/cpuid.rs;
        none of the four patched files is listed
```

The agent APK was built in a temporary GitHub Codespace (Ubuntu 24.04, JDK 17, Gradle 8.14.3, Android SDK 35), signed with the AOSP test platform key (`c8a2e9bc...`), and injected into `system_new.img` with `tools/m1/build-agent-image.sh` (erofs-utils 1.9.4 configured with `--with-selinux`, salt `9c6ea506...`, rollback `1780617600`).

`<session-dir>/gpt-agent.raw` was then assembled on Windows with `tools/m1/assemble_agent_disk.py`.

The Codespaces were deleted after their artifacts were copied.

## Host multi-surface result: two windows

Command (via the probe script):

```text
--gpu displays=[[mode=windowed[720,1280]],[mode=windowed[540,960]]],backend=2d
```

Result after boot to `ready` (44.8-53.6 s):

| Run | Window 1 | Window 2 | Window 1 non-black | Window 2 non-black |
|---|---|---|---|---|
| probe (old disk) | 720x1080 `CROSVM_1` | 536x960 `CROSVM_1` | 0.8000 | 0.8166 |
| run 5 (new disk) | 720x1080 `CROSVM_1` | 536x960 `CROSVM_1` | 0.8000 | 0.8166 |

Both windows exist in one process, both are visible, and both show non-black guest content, so the `0001` presenter is per-surface as designed and `0002` removes the only Windows display-count guard.

## Guest display discovery: two displays, id 0 and id 2

The agent logged the displays it sees:

```text
WINDOWBRIDGE: display id=0 name=Built-in Screen flags=49283 state=2 size=720x1080
WINDOWBRIDGE: display id=2 name=Built-in Screen flags=49283 state=2 size=536x960
```

The second logical display id is 2, not 1; a launch passed `--display 1` was refused with `SecurityException ... with launchDisplayId=1`.

## Launch refusal and root cause

Run 5 passed `--display 2` after declaring `INTERNAL_SYSTEM_WINDOW`; the permission is granted and the refusal changes to:

```text
ActivityTaskManager: Launch on display check: activity launch is not allowed on a display that cannot host tasks
ActivityTaskManager: Permission Denial: starting Intent { act=android.intent.action.MAIN ... cmp=com.android.settings/.Settings } from ProcessRecord{... dev.serapis.agent/1000} (pid=3481, uid=1000) with launchDisplayId=2
```

The boot log shows the state that causes it:

```text
SecondaryDisplayPolicy: Force enable mirroring
DisplayManagerService: Update mirrorBuiltInDisplaySetting: true, shouldSendDisplayChangeEvent: true
LogicalDisplay: Set canHostTasks for display 2: false
WindowManager: Content Recording: Successfully created a ContentRecordingSession for displayId=2 to mirror content from displayId=0
```

The classes were read from the image's `services.jar`:

- `SecondaryDisplayPolicy.enableMirrorBuiltInDisplaySetting()` writes `Settings.Secure` key `mirror_built_in_display` = 1 for user `-2`.
- `SecondaryDisplayPolicy.forceEnableMirrorBuiltInDisplaySettingIfNeeded()` force-enables it when `shouldForceEnableMirrorBuiltInDisplaySetting()` is true.
- `shouldForceEnableMirrorBuiltInDisplaySetting()` returns true when `DesktopModeHelper.isDesktopModeSupportedOnInternalDisplay` is false and the setting is 0.
- `DesktopModeHelper.isDesktopModeSupportedOnInternalDisplay` enforces the device restriction (`persist.wm.debug.desktop_mode_enforce_device_restrictions`, default true) and then reads the framework resource `canInternalDisplayHostDesktops` (17891438), which is false on this phone image.
- `DisplayManagerService.updateCanHostTasksIfNeededLocked` sets `canHostTasks = !mMirrorBuiltInDisplay`, and `ActivityTaskSupervisor` refuses launches on a display whose `canHostTasks` is false.

An earlier attempt wrote `Settings.Global` `mirror_built_in_display` = 0 (the built agent's current code); the log shows `mirror_setting key=mirror_built_in_display previous=-1 written=true current=0`, and the launch stayed refused because the reader uses `Settings.Secure`.

A write to `Settings.Secure` was not attempted in the image because `SecondaryDisplayPolicy`'s observer would immediately force it back to 1 for the reason above.

## The three §5 prototype questions

| Question | Probe | Answer |
|---|---|---|
| 1. Can `SurfaceControl` hand over a running task's surface without restarting the activity? | With `com.android.settings` running as task 9 on display 0, the agent listed `ActivityTaskManager` methods starting with `moveTask`: `moveTaskToFront,moveTaskToRootTask`; no display-move method is available; `handover_result moved=false` | Not available through these APIs; a fresh launch per window is the mechanism, recorded as a limitation |
| 2. Can one surface be shown in two host windows? | `SurfaceControl` exposes `mirrorSurface` and `mirrorWithCrop` overloads, but no public display-layer token (`mirror_ok=false`, reason `no_public_display_layer_token`) | The platform-level display mirror does show display 0 content on display 2 and both host windows show the mirrored content; a single app surface was not independently shared between two host windows |
| 3. What is the memory cost of each extra window? | Host sampling of `crosvm` private bytes, 3 samples each: 1 display (run 6) and 2 displays (run 5) | Private bytes p50 141,307,904 B (1 display) vs 145,432,576 B (2 displays); delta p50 4,124,672 B, delta max 4,075,520 B (about 2 buffers of 536x960x4 = 2,058,240 B each); working-set sum is unstable because child processes share pages |

## Failures and limits

1. The vertical slice did not complete: no app can be launched on the second display on this phone image because the platform marks built-in secondary displays as mirrored and not able to host tasks.
2. The blocker is Secure setting `mirror_built_in_display` forced by `SecondaryDisplayPolicy`; overriding it requires a guest desktop-mode supported configuration (framework resource `canInternalDisplayHostDesktops` or the debug property before boot), which is outside this prototype's approved image changes.
3. Adding `WRITE_SECURE_SETTINGS` to the agent manifest crashed system_server at boot with `Signature|privileged permissions not in privileged permission allowlist: {dev.serapis.agent (/system/priv-app/SerapisAgent): android.permission.WRITE_SECURE_SETTINGS}`; the permission was removed (the system uid can still write secure settings).
4. The first built agent tried `Settings.Global` instead of `Settings.Secure`; the run log records that write, and the built artifact is kept for traceability and documented here.
5. `WRITE_SECURE_SETTINGS` is not declared in the final manifest; the image built with it was discarded.
6. The built agent's Kotlin was not rebuilt after the Secure finding or after the review findings below because the fast-fail condition had already been reached.
7. After the run, both review rounds' findings were fixed in the source only: `WindowBridge` logs the `Settings.Secure` `mirror_built_in_display` value read-only instead of mutating `Settings.Global`, the hand-over probe is restricted to `moveTaskToDisplay` and only accepts a boolean `true` result, the `am` fallback rejects error output, and launch failures propagate instead of returning `ok`; `display_id` is parsed by a pure helper with unit tests and the CLI rejects ids above `i32::MAX`. The probe gained DPI awareness, `PW_CLIENTONLY | PW_RENDERFULLCONTENT`, unique PNG names recorded only when written, strict `session-` `$DataDir` validation on both allowed roots, a `-PreLaunchPackage` pairing check, per-volume free-space checks, case-insensitive hash comparison, redirected supervisor logs and early exit detection, non-zero launch exit checks, process creation-time snapshots for scoped cleanup, and BOM-free JSON. The hashes above identify the pre-review artifact that produced these measurements.
8. `cargo fmt --all --check` lists four pre-existing untouched files under stable rustfmt; all four patched files are clean.
9. The `WindowBridgeTest` unit tests added after the pre-review build (including `parseDisplayId`) were not compiled or run on the host because it has no JDK 17 or Gradle, and the artifact was not rebuilt.

## Cleanup

The crosvm tree was reset to `80376d9` with a clean status and its `target/` removed.

Each probe run ended with `session stop`, 0 `crosvm` or `serapis-supervisor` processes, the throwaway `<session-dir>` and its disk copy removed, and the pristine `gpt-agent.raw` hash unchanged.

All four temporary Codespaces were deleted; `gh codespace list` holds only the unrelated pre-existing `LearnAnythink` Codespace.

The binary staging directory and the throwaway disk copy under `<temp-dir>` were removed after verification.

## History

| Date | Change |
|---|---|
| 2026-12-17 | First entry. `0002` multi-display patch; two visible `CROSVM_1` windows at 720x1080 and 536x960; guest sees displays 0 and 2; launch on display 2 refused because `SecondaryDisplayPolicy` forces mirroring and marks it `canHostTasks=false`; §5 answers recorded; Task 1 fast-fail reached. |
| 2026-12-17 | Review fixes applied to source only after fast-fail: read-only `Settings.Secure` diagnosis, `moveTaskToDisplay`-only hand-over probe, launch failures propagated, probe process scoping and `$DataDir` validation added; artifact not rebuilt. |
| 2026-12-17 | Range review (`--from main --to feat/m3-window-bridge`) reported 17 findings, all fixed in source only: CLI display-id range, Kotlin `parseDisplayId` helper and unit tests, `am` error output check, probe DPI awareness, `PW_CLIENTONLY`, quoted supervisor args, launch exit checks, process creation-time snapshots, BOM-free JSON; artifact not rebuilt. |
