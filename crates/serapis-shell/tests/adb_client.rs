use std::path::Path;

use serapis_shell::adb_client::{
    AdbDeviceState, AdbTransport, PhoneApp, apply_scrcpy_labels, connect_device, disconnect_device,
    display_label, install_apk, list_user_packages, pair_device, parse_devices_output,
    parse_pm_packages, parse_pm_path_output, parse_scrcpy_list_apps, pull_apk_from_adb,
    resolve_phone_apps,
};
use serapis_shell::launcher_state::UI_LABELS;

fn assert_registered(label: &str) {
    let words = label.split_whitespace().count();
    assert!((1..=4).contains(&words), "{label}: {words} words");
    assert!(!label.contains('\u{2014}'), "{label}: contains an em dash");
    assert!(UI_LABELS.contains(&label), "missing UI label: {label}");
}

#[test]
fn parse_devices_output_reads_usb_wireless_unauthorized_and_offline_lines() {
    let output = "\
List of devices attached
R58M123456A            device usb:1-1 product:beyond1q model:SM_G973F device:beyond1q transport_id:1
192.168.1.42:5555      device product:panther model:Pixel_7 device:panther transport_id:2
ABC123                 unauthorized usb:1-2 transport_id:3
OFFLINE123             offline transport_id:4
MYSTERY123             recovery transport_id:5
";
    let devices = parse_devices_output(output);
    assert_eq!(devices.len(), 5);

    assert_eq!(devices[0].serial, "R58M123456A");
    assert_eq!(devices[0].state, AdbDeviceState::Device);
    assert_eq!(devices[0].model.as_deref(), Some("SM_G973F"));
    assert_eq!(devices[0].transport, AdbTransport::Usb);

    assert_eq!(devices[1].serial, "192.168.1.42:5555");
    assert_eq!(devices[1].state, AdbDeviceState::Device);
    assert_eq!(devices[1].model.as_deref(), Some("Pixel_7"));
    assert_eq!(devices[1].transport, AdbTransport::Wireless);

    assert_eq!(devices[2].serial, "ABC123");
    assert_eq!(devices[2].state, AdbDeviceState::Unauthorized);
    assert_eq!(devices[2].model, None);

    assert_eq!(devices[3].serial, "OFFLINE123");
    assert_eq!(devices[3].state, AdbDeviceState::Offline);

    assert_eq!(devices[4].serial, "MYSTERY123");
    assert_eq!(devices[4].state, AdbDeviceState::Unknown);
}

#[test]
fn parse_devices_output_ignores_empty_header_only_and_daemon_lines() {
    assert!(parse_devices_output("").is_empty());
    assert!(parse_devices_output("List of devices attached\n").is_empty());
    assert!(
        parse_devices_output(
            "* daemon not running; starting now at tcp:5037\n* daemon started successfully\nList of devices attached\n\n"
        )
        .is_empty()
    );
}

#[test]
fn parse_pm_packages_deduplicates_sorts_and_skips_malformed_lines() {
    let output = "\
package:com.example.zeta
package:org.termux
package:com.example.zeta

garbage line
package:
package:com.bad package
package:com.example.my_notes
package:com..broken
";
    let apps = parse_pm_packages(output);
    let packages: Vec<&str> = apps.iter().map(|app| app.package.as_str()).collect();
    assert_eq!(
        packages,
        vec!["com.example.my_notes", "com.example.zeta", "org.termux"]
    );
    assert_eq!(apps[0].label, "My Notes");
    assert_eq!(apps[1].label, "Zeta");
    assert_eq!(apps[2].label, "Termux");
}

#[test]
fn parse_pm_packages_accepts_empty_output() {
    assert!(parse_pm_packages("").is_empty());
    assert!(parse_pm_packages("package:\nnot a package\n").is_empty());
}

#[test]
fn parse_scrcpy_list_apps_reads_short_long_duplicate_and_header_lines() {
    let long_package = "com.example.very_long_application";
    let output = format!(
        "List of apps:\n\
         \n\
         \x20* Settings                     com.android.settings\n\
         \x20- Notes                        com.example.notes\n\
         \x20- Very Long Application Name That Exceeds Thirty\n\
         \x20                                {long_package}\n\
         \x20- Notes                        com.example.notes\n\
         some random noise\n\
         \x20- Broken\n\
         "
    );
    let labels = parse_scrcpy_list_apps(&output);
    assert_eq!(labels.len(), 3);
    assert_eq!(
        labels.get("com.android.settings").map(String::as_str),
        Some("Settings")
    );
    assert_eq!(
        labels.get("com.example.notes").map(String::as_str),
        Some("Notes")
    );
    assert_eq!(
        labels.get(long_package).map(String::as_str),
        Some("Very Long Application Name That Exceeds Thirty")
    );
    let keys: Vec<&str> = labels.keys().map(String::as_str).collect();
    let mut sorted = keys.clone();
    sorted.sort_unstable();
    assert_eq!(keys, sorted);
}

