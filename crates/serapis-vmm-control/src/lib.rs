//! The only place `unsafe` is allowed (M1 dependency policy §2).
//!
//! The crate holds three narrow FFI surfaces: the crosvm control ABI, the Win32 standard-handle
//! primitive the CLI uses to keep a detached child from inheriting a caller's redirected output,
//! and the Win32 window queries the ADR-0007 ownership spike drives. The window module exists so
//! the spike needs no `unsafe` and no platform window API inside `serapis-shell` while ADR-0007 is
//! still Proposed.
//!
//! The C-ABI symbols are the ones recorded in `docs/reference/control-api.md`, read from the
//! crosvm source at commit `80376d9`. They need `libcrosvm_control`, which is built from that
//! source on the Linux host, so the binding lives behind the `crosvm-control` feature. Without
//! the feature the crate still provides the trait and the error type, which is what the
//! supervisor is written against, and the workspace tests on any machine.
#![allow(unsafe_code)]

use std::path::{Path, PathBuf};

#[cfg(windows)]
pub mod win32;

/// Win32 window discovery and reparenting for the ADR-0007 spike.
///
/// This is **not** stable API. It exists only while the ADR is Proposed and is removed or replaced
/// when the decision is made, so product code must not depend on it.
#[cfg(windows)]
#[doc(hidden)]
pub mod win32_window;

#[derive(Debug, thiserror::Error)]
pub enum ControlError {
    #[error("crosvm rejected the {0} operation")]
    Rejected(&'static str),
    #[error("the socket path contains a NUL byte")]
    PathNul,
    #[error("the socket path is not UTF-8")]
    PathEncoding,
}

pub trait VmmControl {
    fn pause(&self) -> Result<(), ControlError>;
    fn resume(&self) -> Result<(), ControlError>;
    /// Inflates the balloon, which reclaims guest memory for the host (the opposite of adding
    /// memory). `bytes` is the size passed to `crosvm_client_balloon_vms`. Not yet verified against
    /// a live VM (`docs/evidence/2026-12-01-m1-vmm-control.md`).
    fn inflate(&self, bytes: u64) -> Result<(), ControlError>;
}

/// The Unix socket path the supervisor asks crosvm to create.
///
/// Kept for the control-plane callers that use it; it is not the only definition of the path, and
/// it does not cover the Windows named-pipe transport ([ADR-0014]). The supervisor's binary and
/// `serapis-hypervisor` also build the equivalent path.
pub fn socket_path(data_dir: &Path) -> PathBuf {
    data_dir.join("crosvm.sock")
}

/// Free bytes available to this caller on the volume containing `path`.
///
/// Windows calls `GetDiskFreeSpaceExW`; Linux calls `statvfs`. The helper lives in this crate
/// because it is the workspace's one allowed `unsafe` boundary.
#[cfg(windows)]
pub fn disk_free_bytes(path: &Path) -> std::io::Result<u64> {
    win32::disk_free_bytes(path)
}

/// Free bytes available to this caller on the volume containing `path` on Linux.
#[cfg(all(unix, target_os = "linux"))]
pub fn disk_free_bytes(path: &Path) -> std::io::Result<u64> {
    use std::ffi::{CString, c_char, c_int, c_ulong};
    use std::os::unix::ffi::OsStrExt;

    #[repr(C)]
    struct StatVfs {
        f_bsize: c_ulong,
        f_frsize: c_ulong,
        f_blocks: c_ulong,
        f_bfree: c_ulong,
        f_bavail: c_ulong,
        f_files: c_ulong,
        f_ffree: c_ulong,
        f_favail: c_ulong,
        f_fsid: c_ulong,
        f_flag: c_ulong,
        f_namemax: c_ulong,
        spare: [c_int; 6],
    }

    unsafe extern "C" {
        fn statvfs(path: *const c_char, buffer: *mut StatVfs) -> c_int;
    }

    let encoded = CString::new(path.as_os_str().as_bytes()).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "path contains a NUL byte")
    })?;
    let mut buffer = std::mem::MaybeUninit::<StatVfs>::zeroed();
    // SAFETY: `encoded` is a valid NUL-terminated path, and `buffer` points to a writable
    // `StatVfs` owned by this stack frame for the duration of the call.
    let status = unsafe { statvfs(encoded.as_ptr(), buffer.as_mut_ptr()) };
    if status != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: `statvfs` returned success, so the kernel initialized the structure.
    let stats = unsafe { buffer.assume_init() };
    let block_size = u128::from(stats.f_frsize);
    let available = u128::from(stats.f_bavail);
    let bytes = block_size.checked_mul(available).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "free byte count overflowed",
        )
    })?;
    u64::try_from(bytes).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "free byte count overflowed",
        )
    })
}

