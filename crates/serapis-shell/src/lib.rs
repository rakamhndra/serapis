//! The Serapis shell: one host window that shows the guest surface.

pub mod adb_client;
pub mod apk_dedup;
pub mod audio_volume;
pub mod backend;
pub mod brand;
pub mod clipboard;
pub mod files;
pub mod hint;
pub mod icons;
pub mod image_store;
pub mod launcher;
pub mod launcher_settings;
pub mod launcher_state;
pub mod launcher_ui;
pub mod log_buffer;
pub mod native;
pub mod palette;
pub mod phone_setup;
pub mod phone_tools;
pub mod scrcpy_runner;
pub mod shortcuts;
pub mod shortcuts_win;
pub mod single_instance;
pub mod tasks;
pub mod theme;
pub mod ui_components;
pub mod wake;
pub mod window;

pub use window::App;

/// Record a runtime event into the in-app log ring buffer and mirror it to an attached console.
#[macro_export]
macro_rules! shell_log {
    ($($arg:tt)*) => {
        $crate::log_buffer::record(format_args!($($arg)*))
    };
}
