//! The Serapis shell: one host window that shows the guest surface.

pub mod brand;
pub mod clipboard;
pub mod files;
pub mod launcher;
pub mod launcher_ui;
pub mod native;
pub mod tasks;
pub mod theme;
pub mod window;

pub use window::App;