/// Free bytes available to this caller on the volume containing `path` on non-Linux Unix.
#[cfg(all(unix, not(target_os = "linux")))]
pub fn disk_free_bytes(path: &Path) -> std::io::Result<u64> {
    let output = std::process::Command::new("df")
        .arg("-Pk")
        .arg(path)
        .output()?;
    if !output.status.success() {
        return Err(std::io::Error::other("df exited with failure"));
    }
    let text = String::from_utf8(output.stdout).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "df output is not UTF-8")
    })?;
    let line = text.lines().nth(1).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "df output is short")
    })?;
    let kilobytes = line
        .split_whitespace()
        .nth(3)
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "df output has no available column",
            )
        })?
        .parse::<u64>()
        .map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "df available value is not a number",
            )
        })?;
    kilobytes.checked_mul(1024).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "df free byte count overflowed",
        )
    })
}

#[cfg(feature = "crosvm-control")]
mod abi {
    use std::ffi::{CString, c_char};
    use std::path::PathBuf;

    use super::{ControlError, VmmControl};

    #[link(name = "crosvm_control")]
    unsafe extern "C" {
        // Names from docs/reference/control-api.md (crosvm 80376d9). `crosvm_pause_vm` and
        // friends do not exist.
        fn crosvm_client_suspend_vm(socket_path: *const c_char) -> bool;
        fn crosvm_client_resume_vm(socket_path: *const c_char) -> bool;
        fn crosvm_client_balloon_vms(socket_path: *const c_char, num_bytes: u64) -> bool;
    }

    #[derive(Debug, Clone)]
    pub struct CrosvmControl {
        socket: PathBuf,
    }

    impl CrosvmControl {
        pub fn new(socket: impl Into<PathBuf>) -> Self {
            Self {
                socket: socket.into(),
            }
        }

        fn socket_c(&self) -> Result<CString, ControlError> {
            let text = self.socket.to_str().ok_or(ControlError::PathEncoding)?;
            CString::new(text.as_bytes()).map_err(|_| ControlError::PathNul)
        }
    }

    impl VmmControl for CrosvmControl {
        fn pause(&self) -> Result<(), ControlError> {
            let socket = self.socket_c()?;
            // Safe: `socket` lives for the whole call, and crosvm_control does not keep the
            // pointer after it returns.
            if unsafe { crosvm_client_suspend_vm(socket.as_ptr()) } {
                Ok(())
            } else {
                Err(ControlError::Rejected("pause"))
            }
        }

        fn resume(&self) -> Result<(), ControlError> {
            let socket = self.socket_c()?;
            // Safe: `socket` lives for the whole call, and crosvm_control does not keep the
            // pointer after it returns.
            if unsafe { crosvm_client_resume_vm(socket.as_ptr()) } {
                Ok(())
            } else {
                Err(ControlError::Rejected("resume"))
            }
        }

        fn inflate(&self, bytes: u64) -> Result<(), ControlError> {
            let socket = self.socket_c()?;
            // Safe: `socket` lives for the whole call, and crosvm_control does not keep the
            // pointer after it returns.
            if unsafe { crosvm_client_balloon_vms(socket.as_ptr(), bytes) } {
                Ok(())
            } else {
                Err(ControlError::Rejected("inflate"))
            }
        }
    }
}

#[cfg(feature = "crosvm-control")]
pub use abi::CrosvmControl;
