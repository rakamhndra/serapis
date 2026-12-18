# M3 Task 3: focus sync and per-display input reach the focused app

| Item | Value |
|---|---|
| date | 2026-12-19 |
| host | Windows 10 Pro 22H2 (build 19045), Intel Core i5-8350U, 7.8 GB, Intel UHD Graphics 620; WHPX |
| driver version | 31.0.101.2141 |
| crosvm | pin `80376d9fc557e3d6a43de84f43a93e49e535d5dd` with `0001`, `0002`, `0003`, rebuilt locally |
| crosvm.exe | 7,932,416 B, SHA-256 `4379487a6ed755d2d1c43c2e3dabcefaa308c1903a61a3371ffe042fdfed07c9` |
| guest image | build `16968706` (`CP2A.260605.016`), `aosp_cf_x86_64_only_phone-userdebug`, Android 17 |
| agent APK | 2,405,573 B, SHA-256 `012535daf7a9a6369f6f7e32e1c9cfc3d4b692ffa8710b52d093c37524acdf31` |
| system_new.img | 955,084,800 B, SHA-256 `40b39ef8e7560efd2b6b300b3067a6b2e37337e8fc3136e3155a5469f655c5ff` |
| vbmeta_system.img | 65,536 B, SHA-256 `67571782b73a61980c4e26c0076eb8a2333440a92384eb086333b17115ad6804` |
| product_new.img | 292,118,528 B, SHA-256 `6985bf73ecb6c8eee84747357f75cecde01af3323deccbccee8c1dd24d3f3fad` (unchanged) |
| `gpt-agent.raw` | 12,884,901,888 B, SHA-256 `d98d1f11fae3eb16798de5946daae53fc377b1b3461b2308e299187ce79cb404` |
| fixture-two.apk | 2,344,057 B, SHA-256 `724f4e86eb4dd8011a2b478b34f6a94d94a7745986277fe764365b4af7a16903` |
| fixture-three.apk | 2,344,057 B, SHA-256 `168b0907dab6c395182669ca19938d4fb5d13f50740f42be70ea161a191a11e9` |

Paths are placeholders: `<repo>`, `<build-dir>`, `<session-dir>`, `<temp-dir>`, `<crosvm-dir>`, `<vendor-dir>`, `<out-dir>`.

## Verdict

Task 3 passes on a three-display WHPX run.
The shell focused three host viewports through Win32 foreground activation; the guest reported `setFocusedRootTask` and the matching focused task for tasks 13, 14, and 15.
Keyboard A delivered only to fixture.two on display 2 and keyboard B delivered only to fixture.three on display 3, with each fixture counter at 1 and zero stray keys in the other fixture.
Touch clicks delivered only to the fixture on the matching display with expected coordinates, and the agent bound touchscreen devices 0, 1, 2 to guest displays 0, 2, 3.

## Gate 1: InputReader association

The initial three-touchscreen run without agent association showed all devices bound to display 0:

```text
InputReader: Device reconfigured: Crosvm Virtio Multitouch Touchscreen 0 ... display id 0
InputReader: Device reconfigured: Crosvm Virtio Multitouch Touchscreen 1 ... display id 0
InputReader: Device reconfigured: Crosvm Virtio Multitouch Touchscreen 2 ... display id 0
```

The agent uses the permission-gated `addUniqueIdAssociationByDescriptor` API. Before launching apps it reported:

```text
WINDOWBRIDGE: touch_bind device=Crosvm Virtio Multitouch Touchscreen 1 index=1 display=2 uniqueId=local:4619827353912518657
WINDOWBRIDGE: touch_bind device=Crosvm Virtio Multitouch Touchscreen 0 index=0 display=0 uniqueId=local:4619827353912518656
WINDOWBRIDGE: touch_bind device=Crosvm Virtio Multitouch Touchscreen 2 index=2 display=3 uniqueId=local:4619827353912518658
WINDOWBRIDGE: touch_bind_count=3 devices=7 displays=[0, 2, 3]
InputReader: Device reconfigured: Crosvm Virtio Multitouch Touchscreen 1, size 696x1080, mode DIRECT, display id 2
InputReader: Device reconfigured: Crosvm Virtio Multitouch Touchscreen 2, size 680x1080, mode DIRECT, display id 3
```

Touchscreen 0 remained on display 0 at 720x1080.

## Gate 2: probe result

```text
GPU argument: displays=[[mode=windowed[720,1280]],[mode=windowed[700,1240]],[mode=windowed[680,1200]]],backend=2d
Packages: com.android.settings, dev.serapis.fixture.two, dev.serapis.fixture.three
```

| Metric | Value |
|---|---|
| boot ready | 45,150.1 ms |
| guest displays | 0 (720x1080), 2 (696x1080), 3 (680x1080) |
| shell task windows | `Serapis task 13`, `Serapis task 14`, `Serapis task 15`, all 670x1200 client |
| focus checks | task 13/package settings, task 14/package fixture.two, task 15/package fixture.three all `focused=true` |
| key checks | fixture.two key 29 count 1, fixture.three key 30 count 1; zero stray keys |
| touch checks | fixture.two action 0 at (219,359), fixture.three action 0 at (259,419); both delivered |
| task non-black fractions | 0.7096 / 0.6833 / 0.6567 |
| crash lines | 2 pre-existing `com.android.bluetooth` native `am_crash` lines |
| SystemUI deaths / crashes | 0 / 0 |
| leftover tracked processes | 0 |
| throwaway session directory removed | yes |
| pristine `gpt-agent.raw` unchanged | yes, SHA-256 `d98d1f11...` |
| free GB before / after | 21.82 / 21.83 |
| probe error | null |

## Cleanup

The probe ended with `session stop`, 0 tracked `crosvm` or `serapis-supervisor` processes, the throwaway `<session-dir>` removed, and the pristine `gpt-agent.raw` SHA-256 unchanged.
The temporary Codespace was deleted, and `gh codespace list` showed only the unrelated pre-existing Codespace.
`<crosvm-dir>` was reset to `80376d9` with a clean status and `target/` removed.
