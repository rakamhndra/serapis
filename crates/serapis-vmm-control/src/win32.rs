//! Win32 standard-handle inheritance control.
//!
//! `std::process::Command` creates a child with `bInheritHandles = TRUE` and passes no
//! `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`, so the child's handle table is built from every
//! inheritable handle in this process, not only the three handles named in `STARTUPINFO`. When
//! `serapis` starts the supervisor detached with null standard streams, a
//! caller's redirected stdout or stderr is still copied: the supervisor, and `crosvm` below it,
//! then holds the caller's pipe open for the life of the session, and a harness that reads the
//! output to EOF waits for the whole session
//! ([issue #10](https://github.com/rakamhndra/serapis/issues/10)).
//!
//! Clearing `HANDLE_FLAG_INHERIT` on the three standard handles immediately before the spawn
//! stops that leak. The child's own null streams are opened separately by `Stdio::null()`, so the
//! child still receives valid standard handles.

use std::io;
use std::path::Path;

/// A Win32 `HANDLE`. It is an opaque token: this module passes it back to Win32 and never
/// dereferences it.
type Handle = *mut core::ffi::c_void;

const STD_INPUT_HANDLE: u32 = (-10i32) as u32;
const STD_OUTPUT_HANDLE: u32 = (-11i32) as u32;
const STD_ERROR_HANDLE: u32 = (-12i32) as u32;

/// `HANDLE_FLAG_INHERIT` from `handleapi.h`.
const HANDLE_FLAG_INHERIT: u32 = 0x0000_0001;
/// `INVALID_HANDLE_VALUE`, which `GetStdHandle` returns when the call fails.
const INVALID_HANDLE_VALUE: usize = usize::MAX;

// `BOOL` is bound as `i32` so an unexpected bit pattern can never be read as a Rust `bool`.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetStdHandle(n_std_handle: u32) -> Handle;
    fn SetHandleInformation(object: Handle, mask: u32, flags: u32) -> i32;
    fn GetDiskFreeSpaceExW(
        directory_name: *const u16,
        free_bytes_available_to_caller: *mut u64,
        total_number_of_bytes: *mut u64,
        total_number_of_free_bytes: *mut u64,
    ) -> i32;
}

/// Free bytes available to this caller on the volume containing `path`.
pub fn disk_free_bytes(path: &Path) -> io::Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    let mut available = 0u64;
    let mut total = 0u64;
    let mut free = 0u64;
    // SAFETY: `wide` is a NUL-terminated UTF-16 path that lives for the call, and the three
    // output pointers reference initialized local `u64` values owned by this stack frame.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut available, &mut total, &mut free) };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(available)
    }
}

/// Clears `HANDLE_FLAG_INHERIT` on this process's standard input, output and error handles.
///
/// Call it immediately before spawning a child that must not keep a caller's redirect open. The
/// handles stay non-inheritable for the rest of this process's life; `serapis` runs one command
/// per process and gives every child explicit null streams, so no later child depends on
/// inheriting them.
///
/// A standard handle that is absent (`NULL` or `INVALID_HANDLE_VALUE`) is skipped. A failure on
/// one handle does not stop the others: all three are attempted, and the first error is returned
/// so the caller can report it without losing the chance to clear the remaining handles. The
/// failure should not be fatal, because a run that would otherwise work must not stop merely
/// because the leak mitigation could not be applied.
pub fn clear_std_handle_inheritance() -> io::Result<()> {
    let mut first_error = None;
    for std_handle in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: `GetStdHandle` only reads this process's standard-handle table. Its result is an
        // opaque handle, possibly `NULL` or `INVALID_HANDLE_VALUE`, and is never dereferenced.
        let handle = unsafe { GetStdHandle(std_handle) };
        if let Err(error) = clear_if_present(handle) {
            first_error.get_or_insert(error);
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Clears the flag on one standard handle, skipping the handles that have nothing to clear.
fn clear_if_present(handle: Handle) -> io::Result<()> {
    if handle.is_null() || handle as usize == INVALID_HANDLE_VALUE {
        return Ok(());
    }
    clear_inherit(handle)
}

/// Clears `HANDLE_FLAG_INHERIT` on one handle.
fn clear_inherit(handle: Handle) -> io::Result<()> {
    // SAFETY: `handle` is a live handle supplied by `GetStdHandle`, or by a test file handle.
    // `SetHandleInformation` only changes the named flag; it does not take ownership, retain the
    // handle, or dereference memory owned by Rust. `mask` names exactly the flag changed and
    // `flags = 0` clears it. The `BOOL` result is read as `i32`; zero means failure, and
    // `last_os_error` reads `GetLastError` immediately after the call.
    let changed = unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };
    if changed == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::os::windows::io::AsRawHandle;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::{HANDLE_FLAG_INHERIT, Handle};

    // Test-only: the production path never reads the flags back.
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetHandleInformation(object: Handle, flags: *mut u32) -> i32;
    }

    fn is_inheritable(handle: Handle) -> std::io::Result<bool> {
        let mut flags: u32 = 0;
        // SAFETY: `handle` is a real file handle from `File::as_raw_handle`; `flags` is a live,
        // initialized out-parameter that the call writes only on success. The `BOOL` result is
        // read as `i32`; zero means failure and `last_os_error` is read immediately.
        let ok = unsafe { GetHandleInformation(handle, &mut flags) };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(flags & HANDLE_FLAG_INHERIT != 0)
    }

    #[test]
    fn absent_handles_have_nothing_to_clear() {
        assert!(super::clear_if_present(std::ptr::null_mut()).is_ok());
        assert!(super::clear_if_present(usize::MAX as Handle).is_ok());
    }

    #[test]
    fn an_unknown_handle_is_reported_instead_of_swallowed() {
        // Any value that is not a live handle makes `SetHandleInformation` fail with
        // `ERROR_INVALID_HANDLE`; the module must report that instead of treating it as absent.
        assert!(super::clear_if_present(0xdead_beef as Handle).is_err());
    }

    #[test]
    fn a_real_handle_loses_its_inherit_flag() {
        struct TempFile(std::path::PathBuf);
        impl Drop for TempFile {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("serapis-handle-{}-{nanos}.txt", std::process::id()));
        let _temp = TempFile(path.clone());
        let mut file = std::fs::File::create(&path).unwrap();
        writeln!(file, "handle").unwrap();
        let handle = file.as_raw_handle() as Handle;

        // Rust opens the file without inheritance, so turn the flag on first; the test then
        // proves the production function clears it and that the read-back agrees.
        // SAFETY: `handle` is a live file handle; the call only changes the named flag.
        let on = unsafe {
            super::SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT)
        };
        assert_ne!(
            on,
            0,
            "could not set the flag: {}",
            std::io::Error::last_os_error()
        );
        assert!(is_inheritable(handle).unwrap());

        super::clear_if_present(handle).unwrap();
        assert!(!is_inheritable(handle).unwrap());
    }
}
