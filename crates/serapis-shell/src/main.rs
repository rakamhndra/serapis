#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! The `serapis-shell` binary: opens the WinUI 3 shell once the adapter lands.

use std::process::ExitCode;

fn report_pre_gui(message: &str) {
    serapis_shell::shell_log!("{message}");
    #[cfg(all(windows, not(debug_assertions)))]
    serapis_shell::log_buffer::mirror_stderr(message);
}

fn main() -> ExitCode {
    report_pre_gui("shell UI adapter is not attached yet");
    ExitCode::FAILURE
}
