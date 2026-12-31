# Control API

This API is the boundary between the Shell, the VM Supervisor, and the Guest Agent. It must be
stable before code is written, because any later change forces a change in all three processes
at once.

The method vocabulary comes from `android.emulation.control.EmulatorController` in the Android
Emulator, which is proven sufficient for automating an Android device from the host. Names are
kept as close as possible so users who have used the emulator do not have to learn them again.

## 1. Transport and authorization

| Aspect | Decision |
|---|---|
| Transport | Length-prefixed JSON frames over the `hvc3` channel (host ↔ guest), `crosvm_control` (host ↔ VMM) ([ADR-0012](../adr/0012-rpc-wire-format.md)) |
| Bind | loopback only; no mode listens on a network interface |
| Authorization | random token per session, sent by the host during the handshake; rejected after 1 failure |
| Version | `major.minor`; adding a method is a minor change, a semantic change is major |
| Timeout | every call has a deadline; default 5 seconds, `launch` 30 seconds, `install` unlimited with progress |

One rule is not negotiable: no call without a deadline. A hung VM must not make the host UI
hang with it.

The `hvc3` and `hvc4` frames are `[u32 LE length][kind: u8][payload]`, where the length covers
the kind byte and the payload; the payload is JSON for RPC. The maximum frame is 1 MiB
([ADR-0012](../adr/0012-rpc-wire-format.md)).

### VMM transport (`crosvm_control`)

C-ABI symbols verified in `crosvm_control/src/lib.rs` (commit
`80376d9fc557e3d6a43de84f43a93e49e535d5dd`; symbols such as `crosvm_pause_vm` do not exist):

| C-ABI symbol | Signature | VMM request | Note |
|---|---|---|---|
| `crosvm_client_stop_vm` | `pub unsafe extern "C" fn crosvm_client_stop_vm(socket_path: *const c_char) -> bool` | `VmRequest::Exit` | stops the VM |
| `crosvm_client_suspend_vm` | `pub unsafe extern "C" fn crosvm_client_suspend_vm(socket_path: *const c_char) -> bool` | `VmRequest::SuspendVcpus` | suspends the vCPUs |
| `crosvm_client_resume_vm` | `pub unsafe extern "C" fn crosvm_client_resume_vm(socket_path: *const c_char) -> bool` | `VmRequest::ResumeVcpus` | resumes the vCPUs only |
| `crosvm_client_resume_vm_full` | `pub unsafe extern "C" fn crosvm_client_resume_vm_full(socket_path: *const c_char) -> bool` | `VmRequest::ResumeVm` | resumes the vCPUs and devices |
| `crosvm_client_make_rt_vm` | `pub unsafe extern "C" fn crosvm_client_make_rt_vm(socket_path: *const c_char) -> bool` | `VmRequest::MakeRT` | makes the vCPUs real-time |
| `crosvm_client_balloon_vms` | `pub unsafe extern "C" fn crosvm_client_balloon_vms(socket_path: *const c_char, num_bytes: u64) -> bool` | `VmRequest::BalloonCommand` | adjusts the balloon size |

Direct test status on the `--socket` socket of a live VM (`~/serapis/run/m0/crosvm.sock` on
Linux KVM, `libcrosvm_control.so` commit `80376d9`): verified. `crosvm_client_suspend_vm`,
`crosvm_client_resume_vm`, `crosvm_client_resume_vm_full`, and `crosvm_client_stop_vm` all
return `True`, guest log growth in `hvc0.log` stops completely (`delta=0` bytes for 6-8
seconds) while suspended, and resumes (`+3536` bytes in 8 seconds) after resuming (see the
[M0 Linux evidence](../evidence/2026-12-01-m0-linux.md)).

## 2. Methods

This is the v1 target.
Wire method names are snake_case (`get_app_label`, `get_app_icon`, `get_status`, and so on); the CamelCase names in this section are the API vocabulary.
As of 2026-12-30 the guest agent implements `get_status`, `launch_app`, `focus_task`, `resize_task`, `close_task`, `get_app_icon`, `get_app_label`, `get_runtime_stats`, `stop_app`, `get_screenshot`, `list_packages`, and `install_package`.
The rows below note the earlier M1 shape where it still differs.

### Status and lifecycle

