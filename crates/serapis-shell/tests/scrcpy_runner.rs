use std::path::Path;

use serapis_shell::scrcpy_runner::{
    ScrcpyError, ScrcpyOrchestrator, ScrcpySession, build_scrcpy_args, build_scrcpy_command,
    list_apps,
};

#[test]
fn scrcpy_argv_contains_required_v51_flags_and_never_physical_window_size_unit() {
    let args = build_scrcpy_args("R58M123", "com.example.app", "Example App", true).unwrap();
    for required in [
        "--serial=R58M123",
        "--new-display",
        "--flex-display",
        "--no-window-aspect-ratio-lock",
        "--start-app=com.example.app",
        "--no-vd-system-decorations",
        "--display-ime-policy=local",
        "--vd-name=Example-App",
        "--keep-active",
        "--window-title=Example App",
    ] {
        assert!(
            args.iter().any(|arg| arg == required),
            "missing {required}: {args:?}"
        );
    }
    assert!(
        !args
            .iter()
            .any(|arg| arg.contains("--window-size-unit=physical")),
        "the nonexistent physical window-size flag must never be emitted: {args:?}"
    );
    assert!(
        !args.iter().any(|arg| arg == "--no-audio"),
        "the media owner keeps audio: {args:?}"
    );
    assert!(
        !args.iter().any(|arg| arg == "--no-clipboard-autosync"),
        "the media owner keeps clipboard sync: {args:?}"
    );
}

#[test]
fn secondary_scrcpy_windows_disable_audio_and_clipboard_autosync() {
    let args = build_scrcpy_args("192.168.1.5:5555", "org.termux", "Termux", false).unwrap();
    assert!(args.iter().any(|arg| arg == "--no-audio"), "{args:?}");
    assert!(
        args.iter().any(|arg| arg == "--no-clipboard-autosync"),
        "{args:?}"
    );
    assert!(
        !args
            .iter()
            .any(|arg| arg.contains("--window-size-unit=physical")),
        "{args:?}"
    );
    assert!(args.iter().any(|arg| arg == "--new-display"), "{args:?}");
}

#[test]
fn scrcpy_argv_sanitizes_display_name_and_window_title() {
    let args = build_scrcpy_args("serial", "com.example.notes", "  My\n\tNotes  ", true).unwrap();
    assert!(
        args.iter().any(|arg| arg == "--vd-name=My-Notes"),
        "{args:?}"
    );
    assert!(
        args.iter().any(|arg| arg == "--window-title=My Notes"),
        "{args:?}"
    );
    let blank = build_scrcpy_args("serial", "com.example.app", " \n\t ", true).unwrap();
    assert!(
        blank.iter().any(|arg| arg == "--vd-name=Serapis"),
        "{blank:?}"
    );
    assert!(
        blank.iter().any(|arg| arg == "--window-title=Serapis"),
        "{blank:?}"
    );
}

#[test]
fn scrcpy_argv_rejects_empty_or_dash_prefixed_identifiers() {
    for (serial, package) in [
        ("", "com.example.app"),
        ("serial with space", "com.example.app"),
        ("-serial", "com.example.app"),
        ("serial", ""),
        ("serial", "com.example app"),
        ("serial", "-package"),
    ] {
        assert!(
            matches!(
                build_scrcpy_args(serial, package, "App", true),
                Err(ScrcpyError::InvalidInput(_))
            ),
            "{serial:?} / {package:?} should be rejected"
        );
    }
}

#[test]
fn unlimited_concurrent_windows_keep_one_media_owner() {
    let mut session = ScrcpySession::new();
    assert!(session.next_launch_is_media_owner());
    let owner = session
        .register_window("com.example.one", "One", true)
        .unwrap();
    assert!(owner.is_media_owner);
    assert_eq!(session.owner_id(), Some(owner.id));

    for index in 2..=64 {
        assert!(!session.next_launch_is_media_owner());
        let window = session
            .register_window(format!("com.example.app{index}"), "Phone app", false)
            .unwrap();
        assert!(!window.is_media_owner);
    }

    assert_eq!(session.active_count(), 64);
    assert_eq!(session.windows().len(), 64);
    assert_eq!(
        session
            .windows()
            .iter()
            .filter(|window| window.is_media_owner)
            .count(),
        1,
        "there must never be more than one media owner"
    );
    assert_eq!(session.owner_id(), Some(owner.id));
}

#[test]
fn registering_a_second_owner_request_keeps_the_existing_owner() {
    let mut session = ScrcpySession::new();
    let first = session.register_window("com.example.a", "A", true).unwrap();
    let second = session.register_window("com.example.b", "B", true).unwrap();
    assert!(first.is_media_owner);
    assert!(
        !second.is_media_owner,
        "only the first active window owns audio and clipboard"
    );
    assert_eq!(session.owner_id(), Some(first.id));
}

