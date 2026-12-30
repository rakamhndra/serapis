use clap::Parser;
use serapis_cli::cli::{AppCommand, Cli, Command, DevCommand, LogsCommand, SessionCommand};
use serapis_cli::exit::Exit;
use serapis_core::error::AppError;
use std::path::PathBuf;

#[test]
fn the_cli_definition_is_internally_consistent() {
    use clap::CommandFactory;
    Cli::command().debug_assert();
}

#[test]
fn app_install_accepts_reinstall_without_a_ui() {
    let cli = Cli::try_parse_from([
        "serapis",
        "app",
        "install",
        "telegram.apk",
        "--reinstall",
        "--json",
    ])
    .unwrap();

    match cli.command {
        Command::App { command } => {
            assert!(cli.json);
            assert!(matches!(command, AppCommand::Install { .. }));
        }
        _ => panic!("expected command: app install"),
    }
}

#[test]
fn app_launch_accepts_a_display_target() {
    let cli = Cli::try_parse_from([
        "serapis",
        "app",
        "launch",
        "com.example.app",
        "--display",
        "1",
    ])
    .unwrap();

    match cli.command {
        Command::App {
            command: AppCommand::Launch { display, .. },
        } => assert_eq!(display, Some(1)),
        _ => panic!("expected command: app launch"),
    }

    let plain = Cli::try_parse_from(["serapis", "app", "launch", "com.example.app"]).unwrap();
    match plain.command {
        Command::App {
            command: AppCommand::Launch { display, .. },
        } => assert_eq!(display, None),
        _ => panic!("expected command: app launch"),
    }
}

#[test]
fn app_icon_accepts_a_package_and_output_path() {
    let cli = Cli::try_parse_from([
        "serapis",
        "app",
        "icon",
        "com.android.settings",
        "-o",
        "settings.bmp",
        "--json",
    ])
    .unwrap();

    match cli.command {
        Command::App {
            command: AppCommand::Icon { package, output },
        } => {
            assert!(cli.json);
            assert_eq!(package, "com.android.settings");
            assert_eq!(output, PathBuf::from("settings.bmp"));
        }
        _ => panic!("expected command: app icon"),
    }

    assert!(Cli::try_parse_from(["serapis", "app", "icon", "com.android.settings"]).is_err());
}

#[test]
fn app_label_accepts_a_package_and_json() {
    let cli =
        Cli::try_parse_from(["serapis", "app", "label", "com.android.settings", "--json"]).unwrap();

    match cli.command {
        Command::App {
            command: AppCommand::Label { package },
        } => {
            assert!(cli.json);
            assert_eq!(package, "com.android.settings");
        }
        _ => panic!("expected command: app label"),
    }

    assert!(Cli::try_parse_from(["serapis", "app", "label"]).is_err());
}

#[test]
fn app_close_accepts_a_positive_task_id() {
    let cli = Cli::try_parse_from(["serapis", "app", "close", "14", "--json"]).unwrap();

    match cli.command {
        Command::App {
            command: AppCommand::Close { task_id },
        } => {
            assert!(cli.json);
            assert_eq!(task_id, 14);
        }
        _ => panic!("expected command: app close"),
    }
}

#[test]
fn app_close_rejects_zero_and_overflowing_task_ids() {
    assert!(Cli::try_parse_from(["serapis", "app", "close", "0"]).is_err());
    assert!(Cli::try_parse_from(["serapis", "app", "close", "2147483648"]).is_err());
}

#[test]
fn app_resize_accepts_a_task_and_positive_dimensions() {
    let cli = Cli::try_parse_from([
        "serapis", "app", "resize", "14", "--width", "335", "--height", "1200", "--dpi", "160",
        "--json",
    ])
    .unwrap();

    match cli.command {
        Command::App {
            command:
                AppCommand::Resize {
                    task_id,
                    width,
                    height,
                    dpi,
                },
        } => {
            assert!(cli.json);
            assert_eq!((task_id, width, height, dpi), (14, 335, 1200, 160));
        }
        _ => panic!("expected command: app resize"),
    }
}

