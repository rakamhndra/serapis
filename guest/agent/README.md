# Guest Agent

The system app that answers the host on `hvc3` and reports on `hvc4`.

## Build

Requires JDK 17, Android SDK platform 35 with build-tools 35.0.0, and Gradle 8.14.3.

```bash
source ~/opt/android-env.sh
cd guest/agent
gradle --no-daemon assembleDebug
```

The APK lands in `build/outputs/apk/debug/`.

## Channels

| Port | Direction | Frames |
|---|---|---|
| `hvc3` | two-way | handshake (`Kind::Event`), RPC request and response |
| `hvc4` | guest to host | `boot_completed`, then a heartbeat every second |

The frame is a little-endian `u32` length covering the kind byte and the payload, then the kind
byte, then the payload. Java reads big-endian, so every length goes through
`Integer.reverseBytes`.

## Handshake

The host sends a `Kind::Event` frame whose payload is the 8-byte little-endian session token.
The agent echoes the same payload in a `Kind::Event` frame. A wrong or missing echo fails the
handshake. This form is provisional until the host and the agent are frozen together.

## RPC

The envelope matches `serapis-agent-protocol::rpc`. M1 serves `get_status`, `launch_app`,
`stop_app`, `get_screenshot`, and `install_package` (uploaded as `begin`/`chunk`/`commit`).
`launch_app` and `stop_app` read `package_name`, falling back to the older `package` key. A
screenshot is PNG bytes, base64-encoded inside the JSON `result` string.

## Install

The agent needs `MANAGE_ACTIVITY_TASKS`, `READ_FRAME_BUFFER`, and access to `/dev/hvc3` and
`/dev/hvc4`. It is a system app (`sharedUserId="android.uid.system"`), so the APK has to be
signed with the platform key and placed in the system image.

The agent starts at boot from `AgentApplication` (a persistent system app) and the
`BOOT_COMPLETED` receiver, so the channels open without a manual step. On a userdebug image the
manual path is a fallback:

```bash
adb root
adb remount
adb push build/outputs/apk/debug/serapis-agent-debug.apk /system/priv-app/SerapisAgent/
adb shell pm install -r /system/priv-app/SerapisAgent/serapis-agent-debug.apk
adb shell am startservice dev.serapis.agent/.AgentService
adb shell 'logcat -d -s SerapisAgent:*' | tail -5
```

The platform key is not in this repository. A local build of the image can add the app with
`PRODUCT_PACKAGES += SerapisAgent` instead.