| Method | Input | Output |
|---|---|---|
| `getStatus` | none | `boot_state`, `uptime_ms`, `gpu_mode`, `profile`, `agent_version` (M1 returns `boot_state`, `agent_version`; `boot_state` is `booting` until the framework sets `sys.boot_completed=1`, then `ready`) |
| `getProperties` | list of keys | map of active `androidboot.serapis_*` values |
| `shutdown` | `force: bool` | `ok` |
| `reboot` | none | `ok` |

### Applications

| Method | Input | Output |
|---|---|---|
| `listPackages` | `include_system: bool` | list of `package_name`, `label`, `version_name`, `icon_png` |
| `installPackage` | stream `apk`, `replace: bool` (M1 uses `begin`, `chunk`, `commit`) | `package_name`, `success`, `failure_reason` (M1 returns `success`, `output`) |
| `uninstallPackage` | `package_name` | `ok` |
| `launchApp` | `package_name`, `activity?`, `display_id?` | `task_id?`; omitted or legacy `"ok"` when no task id is available |
| `stopApp` | `package_name` | `ok` |
| `focusTask` | `task_id?` | `task_id`, `display_id`; omitted `task_id` queries current focus |
| `listTasks` | none | list of `task_id`, `package_name`, `surface_id`, `state` |
| `resizeTask` | `task_id`, `width`, `height`, `dpi` | `task_id`, `display_id`, `width`, `height`, `dpi` |
| `closeTask` | `task_id` | `task_id`, `display_id`, `cleared`, `stopped` |
| `getAppIcon` | `package_name` | `package_name`, `width`, `height`, `format` (`bgra`), `data` (base64 BGRA) |
| `getAppLabel` | `package_name` (legacy `package`) | `package_name`, `label` (wire `get_app_label`, [ADR-0043](../adr/0043-app-label-icon-identity.md)) |

### Display

| Method | Input | Output |
|---|---|---|
| `getScreenshot` | `task_id?` | PNG |
| `setDisplayPower` | `on: bool` | `ok` |
| `setRotation` | `rotation: 0\|90\|180\|270` | `ok` |
| `setDisplayMode` | `width`, `height`, `dpi`, `refresh` | `ok` |

`getScreenshot` is required from M1: it is the only way to verify results in CI without human
eyes.

[ADR-0017](../adr/0017-m3-host-task-windows.md) makes `launchApp` return an optional `task_id` for Task 2 while keeping legacy `"ok"` compatible.
Task 2 registers only launches initiated by the shell; external CLI launches remain on crosvm's top-level windows.
The fixed scanout pool is selected by `session start --displays <N>`.
Secondary-display pointer input and focus are resolved by Task 3 through [ADR-0018](../adr/0018-m3-focus-and-display-input.md): `focusTask` and `app focus` synchronize focus, and the agent binds each crosvm touchscreen to its display by descriptor.
Task 4 resolves `resizeTask` and per-window DPI through [ADR-0019](../adr/0019-m3-resize-and-per-window-dpi.md): the shell owns the Win32 child resize and the debounced policy, while the agent calls `IWindowManager.setForcedDisplaySize` and `setForcedDisplayDensityForUser` for the task's display.
The shell keeps dp width constant by scaling density proportionally, clamps size to `160..=4096` and density to `120..=640`, and returns to the attached baseline on restore.
Task 5 resolves task-window closing through [ADR-0020](../adr/0020-m3-close-task.md): `closeTask` clears the task display's forced size and density, then runs the same `am force-stop` path as `stopApp`, so the task and its surface are gone while the package stays installed.
The shell detaches and hides the crosvm child window instead of destroying it, frees the display slot for a later launch, and hands focus to a surviving task window.
Task 6 resolves per-window taskbar identity and icons through [ADR-0021](../adr/0021-m3-taskbar-icons.md): `getAppIcon` returns a guest-rendered 96x96 BGRA icon under a 128 KiB cap, while the shell gives each task window its own `Serapis.App.<package>` AppUserModelID and sets `ICON_BIG` and `ICON_SMALL` from the decoded payload.
The future `listPackages` `icon_png` field stays unchanged in this task.

### Input

