# guest/agent/AGENTS.md

Android 17 (`CP2A.260605.016`, API 35) system app `dev.serapis.agent` that answers RPC on `hvc3`.

## Commands

```bash
# JDK 17 only: the host default JDK 25 fails against Gradle 8.14.3.
source ~/opt/android-env.sh
cd guest/agent
gradle --no-daemon testDebugUnitTest assembleDebug
```

- APK output: `guest/agent/build/outputs/apk/debug/serapis-agent-debug.apk`.
- Sign with the AOSP test platform key before `tools/m1/build-agent-image.sh`.
- Unit tests live in `src/test/java/dev/serapis/agent/` and must pass before any image rebuild.

## Traps

- Public SDK 35 stubs only: write `Settings.Secure.getInt`, not the hidden `getIntForUser` or `UserHandle.USER_ALL`.
- Keep `compileSdk = 35`, `minSdk = 35` and Java/Kotlin 17; do not raise them for host convenience.
- `android:sharedUserId="android.uid.system"` belongs on `<manifest>`, not `<application>`, and the APK must be platform-signed or the uid is not granted.
- A new privileged permission (`WRITE_SECURE_SETTINGS`, `MANAGE_ACTIVITY_TASKS`, ...) needs an entry in `tools/m1/privapp-permissions-serapis.xml` or `system_server` aborts at boot.
- A reply must fit one frame: `MAX_FRAME_BYTES` is 1 MiB in `crates/serapis-agent-protocol/src/lib.rs`.
  Large results (`get_screenshot`, icon payloads) are base64 in the JSON `result` string and must check the encoded length before replying, or the host rejects the frame and desyncs `hvc3`.
- Wire method names are snake_case (`launch_app`, `get_app_icon`) to match `Method`'s `serde(rename_all = "snake_case")`; docs use camelCase (`launchApp`).
- The service is `directBootAware`; use `context.createDeviceProtectedStorageContext()` for staging files.
- Keep `AgentService` unexported; `AgentApplication` and `BootReceiver` start it.
- The agent is a system app in the image, not an adb-installed package; install paths are in `guest/agent/README.md`.