#[test]
fn closing_the_owner_releases_ownership_for_the_next_launch() {
    let mut session = ScrcpySession::new();
    let owner = session.register_window("com.example.a", "A", true).unwrap();
    let secondary = session
        .register_window("com.example.b", "B", false)
        .unwrap();
    assert!(!session.next_launch_is_media_owner());

    let removed = session.remove_window(owner.id).unwrap();
    assert_eq!(removed.id, owner.id);
    assert_eq!(session.owner_id(), None);
    assert!(session.next_launch_is_media_owner());
    assert_eq!(session.active_count(), 1);

    let next = session
        .register_window("com.example.c", "C", session.next_launch_is_media_owner())
        .unwrap();
    assert!(next.is_media_owner);
    assert_eq!(session.owner_id(), Some(next.id));
    assert!(
        !session
            .windows()
            .iter()
            .find(|window| window.id == secondary.id)
            .unwrap()
            .is_media_owner
    );

    session.remove_window(secondary.id).unwrap();
    assert_eq!(session.owner_id(), Some(next.id));
    session.remove_window(next.id).unwrap();
    assert_eq!(session.owner_id(), None);
    assert_eq!(session.active_count(), 0);
}

#[test]
fn scrcpy_command_sets_per_package_icon_dir_environment() {
    let args = build_scrcpy_args("serial", "com.example.app", "Example", true).unwrap();
    let icon_dir = Path::new("data").join("app-icons").join("com.example.app");
    let command = build_scrcpy_command(Path::new("scrcpy"), &args, &icon_dir);
    let mut envs = command.get_envs();
    let (key, value) = envs
        .find(|(key, _)| *key == "SCRCPY_ICON_DIR")
        .expect("SCRCPY_ICON_DIR must be set");
    assert_eq!(key, "SCRCPY_ICON_DIR");
    assert_eq!(value, Some(icon_dir.as_os_str()));
    assert!(
        !args.iter().any(|arg| arg.contains("--window-icon")),
        "scrcpy v5.1/v5.2 have no --window-icon: {args:?}"
    );
}

#[test]
fn orchestrator_uses_configured_data_dir_and_rejects_invalid_packages() {
    let data_dir = Path::new("custom-data");
    let mut orchestrator = ScrcpyOrchestrator::with_data_dir(data_dir);
    assert_eq!(
        orchestrator.icon_dir_for("com.example.app").unwrap(),
        data_dir.join("app-icons").join("com.example.app")
    );
    for bad in ["../escape", "com.example app", "nodot"] {
        assert!(
            matches!(
                orchestrator.icon_dir_for(bad),
                Err(ScrcpyError::InvalidInput(_))
            ),
            "{bad:?} must be rejected"
        );
        assert!(
            matches!(
                orchestrator.launch(Path::new("missing-scrcpy"), "serial", bad, "App"),
                Err(ScrcpyError::InvalidInput(_))
            ),
            "{bad:?} must be rejected before spawn"
        );
    }
    orchestrator.set_data_dir("updated-data");
    assert_eq!(
        orchestrator.icon_dir_for("com.example.app").unwrap(),
        Path::new("updated-data")
            .join("app-icons")
            .join("com.example.app")
    );
}

#[test]
fn list_apps_rejects_invalid_serial_before_spawn_and_reports_missing_scrcpy() {
    let missing = Path::new("definitely-missing-serapis-scrcpy");
    assert!(matches!(
        list_apps(missing, ""),
        Err(ScrcpyError::InvalidInput(_))
    ));
    assert!(matches!(
        list_apps(missing, "-serial"),
        Err(ScrcpyError::InvalidInput(_))
    ));
    assert!(matches!(
        list_apps(missing, "serial-1"),
        Err(ScrcpyError::Spawn(_))
    ));
}

#[test]
fn failed_spawn_does_not_keep_window_metadata_or_consume_ownership() {
    let mut orchestrator = ScrcpyOrchestrator::new();
    let result = orchestrator.launch(
        Path::new("definitely-missing-serapis-scrcpy"),
        "serial-1",
        "com.example.app",
        "Example",
    );
    assert!(
        matches!(result, Err(ScrcpyError::Spawn(_))),
        "unexpected result: {result:?}"
    );
    assert_eq!(orchestrator.active_count(), 0);
    assert_eq!(orchestrator.owner_id(), None);
    assert!(orchestrator.windows().is_empty());
    assert!(orchestrator.shutdown().is_ok());
}