#[test]
fn scrcpy_labels_override_heuristic_only_for_matching_packages() {
    let labels =
        parse_scrcpy_list_apps("List of apps:\n - Real Notes                  com.example.notes\n");
    let mut apps = vec![
        PhoneApp {
            package: "com.example.notes".to_owned(),
            label: display_label("com.example.notes"),
        },
        PhoneApp {
            package: "com.example.hidden".to_owned(),
            label: display_label("com.example.hidden"),
        },
    ];
    apply_scrcpy_labels(&mut apps, &labels);
    assert_eq!(apps[0].label, "Real Notes");
    assert_eq!(apps[1].label, "Hidden");

    let resolved = resolve_phone_apps(
        "package:com.example.notes\npackage:com.example.hidden\npackage:com.example.notes\n",
        "List of apps:\n - Real Notes                  com.example.notes\n",
    );
    assert_eq!(resolved.len(), 2);
    assert_eq!(resolved[0].package, "com.example.hidden");
    assert_eq!(resolved[0].label, "Hidden");
    assert_eq!(resolved[1].package, "com.example.notes");
    assert_eq!(resolved[1].label, "Real Notes");
}

#[test]
fn parse_pm_path_output_keeps_base_first_and_deduplicates() {
    let output = "\
package:/data/app/~~abc/com.example.app-xyz/base.apk
package:/data/app/~~abc/com.example.app-xyz/split_config.arm64_v8a.apk
package:/data/app/~~abc/com.example.app-xyz/split_config.xxhdpi.apk
garbage line
package:
package:/data/app/~~abc/com.example.app-xyz/base.apk
";
    let paths = parse_pm_path_output(output);
    assert_eq!(
        paths,
        vec![
            "/data/app/~~abc/com.example.app-xyz/base.apk",
            "/data/app/~~abc/com.example.app-xyz/split_config.arm64_v8a.apk",
            "/data/app/~~abc/com.example.app-xyz/split_config.xxhdpi.apk",
        ]
    );
    assert!(parse_pm_path_output("").is_empty());
}

#[test]
fn pull_apk_rejects_invalid_inputs_before_spawning_adb() {
    let missing_adb = Path::new("definitely-missing-serapis-adb");
    let temp = Path::new("temp-never-created");
    assert!(matches!(
        pull_apk_from_adb(missing_adb, "", "com.example.app", temp),
        Err(serapis_shell::adb_client::AdbError::InvalidInput(_))
    ));
    assert!(matches!(
        pull_apk_from_adb(missing_adb, "serial", "../escape", temp),
        Err(serapis_shell::adb_client::AdbError::InvalidInput(_))
    ));
    assert!(matches!(
        pull_apk_from_adb(missing_adb, "serial", "com.example.app", temp),
        Err(serapis_shell::adb_client::AdbError::Spawn(_))
    ));
    assert!(!temp.exists());
}

#[test]
fn invalid_inputs_are_rejected_before_spawning_adb() {
    let missing_adb = Path::new("definitely-missing-serapis-adb");
    assert!(pair_device(missing_adb, "not-a-host", "123456").is_err());
    assert!(pair_device(missing_adb, "192.168.1.5:37000", "12345").is_err());
    assert!(connect_device(missing_adb, "192.168.1.5").is_err());
    assert!(disconnect_device(missing_adb, "").is_err());
    assert!(disconnect_device(missing_adb, "-s").is_err());
    assert!(list_user_packages(missing_adb, "").is_err());
    assert!(install_apk(missing_adb, "serial", Path::new("missing.apk")).is_err());
}

#[test]
fn new_phone_screen_labels_are_concise_and_registered() {
    for label in [
        "Wireless IP:port",
        "Pairing code",
        "Connect",
        "Pair Phone",
        "Disconnect",
        "Refresh devices",
        "Devices",
        "No devices",
        "No device",
        "Connected",
        "Phone connected",
        "Disconnected",
        "Pairing complete",
        "Invalid address",
        "Invalid code",
        "Pair failed",
        "Connect failed",
        "Disconnect failed",
        "Apps failed",
        "ADB failed",
        "Timed out",
        "Invalid input",
        "Working...",
        "Connecting...",
        "Pairing...",
        "Disconnecting...",
        "USB",
        "Wireless",
        "Wired",
        "Volume",
        "Unauthorized",
        "Offline",
        "Unknown",
        "Device ready",
        "Device required",
        "APK installed",
        "APK queued",
    ] {
        assert_registered(label);
    }
}

#[test]
fn removed_owner_and_capacity_placeholders_stay_out_of_ui_labels() {
    for removed in [
        "1 audio/clipboard owner",
        "Audio owner",
        "Max 3",
        "Free slot",
        "2 / 3",
        "GitHub v5.1",
        "Manual pins only",
        "Phone mode",
        "AOSP · LocalVm",
        "Playback only",
        "48 kHz stereo",
        "Channel v2",
        "Local VM",
        "Select active runtime backend",
        "Theme & developer dock",
        "Dark tonal surface active",
        "Light tonal surface active",
        "Bottom dock shown",
        "Bottom dock hidden",
        "Mode saved",
        "launcher-settings.json",
        "Recheck",
        "PASS",
        "WARN",
        "FAIL",
    ] {
        assert!(
            !UI_LABELS.contains(&removed),
            "removed label still registered: {removed}"
        );
    }
}
