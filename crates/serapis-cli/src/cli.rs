use clap::{Parser, Subcommand};
use std::path::PathBuf;

/// The largest scanout pool crosvm creates on Windows.
pub const MAX_DISPLAYS: u32 = 16;

/// The command surface in `docs/reference/cli.md`. Do not add a command here before it is in
/// that document.
#[derive(Debug, Parser)]
#[command(name = "serapis", version, about = "Run an APK as a desktop app")]
pub struct Cli {
    #[arg(long, global = true)]
    pub json: bool,
    #[arg(long, global = true, default_value = "phone")]
    pub profile: String,
    #[arg(long, global = true)]
    pub data_dir: Option<PathBuf>,
    /// Path to the supervisor control socket. Defaults to `<data-dir>/control.sock`.
    #[arg(long, global = true)]
    pub control: Option<PathBuf>,
    #[arg(
        long,
        global = true,
        default_value = "info",
        value_parser = ["error", "warn", "info", "debug", "trace"]
    )]
    pub log_level: String,
    #[arg(long, global = true)]
    pub no_window: bool,
    #[arg(
        long,
        global = true,
        default_value = "host",
        value_parser = ["host", "guest", "none"]
    )]
    pub gpu: String,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    Init {
        /// The extracted image directory (boot.img, vendor_boot.img, super.img, ...).
        #[arg(long)]
        vendor: Option<PathBuf>,
        /// A channel JSON file or URL; init downloads the newest image and verifies it.
        #[arg(long)]
        channel: Option<String>,
        #[arg(long)]
        force: bool,
        /// Confirm a destructive `--force` reset without an interactive prompt.
        #[arg(long)]
        yes: bool,
    },
    Status,
    Session {
        #[command(subcommand)]
        command: SessionCommand,
    },
    Container {
        #[command(subcommand)]
        command: Lifecycle,
    },
    App {
        #[command(subcommand)]
        command: AppCommand,
    },
    Log {
        #[arg(long)]
        follow: bool,
        #[arg(long, default_value = "info")]
        level: String,
    },
    Logs {
        #[command(subcommand)]
        command: LogsCommand,
    },
    Prop {
        keys: Vec<String>,
    },
    Image {
        #[command(subcommand)]
        command: ImageCommand,
    },
    Dev {
        #[command(subcommand)]
        command: DevCommand,
    },
}

#[derive(Debug, Subcommand)]
pub enum Lifecycle {
    Start,
    Stop,
    Restart,
}

/// `session` has no `restart`; only `container` does (`docs/reference/cli.md` §1).
#[derive(Debug, Subcommand)]
pub enum SessionCommand {
    Start {
        /// Number of virtio-gpu display scanouts to create.
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=i64::from(MAX_DISPLAYS)))]
        displays: u32,
    },
    Stop,
}

#[derive(Debug, Subcommand)]
pub enum AppCommand {
    List,
    Install {
        apk: PathBuf,
        #[arg(long)]
        reinstall: bool,
    },
    Uninstall {
        package: String,
    },
    Launch {
        package: String,
        /// Target display id; omitted launches on the primary display.
        #[arg(long)]
        display: Option<u32>,
        #[arg(long)]
        wait_ready: bool,
    },
    Focus {
        task_id: Option<u64>,
    },
    Resize {
        #[arg(value_parser = clap::value_parser!(u64).range(1..=i32::MAX as u64))]
        task_id: u64,
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..=i64::from(i32::MAX)))]
        width: u32,
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..=i64::from(i32::MAX)))]
        height: u32,
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..=i64::from(i32::MAX)))]
        dpi: u32,
    },
    Close {
        #[arg(value_parser = clap::value_parser!(u64).range(1..=i32::MAX as u64))]
        task_id: u64,
    },
    Icon {
        package: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    Label {
        package: String,
    },
    Stop {
        package: String,
    },
    Shot {
        package: String,
        #[arg(short, long)]
        output: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub enum LogsCommand {
    Collect {
        /// Output ZIP path; defaults to serapis-diag-<timestamp>.zip in the current directory.
        #[arg(long)]
        output: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
pub enum ImageCommand {
    List,
    Verify,
    Prune,
}

#[derive(Debug, Subcommand)]
pub enum DevCommand {
    Adb,
    Stats,
}
