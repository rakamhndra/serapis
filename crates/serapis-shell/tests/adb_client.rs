use std::path::Path;

use eframe::egui::FontFamily;
use serapis_shell::adb_client::{
    AdbDeviceState, AdbTransport, connect_device, disconnect_device, install_apk,
    list_user_packages, pair_device, parse_devices_output, parse_pm_packages,
};
use serapis_shell::launcher_ui::UI_LABELS;
use serapis_shell::theme;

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

#[test]
fn material_symbols_font_is_embedded_and_registered_once() {
    assert!(!theme::MATERIAL_SYMBOLS.is_empty());
    assert!(theme::MATERIAL_SYMBOLS.len() > 4_000);
    assert_eq!(
        theme::MATERIAL_SYMBOLS.get(..4),
        Some(&[0, 1, 0, 0][..]),
        "expected a static TrueType font"
    );

    let fonts = theme::font_definitions();
    assert!(
        fonts.font_data.contains_key(theme::FONT_ICONS),
        "icon font is missing from FontDefinitions"
    );
    assert_eq!(
        fonts
            .font_data
            .keys()
            .filter(|key| key.as_str() == theme::FONT_ICONS)
            .count(),
        1,
        "icon font must be registered exactly once"
    );
    let icon_family = FontFamily::Name(theme::FAMILY_ICONS.into());
    assert_eq!(
        fonts
            .families
            .get(&icon_family)
            .map(|family| family.as_slice()),
        Some(&[theme::FONT_ICONS.to_owned()][..])
    );
    assert_eq!(theme::font_family_icons(), icon_family);
}
