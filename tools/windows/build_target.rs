//! Target detection and version parsing shared by Windows resource build scripts and tests.

#![allow(
    dead_code,
    reason = "shared helpers are used by Windows resource builds or their tests"
)]

/// Return whether the build target is Windows.
pub fn is_windows_target(target_os: Option<&str>) -> bool {
    target_os == Some("windows")
}

/// Pack a semantic version's numeric fields into the Windows FILEVERSION layout.
pub fn numeric_version(version: &str) -> Option<u64> {
    let core = version.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u16>().ok()?;
    let minor = parts.next()?.parse::<u16>().ok()?;
    let patch = parts.next()?.parse::<u16>().ok()?;
    let build = match parts.next() {
        Some(value) => value.parse::<u16>().ok()?,
        None => 0,
    };
    if parts.next().is_some() {
        return None;
    }
    let major = u64::from(major).checked_shl(48)?;
    let minor = u64::from(minor).checked_shl(32)?;
    let patch = u64::from(patch).checked_shl(16)?;
    Some(major | minor | patch | u64::from(build))
}