| Method | Input | Output |
|---|---|---|
| `sendTouch` | `action`, `pointer_id`, `x`, `y`, `pressure` | `ok` |
| `sendScroll` | `x`, `y`, `hscroll`, `vscroll` | `ok` |
| `sendKey` | `keycode`, `meta_state`, `action` | `ok` |
| `sendText` | `text` | `ok` |

The `sendTouch` structure follows scrcpy's `control_msg.h`: `action`, `action_button`,
`buttons`, `pointer_id`, `position`, `pressure`. That is enough for full multi-touch with a
separate pointer id per finger.

### Clipboard and files

| Method | Input | Output |
|---|---|---|
| `getClipboard` | none | `text` or `uri` |
| `setClipboard` | `text` or `uri` | `ok` |
| `setClipboardSync` | `enabled: bool` | `ok` |
| `openFile` | `uri` (from the guest) | `granted_path` or `denied` |
| `shareFolder` | `host_path`, `mode: ro\|rw` | `tag` |

`setClipboardSync` exists because automatic two-way sync is not what everyone wants; scrcpy
provides `--no-clipboard-autosync` for the same reason.

### Diagnostics

| Method | Input | Output |
|---|---|---|
| `streamLogcat` | `filter?`, `min_level?` | line stream |
| `streamAudio` | `format: pcm` | PCM stream |
| `getDiagnostics` | none | component versions, image hash, profile, last log |
| `getRuntimeStats` | none | `surface_layers`, `mem_avail_kb` |

[ADR-0022](../adr/0022-m3-runtime-stats.md) adds `getRuntimeStats` for the Task 7 stress probe: `surface_layers` counts the non-blank lines of `dumpsys SurfaceFlinger --list` and `mem_avail_kb` reads `ActivityManager.MemoryInfo.availMem`.
The probe samples it every 120 s to assert the layer count stays flat and returns to the pre-launch baseline after close-all.

## 3. CLI counterparts

Every method must have a command counterpart, and the reverse. Without this rule the API and
CLI drift apart and only one of them gets tested.
As of 2026-12-30 the implemented CLI-to-RPC pairs are `serapis status`, `serapis app list`, `serapis app install`, `serapis app launch` (without `--wait-ready`), `serapis app stop`, `serapis app focus`, `serapis app resize`, `serapis app close`, `serapis app icon`, `serapis app label`, `serapis app shot`, and `serapis dev stats`; `app uninstall`, `container`, `log`, `prop`, `image`, and `dev adb` remain unimplemented.
`serapis logs collect` is a host-only diagnostics command and has no guest RPC.

| CLI | RPC |
|---|---|
| `serapis status` | `getStatus` |
| `serapis app list` | `listPackages` |
| `serapis app install <apk>` | `installPackage` |
| `serapis app launch <pkg>` | `launchApp` |
| `serapis app stop <pkg>` | `stopApp` |
| `serapis app focus [task_id]` | `focusTask` |
| `serapis app resize <task_id> --width <px> --height <px> --dpi <dpi>` | `resizeTask` |
| `serapis app close <task_id>` | `closeTask` |
| `serapis app icon <pkg> -o out.bmp` | `getAppIcon` |
| `serapis app label <pkg> [--json]` | `getAppLabel` (wire `get_app_label`) |
| `serapis app shot <pkg> -o out.png` | `getScreenshot` |
| `serapis log` | `streamLogcat` |
| `serapis prop` | `getProperties` |
| `serapis dev stats [--json]` | `getRuntimeStats` |

## 4. Deliberately absent

| Not present | Reason |
|---|---|
| `setGps`, `sendFingerprint`, `setBattery`, `setPosture` | these belong to the emulator; not relevant for running APKs on a desktop |
| Telnet-style text protocol | unencrypted, has no schema, and is obsolete |
| Methods that open adb to the network | they conflict with `serapis_adb` |
| Free `exec` in the guest | adds attack surface without a product need |

## 5. Sources

- Android Emulator, `EmulatorController` and the console to gRPC mapping:
  <https://developer.android.com/studio/run/emulator-console>
- scrcpy, `app/src/control_msg.h`:
  <https://github.com/Genymobile/scrcpy/blob/master/app/src/control_msg.h>
- scrcpy, `doc/control.md`:
  <https://github.com/Genymobile/scrcpy/blob/master/doc/control.md>
