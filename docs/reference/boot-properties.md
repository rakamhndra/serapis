# Boot property contract

This file defines the configuration interface between host and guest that must not change
without a new ADR. All runtime configuration goes through boot properties, not through
editing the image or calling internal Android APIs.

The pattern comes from redroid, which makes `androidboot.redroid_*` the only configuration
interface and documents every parameter with its default.

## 1. `androidboot.serapis_*` properties

| Property | Type | Default | Meaning |
|---|---|---|---|
| `serapis_width` | int | 1080 | logical surface width, pixels |
| `serapis_height` | int | 2400 | logical surface height, pixels |
| `serapis_dpi` | int | 440 | logical density |
| `serapis_refresh` | int | 60 | refresh rate reported to SurfaceFlinger |
| `serapis_gpu_mode` | enum | `host` | `host` (gfxstream) · `guest` (SwiftShader) · `none` |
| `serapis_gpu_node` | path | none | host DRM node, for diagnosis only |
| `serapis_profile` | string | `phone` | profile name from `profiles/` |
| `serapis_share_mode` | enum | `picker` | `picker` (selected folder) · `none` |
| `serapis_adb` | enum | `loopback` | `loopback` · `off`; no value opens to the network |
| `serapis_net_mode` | enum | `slirp` | only `slirp` in v1 |
| `serapis_snapshot_ok` | bool | `false` | filled by the host, read by the guest to refuse incompatible operations |

Rules:

- Properties are read once at boot. There are no runtime changes; changing the profile means
  rebooting the guest.
- Runtime display override is the documented exception ([ADR-0019](../adr/0019-m3-resize-and-per-window-dpi.md)): `resizeTask` changes only the target task display's forced size and density through `IWindowManager`, without changing boot properties, profiles, `LaunchSpec` or supervisor arguments.
- Unknown values are ignored and do not cause a boot failure.
- `serapis_adb` has no `network` value. Opening adb to the network is a configuration error
  that must not be reachable through the configuration file.
- `serapis_net_mode=slirp` is the contract target; on the crosvm pin `80376d9`, built-in
  `slirp` exists only on Windows (`run-slirp`), while Linux `--net` accepts only TAP/host-ip
  (see the [flag reference](crosvm-flags.md) §5). Changing this contract if Linux picks
  another mechanism requires a new ADR.

## 2. Graphics mapping

For the guest to select the right GLES path and composer, the following hardware properties
must be set consistently with `serapis_gpu_mode`. The values come from `ConfigureGraphics()`
in Cuttlefish's `crosvm_manager.cpp`; they are not verified for the crosvm + WHPX combination.

| Property | `gpu_mode=host` | `gpu_mode=guest` |
|---|---|---|
| `androidboot.hardware.gltransport` | `virtio-gpu-pci` | `virtio-gpu-pci` |
| `androidboot.hardware.egl` | `emulation` | `swiftshader` |
| `androidboot.hardware.hwcomposer` | `ranchu` | `ranchu` |
| `androidboot.hardware.gralloc` | `minigbm` | `minigbm` |

With `serapis_gpu_mode=none`, the guest boots without SurfaceFlinger and is only useful for
headless tests.

The host currently sets only `serapis_profile` and `serapis_gpu_mode` on the kernel command
line; the `androidboot.hardware.*` values come from the image. Setting them from
`serapis_gpu_mode` on the host is open ([ADR-0012](../adr/0012-rpc-wire-format.md)).

## 3. virtio-console channels

The control channel uses a multiplexed virtio-console, not vsock
([ADR-0004](../adr/0004-hvc-control-channel.md)). The channel numbers are a public contract.

| Guest device | Name | Content | Framing |
|---|---|---|---|
| `hvc0` | kernel log | `dmesg` output | free-form lines |
| `hvc1` | emergency console | serial shell when init fails | free-form lines |
| `hvc2` | logcat | `logcat -v threadtime` | free-form lines |
| `hvc3` | RPC agent | schema-checked request/reply | length-prefixed JSON frames ([ADR-0012](../adr/0012-rpc-wire-format.md)) |
| `hvc4` | event | boot complete, app start/stop, focus | length-prefixed event frames ([ADR-0012](../adr/0012-rpc-wire-format.md)) |

Channels `hvc0` through `hvc2` are text streams with no message boundary guarantee. Channels
`hvc3` and `hvc4` are framed: one frame is one record.

## 4. Boot sequence the host expects

`boot_completed` means Android's framework has set `sys.boot_completed=1`, not merely that the agent opened its channels.
The guest agent polls `getprop sys.boot_completed` until it returns `1` before writing the event.

```
1. guest writes `boot_completed` on hvc4 once `sys.boot_completed=1`
2. host waits for that event
3. host writes the session token on hvc3 and expects it echoed (the handshake)
4. host marks READY and shows the window
```

If the handshake fails three times in a row, the supervisor treats the agent as dead and
reports the failure instead of waiting without a limit.

## 5. Sources

- redroid `README.md`, `androidboot.redroid_*` parameter table:
  <https://github.com/remote-android/redroid-doc/blob/master/README.md>
- Cuttlefish `crosvm_manager.cpp`, function `ConfigureGraphics()`:
  <https://github.com/google/android-cuttlefish/blob/main/base/cvd/cuttlefish/host/libs/vm_manager/crosvm_manager.cpp>
- Cuttlefish, `hvc` channel mapping, virtual device documentation, console channels
