use clap::Parser;
use serapis_cli::cli::{AppCommand, Cli, Command};
use serapis_cli::exit::Exit;
use serapis_core::error::AppError;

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
