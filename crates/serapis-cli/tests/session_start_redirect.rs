#![cfg(windows)]
// Test-only Win32 calls: the test creates the inheritable pipe that a caller redirecting
// `session start` creates, and makes it this process's stdout. Product `unsafe` stays in
// `serapis-vmm-control`; this file only reproduces the caller side.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::fs::File;
use std::io::Read;
use std::os::windows::io::{FromRawHandle, RawHandle};
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use serapis_cli::commands::spawn_detached;

const STD_OUTPUT_HANDLE: u32 = (-11i32) as u32;

#[repr(C)]
struct SecurityAttributes {
    length: u32,
    descriptor: *mut c_void,
    inherit: i32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreatePipe(
        read: *mut RawHandle,
        write: *mut RawHandle,
        attributes: *const SecurityAttributes,
        size: u32,
    ) -> i32;
    fn GetStdHandle(which: u32) -> RawHandle;
    fn SetStdHandle(which: u32, handle: RawHandle) -> i32;
}

/// A caller that captures `session start` output reads the pipe to EOF. The detached supervisor
/// must not keep that pipe open after the CLI exits, or the caller waits for the whole session.
#[test]
fn a_detached_child_does_not_hold_the_callers_redirected_stdout() {
    let attributes = SecurityAttributes {
        length: std::mem::size_of::<SecurityAttributes>() as u32,
        descriptor: std::ptr::null_mut(),
        inherit: 1,
    };
    let mut read: RawHandle = std::ptr::null_mut();
    let mut write: RawHandle = std::ptr::null_mut();

    // SAFETY: both out-parameters are live locals; `attributes` is a valid, correctly sized
    // SECURITY_ATTRIBUTES with inheritance enabled; `nSize` is a reserved zero.
    let created = unsafe { CreatePipe(&mut read, &mut write, &attributes, 0) };
    assert_ne!(
        created,
        0,
        "CreatePipe failed: {}",
        std::io::Error::last_os_error()
    );

    // SAFETY: `STD_OUTPUT_HANDLE` is one of the three documented identifiers; the call only reads
    // this process's standard-handle table.
    let saved = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };

    // SAFETY: both handles are valid: `write` is the pipe end just created, and the standard
    // handle table accepts the value without dereferencing it.
    let replaced = unsafe { SetStdHandle(STD_OUTPUT_HANDLE, write) };
    assert_ne!(
        replaced,
        0,
        "SetStdHandle failed: {}",
        std::io::Error::last_os_error()
    );

    let mut command = Command::new("cmd");
    command.args(["/c", "ping", "-n", "5", "127.0.0.1"]);
    let mut child = spawn_detached(&mut command).expect("spawn the detached child");

    // Put the process's stdout back, then drop every copy of the write end this process owns.
    // SAFETY: `saved` is the handle returned by `GetStdHandle`; the table accepts it as-is.
    unsafe { SetStdHandle(STD_OUTPUT_HANDLE, saved) };
    // SAFETY: the process table no longer references `write`, so this `File` is the only owner
    // and is dropped exactly once.
    drop(unsafe { File::from_raw_handle(write) });

    // SAFETY: only this test owns the read end; it was never placed in the standard-handle table.
    let mut reader = unsafe { File::from_raw_handle(read) };
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut buffer = Vec::new();
        let result = reader.read_to_end(&mut buffer);
        let _ = sender.send((result, buffer.len()));
    });

    match receiver.recv_timeout(Duration::from_secs(2)) {
        Ok((Ok(_), 0)) => {}
        Ok((Ok(_), bytes)) => panic!("the pipe carried {bytes} bytes; the child wrote to it"),
        Ok((Err(error), _)) => panic!("reading the caller's pipe failed: {error}"),
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the detached child kept the caller's stdout open; EOF did not arrive in 2 s");
        }
    }

    let _ = child.kill();
    let _ = child.wait();
}
