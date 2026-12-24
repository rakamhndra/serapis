//! Official Material Symbols Rounded glyphs for the launcher.

use eframe::egui::{Align2, Color32, Painter, Pos2};

use crate::theme;

/// Material Symbols glyphs used by the launcher screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Contrast,
    Refresh,
    Sync,
    PlayArrow,
    Rocket,
    StopCircle,
    Apps,
    Verified,
    HardDrive,
    GraphicEq,
    Smartphone,
    Tune,
    DeployedCode,
    DarkMode,
    Terminal,
    Delete,
    DeleteForever,
    BugReport,
    Monitoring,
    FolderOpen,
    Download,
    CloudDownload,
    InstallDesktop,
    InstallMobile,
    ArrowForward,
    Check,
    Close,
    RadioChecked,
    RadioUnchecked,
    CheckCircle,
    Link,
    Memory,
    Wifi,
    LinkOff,
    Usb,
    Adb,
}

impl Icon {
    /// Codepoint from Google's `MaterialSymbolsRounded` codepoint map.
    pub const fn glyph(self) -> char {
        match self {
            Self::Contrast => '\u{eb37}',
            Self::Refresh => '\u{e5d5}',
            Self::Sync => '\u{e627}',
            Self::PlayArrow => '\u{e037}',
            Self::Rocket => '\u{eba5}',
            Self::StopCircle => '\u{ef71}',
            Self::Apps => '\u{e5c3}',
            Self::Verified => '\u{ef76}',
            Self::HardDrive => '\u{f80e}',
            Self::GraphicEq => '\u{e1b8}',
            Self::Smartphone => '\u{e7ba}',
            Self::Tune => '\u{e429}',
            Self::DeployedCode => '\u{f720}',
            Self::DarkMode => '\u{e51c}',
            Self::Terminal => '\u{eb8e}',
            Self::Delete => '\u{e92e}',
            Self::DeleteForever => '\u{e92b}',
            Self::BugReport => '\u{e868}',
            Self::Monitoring => '\u{f190}',
            Self::FolderOpen => '\u{e2c8}',
            Self::Download => '\u{f090}',
            Self::CloudDownload => '\u{e2c0}',
            Self::InstallDesktop => '\u{eb71}',
            Self::InstallMobile => '\u{f2cd}',
            Self::ArrowForward => '\u{e5c8}',
            Self::Check => '\u{e668}',
            Self::Close => '\u{e5cd}',
            Self::RadioChecked => '\u{e837}',
            Self::RadioUnchecked => '\u{e836}',
            Self::CheckCircle => '\u{f0be}',
            Self::Link => '\u{e250}',
            Self::Memory => '\u{e322}',
            Self::Wifi => '\u{e63e}',
            Self::LinkOff => '\u{e16f}',
            Self::Usb => '\u{e1e0}',
            Self::Adb => '\u{e60e}',
        }
    }
}

/// Paint one Material Symbols glyph centered on `center`.
pub fn paint_icon(painter: &Painter, icon: Icon, center: Pos2, size: f32, color: Color32) {
    painter.text(
        center,
        Align2::CENTER_CENTER,
        icon.glyph().to_string(),
        theme::font_icon(size),
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::Icon;

    const ALL: [Icon; 36] = [
        Icon::Contrast,
        Icon::Refresh,
        Icon::Sync,
        Icon::PlayArrow,
        Icon::Rocket,
        Icon::StopCircle,
        Icon::Apps,
        Icon::Verified,
        Icon::HardDrive,
        Icon::GraphicEq,
        Icon::Smartphone,
        Icon::Tune,
        Icon::DeployedCode,
        Icon::DarkMode,
        Icon::Terminal,
        Icon::Delete,
        Icon::DeleteForever,
        Icon::BugReport,
        Icon::Monitoring,
        Icon::FolderOpen,
        Icon::Download,
        Icon::CloudDownload,
        Icon::InstallDesktop,
        Icon::InstallMobile,
        Icon::ArrowForward,
        Icon::Check,
        Icon::Close,
        Icon::RadioChecked,
        Icon::RadioUnchecked,
        Icon::CheckCircle,
        Icon::Link,
        Icon::Memory,
        Icon::Wifi,
        Icon::LinkOff,
        Icon::Usb,
        Icon::Adb,
    ];

    #[test]
    fn every_icon_maps_to_a_unique_private_use_glyph() {
        let mut glyphs: Vec<char> = ALL.iter().map(|icon| icon.glyph()).collect();
        glyphs.sort_unstable();
        glyphs.dedup();
        assert_eq!(glyphs.len(), ALL.len());
        assert!(ALL.iter().all(|icon| icon.glyph() >= '\u{e000}'));
    }
}