#[test]
fn app_resize_rejects_zero_or_overflowing_values() {
    for args in [
        vec!["14", "--width", "0", "--height", "1200", "--dpi", "160"],
        vec!["14", "--width", "335", "--height", "0", "--dpi", "160"],
        vec!["14", "--width", "335", "--height", "1200", "--dpi", "0"],
        vec![
            "14",
            "--width",
            "2147483648",
            "--height",
            "1200",
            "--dpi",
            "160",
        ],
        vec![
            "2147483648",
            "--width",
            "335",
            "--height",
            "1200",
            "--dpi",
            "160",
        ],
    ] {
        let mut command = vec!["serapis", "app", "resize"];
        command.extend(args);
        assert!(Cli::try_parse_from(command).is_err());
    }
}

#[test]
fn session_start_defaults_to_one_display_and_accepts_a_count() {
    let plain = Cli::try_parse_from(["serapis", "session", "start"]).unwrap();
    match plain.command {
        Command::Session {
            command: SessionCommand::Start { displays },
        } => assert_eq!(displays, 1),
        _ => panic!("expected command: session start"),
    }

    let three = Cli::try_parse_from(["serapis", "session", "start", "--displays", "3"]).unwrap();
    match three.command {
        Command::Session {
            command: SessionCommand::Start { displays },
        } => assert_eq!(displays, 3),
        _ => panic!("expected command: session start"),
    }
}

#[test]
fn session_start_rejects_zero_and_an_overflowing_display_count() {
    assert!(Cli::try_parse_from(["serapis", "session", "start", "--displays", "0"]).is_err());
    assert!(
        Cli::try_parse_from(["serapis", "session", "start", "--displays", "999999999999"]).is_err()
    );
}

#[test]
fn dev_stats_parses_with_json() {
    let cli = Cli::try_parse_from(["serapis", "dev", "stats", "--json"]).unwrap();
    match cli.command {
        Command::Dev {
            command: DevCommand::Stats,
        } => assert!(cli.json),
        _ => panic!("expected command: dev stats"),
    }
}

#[test]
fn the_documented_dev_command_and_globals_parse() {
    let cli = Cli::try_parse_from([
        "serapis",
        "dev",
        "adb",
        "--gpu",
        "guest",
        "--log-level",
        "warn",
        "--no-window",
    ])
    .unwrap();

    assert_eq!(cli.gpu, "guest");
    assert_eq!(cli.log_level, "warn");
    assert!(cli.no_window);
    assert!(matches!(cli.command, Command::Dev { .. }));
}

#[test]
fn logs_collect_parses_output_and_data_dir() {
    let cli = Cli::try_parse_from([
        "serapis",
        "logs",
        "collect",
        "--data-dir",
        "diag-data",
        "--output",
        "diag.zip",
        "--json",
    ])
    .unwrap();

    assert!(cli.json);
    assert_eq!(cli.data_dir, Some(PathBuf::from("diag-data")));
    match cli.command {
        Command::Logs {
            command: LogsCommand::Collect { output },
        } => assert_eq!(output, Some(PathBuf::from("diag.zip"))),
        _ => panic!("expected command: logs collect"),
    }
}

#[test]
fn exit_codes_match_the_documented_table() {
    assert_eq!(Exit::Ok.code(), 0);
    assert_eq!(Exit::General.code(), 1);
    assert_eq!(Exit::Usage.code(), 2);
    assert_eq!(Exit::Prerequisite.code(), 3);
    assert_eq!(Exit::GuestBoot.code(), 4);
    assert_eq!(Exit::Incompatible.code(), 5);

    assert_eq!(Exit::from(AppError::Usage), Exit::Usage);
    assert_eq!(Exit::from(AppError::Prerequisite), Exit::Prerequisite);
    assert_eq!(Exit::from(AppError::GuestBoot), Exit::GuestBoot);
    assert_eq!(Exit::from(AppError::Incompatible), Exit::Incompatible);
    assert_eq!(Exit::from(AppError::General), Exit::General);
}
