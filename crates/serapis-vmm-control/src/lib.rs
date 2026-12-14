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
