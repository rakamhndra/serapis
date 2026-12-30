//! Win32 window discovery and reparenting, the FFI behind ADR-0007 Path A.
//!
//! This module exists so that the window-ownership harness and the M3 Task 1 probe can find a
//! process's window, reparent it into a host window, and query its geometry without putting any
//! `unsafe` or platform-specific call into `serapis-shell`. ADR-0007 is Accepted for Windows/WHPX
//! (Path A with the 2D WndProc-side GDI presenter), so the FFI lives here and is driven by
//! `examples/adr0007_reparent.rs` and the M3 Task 1 probe.
//!
//! Every handle this module hands out is an opaque `isize` token. It is never dereferenced as a
//! pointer by Rust; the only owner of the window is the process that created it.
//!
//! The Win32 contract assumed here, from the Microsoft documentation:
//!
//! - `EnumWindows` enumerates top-level windows only, so a child window is reached through its
//!   top-level ancestor. A reparented window keeps its handle but stops being top-level, which is
//!   why the harness re-queries through `GetParent` after attaching.
//! - `GetWindowThreadProcessId` returns the thread id and writes the process id; the process id is
//!   only valid when the window still exists, so callers re-check `IsWindow`.
//! - `SetParent` returns the previous parent, or `NULL` when there was none or the call failed;
//!   the two cases are told apart with `SetLastError(0)` before the call plus `GetLastError`.
//! - `SetParent` does **not** add `WS_CHILD` or clear `WS_POPUP`; a reparented window that keeps a
//!   top-level style may not be composed into the new parent, so the harness sets the style bits
//!   itself and restores them when it detaches.
//! - `GetDpiForWindow` returns 0 for an invalid window. The harness runs per-monitor-v2 DPI aware,
//!   so the coordinates it passes to `MoveWindow` are physical pixels.

use std::cell::Cell;
use std::ffi::c_void;
use std::io;
use std::sync::{Mutex, OnceLock};

/// A Win32 `HWND`. Opaque: this module never dereferences it.
pub type Handle = *mut c_void;

type Bool = i32;
type Dword = u32;
type Hresult = i32;
type Long = i32;
type Lparam = isize;
type Uint = u32;

/// `GWL_STYLE` from `winuser.h`.
pub const GWL_STYLE: i32 = -16;
/// `GWL_EXSTYLE` from `winuser.h`.
pub const GWL_EXSTYLE: i32 = -20;

/// `WS_CHILD`: the window is a child of another window.
pub const WS_CHILD: u32 = 0x4000_0000;
/// `WS_POPUP`: the window is a pop-up; mutually exclusive with `WS_CHILD` in practice.
pub const WS_POPUP: u32 = 0x8000_0000;
/// `WS_CLIPCHILDREN`: the parent leaves the area of child windows unpainted.
pub const WS_CLIPCHILDREN: u32 = 0x0200_0000;
/// `WS_CAPTION`: the window has a title bar and border.
pub const WS_CAPTION: u32 = 0x00C0_0000;
/// `WS_THICKFRAME`: the window has a sizing border.
pub const WS_THICKFRAME: u32 = 0x0004_0000;
/// `WS_SYSMENU`: the window has a system menu.
pub const WS_SYSMENU: u32 = 0x0008_0000;
/// `WS_MINIMIZEBOX`: the window has a minimize button.
pub const WS_MINIMIZEBOX: u32 = 0x0002_0000;
/// `WS_MAXIMIZEBOX`: the window has a maximize button.
pub const WS_MAXIMIZEBOX: u32 = 0x0001_0000;

/// `SWP_NOSIZE`: keep the current size.
const SWP_NOSIZE: u32 = 0x0001;
/// `SWP_NOMOVE`: keep the current position.
const SWP_NOMOVE: u32 = 0x0002;
/// `SWP_NOZORDER`: keep the current z-order.
const SWP_NOZORDER: u32 = 0x0004;
/// `SWP_NOACTIVATE`: do not activate the window.
const SWP_NOACTIVATE: u32 = 0x0010;
/// `SWP_FRAMECHANGED`: recalculate the non-client area after a style change.
const SWP_FRAMECHANGED: u32 = 0x0020;
/// `GA_PARENT`: ask `GetAncestor` for the real parent, not the owner.
const GA_PARENT: u32 = 1;
/// `GW_HWNDPREV`: previous window in the z-order (the nearest window above this one).
const GW_HWNDPREV: u32 = 3;
/// `SW_HIDE`: hide the window without destroying it.
const SW_HIDE: i32 = 0;
/// `SW_SHOW`: show the window and activate it.
const SW_SHOW: i32 = 5;
/// `SW_SHOWNOACTIVATE`: show or restore the window without changing foreground activation.
const SW_SHOWNOACTIVATE: i32 = 4;
/// `WS_OVERLAPPEDWINDOW`: caption, sizing border, system menu, minimize and maximize buttons.
const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
/// `CW_USEDEFAULT`: let Windows pick the initial position.
const CW_USEDEFAULT: i32 = i32::MIN;
/// `WM_CLOSE`: the user asked to close the window.
const WM_CLOSE: Uint = 0x0010;
/// `WM_SIZE`: the window changed size or minimized state.
const WM_SIZE: Uint = 0x0005;
/// `WM_MOUSEMOVE`: pointer moved while a button state is described by `wParam`.
const WM_MOUSEMOVE: Uint = 0x0200;
/// `WM_LBUTTONDOWN`: left mouse button pressed.
const WM_LBUTTONDOWN: Uint = 0x0201;
/// `WM_LBUTTONUP`: left mouse button released.
const WM_LBUTTONUP: Uint = 0x0202;
/// `MK_LBUTTON`: the left mouse button is held during a mouse move.
const MK_LBUTTON: usize = 0x0001;
/// Number of intermediate mouse-move messages in one unlock swipe.
const SWIPE_STEPS: i32 = 12;
/// Delay between swipe move messages so the guest sees distinct touch samples.
const SWIPE_STEP_DELAY: std::time::Duration = std::time::Duration::from_millis(20);
/// `SIZE_MINIMIZED`: `WM_SIZE` reports a minimized window.
const SIZE_MINIMIZED: usize = 0;
/// `WM_SYSCOMMAND`: a system menu or caption command was chosen.
const WM_SYSCOMMAND: Uint = 0x0112;
/// `SC_MINIMIZE`: the caption minimize command.
const SC_MINIMIZE: usize = 0xF020;
/// Low bits of `WM_SYSCOMMAND`'s `wParam` that carry the command id.
const SC_COMMAND_MASK: usize = 0xFFF0;
/// `WM_GETMINMAXINFO`: the system asks for the window's sizing constraints.
const WM_GETMINMAXINFO: Uint = 0x0024;
/// `WM_NCDESTROY`: the window has been destroyed and the guard can be removed.
const WM_NCDESTROY: Uint = 0x0082;
/// `GWLP_WNDPROC`: the window procedure slot.
const GWLP_WNDPROC: i32 = -4;
/// The system arrow cursor resource id.
const IDC_ARROW: usize = 32512;
/// `COLOR_WINDOW` background brush index.
const COLOR_WINDOW: usize = 5;
const TASK_WINDOW_CLASS_NAME: &str = "SerapisTaskWindow";
const TASK_WINDOW_MIN_WIDTH: i32 = 320;
const TASK_WINDOW_MIN_HEIGHT: i32 = 480;

/// A point in physical pixels.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

/// `ERROR_SUCCESS`: the sentinel `GetLastError` returns when nothing went wrong.
const ERROR_SUCCESS: Dword = 0;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct NativeRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct WndClassExW {
    size: Uint,
    style: Uint,
    wnd_proc: unsafe extern "system" fn(Handle, Uint, usize, isize) -> isize,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu_name: *const u16,
    class_name: *const u16,
    small_icon: Handle,
}

#[repr(C)]
struct MinMaxInfo {
    _reserved: Point,
    _max_size: Point,
    _max_position: Point,
    min_track_size: Point,
    _max_track_size: Point,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumWindows(callback: extern "system" fn(Handle, Lparam) -> Bool, lparam: Lparam) -> Bool;
    fn GetWindowThreadProcessId(window: Handle, process_id: *mut Dword) -> Dword;
    fn IsWindow(window: Handle) -> Bool;
    fn IsWindowVisible(window: Handle) -> Bool;
    fn GetWindowTextW(window: Handle, text: *mut u16, max_count: i32) -> i32;
    fn SetWindowTextW(window: Handle, text: *const u16) -> Bool;
    fn GetClassNameW(window: Handle, class_name: *mut u16, max_count: i32) -> i32;
    fn GetWindowRect(window: Handle, rect: *mut NativeRect) -> Bool;
    fn GetClientRect(window: Handle, rect: *mut NativeRect) -> Bool;
    fn GetAncestor(window: Handle, flags: Uint) -> Handle;
    fn GetDesktopWindow() -> Handle;
    fn SetParent(child: Handle, new_parent: Handle) -> Handle;
    fn MoveWindow(window: Handle, x: i32, y: i32, width: i32, height: i32, repaint: Bool) -> Bool;
    fn SetForegroundWindow(window: Handle) -> Bool;
    fn GetForegroundWindow() -> Handle;
    fn GetWindow(window: Handle, command: Uint) -> Handle;
    fn GetWindowLongW(window: Handle, index: i32) -> Long;
    fn SetWindowLongW(window: Handle, index: i32, value: Long) -> Long;
    fn GetWindowLongPtrW(window: Handle, index: i32) -> isize;
    fn SetWindowLongPtrW(window: Handle, index: i32, value: isize) -> isize;
    fn CallWindowProcW(
        previous: isize,
        window: Handle,
        message: Uint,
        wparam: usize,
        lparam: isize,
    ) -> isize;
    fn SetWindowPos(
        window: Handle,
        insert_after: Handle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: Uint,
    ) -> Bool;
    fn PostMessageW(window: Handle, message: Uint, wparam: usize, lparam: isize) -> Bool;
    fn GetDpiForWindow(window: Handle) -> Uint;
    fn ClientToScreen(window: Handle, point: *mut Point) -> Bool;
    fn AttachThreadInput(attach: Dword, attach_to: Dword, do_attach: Bool) -> Bool;
    fn SetFocus(window: Handle) -> Handle;
    fn ShowWindow(window: Handle, command: i32) -> Bool;
    fn ShowWindowAsync(window: Handle, command: i32) -> Bool;
    fn RegisterClassExW(class: *const WndClassExW) -> u16;
    fn CreateWindowExW(
        ex_style: Dword,
        class_name: *const u16,
        window_name: *const u16,
        style: Dword,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        param: *mut c_void,
    ) -> Handle;
    fn DestroyWindow(window: Handle) -> Bool;
    fn DefWindowProcW(window: Handle, message: Uint, wparam: usize, lparam: isize) -> isize;
    fn UpdateWindow(window: Handle) -> Bool;
    fn AdjustWindowRectEx(rect: *mut NativeRect, style: Dword, menu: Bool, ex_style: Dword)
    -> Bool;
    fn LoadCursorW(instance: Handle, name: *const u16) -> Handle;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLastError() -> Dword;
    fn SetLastError(error: Dword);
    fn GetCurrentThreadId() -> Dword;
    fn GetModuleHandleW(module_name: *const u16) -> Handle;
}

/// A window rectangle in physical pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    /// The width, clamping a malformed rectangle to zero instead of overflowing.
    pub fn width(self) -> i32 {
        self.right.saturating_sub(self.left).max(0)
    }

    /// The height, clamping a malformed rectangle to zero instead of overflowing.
    pub fn height(self) -> i32 {
        self.bottom.saturating_sub(self.top).max(0)
    }

    /// The area in pixels, saturating at `i64::MAX`.
    pub fn area(self) -> i64 {
        i64::from(self.width()).saturating_mul(i64::from(self.height()))
    }
}

/// One enumerated top-level window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    /// The opaque `HWND` token.
    pub handle: isize,
    pub process_id: u32,
    pub title: String,
    pub class_name: String,
    pub rect: Rect,
    /// Client-area width in physical pixels.
    pub client_width: i32,
    /// Client-area height in physical pixels.
    pub client_height: i32,
    pub dpi: u32,
    pub visible: bool,
}

impl WindowInfo {
    /// The window's size in physical pixels.
    pub fn size(&self) -> (i32, i32) {
        (self.rect.width(), self.rect.height())
    }
}

/// Reads a UTF-16 window property with a bounded buffer.
///
/// The buffer is fixed so a hostile or broken window procedure cannot make this allocate without
/// bound. The returned length is clamped to the buffer, so the slice is always in range.
fn read_wide_string(read: impl FnOnce(*mut u16, i32) -> i32) -> String {
    const CAPACITY: usize = 256;
    let mut buffer = [0u16; CAPACITY];
    let capacity = i32::try_from(CAPACITY).unwrap_or(i32::MAX);
    let written = read(buffer.as_mut_ptr(), capacity);
    let written = usize::try_from(written).unwrap_or(0).min(CAPACITY);
    match buffer.get(..written) {
        Some(text) => String::from_utf16_lossy(text),
        None => String::new(),
    }
}

/// Whether `handle` still names a window this process can query.
pub fn is_window(handle: isize) -> bool {
    // SAFETY: `handle` is an opaque token produced by `EnumWindows` or by the harness; the call
    // only tests whether the window exists and does not dereference the token in Rust.
    unsafe { IsWindow(handle as Handle) != 0 }
}

/// Rejects a handle that already names no window.
///
/// This is a best-effort pre-check, not an atomicity guarantee: the window's owner can destroy it
/// between this check and the real call, and Windows can then recycle the handle onto another
/// window. Callers treat a failure as "the window is gone", not as "the next call is safe".
fn require_window(handle: isize) -> io::Result<()> {
    if is_window(handle) {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the window is gone",
        ))
    }
}

/// Hides a live window without destroying it.
///
/// `ShowWindow` returns the previous visibility state rather than a success code, so this checks
/// the handle names a live window first and treats the visibility change itself as infallible.
pub fn hide_window(handle: isize) -> io::Result<()> {
    require_window(handle)?;
    // SAFETY: `handle` passed `IsWindow` just above, and `ShowWindow` only changes its visibility
    // state; it does not dereference or retain the Rust-side token.
    unsafe {
        ShowWindow(handle as Handle, SW_HIDE);
    }
    Ok(())
}

/// Shows a live window, restoring it if minimized, without changing foreground activation.
///
/// `ShowWindow` returns the previous visibility state rather than a success code, so this checks
/// the handle names a live window first and treats the visibility change itself as infallible.
pub fn show_window(handle: isize) -> io::Result<()> {
    require_window(handle)?;
    // SAFETY: `handle` passed `IsWindow` just above, and `ShowWindow` only changes its visibility
    // state; it does not dereference or retain the Rust-side token.
    unsafe {
        ShowWindow(handle as Handle, SW_SHOWNOACTIVATE);
    }
    Ok(())
}

/// Hides every top-level `CROSVM` window on this desktop with a non-blocking show request.
///
/// Returns the number of windows for which `ShowWindowAsync` accepted the hide request; windows
/// that vanish mid-enumeration are skipped. `EnumWindows` never enumerates child windows, so an
/// attached scanout is left alone until its host calls [`show_window`].
pub fn hide_guest_windows() -> io::Result<usize> {
    let windows = windows_with_class_prefix("CROSVM")?;
    Ok(windows
        .iter()
        .filter(|window| hide_guest_window(window.handle))
        .count())
}

fn hide_guest_window(handle: isize) -> bool {
    if !is_window(handle) {
        return false;
    }
    // SAFETY: `handle` names a live top-level window; `ShowWindowAsync` only posts a visibility
    // change to the owning thread's queue and returns zero when the window is gone or invalid.
    unsafe { ShowWindowAsync(handle as Handle, SW_HIDE) != 0 }
}

/// The current parent of `handle`, or `None` when it sits on the desktop.
///
/// `GetParent` returns the **owner** for a top-level `WS_POPUP` window, so it cannot answer this
/// question: an owned popup would look already-parented. `GetAncestor(GA_PARENT)` follows the real
/// parent link, and it reports the desktop window for a top-level window, which is mapped to `None`.
pub fn parent_of(handle: isize) -> Option<isize> {
    if !is_window(handle) {
        return None;
    }
    // SAFETY: `handle` names a live window; `GetAncestor` only walks the parent chain.
    let ancestor = unsafe { GetAncestor(handle as Handle, GA_PARENT) };
    // SAFETY: returns the desktop window handle for this thread's desktop; no state is modified.
    let desktop = unsafe { GetDesktopWindow() };
    if ancestor.is_null() || ancestor == desktop {
        None
    } else {
        Some(ancestor as isize)
    }
}

/// Enumerates the top-level windows that belong to `process_id`.
///
/// Child windows are not enumerated: after a reparent they are reachable through their parent, so
/// a caller that wants "the guest window" keeps the handle it already had.
pub fn windows_for_process(process_id: u32) -> io::Result<Vec<WindowInfo>> {
    if process_id == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "process id 0 cannot own a window",
        ));
    }

    let mut collected: Vec<WindowInfo> = Vec::new();
    let mut context = CollectionContext {
        process_id: Some(process_id),
        class_prefix: None,
        windows: &mut collected,
    };
    enumerate_windows(&mut context)?;
    Ok(collected)
}

/// Enumerates top-level windows whose class name starts with `prefix`, across processes.
pub fn windows_with_class_prefix(prefix: &str) -> io::Result<Vec<WindowInfo>> {
    if prefix.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a class prefix must not be empty",
        ));
    }
    let mut collected: Vec<WindowInfo> = Vec::new();
    let mut context = CollectionContext {
        process_id: None,
        class_prefix: Some(prefix),
        windows: &mut collected,
    };
    enumerate_windows(&mut context)?;
    Ok(collected)
}

fn enumerate_windows(context: &mut CollectionContext<'_>) -> io::Result<()> {
    let context_ptr: *mut CollectionContext<'_> = context;
    // SAFETY: the callback receives this pointer as its `lParam` and only pushes into the vector
    // for the duration of the `EnumWindows` call; the pointer outlives the call and is never
    // retained by the API.
    let enumerated = unsafe { EnumWindows(collect_window, context_ptr as Lparam) };
    if enumerated == 0 {
        let error = io::Error::last_os_error();
        // `EnumWindows` returns zero both on failure and when the callback stops early, and it does
        // not guarantee a latched error in either case. The callback only stops early on a null
        // context, which is a programming error, so a zero with no error is reported as its own
        // failure instead of "The operation completed successfully".
        if error.raw_os_error() == Some(0) {
            return Err(io::Error::other(
                "EnumWindows stopped before enumerating every window",
            ));
        }
        return Err(error);
    }
    Ok(())
}

struct CollectionContext<'a> {
    process_id: Option<u32>,
    class_prefix: Option<&'a str>,
    windows: &'a mut Vec<WindowInfo>,
}

/// The `EnumWindows` callback. A failure inside it is recorded by leaving the window out; the
/// outer call still reports a real enumeration failure.
extern "system" fn collect_window(window: Handle, lparam: Lparam) -> Bool {
    if lparam == 0 {
        // A null context can only come from a programming error; stop enumerating rather than
        // dereference it.
        return 0;
    }
    // SAFETY: `lparam` is the `&mut CollectionContext` that `windows_for_process` passed, and the
    // API guarantees the callback only runs during that call.
    let context = unsafe { &mut *(lparam as *mut CollectionContext<'_>) };

    let mut process_id: Dword = 0;
    // SAFETY: `window` is a live handle supplied by the API, and `process_id` is a valid out
    // parameter. The call does not retain either.
    unsafe { GetWindowThreadProcessId(window, &mut process_id) };
    if context
        .process_id
        .is_some_and(|expected| process_id != expected)
    {
        return 1;
    }

    // SAFETY: `window` is a live handle supplied by the API.
    let Some(info) = describe_window(window, process_id) else {
        return 1;
    };
    if context
        .class_prefix
        .is_some_and(|prefix| !info.class_name.starts_with(prefix))
    {
        return 1;
    }
    context.windows.push(info);
    1
}

/// Reads one window's properties. Returns `None` when the window disappears mid-read, which is a
/// normal race during enumeration and not an error for the caller.
fn describe_window(window: Handle, process_id: u32) -> Option<WindowInfo> {
    let title = read_wide_string(|text, capacity| {
        // SAFETY: `text` points at a `[u16; 256]` owned by `read_wide_string`; `capacity` is that
        // buffer's length, so the API cannot write past it.
        unsafe { GetWindowTextW(window, text, capacity) }
    });
    let class_name = read_wide_string(|class_name, capacity| {
        // SAFETY: as above, with the class-name buffer.
        unsafe { GetClassNameW(window, class_name, capacity) }
    });

    let mut rect = NativeRect::default();
    // SAFETY: `rect` is a live, correctly sized out parameter.
    let rect_ok = unsafe { GetWindowRect(window, &mut rect) };
    if rect_ok == 0 {
        return None;
    }

    let mut client = NativeRect::default();
    // SAFETY: `client` is a live, correctly sized out parameter.
    let client_ok = unsafe { GetClientRect(window, &mut client) };
    if client_ok == 0 {
        return None;
    }

    // SAFETY: the handle was live when `GetWindowRect` succeeded; the DPI call only reads it.
    let dpi = unsafe { GetDpiForWindow(window) };
    if dpi == 0 {
        // The window went invalid between the rectangle read and this call; skipping it is the
        // same contract `dpi_for_window` enforces instead of handing out a zero scale.
        return None;
    }
    // SAFETY: as above; the call only reads visibility.
    let visible = unsafe { IsWindowVisible(window) } != 0;

    Some(WindowInfo {
        handle: window as isize,
        process_id,
        title,
        class_name,
        rect: Rect {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        },
        client_width: client.right.saturating_sub(client.left).max(0),
        client_height: client.bottom.saturating_sub(client.top).max(0),
        dpi,
        visible,
    })
}

/// Describes one window by handle, without enumerating its process.
///
/// This is how the harness resolves a handle the caller already has, so `--handle` does not need
/// the process ids of the window's owner.
pub fn window_info(handle: isize) -> io::Result<WindowInfo> {
    require_window(handle)?;
    let mut process_id: Dword = 0;
    // SAFETY: `handle` names a live window and `process_id` is a valid out parameter.
    unsafe { GetWindowThreadProcessId(handle as Handle, &mut process_id) };
    // SAFETY: the handle was live above; the helper only reads window properties.
    describe_window(handle as Handle, process_id).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "the window disappeared while it was being read",
        )
    })
}

/// A Win32 call that failed without documenting `SetLastError`, so the raw code is only detail.
fn win32_failure(operation: &str) -> io::Error {
    io::Error::other(format!(
        "{operation} failed (last error: {})",
        io::Error::last_os_error()
    ))
}

/// Picks the window that most plausibly holds the guest surface: visible, with the largest area.
///
/// The choice is deliberately mechanical and testable. crosvm's message-only and helper windows
/// are not visible and have a zero area, so a visible window with a positive area wins.
pub fn pick_main_window(windows: &[WindowInfo]) -> Option<&WindowInfo> {
    windows
        .iter()
        .filter(|window| window.visible && window.rect.area() > 0)
        .max_by_key(|window| window.rect.area())
}

/// Orders the top-level crosvm scanout windows by distinct client area, largest first.
///
/// Hidden windows are included while they still have a client area above one pixel, because the
/// shell hides every scanout at boot and attaches them on demand. crosvm also creates hidden 1x1
/// placeholder `CROSVM_1` windows; they are ignored so they do not collide with a real scanout.
/// `EnumWindows` never reports child windows, so an attached scanout is excluded even though its
/// class still starts with `CROSVM`.
pub fn guest_windows_by_area(windows: &[WindowInfo]) -> io::Result<Vec<isize>> {
    let mut scanouts: Vec<&WindowInfo> = windows
        .iter()
        .filter(|window| {
            window.client_width > 1
                && window.client_height > 1
                && window.class_name.starts_with("CROSVM")
        })
        .collect();
    if scanouts.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no crosvm windows with a client area larger than one pixel were found",
        ));
    }
    scanouts.sort_by_key(|window| {
        std::cmp::Reverse(i64::from(window.client_width) * i64::from(window.client_height))
    });
    for pair in scanouts.windows(2) {
        let first = i64::from(pair[0].client_width) * i64::from(pair[0].client_height);
        let second = i64::from(pair[1].client_width) * i64::from(pair[1].client_height);
        if first == second {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "two crosvm windows have the same client area",
            ));
        }
    }
    Ok(scanouts.into_iter().map(|window| window.handle).collect())
}

/// Finds the one window with `title`; zero matches is `NotFound`, several is `InvalidData`.
pub fn find_unique_by_title<'a>(
    windows: &'a [WindowInfo],
    title: &str,
) -> io::Result<&'a WindowInfo> {
    let mut matches = windows.iter().filter(|window| window.title == title);
    let Some(found) = matches.next() else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no window has that title",
        ));
    };
    if matches.next().is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "more than one window has that title",
        ));
    }
    Ok(found)
}

/// Finds the one window with the exact client size; duplicates fail closed.
pub fn find_unique_by_client_size(
    windows: &[WindowInfo],
    width: i32,
    height: i32,
) -> io::Result<&WindowInfo> {
    let mut matches = windows
        .iter()
        .filter(|window| window.client_width == width && window.client_height == height);
    let Some(found) = matches.next() else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no window has that client size",
        ));
    };
    if matches.next().is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "more than one window has that client size",
        ));
    }
    Ok(found)
}

/// The style a reparented guest window keeps while hosted as a child.
pub fn child_style(style: u32) -> u32 {
    (style & !WS_POPUP) | WS_CHILD | WS_CLIPCHILDREN
}

/// A reparented guest window plus the state needed to detach it without destroying it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttachedWindow {
    child: isize,
    original_parent: Option<isize>,
    original_style: u32,
    original_ex_style: u32,
    original_rect: Rect,
}

impl AttachedWindow {
    /// Restores the crosvm-owned window to its original top-level parent, style and geometry.
    pub fn detach(self) -> io::Result<()> {
        if !is_window(self.child) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the attached child is gone",
            ));
        }
        let mut failures = Vec::new();
        if let Err(error) = reparent(self.child, self.original_parent) {
            failures.push(format!("reparent: {error}"));
        }
        if let Err(error) = set_style_bits(self.child, self.original_style, self.original_ex_style)
        {
            failures.push(format!("style: {error}"));
        }
        if let Err(error) = refresh_frame(self.child) {
            failures.push(format!("frame refresh: {error}"));
        }
        let width = self.original_rect.width();
        let height = self.original_rect.height();
        if width > 0
            && height > 0
            && let Err(error) = move_window(
                self.child,
                self.original_rect.left,
                self.original_rect.top,
                width,
                height,
            )
        {
            failures.push(format!("geometry: {error}"));
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "detaching the guest window failed: {}",
                failures.join("; ")
            )))
        }
    }
}

/// Reparents a crosvm window into a shell host window and fits it to `bounds`.
///
/// The caller keeps ownership of the crosvm window; [`AttachedWindow::detach`] restores it before
/// the host window is destroyed. Any failed step rolls the earlier steps back and reports the
/// original error plus any rollback failure.
pub fn attach_window(child: isize, parent: isize, bounds: Rect) -> io::Result<AttachedWindow> {
    if !is_window(child) {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the guest window is gone",
        ));
    }
    if !is_window(parent) {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the host window is gone",
        ));
    }
    if bounds.width() <= 0 || bounds.height() <= 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the host bounds must have a positive size",
        ));
    }
    let original_parent = parent_of(child);
    let original_rect = window_rect(child)?;
    let (original_style, original_ex_style) = style_bits(child)?;
    let new_style = child_style(original_style);

    reparent(child, Some(parent))?;
    if let Err(error) = set_style_bits(child, new_style, original_ex_style) {
        let rollback = reparent(child, original_parent).map(|_| ());
        return Err(with_rollback(error, "reparent rollback", rollback));
    }
    if let Err(error) = refresh_frame(child) {
        let rollback = restore_window(
            child,
            original_parent,
            original_style,
            original_ex_style,
            original_rect,
        );
        return Err(with_rollback(error, "frame rollback", rollback));
    }
    if let Err(error) = move_window(
        child,
        bounds.left,
        bounds.top,
        bounds.width(),
        bounds.height(),
    ) {
        let rollback = restore_window(
            child,
            original_parent,
            original_style,
            original_ex_style,
            original_rect,
        );
        return Err(with_rollback(error, "geometry rollback", rollback));
    }
    if let Err(error) = show_window(child) {
        let rollback = restore_window(
            child,
            original_parent,
            original_style,
            original_ex_style,
            original_rect,
        );
        return Err(with_rollback(error, "visibility rollback", rollback));
    }
    Ok(AttachedWindow {
        child,
        original_parent,
        original_style,
        original_ex_style,
        original_rect,
    })
}

fn restore_window(
    child: isize,
    parent: Option<isize>,
    style: u32,
    ex_style: u32,
    rect: Rect,
) -> io::Result<()> {
    let mut failures = Vec::new();
    if let Err(error) = reparent(child, parent) {
        failures.push(format!("reparent: {error}"));
    }
    if let Err(error) = set_style_bits(child, style, ex_style) {
        failures.push(format!("style: {error}"));
    }
    if let Err(error) = refresh_frame(child) {
        failures.push(format!("frame refresh: {error}"));
    }
    if rect.width() > 0
        && rect.height() > 0
        && let Err(error) = move_window(child, rect.left, rect.top, rect.width(), rect.height())
    {
        failures.push(format!("geometry: {error}"));
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(io::Error::other(failures.join("; ")))
    }
}

fn with_rollback(error: io::Error, what: &str, rollback: io::Result<()>) -> io::Error {
    match rollback {
        Ok(()) => error,
        Err(rollback_error) => io::Error::new(
            error.kind(),
            format!("{error}; {what} failed: {rollback_error}"),
        ),
    }
}

/// The window's style and extended style bits.
pub fn style_bits(handle: isize) -> io::Result<(u32, u32)> {
    require_window(handle)?;
    // `GetWindowLongW` returns zero both for a legitimate zero value and for a failure, so the
    // error is cleared first and read back to tell the two apart. A failure must not be reported
    // as a zero style: the harness derives its embedded style from this value and would then
    // "restore" the wrong bits.
    // SAFETY: `handle` names a live window; the call only reads a style word. Resetting the last
    // error first is the documented way to distinguish failure from a zero value.
    let style = unsafe {
        SetLastError(ERROR_SUCCESS);
        GetWindowLongW(handle as Handle, GWL_STYLE)
    };
    // SAFETY: reads the thread-local error set by the call above.
    if style == 0 && unsafe { GetLastError() } != ERROR_SUCCESS {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: as above, for the extended style word.
    let ex_style = unsafe {
        SetLastError(ERROR_SUCCESS);
        GetWindowLongW(handle as Handle, GWL_EXSTYLE)
    };
    // SAFETY: reads the thread-local error set by the call above.
    if ex_style == 0 && unsafe { GetLastError() } != ERROR_SUCCESS {
        return Err(io::Error::last_os_error());
    }
    Ok((style as u32, ex_style as u32))
}

/// Replaces the style and extended style bits of a live window.
///
/// The two writes are not atomic. If the extended-style write fails, the base style that was just
/// replaced is put back before the error is returned, so a failure cannot leave a half-styled
/// window behind. This does not refresh the non-client frame cache; callers changing frame styles
/// must call [`refresh_frame`] after the parent/child relationship is in its final state.
pub fn set_style_bits(handle: isize, style: u32, ex_style: u32) -> io::Result<()> {
    require_window(handle)?;
    // `SetWindowLongW` returns the previous value, which can legitimately be zero, so success is
    // decided through `SetLastError(0)` plus `GetLastError` as the documentation requires.
    // SAFETY: `handle` names a live window; the call only writes style words. Setting the last
    // error first is the documented way to tell a real failure from a zero previous value.
    let previous_style = unsafe {
        SetLastError(ERROR_SUCCESS);
        SetWindowLongW(handle as Handle, GWL_STYLE, style as Long)
    };
    // SAFETY: reads the thread-local error set by the call above.
    if previous_style == 0 && unsafe { GetLastError() } != ERROR_SUCCESS {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: as above, for the extended style word.
    let previous_ex_style = unsafe {
        SetLastError(ERROR_SUCCESS);
        SetWindowLongW(handle as Handle, GWL_EXSTYLE, ex_style as Long)
    };
    // SAFETY: reads the thread-local error set by the call above.
    if previous_ex_style == 0 && unsafe { GetLastError() } != ERROR_SUCCESS {
        let error = io::Error::last_os_error();
        // SAFETY: `handle` may still be a live window; writing back the value just read is the
        // documented rollback for the base style. The result is checked, because a failed rollback
        // must not be reported as a clean failure.
        let rolled_back = unsafe {
            SetLastError(ERROR_SUCCESS);
            SetWindowLongW(handle as Handle, GWL_STYLE, previous_style);
            GetLastError() == ERROR_SUCCESS
        };
        if rolled_back {
            return Err(error);
        }
        return Err(io::Error::new(
            error.kind(),
            format!(
                "the extended-style write failed ({error}) and the base-style rollback failed; the \
                 window may still carry the new style"
            ),
        ));
    }
    Ok(())
}

struct CloseGuard {
    window: isize,
    previous: isize,
    allow: bool,
}

static CLOSE_GUARDS: OnceLock<Mutex<Vec<CloseGuard>>> = OnceLock::new();
static GUARDED_CLOSE_REQUESTS: OnceLock<Mutex<Vec<isize>>> = OnceLock::new();

fn guarded_close_requests() -> &'static Mutex<Vec<isize>> {
    GUARDED_CLOSE_REQUESTS.get_or_init(|| Mutex::new(Vec::new()))
}

fn close_guards() -> &'static Mutex<Vec<CloseGuard>> {
    CLOSE_GUARDS.get_or_init(|| Mutex::new(Vec::new()))
}

fn close_guard_for(handle: isize) -> Option<(isize, bool)> {
    let guards = match close_guards().lock() {
        Ok(guards) => guards,
        Err(poisoned) => poisoned.into_inner(),
    };
    guards
        .iter()
        .find(|guard| guard.window == handle)
        .map(|guard| (guard.previous, guard.allow))
}

fn remove_close_guard(handle: isize) {
    let mut guards = match close_guards().lock() {
        Ok(guards) => guards,
        Err(poisoned) => poisoned.into_inner(),
    };
    guards.retain(|guard| guard.window != handle);
}

/// Ignores `WM_CLOSE` for `handle` until [`allow_window_close`] is called, and turns native
/// minimize commands into a hide-to-tray request.
///
/// This prevents Alt+F4 and taskbar close requests from destroying a window whose component drives
/// a tray-resident pump; the shell still closes it cleanly through the application exit path.
/// Each swallowed close request is queued for [`take_window_close_requests`] so the UI can run its
/// shutdown path before allowing the close.
/// The caption minimize command and a minimized `WM_SIZE` hide the window instead of minimizing
/// it, so the launcher stays tray-resident until restored with [`show_window`].
pub fn prevent_window_close(handle: isize) -> io::Result<()> {
    require_window(handle)?;
    {
        let guards = match close_guards().lock() {
            Ok(guards) => guards,
            Err(poisoned) => poisoned.into_inner(),
        };
        if guards.iter().any(|guard| guard.window == handle) {
            return Ok(());
        }
    }
    // SAFETY: `handle` names a live window; the call only reads its procedure pointer.
    let previous = unsafe { GetWindowLongPtrW(handle as Handle, GWLP_WNDPROC) };
    if previous == 0 {
        return Err(win32_failure("GetWindowLongPtrW"));
    }
    // SAFETY: `handle` names a live window and `window_guard_proc` is a valid WNDPROC that forwards
    // every message except a disallowed `WM_CLOSE` to the previous procedure and hides on
    // minimize commands.
    let replaced = unsafe {
        SetWindowLongPtrW(
            handle as Handle,
            GWLP_WNDPROC,
            window_guard_proc as *const () as usize as isize,
        )
    };
    if replaced == 0 {
        return Err(win32_failure("SetWindowLongPtrW"));
    }
    let mut guards = match close_guards().lock() {
        Ok(guards) => guards,
        Err(poisoned) => poisoned.into_inner(),
    };
    guards.push(CloseGuard {
        window: handle,
        previous,
        allow: false,
    });
    Ok(())
}

/// Lets a window guarded by [`prevent_window_close`] process `WM_CLOSE` again.
pub fn allow_window_close(handle: isize) -> io::Result<()> {
    let mut guards = match close_guards().lock() {
        Ok(guards) => guards,
        Err(poisoned) => poisoned.into_inner(),
    };
    match guards.iter_mut().find(|guard| guard.window == handle) {
        Some(guard) => {
            guard.allow = true;
            Ok(())
        }
        None => Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the window has no close guard",
        )),
    }
}

/// Drains `WM_CLOSE` requests swallowed by windows guarded with [`prevent_window_close`].
pub fn take_window_close_requests() -> Vec<isize> {
    match guarded_close_requests().lock() {
        Ok(mut queue) => std::mem::take(&mut *queue),
        Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
    }
}

unsafe extern "system" fn window_guard_proc(
    window: Handle,
    message: Uint,
    wparam: usize,
    lparam: isize,
) -> isize {
    let handle = window as isize;
    let guard = close_guard_for(handle);
    if message == WM_NCDESTROY {
        remove_close_guard(handle);
        let mut queue = match guarded_close_requests().lock() {
            Ok(queue) => queue,
            Err(poisoned) => poisoned.into_inner(),
        };
        queue.retain(|queued| *queued != handle);
    }
    if message == WM_CLOSE && !guard.is_some_and(|(_, allow)| allow) {
        match guarded_close_requests().lock() {
            Ok(mut queue) => queue.push(handle),
            Err(poisoned) => poisoned.into_inner().push(handle),
        }
        return 0;
    }
    match guard {
        Some((previous, _)) => {
            let minimize_command =
                message == WM_SYSCOMMAND && (wparam & SC_COMMAND_MASK) == SC_MINIMIZE;
            let minimized = message == WM_SIZE && wparam == SIZE_MINIMIZED;
            if minimize_command || minimized {
                // SAFETY: `window` is the live window currently dispatching this message; hiding it
                // only changes visibility and keeps the window alive for tray restore.
                unsafe {
                    ShowWindow(window, SW_HIDE);
                }
                return 0;
            }
            // SAFETY: `previous` was the window procedure replaced by `prevent_window_close`, and
            // all arguments are the system-supplied values forwarded unchanged.
            unsafe { CallWindowProcW(previous, window, message, wparam, lparam) }
        }
        None => {
            // SAFETY: `DefWindowProcW` is the default handler and all arguments come from the
            // system unchanged.
            unsafe { DefWindowProcW(window, message, wparam, lparam) }
        }
    }
}

/// Clears `WS_SYSMENU` so the window has no system menu or close button.
///
/// The window keeps its caption, sizing bits and frame style; the non-client frame is refreshed so
/// the removed close button disappears immediately. If the refresh fails, the previous style is
/// restored before the error is returned.
pub fn disable_close_button(handle: isize) -> io::Result<()> {
    let (style, ex_style) = style_bits(handle)?;
    if style & WS_SYSMENU == 0 {
        return Ok(());
    }
    set_style_bits(handle, style & !WS_SYSMENU, ex_style)?;
    if let Err(error) = refresh_frame(handle) {
        let rollback = set_style_bits(handle, style, ex_style);
        return Err(with_rollback(error, "style rollback", rollback));
    }
    Ok(())
}

/// Asks Windows to recalculate the frame after a style change.
///
/// `SetWindowLongW` only writes the cached window data; the Microsoft documentation states that a
/// `WS_CHILD`/`WS_POPUP` change does not take effect until `SetWindowPos` is called with
/// `SWP_FRAMECHANGED`. Without this, a spike could attribute "not composed into the parent" to
/// `SetParent` when the style never took effect.
///
/// Like [`move_window`], this is synchronous across processes: if the owning thread stops pumping
/// messages, the call waits for it instead of returning a timeout.
pub fn refresh_frame(handle: isize) -> io::Result<()> {
    require_window(handle)?;
    let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    // SAFETY: `handle` names a live window; a null `insert_after` with `SWP_NOZORDER` is the
    // documented form for "do not change z-order", and the size/position are ignored.
    let refreshed =
        unsafe { SetWindowPos(handle as Handle, std::ptr::null_mut(), 0, 0, 0, 0, flags) };
    if refreshed == 0 {
        return Err(win32_failure("SetWindowPos(SWP_FRAMECHANGED)"));
    }
    Ok(())
}

/// Reparents `child` into `parent`, or back to the desktop when `parent` is `None`.
///
/// `SetParent` returns the previous parent, which is `NULL` both when there was none and when the
/// call failed. `SetLastError(0)` before the call tells the two apart.
pub fn reparent(child: isize, parent: Option<isize>) -> io::Result<Option<isize>> {
    if !is_window(child) {
        return Err(io::Error::new(io::ErrorKind::NotFound, "the child is gone"));
    }
    if let Some(parent) = parent
        && !is_window(parent)
    {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the parent is gone",
        ));
    }
    let parent_handle = parent.map_or(std::ptr::null_mut(), |handle| handle as Handle);
    // SAFETY: both handles name live windows (checked above); the call only changes the parent
    // link. The last-error reset is the documented way to distinguish "no previous parent" from
    // "the call failed".
    let previous = unsafe {
        SetLastError(ERROR_SUCCESS);
        SetParent(child as Handle, parent_handle)
    };
    // SAFETY: reads the thread-local error set by the call above.
    if previous.is_null() && unsafe { GetLastError() } != ERROR_SUCCESS {
        return Err(io::Error::last_os_error());
    }
    if previous.is_null() {
        Ok(None)
    } else {
        Ok(Some(previous as isize))
    }
}

/// Moves and resizes a window, in physical pixels, without waiting for the window to react.
///
/// This is synchronous for a window owned by another thread: `MoveWindow` sends
/// `WM_WINDOWPOSCHANGING`/`WM_WINDOWPOSCHANGED`, so a target whose thread has stopped pumping
/// messages blocks the call until it returns. The harness's `wait_until` deadlines start after the
/// call, not before it, so a hung guest UI can stall a measurement rather than time it out.
pub fn move_window(handle: isize, x: i32, y: i32, width: i32, height: i32) -> io::Result<()> {
    require_window(handle)?;
    if width <= 0 || height <= 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the requested size must be positive",
        ));
    }
    // SAFETY: `handle` names a live window, the size is validated, and `repaint = 1` asks the
    // window to redraw itself.
    let moved = unsafe { MoveWindow(handle as Handle, x, y, width, height, 1) };
    if moved == 0 {
        return Err(win32_failure("MoveWindow"));
    }
    Ok(())
}

/// The window's screen rectangle (the frame, including any non-client area).
pub fn window_rect(handle: isize) -> io::Result<Rect> {
    require_window(handle)?;
    let mut rect = NativeRect::default();
    // SAFETY: `handle` names a live window and `rect` is a valid out parameter.
    let ok = unsafe { GetWindowRect(handle as Handle, &mut rect) };
    if ok == 0 {
        return Err(win32_failure("GetWindowRect"));
    }
    Ok(Rect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    })
}

/// The window's client rectangle, in client coordinates.
pub fn client_rect(handle: isize) -> io::Result<Rect> {
    require_window(handle)?;
    let mut rect = NativeRect::default();
    // SAFETY: `handle` names a live window and `rect` is a valid out parameter.
    let ok = unsafe { GetClientRect(handle as Handle, &mut rect) };
    if ok == 0 {
        return Err(win32_failure("GetClientRect"));
    }
    Ok(Rect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    })
}

/// The effective DPI of a window. `96` is 100% scaling.
pub fn dpi_for_window(handle: isize) -> io::Result<u32> {
    require_window(handle)?;
    // SAFETY: `handle` names a live window; the call only reads its DPI.
    let dpi = unsafe { GetDpiForWindow(handle as Handle) };
    if dpi == 0 {
        return Err(io::Error::other(
            "GetDpiForWindow returned 0 for a live window",
        ));
    }
    Ok(dpi)
}

/// Converts a client-area point of `handle` into screen pixels.
pub fn client_to_screen(handle: isize, x: i32, y: i32) -> io::Result<Point> {
    require_window(handle)?;
    let mut point = Point { x, y };
    // SAFETY: `handle` names a live window and `point` is a valid in/out parameter.
    let ok = unsafe { ClientToScreen(handle as Handle, &mut point) };
    if ok == 0 {
        return Err(win32_failure("ClientToScreen"));
    }
    Ok(point)
}

/// Makes `handle` the foreground window.
///
/// Windows may refuse the request when the calling process does not own the foreground window;
/// the boolean is the API's answer, not a promise, so the harness also compares
/// [`foreground_window`] afterwards.
pub fn set_foreground(handle: isize) -> io::Result<bool> {
    require_window(handle)?;
    // SAFETY: `handle` names a live window; the call only requests a foreground change.
    let raised = unsafe { SetForegroundWindow(handle as Handle) };
    Ok(raised != 0)
}

/// Gives keyboard focus to `child`, attaching this thread to the child's input queue.
///
/// `SetFocus` only changes focus for windows in the calling thread's input queue. The crosvm
/// child window is owned by another process, so the shell thread attaches, sets focus, and
/// detaches again. A failed detach is reported because leaving the queues attached would leak
/// input state into unrelated windows.
pub fn focus_child(child: isize) -> io::Result<()> {
    require_window(child)?;
    let mut owner: Dword = 0;
    // SAFETY: `child` names a live window and `owner` is a valid out parameter.
    let target_thread = unsafe { GetWindowThreadProcessId(child as Handle, &mut owner) };
    if target_thread == 0 {
        return Err(win32_failure("GetWindowThreadProcessId"));
    }
    // SAFETY: reads the current thread's identifier.
    let current_thread = unsafe { GetCurrentThreadId() };
    let attached = if target_thread != current_thread {
        // SAFETY: both ids are live thread ids and the call only changes this thread's queue.
        if unsafe { AttachThreadInput(current_thread, target_thread, 1) } == 0 {
            return Err(win32_failure("AttachThreadInput(attach)"));
        }
        true
    } else {
        false
    };
    // SAFETY: `child` is live; resetting last error distinguishes a null previous focus from a
    // failed call as documented for SetFocus.
    let previous = unsafe {
        SetLastError(ERROR_SUCCESS);
        SetFocus(child as Handle)
    };
    // SAFETY: reads the thread-local error set by SetFocus.
    let focus_error = if previous.is_null() {
        let error = io::Error::last_os_error();
        Some(if error.raw_os_error() == Some(0) {
            io::Error::other("SetFocus returned no window and reported no error")
        } else {
            error
        })
    } else {
        None
    };
    let detach_error = if attached {
        // SAFETY: reverses the successful attach above.
        if unsafe { AttachThreadInput(current_thread, target_thread, 0) } == 0 {
            Some(win32_failure("AttachThreadInput(detach)"))
        } else {
            None
        }
    } else {
        None
    };
    match (focus_error, detach_error) {
        (None, None) => Ok(()),
        (Some(error), None) => Err(error),
        (None, Some(error)) => Err(error),
        (Some(focus), Some(detach)) => Err(io::Error::new(
            focus.kind(),
            format!("focus failed ({focus}) and input-queue detach failed ({detach})"),
        )),
    }
}

/// Brings `host` to the foreground and gives its crosvm `child` keyboard focus.
///
/// On failure after changing the foreground window, the previous foreground window is restored;
/// a failed restoration is included in the returned error instead of being swallowed.
pub fn activate_window(host: isize, child: isize) -> io::Result<()> {
    require_window(host)?;
    require_window(child)?;
    let previous = foreground_window();
    // SAFETY: `host` is live and the call only requests a foreground change.
    let raised = unsafe { SetForegroundWindow(host as Handle) };
    if raised == 0 {
        return Err(win32_failure("SetForegroundWindow"));
    }
    if let Err(error) = focus_child(child) {
        if let Some(previous) = previous
            && previous != host
        {
            // SAFETY: the previous foreground window may have disappeared; failure is only
            // used as restore detail.
            let restored = unsafe { SetForegroundWindow(previous as Handle) } != 0;
            if !restored {
                return Err(io::Error::new(
                    error.kind(),
                    format!("{error}; restoring the previous focus window failed"),
                ));
            }
        }
        return Err(error);
    }
    Ok(())
}

/// The current foreground window, if any.
pub fn foreground_window() -> Option<isize> {
    // SAFETY: the call only reads the thread's foreground window.
    let window = unsafe { GetForegroundWindow() };
    if window.is_null() {
        None
    } else {
        Some(window as isize)
    }
}

/// The nearest window above `handle` in z-order. For a top-level window this is another
/// top-level window; for a child window this is the previous sibling in its parent.
pub fn previous_z_order_window(handle: isize) -> io::Result<Option<isize>> {
    require_window(handle)?;
    // SAFETY: `handle` names a live window; `GW_HWNDPREV` only queries its z-order neighbor.
    let previous = unsafe { GetWindow(handle as Handle, GW_HWNDPREV) };
    if previous.is_null() {
        Ok(None)
    } else {
        Ok(Some(previous as isize))
    }
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SendMessageW(window: Handle, message: Uint, wparam: usize, lparam: isize) -> isize;
    fn GetDC(window: Handle) -> Handle;
    fn ReleaseDC(window: Handle, dc: Handle) -> i32;
}

static TASK_WINDOW_CLASS: OnceLock<Result<u16, String>> = OnceLock::new();
static CLOSE_REQUESTS: OnceLock<Mutex<Vec<isize>>> = OnceLock::new();

fn wide_string(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn module_handle() -> io::Result<Handle> {
    // SAFETY: a null module name asks for this process's executable module and the call takes no
    // other pointers.
    let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
    if instance.is_null() {
        Err(win32_failure("GetModuleHandleW"))
    } else {
        Ok(instance)
    }
}

fn push_close_request(handle: isize) {
    let queue = CLOSE_REQUESTS.get_or_init(|| Mutex::new(Vec::new()));
    match queue.lock() {
        Ok(mut queue) => queue.push(handle),
        Err(poisoned) => poisoned.into_inner().push(handle),
    }
}

/// Keeps the host window alive until the user closes it through the shell controller.
///
/// `WM_CLOSE` is intercepted and queued instead of letting `DefWindowProcW` destroy the window:
/// the controller owns the close handshake with the guest task and destroys the window itself.
unsafe extern "system" fn task_window_proc(
    window: Handle,
    message: Uint,
    wparam: usize,
    lparam: isize,
) -> isize {
    if message == WM_CLOSE {
        push_close_request(window as isize);
        return 0;
    }
    if message == WM_GETMINMAXINFO && lparam != 0 {
        // SAFETY: for `WM_GETMINMAXINFO` the system passes a writable `MINMAXINFO` in `lparam`
        // for the duration of this call.
        let info = unsafe { &mut *(lparam as *mut MinMaxInfo) };
        // SAFETY: `window` is the window this message is for; the call only reads its DPI and
        // reports 0 when the window is no longer valid.
        let dpi = unsafe { GetDpiForWindow(window) };
        let dpi = i64::from(dpi.max(96));
        let min_width = i64::from(TASK_WINDOW_MIN_WIDTH) * dpi / 96;
        let min_height = i64::from(TASK_WINDOW_MIN_HEIGHT) * dpi / 96;
        info.min_track_size = Point {
            x: i32::try_from(min_width).unwrap_or(i32::MAX),
            y: i32::try_from(min_height).unwrap_or(i32::MAX),
        };
        return 0;
    }
    // SAFETY: `DefWindowProcW` is the default handler for messages this procedure does not
    // handle; all arguments come from the system unchanged.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

fn register_task_window_class() -> Result<u16, String> {
    let instance = module_handle().map_err(|error| error.to_string())?;
    let class_name = wide_string(TASK_WINDOW_CLASS_NAME);
    // SAFETY: a null instance with an integer resource id names a system cursor; the call does
    // not retain the pointer.
    let cursor = unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW as *const u16) };
    let size = u32::try_from(std::mem::size_of::<WndClassExW>())
        .map_err(|_| "WNDCLASSEXW is too large".to_owned())?;
    let class = WndClassExW {
        size,
        style: 0,
        wnd_proc: task_window_proc,
        class_extra: 0,
        window_extra: 0,
        instance,
        icon: std::ptr::null_mut(),
        cursor,
        background: (COLOR_WINDOW + 1) as Handle,
        menu_name: std::ptr::null(),
        class_name: class_name.as_ptr(),
        small_icon: std::ptr::null_mut(),
    };
    // SAFETY: `class` is a fully initialized `WNDCLASSEXW` whose size matches its layout, and
    // `RegisterClassExW` copies the class name rather than retaining the pointer.
    let atom = unsafe { RegisterClassExW(&class) };
    if atom == 0 {
        return Err(win32_failure("RegisterClassExW").to_string());
    }
    Ok(atom)
}

fn task_window_class_atom() -> io::Result<u16> {
    match TASK_WINDOW_CLASS.get_or_init(register_task_window_class) {
        Ok(atom) => Ok(*atom),
        Err(message) => Err(io::Error::other(message.clone())),
    }
}

/// Creates a visible top-level host window for one guest task.
///
/// The window uses the once-registered `SerapisTaskWindow` class and an overlapped frame; `width`
/// and `height` are the requested client size and the outer size is grown by
/// `AdjustWindowRectEx`. `WM_CLOSE` is queued for [`take_task_window_close_requests`] instead of
/// destroying the window, so the shell controller decides when it is torn down.
pub fn create_task_window(title: &str, width: i32, height: i32) -> io::Result<isize> {
    if width <= 0 || height <= 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the task window size must be positive",
        ));
    }
    let class_atom = task_window_class_atom()?;
    let instance = module_handle()?;
    let title = wide_string(title);
    let mut rect = NativeRect {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    // SAFETY: `rect` is a valid in/out rectangle and the style arguments are plain constants.
    if unsafe { AdjustWindowRectEx(&mut rect, WS_OVERLAPPEDWINDOW, 0, 0) } == 0 {
        return Err(win32_failure("AdjustWindowRectEx"));
    }
    let outer_width = rect.right.saturating_sub(rect.left).max(width);
    let outer_height = rect.bottom.saturating_sub(rect.top).max(height);
    // SAFETY: `class_atom` is a class registered by this module, `title` is a null-terminated
    // wide string that outlives the call, `instance` is this process's module handle, and the
    // remaining handles are intentionally null.
    let window = unsafe {
        CreateWindowExW(
            0,
            class_atom as usize as *const u16,
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            outer_width,
            outer_height,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null_mut(),
        )
    };
    if window.is_null() {
        return Err(win32_failure("CreateWindowExW"));
    }
    // SAFETY: `window` is a live window just created by this thread; `ShowWindow` only changes
    // visibility and `UpdateWindow` only repaints its client area.
    unsafe {
        ShowWindow(window, SW_SHOW);
        if UpdateWindow(window) == 0 {
            let error = win32_failure("UpdateWindow");
            let _ = DestroyWindow(window);
            return Err(error);
        }
    }
    Ok(window as isize)
}

/// Replaces a live task window's title, for example when the real app label arrives late.
pub fn set_window_title(handle: isize, title: &str) -> io::Result<()> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the task window title must not be empty",
        ));
    }
    require_window(handle)?;
    let title = wide_string(trimmed);
    // SAFETY: `handle` passed `IsWindow`, and `title` is a null-terminated wide string that
    // outlives the call; `SetWindowTextW` only reads it during the call.
    if unsafe { SetWindowTextW(handle as Handle, title.as_ptr()) } == 0 {
        return Err(win32_failure("SetWindowTextW"));
    }
    Ok(())
}

fn mouse_lparam(x: i32, y: i32) -> isize {
    let packed_x = (x as isize) & 0xFFFF;
    let packed_y = (y as isize) & 0xFFFF;
    (packed_y << 16) | packed_x
}

/// Posts an upward left-button drag to a crosvm display window, which crosvm forwards as touch.
///
/// The guest uses an insecure swipe keyguard in this image, so a 90% to 15% drag on display 0
/// dismisses it without a guest-agent change. The move steps are spaced so the guest receives
/// distinct touch samples instead of one coalesced jump.
pub fn post_swipe_up(handle: isize) -> io::Result<()> {
    require_window(handle)?;
    let rect = client_rect(handle)?;
    let width = rect.width();
    let height = rect.height();
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "the display window client area is too small for a swipe",
        )
    };
    if width <= 1 || height <= 1 {
        return Err(invalid());
    }
    let x = width.checked_div(2).ok_or_else(invalid)?;
    let from_y = height
        .checked_mul(9)
        .and_then(|value| value.checked_div(10))
        .ok_or_else(invalid)?;
    let to_y = height
        .checked_mul(15)
        .and_then(|value| value.checked_div(100))
        .ok_or_else(invalid)?;
    if from_y <= to_y {
        return Err(invalid());
    }
    let post = |message: Uint, wparam: usize, lparam: isize| -> io::Result<()> {
        // SAFETY: `handle` passed `IsWindow`, and the message carries only plain integers; the call
        // posts to the target window's queue and does not retain any Rust-side pointer.
        if unsafe { PostMessageW(handle as Handle, message, wparam, lparam) } == 0 {
            Err(win32_failure("PostMessageW"))
        } else {
            Ok(())
        }
    };
    post(WM_LBUTTONDOWN, MK_LBUTTON, mouse_lparam(x, from_y))?;
    for step in 1..=SWIPE_STEPS {
        let offset = to_y
            .checked_sub(from_y)
            .and_then(|span| span.checked_mul(step))
            .and_then(|value| value.checked_div(SWIPE_STEPS))
            .ok_or_else(invalid)?;
        let y = from_y.checked_add(offset).ok_or_else(invalid)?;
        std::thread::sleep(SWIPE_STEP_DELAY);
        post(WM_MOUSEMOVE, MK_LBUTTON, mouse_lparam(x, y))?;
    }
    post(WM_LBUTTONUP, 0, mouse_lparam(x, to_y))
}

/// Destroys a live task host window.
///
/// Fails closed on a stale or invalid handle (`NotFound` from the pre-check) and removes any
/// queued close request for the destroyed handle.
pub fn destroy_task_window(handle: isize) -> io::Result<()> {
    require_window(handle)?;
    // SAFETY: `handle` passed `IsWindow` just above; `DestroyWindow` only acts on this process's
    // window and does not retain the Rust-side token.
    if unsafe { DestroyWindow(handle as Handle) } == 0 {
        return Err(win32_failure("DestroyWindow"));
    }
    if let Some(queue) = CLOSE_REQUESTS.get() {
        match queue.lock() {
            Ok(mut queue) => queue.retain(|queued| *queued != handle),
            Err(poisoned) => poisoned.into_inner().retain(|queued| *queued != handle),
        }
    }
    Ok(())
}

/// Drains the task host window close requests queued by `WM_CLOSE`.
pub fn take_task_window_close_requests() -> Vec<isize> {
    let queue = CLOSE_REQUESTS.get_or_init(|| Mutex::new(Vec::new()));
    match queue.lock() {
        Ok(mut queue) => std::mem::take(&mut *queue),
        Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
    }
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateDIBSection(
        dc: Handle,
        header: *const c_void,
        usage: Uint,
        bits: *mut *mut c_void,
        section: Handle,
        offset: Dword,
    ) -> Handle;
    fn CreateBitmap(
        width: i32,
        height: i32,
        planes: Uint,
        bit_count: Uint,
        bits: *const c_void,
    ) -> Handle;
    fn CreateIconIndirect(info: *const IconInfo) -> Handle;
    fn DestroyIcon(icon: Handle) -> Bool;
    fn DeleteObject(object: Handle) -> Bool;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetPropertyStoreForWindow(
        window: Handle,
        interface: *const Guid,
        store: *mut *mut c_void,
    ) -> Hresult;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, mode: Dword) -> Hresult;
    fn CoTaskMemAlloc(size: usize) -> *mut c_void;
    fn PropVariantClear(value: *mut PropVariant) -> Hresult;
}

/// Longest AppUserModelID Windows accepts for a window, in characters.
pub const MAX_APP_USER_MODEL_ID: usize = 128;
/// Smallest icon edge [`set_window_icon`] accepts, in pixels.
pub const MIN_ICON_EDGE: u32 = 32;
/// Largest icon edge [`set_window_icon`] accepts, in pixels.
pub const MAX_ICON_EDGE: u32 = 256;

const APP_USER_MODEL_PREFIX: &str = "Serapis.";
const TASK_APP_USER_MODEL_PREFIX: &str = "Serapis.App.";
const WM_SETICON: Uint = 0x0080;
const WM_GETICON: Uint = 0x007F;
const ICON_SMALL: usize = 0;
const ICON_BIG: usize = 1;
const S_OK: Hresult = 0;
const S_FALSE: Hresult = 1;
const RPC_E_CHANGED_MODE: Hresult = 0x8001_0106u32 as Hresult;
const COINIT_APARTMENTTHREADED: Dword = 0x2;
const VT_BOOL: u16 = 11;
const VT_LPWSTR: u16 = 31;
const VARIANT_TRUE: i16 = -1;
const DIB_RGB_COLORS: Uint = 0;
const BI_BITFIELDS: Dword = 3;
const LCS_SRGB: Dword = 0x7352_4742;

/// A Win32 `GUID`.
#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

/// A Win32 `PROPERTYKEY`.
#[repr(C)]
struct PropertyKey {
    format_id: Guid,
    property_id: u32,
}

/// The union members of `PROPVARIANT` this module writes.
#[repr(C)]
union PropVariantValue {
    bool_val: i16,
    string: *mut u16,
    /// `DECIMAL` in `propidlbase.h` is 16 bytes and sets the union's x64 size; never read here.
    _decimal: [u64; 2],
}

/// A Win32 `PROPVARIANT`: the four-word header and the 16-byte union on x64.
#[repr(C)]
struct PropVariant {
    value_type: u16,
    reserved1: u16,
    reserved2: u16,
    reserved3: u16,
    value: PropVariantValue,
}

/// A `BITMAPV5HEADER` for a 32-bit top-down DIB section with a valid alpha channel.
#[repr(C)]
struct BitmapV5Header {
    size: Dword,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: Dword,
    size_image: Dword,
    x_pels_per_meter: i32,
    y_pels_per_meter: i32,
    clr_used: Dword,
    clr_important: Dword,
    red_mask: Dword,
    green_mask: Dword,
    blue_mask: Dword,
    alpha_mask: Dword,
    cs_type: Dword,
    endpoints: [i32; 9],
    gamma_red: Dword,
    gamma_green: Dword,
    gamma_blue: Dword,
    intent: Dword,
    profile_data: Dword,
    profile_size: Dword,
    reserved: Dword,
}

impl BitmapV5Header {
    fn bgra(width: i32, height: i32, size_image: Dword) -> Self {
        Self {
            size: 124,
            width,
            height: -height,
            planes: 1,
            bit_count: 32,
            compression: BI_BITFIELDS,
            size_image,
            x_pels_per_meter: 0,
            y_pels_per_meter: 0,
            clr_used: 0,
            clr_important: 0,
            red_mask: 0x00FF_0000,
            green_mask: 0x0000_FF00,
            blue_mask: 0x0000_00FF,
            alpha_mask: 0xFF00_0000,
            cs_type: LCS_SRGB,
            endpoints: [0; 9],
            gamma_red: 0,
            gamma_green: 0,
            gamma_blue: 0,
            intent: 0,
            profile_data: 0,
            profile_size: 0,
            reserved: 0,
        }
    }
}

/// A Win32 `ICONINFO`.
#[repr(C)]
struct IconInfo {
    is_icon: Bool,
    x_hotspot: Dword,
    y_hotspot: Dword,
    mask_bitmap: Handle,
    color_bitmap: Handle,
}

/// The `IPropertyStore` vtable: the three `IUnknown` slots, then the property methods.
#[repr(C)]
struct IPropertyStoreVtable {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> Hresult,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_count: unsafe extern "system" fn(*mut c_void, *mut Dword) -> Hresult,
    get_at: unsafe extern "system" fn(*mut c_void, Dword, *mut PropertyKey) -> Hresult,
    get_value:
        unsafe extern "system" fn(*mut c_void, *const PropertyKey, *mut PropVariant) -> Hresult,
    set_value:
        unsafe extern "system" fn(*mut c_void, *const PropertyKey, *const PropVariant) -> Hresult,
    commit: unsafe extern "system" fn(*mut c_void) -> Hresult,
}

/// `{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}` from `propkey.h`.
const APP_USER_MODEL_FORMAT_ID: Guid = Guid {
    data1: 0x9f4c_2855,
    data2: 0x9f79,
    data3: 0x4b39,
    data4: [0xa8, 0xd0, 0xe1, 0xd4, 0x2d, 0xe1, 0xd5, 0xf3],
};

/// `PKEY_AppUserModel_ID` (`propkey.h`, pid 5).
const PKEY_APP_USER_MODEL_ID: PropertyKey = PropertyKey {
    format_id: APP_USER_MODEL_FORMAT_ID,
    property_id: 5,
};

/// `PKEY_AppUserModel_PreventPinning` (`propkey.h`, pid 9).
const PKEY_APP_USER_MODEL_PREVENT_PINNING: PropertyKey = PropertyKey {
    format_id: APP_USER_MODEL_FORMAT_ID,
    property_id: 9,
};

/// `IID_IPropertyStore` from `propsys.h`.
const IID_IPROPERTY_STORE: Guid = Guid {
    data1: 0x886d_8eeb,
    data2: 0x8cf2,
    data3: 0x4446,
    data4: [0x8d, 0x02, 0xcd, 0xba, 0x1d, 0xbd, 0xcf, 0x99],
};

thread_local! {
    static COM_APARTMENT: Cell<bool> = const { Cell::new(false) };
}

fn check_hresult(result: Hresult, call: &str) -> io::Result<()> {
    if result < 0 {
        Err(io::Error::other(format!(
            "{call} failed: 0x{:08X}",
            result as u32
        )))
    } else {
        Ok(())
    }
}

fn ensure_com_apartment() -> io::Result<()> {
    COM_APARTMENT.with(|initialized| {
        if initialized.get() {
            return Ok(());
        }
        // SAFETY: a null reserved pointer and apartment-threaded mode only initialize this
        // thread's COM state; the call takes no pointer arguments.
        let result = unsafe { CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED) };
        if result == S_OK || result == S_FALSE || result == RPC_E_CHANGED_MODE {
            // `RPC_E_CHANGED_MODE` means the thread already runs in another apartment; the
            // property store still marshals, so it is not fatal here.
            initialized.set(true);
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "CoInitializeEx failed: 0x{:08X}",
                result as u32
            )))
        }
    })
}

/// Holds one reference to an `IPropertyStore` returned by `SHGetPropertyStoreForWindow`.
struct PropertyStoreGuard {
    store: *mut c_void,
}

impl PropertyStoreGuard {
    fn new(store: *mut c_void) -> Self {
        Self { store }
    }

    fn set_value(&self, key: &PropertyKey, value: &PropVariant) -> io::Result<()> {
        // SAFETY: the guard keeps the interface pointer live, `key` and `value` outlive the
        // call, and `SetValue` copies the value instead of retaining it.
        let result = unsafe {
            let vtable = *(self.store as *const *const IPropertyStoreVtable);
            ((*vtable).set_value)(self.store, key, value)
        };
        check_hresult(result, "IPropertyStore::SetValue")
    }

    fn commit(&self) -> io::Result<()> {
        // SAFETY: the guard keeps the interface pointer live and `Commit` takes no other
        // arguments.
        let result = unsafe {
            let vtable = *(self.store as *const *const IPropertyStoreVtable);
            ((*vtable).commit)(self.store)
        };
        check_hresult(result, "IPropertyStore::Commit")
    }
}

impl Drop for PropertyStoreGuard {
    fn drop(&mut self) {
        // SAFETY: the guard owns the single reference returned by
        // `SHGetPropertyStoreForWindow`; `Release` is the last call made on that pointer.
        unsafe {
            let vtable = *(self.store as *const *const IPropertyStoreVtable);
            ((*vtable).release)(self.store);
        }
    }
}

/// Builds the per-window identity `Serapis.App.<package>` for taskbar button grouping.
pub fn task_app_user_model_id(package: &str) -> io::Result<String> {
    let package = package.trim();
    if package.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "package must not be empty",
        ));
    }
    let app_id = format!("{TASK_APP_USER_MODEL_PREFIX}{package}");
    validate_app_user_model_id(&app_id)?;
    Ok(app_id)
}

fn validate_app_user_model_id(app_id: &str) -> io::Result<()> {
    let valid = app_id.len() <= MAX_APP_USER_MODEL_ID
        && app_id.len() > APP_USER_MODEL_PREFIX.len()
        && app_id.starts_with(APP_USER_MODEL_PREFIX)
        && !app_id.ends_with('.')
        && app_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
    if valid {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "the AppUserModelID must start with {APP_USER_MODEL_PREFIX} and not end with a dot, \
                 with at most {MAX_APP_USER_MODEL_ID} characters of [A-Za-z0-9._-]"
            ),
        ))
    }
}

/// Gives `window` its own taskbar identity so Windows stops grouping it with the shell.
///
/// Task identities (`Serapis.App.<package>`) commit `PKEY_AppUserModel_PreventPinning` before
/// `PKEY_AppUserModel_ID`, so the guest window cannot be pinned as a separate app; the launcher
/// identity (`Serapis.Launcher`) stays pinnable so it matches its Start Menu shortcut.
pub fn set_app_user_model_id(window: isize, app_id: &str) -> io::Result<()> {
    require_window(window)?;
    validate_app_user_model_id(app_id)?;
    ensure_com_apartment()?;

    let mut store: *mut c_void = std::ptr::null_mut();
    // SAFETY: `window` names a live window, `IID_IPROPERTY_STORE` is the interface identifier
    // from `propsys.h`, and `store` is a valid out pointer.
    let result =
        unsafe { SHGetPropertyStoreForWindow(window as Handle, &IID_IPROPERTY_STORE, &mut store) };
    if result < 0 || store.is_null() {
        return Err(io::Error::other(format!(
            "SHGetPropertyStoreForWindow failed: 0x{:08X}",
            result as u32
        )));
    }
    let guard = PropertyStoreGuard::new(store);

    if app_id.starts_with(TASK_APP_USER_MODEL_PREFIX) {
        let prevent_pinning = PropVariant {
            value_type: VT_BOOL,
            reserved1: 0,
            reserved2: 0,
            reserved3: 0,
            value: PropVariantValue {
                bool_val: VARIANT_TRUE,
            },
        };
        guard.set_value(&PKEY_APP_USER_MODEL_PREVENT_PINNING, &prevent_pinning)?;
        guard.commit()?;
    }

    let units: Vec<u16> = app_id.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = units
        .len()
        .checked_mul(std::mem::size_of::<u16>())
        .ok_or_else(|| io::Error::other("the AppUserModelID is too long"))?;
    // SAFETY: `CoTaskMemAlloc` returns at least `bytes` writable bytes or null.
    let raw = unsafe { CoTaskMemAlloc(bytes) }.cast::<u16>();
    if raw.is_null() {
        return Err(io::Error::other(
            "CoTaskMemAlloc failed for the AppUserModelID",
        ));
    }
    // SAFETY: `raw` points at `units.len()` writable `u16` slots inside that allocation.
    unsafe {
        std::ptr::copy_nonoverlapping(units.as_ptr(), raw, units.len());
    }
    let mut id_value = PropVariant {
        value_type: VT_LPWSTR,
        reserved1: 0,
        reserved2: 0,
        reserved3: 0,
        value: PropVariantValue { string: raw },
    };
    let set_result = guard.set_value(&PKEY_APP_USER_MODEL_ID, &id_value);
    // SAFETY: `id_value` owns the `CoTaskMemAlloc` string above, and `PropVariantClear` frees
    // it exactly once whether or not `SetValue` succeeded.
    unsafe {
        PropVariantClear(&mut id_value);
    }
    set_result?;
    guard.commit()
}

fn validate_icon_pixels(bgra: &[u8], width: u32, height: u32) -> io::Result<()> {
    if width != height {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("the icon must be square, got {width}x{height}"),
        ));
    }
    if !(MIN_ICON_EDGE..=MAX_ICON_EDGE).contains(&width) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("the icon edge {width} is outside {MIN_ICON_EDGE}..={MAX_ICON_EDGE}"),
        ));
    }
    let expected = usize::try_from(width)
        .ok()
        .and_then(|edge| edge.checked_mul(edge))
        .and_then(|area| area.checked_mul(4))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the icon edge overflows"))?;
    if bgra.len() != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("the icon has {} bytes, expected {expected}", bgra.len()),
        ));
    }
    Ok(())
}

/// A window icon created by [`set_window_icon`] and the window that displays it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnedIcon {
    window: isize,
    icon: isize,
}

impl OwnedIcon {
    /// The opaque `HICON` token; only this module creates or destroys it.
    pub fn handle(self) -> isize {
        self.icon
    }

    /// Detaches the icon from both sizes and destroys it; call before the window is destroyed.
    pub fn clear(self) -> io::Result<()> {
        if !is_window(self.window) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the window is gone",
            ));
        }
        for (name, which) in [("ICON_SMALL", ICON_SMALL), ("ICON_BIG", ICON_BIG)] {
            if window_icon(self.window, which) != Some(self.icon) {
                continue;
            }
            // SAFETY: `self.window` is live and this slot holds the icon this handle owns;
            // sending null removes it without destroying the handle.
            unsafe {
                SendMessageW(self.window as Handle, WM_SETICON, which, 0);
            }
            if window_icon(self.window, which) == Some(self.icon) {
                return Err(io::Error::other(format!("{name} still holds the icon")));
            }
        }
        // SAFETY: `self.icon` came from `CreateIconIndirect` in this module, and neither icon
        // slot references it any more.
        if unsafe { DestroyIcon(self.icon as Handle) } == 0 {
            return Err(win32_failure("DestroyIcon"));
        }
        Ok(())
    }
}

fn window_icon(handle: isize, which: usize) -> Option<isize> {
    // SAFETY: `handle` belongs to a window owned by this process; `WM_GETICON` only reads the
    // icon slot and retains nothing.
    let value = unsafe { SendMessageW(handle as Handle, WM_GETICON, which, 0) };
    if value == 0 { None } else { Some(value) }
}

/// Sets `bgra` (top-down rows) as both the big and small icon of `window`.
///
/// `CreateIconIndirect` copies its bitmaps, so both `HBITMAP`s are deleted immediately; the
/// returned [`OwnedIcon`] is the only owner of the `HICON`.
pub fn set_window_icon(
    window: isize,
    bgra: &[u8],
    width: u32,
    height: u32,
) -> io::Result<OwnedIcon> {
    require_window(window)?;
    validate_icon_pixels(bgra, width, height)?;
    let width_i32 = i32::try_from(width)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "icon width is out of range"))?;
    let height_i32 = i32::try_from(height)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "icon height is out of range"))?;
    let size_image = u32::try_from(bgra.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "icon is too large"))?;
    let rows = usize::try_from(height)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "icon height is out of range"))?;
    let mask_stride = usize::try_from(width)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "icon width is out of range"))?
        .div_ceil(32)
        * 4;
    let mask_len = mask_stride
        .checked_mul(rows)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "icon is too large"))?;

    // SAFETY: a null window asks for the screen DC, and the paired `ReleaseDC` below releases
    // the same handle.
    let dc = unsafe { GetDC(std::ptr::null_mut()) };
    if dc.is_null() {
        return Err(win32_failure("GetDC"));
    }
    let header = BitmapV5Header::bgra(width_i32, height_i32, size_image);
    let mut bits: *mut c_void = std::ptr::null_mut();
    let header_ptr = (&header as *const BitmapV5Header).cast::<c_void>();
    // SAFETY: `dc` is a live screen DC, `header` is a fully initialized `BITMAPV5HEADER` whose
    // `size` field matches its layout, `bits` is a valid out pointer, and a null section with
    // zero offset requests a new DIB section.
    let color_bitmap = unsafe {
        CreateDIBSection(
            dc,
            header_ptr,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        )
    };
    // SAFETY: `dc` came from `GetDC(null)` above and is released exactly once here.
    unsafe {
        ReleaseDC(std::ptr::null_mut(), dc);
    }
    if color_bitmap.is_null() || bits.is_null() {
        return Err(win32_failure("CreateDIBSection"));
    }
    // SAFETY: `bits` addresses `width * height * 4` bytes inside the DIB section just created,
    // and `bgra` has exactly that length after validation.
    unsafe {
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits.cast::<u8>(), bgra.len());
    }

    let mask_pixels = vec![0u8; mask_len];
    // SAFETY: dimensions are positive and `mask_pixels` holds `mask_stride * height` readable
    // bytes for the 1-bpp monochrome bitmap.
    let mask_bitmap = unsafe {
        CreateBitmap(
            width_i32,
            height_i32,
            1,
            1,
            mask_pixels.as_ptr().cast::<c_void>(),
        )
    };
    if mask_bitmap.is_null() {
        // SAFETY: `color_bitmap` was created above and is not used after this failure.
        unsafe {
            DeleteObject(color_bitmap);
        }
        return Err(win32_failure("CreateBitmap"));
    }
    let info = IconInfo {
        is_icon: 1,
        x_hotspot: 0,
        y_hotspot: 0,
        mask_bitmap,
        color_bitmap,
    };
    // SAFETY: both bitmaps are live and `info` is a fully initialized `ICONINFO`.
    let icon = unsafe { CreateIconIndirect(&info) };
    // `CreateIconIndirect` copies both bitmaps, so they are deleted immediately whether or not
    // the icon was created.
    // SAFETY: `mask_bitmap` was created above and is not referenced again.
    let mask_deleted = unsafe { DeleteObject(mask_bitmap) } != 0;
    // SAFETY: as above for the colour bitmap.
    let color_deleted = unsafe { DeleteObject(color_bitmap) } != 0;
    if icon.is_null() {
        return Err(win32_failure("CreateIconIndirect"));
    }
    if !mask_deleted || !color_deleted {
        // SAFETY: `icon` was just created and no window holds it yet.
        unsafe {
            DestroyIcon(icon);
        }
        return Err(io::Error::other(format!(
            "DeleteObject failed after CreateIconIndirect (last error: {})",
            io::Error::last_os_error()
        )));
    }

    let icon_token = icon as isize;
    let owned = OwnedIcon {
        window,
        icon: icon_token,
    };
    for (name, which) in [("ICON_SMALL", ICON_SMALL), ("ICON_BIG", ICON_BIG)] {
        // SAFETY: `window` is live and `icon` is a valid `HICON` owned by `owned`.
        unsafe {
            SendMessageW(window as Handle, WM_SETICON, which, icon_token);
        }
        if window_icon(window, which) != Some(icon_token) {
            let _ = owned.clear();
            return Err(io::Error::other(format!(
                "WM_SETICON did not keep the icon in {name}"
            )));
        }
    }
    Ok(owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    static CLOSE_QUEUE_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn window(handle: isize, visible: bool, width: i32, height: i32) -> WindowInfo {
        WindowInfo {
            handle,
            process_id: 42,
            title: String::from("test"),
            class_name: String::from("TestClass"),
            rect: Rect {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
            client_width: width,
            client_height: height,
            dpi: 96,
            visible,
        }
    }

    fn titled(handle: isize, title: &str, width: i32, height: i32) -> WindowInfo {
        let mut info = window(handle, true, width, height);
        info.title = title.to_owned();
        info
    }

    #[test]
    fn the_largest_visible_window_wins() {
        let windows = vec![
            window(1, true, 100, 100),
            window(2, true, 800, 600),
            window(3, false, 4000, 4000),
        ];
        assert_eq!(pick_main_window(&windows).map(|w| w.handle), Some(2));
    }

    #[test]
    fn a_process_without_a_visible_window_has_no_main_window() {
        let windows = vec![window(1, false, 800, 600), window(2, true, 0, 0)];
        assert!(pick_main_window(&windows).is_none());
        assert!(pick_main_window(&[]).is_none());
    }

    #[test]
    fn a_unique_title_and_client_size_select_the_intended_window() {
        let windows = vec![
            titled(1, "Serapis task 7", 536, 960),
            titled(2, "Serapis task 8", 516, 920),
        ];
        assert_eq!(
            find_unique_by_title(&windows, "Serapis task 8")
                .unwrap()
                .handle,
            2
        );
        assert_eq!(
            find_unique_by_client_size(&windows, 536, 960)
                .unwrap()
                .handle,
            1
        );
    }

    #[test]
    fn crosvm_windows_are_ordered_by_distinct_client_area_including_hidden() {
        let mut small = titled(1, "", 500, 900);
        small.class_name = "CROSVM_1".to_owned();
        let mut large = titled(2, "", 700, 1200);
        large.class_name = "CROSVM_1".to_owned();
        let mut hidden = titled(3, "", 600, 1000);
        hidden.class_name = "CROSVM_1".to_owned();
        hidden.visible = false;
        let mut other_class = titled(4, "", 4000, 4000);
        other_class.class_name = "NotCrosvm".to_owned();
        let mut zero_area = titled(5, "", 0, 1000);
        zero_area.class_name = "CROSVM_1".to_owned();
        zero_area.visible = false;
        assert_eq!(
            guest_windows_by_area(&[small.clone(), hidden.clone(), large, other_class, zero_area])
                .unwrap(),
            vec![2, 3, 1]
        );

        let duplicate = WindowInfo {
            handle: 6,
            ..small.clone()
        };
        assert!(guest_windows_by_area(&[small, duplicate]).is_err());

        let error = guest_windows_by_area(&[zero_area_only()]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(error.to_string().contains("crosvm"), "{error}");
    }

    #[test]
    fn hidden_one_pixel_crosvm_placeholders_do_not_collide_with_the_scanout() {
        let mut scanout = titled(100, "", 720, 1080);
        scanout.class_name = "CROSVM_1".to_owned();
        scanout.visible = false;
        let mut windows = vec![scanout];
        for handle in 1..=15 {
            let mut placeholder = titled(handle, "", 1, 1);
            placeholder.class_name = "CROSVM_1".to_owned();
            placeholder.visible = false;
            windows.push(placeholder);
        }
        assert_eq!(guest_windows_by_area(&windows).unwrap(), vec![100]);
    }

    fn zero_area_only() -> WindowInfo {
        let mut hidden = titled(7, "", 0, 0);
        hidden.class_name = "CROSVM_1".to_owned();
        hidden.visible = false;
        hidden
    }

    #[test]
    fn hide_guest_window_skips_stale_handles() {
        assert!(!hide_guest_window(0));
        assert!(!hide_guest_window(1));
    }

    #[test]
    fn duplicate_titles_and_client_sizes_fail_closed() {
        let windows = vec![titled(1, "same", 536, 960), titled(2, "same", 536, 960)];
        assert!(find_unique_by_title(&windows, "same").is_err());
        assert!(find_unique_by_client_size(&windows, 536, 960).is_err());
    }

    #[test]
    fn hide_window_rejects_stale_handles() {
        assert!(hide_window(0).is_err());
        assert!(hide_window(1).is_err());
    }

    #[test]
    fn show_window_rejects_stale_handles() {
        assert!(show_window(0).is_err());
    }

    #[test]
    fn focus_helpers_reject_stale_handles() {
        assert!(focus_child(0).is_err());
        assert!(activate_window(0, 0).is_err());
        assert!(activate_window(1, 0).is_err());
    }

    #[test]
    fn a_missing_window_and_invalid_attach_handles_are_explicit_errors() {
        let windows = vec![titled(1, "only", 536, 960)];
        assert!(find_unique_by_title(&windows, "missing").is_err());
        assert!(find_unique_by_client_size(&windows, 1, 1).is_err());
        assert!(attach_window(0, 1, Rect::default()).is_err());
        assert!(attach_window(1, 0, Rect::default()).is_err());
    }

    #[test]
    fn the_child_style_is_derived_without_losing_other_bits() {
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
        assert_eq!(
            child_style(style),
            WS_CAPTION | WS_SYSMENU | WS_CHILD | WS_CLIPCHILDREN
        );
    }

    #[test]
    fn a_malformed_rectangle_saturates_instead_of_overflowing() {
        let rect = Rect {
            left: i32::MAX,
            top: i32::MAX,
            right: i32::MIN,
            bottom: i32::MIN,
        };
        assert_eq!(rect.width(), 0);
        assert_eq!(rect.height(), 0);
    }

    #[test]
    fn process_zero_is_rejected_before_enumeration() {
        assert!(windows_for_process(0).is_err());
    }

    #[test]
    fn a_dead_handle_is_rejected_instead_of_used() {
        assert!(style_bits(0).is_err());
        assert!(reparent(0, None).is_err());
        assert!(move_window(0, 0, 0, 10, 10).is_err());
    }

    #[test]
    fn the_current_process_can_be_enumerated() {
        // The test runner usually owns no visible window, but the call itself must succeed: this
        // proves the enumeration path and the callback's out-parameter handling on a live process.
        let windows = windows_for_process(std::process::id())
            .expect("enumerating this process's windows must succeed");
        for window in windows {
            assert_eq!(window.process_id, std::process::id());
        }
    }

    #[test]
    fn a_dead_handle_has_no_info_and_cannot_refresh() {
        assert!(window_info(0).is_err());
        assert!(refresh_frame(0).is_err());
    }

    #[test]
    fn the_task_app_user_model_id_is_prefixed_and_bounded() {
        assert_eq!(
            task_app_user_model_id("com.android.settings").unwrap(),
            "Serapis.App.com.android.settings"
        );
        assert_eq!(
            task_app_user_model_id("dev.serapis.fixture.two").unwrap(),
            "Serapis.App.dev.serapis.fixture.two"
        );
        for bad in ["", "   ", "com.android settings", "com/example"] {
            assert!(task_app_user_model_id(bad).is_err(), "must reject {bad:?}");
        }
        let longest = "a".repeat(MAX_APP_USER_MODEL_ID - "Serapis.App.".len());
        assert!(task_app_user_model_id(&longest).is_ok());
        let overlong = "a".repeat(MAX_APP_USER_MODEL_ID - "Serapis.App.".len() + 1);
        assert!(task_app_user_model_id(&overlong).is_err());
    }

    #[test]
    fn the_app_user_model_id_validator_enforces_the_prefix_and_charset() {
        assert!(validate_app_user_model_id("Serapis.App.com.example").is_ok());
        assert!(validate_app_user_model_id("Serapis.Launcher").is_ok());
        for bad in [
            "",
            "Serapis.App.",
            "Serapis.",
            "Other.App.com.example",
            "Serapis.App.com example",
            "Serapis.App.com/example",
        ] {
            assert!(
                validate_app_user_model_id(bad).is_err(),
                "must reject {bad:?}"
            );
        }
    }

    #[test]
    fn set_app_user_model_id_rejects_stale_windows_and_bad_ids() {
        assert!(set_app_user_model_id(0, "Serapis.App.com.example").is_err());
        assert!(set_app_user_model_id(0, "").is_err());
    }

    #[test]
    fn the_icon_pixel_validator_enforces_square_bounded_bgra() {
        let pixels = vec![0u8; 96 * 96 * 4];
        assert!(validate_icon_pixels(&pixels, 96, 96).is_ok());
        assert!(validate_icon_pixels(&pixels, 160, 160).is_err());
        assert!(validate_icon_pixels(&pixels, 96, 64).is_err());
        assert!(validate_icon_pixels(&pixels, 16, 16).is_err());
        let huge = vec![0u8; 257 * 257 * 4];
        assert!(validate_icon_pixels(&huge, 257, 257).is_err());
        assert!(validate_icon_pixels(&pixels[..pixels.len() - 1], 96, 96).is_err());
    }

    #[test]
    fn set_window_icon_rejects_stale_windows_and_bad_pixels() {
        let pixels = vec![0u8; 32 * 32 * 4];
        assert!(set_window_icon(0, &pixels, 32, 32).is_err());
        assert!(set_window_icon(0, &pixels[..4], 32, 32).is_err());
        assert!(set_window_icon(0, &pixels, 32, 16).is_err());
    }

    #[test]
    fn an_owned_icon_clears_only_a_stale_window_with_an_error() {
        let icon = OwnedIcon { window: 0, icon: 1 };
        assert!(icon.clear().is_err());
        assert_eq!(icon.handle(), 1);
    }

    #[test]
    fn the_win32_property_and_icon_structs_match_the_c_abi() {
        assert_eq!(std::mem::size_of::<Guid>(), 16);
        assert_eq!(std::mem::size_of::<PropertyKey>(), 20);
        assert_eq!(std::mem::size_of::<PropVariant>(), 24);
        assert_eq!(std::mem::size_of::<IconInfo>(), 32);
        assert_eq!(std::mem::size_of::<BitmapV5Header>(), 124);
        assert_eq!(std::mem::offset_of!(BitmapV5Header, red_mask), 40);
        assert_eq!(std::mem::offset_of!(IconInfo, color_bitmap), 24);
    }

    #[test]
    fn disable_close_button_clears_system_menu_and_keeps_other_style_bits() {
        use std::sync::atomic::{AtomicU32, Ordering};

        static NEXT_TITLE: AtomicU32 = AtomicU32::new(0);

        struct TaskWindowGuard(isize);
        impl Drop for TaskWindowGuard {
            fn drop(&mut self) {
                let _ = destroy_task_window(self.0);
            }
        }

        assert!(disable_close_button(0).is_err());
        let title = format!(
            "Serapis close-button test {} {}",
            std::process::id(),
            NEXT_TITLE.fetch_add(1, Ordering::Relaxed)
        );
        let handle = create_task_window(&title, 320, 480).expect("create host window");
        let _guard = TaskWindowGuard(handle);
        let (before, ex_before) = style_bits(handle).expect("style bits");
        assert_ne!(before & WS_SYSMENU, 0);
        disable_close_button(handle).expect("disable close button");
        let (after, ex_after) = style_bits(handle).expect("style bits after change");
        assert_eq!(after & WS_SYSMENU, 0);
        assert_eq!(after & !WS_SYSMENU, before & !WS_SYSMENU);
        assert_eq!(ex_after, ex_before);
        disable_close_button(handle).expect("second call is a no-op");
    }

    #[test]
    fn window_guard_hides_minimized_launcher_to_tray_and_restores_it() {
        use std::sync::atomic::{AtomicU32, Ordering};

        static NEXT_TITLE: AtomicU32 = AtomicU32::new(0);

        struct TaskWindowGuard(isize);
        impl Drop for TaskWindowGuard {
            fn drop(&mut self) {
                let _ = destroy_task_window(self.0);
            }
        }

        let _serial = CLOSE_QUEUE_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let title = format!(
            "Serapis minimize-guard test {} {}",
            std::process::id(),
            NEXT_TITLE.fetch_add(1, Ordering::Relaxed)
        );
        let handle = create_task_window(&title, 320, 480).expect("create host window");
        let _guard = TaskWindowGuard(handle);
        prevent_window_close(handle).expect("install window guard");
        // SAFETY: `handle` is a live top-level window owned by this test thread.
        unsafe {
            ShowWindow(handle as Handle, SW_SHOW);
        }
        // SAFETY: `handle` is live; `IsWindowVisible` only queries its state.
        assert!(unsafe { IsWindowVisible(handle as Handle) } != 0);
        // SAFETY: `handle` is live and the system minimize command carries no pointers.
        unsafe {
            SendMessageW(handle as Handle, WM_SYSCOMMAND, SC_MINIMIZE, 0);
        }
        // SAFETY: `handle` is still live; `IsWindowVisible` only queries its state.
        assert!(
            unsafe { IsWindowVisible(handle as Handle) } == 0,
            "minimize must hide the launcher to the tray"
        );
        assert!(is_window(handle), "hidden launcher must stay alive");
        show_window(handle).expect("restore hidden launcher");
        // SAFETY: `handle` is live; `IsWindowVisible` only queries its state.
        assert!(
            unsafe { IsWindowVisible(handle as Handle) } != 0,
            "restore from tray must show the launcher again"
        );
        // SAFETY: `handle` is live and the size message carries no pointers.
        unsafe {
            SendMessageW(handle as Handle, WM_SIZE, SIZE_MINIMIZED, 0);
        }
        // SAFETY: `handle` is still live; `IsWindowVisible` only queries its state.
        assert!(
            unsafe { IsWindowVisible(handle as Handle) } == 0,
            "a native minimize must also hide the launcher to the tray"
        );
        show_window(handle).expect("restore after native minimize");
        // SAFETY: `handle` is live; `IsWindowVisible` only queries its state.
        assert!(unsafe { IsWindowVisible(handle as Handle) } != 0);
    }

    #[test]
    fn close_guard_swallows_close_until_the_window_is_allowed_to_close() {
        use std::sync::atomic::{AtomicU32, Ordering};

        static NEXT_TITLE: AtomicU32 = AtomicU32::new(0);

        struct TaskWindowGuard(isize);
        impl Drop for TaskWindowGuard {
            fn drop(&mut self) {
                let _ = destroy_task_window(self.0);
            }
        }

        let _serial = CLOSE_QUEUE_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert!(prevent_window_close(0).is_err());
        assert!(allow_window_close(0).is_err());
        let title = format!(
            "Serapis close-guard test {} {}",
            std::process::id(),
            NEXT_TITLE.fetch_add(1, Ordering::Relaxed)
        );
        let handle = create_task_window(&title, 320, 480).expect("create host window");
        let _guard = TaskWindowGuard(handle);
        let _ = take_task_window_close_requests();
        let _ = take_window_close_requests();
        prevent_window_close(handle).expect("install close guard");
        // SAFETY: `handle` is live and `WM_CLOSE` carries no pointer arguments.
        unsafe {
            SendMessageW(handle as Handle, WM_CLOSE, 0, 0);
        }
        assert!(
            is_window(handle),
            "guarded WM_CLOSE must not close the window"
        );
        assert!(
            take_window_close_requests().contains(&handle),
            "guarded WM_CLOSE must queue a close request for the guard owner"
        );
        assert!(
            !take_task_window_close_requests().contains(&handle),
            "guarded WM_CLOSE must not reach the task window procedure"
        );
        allow_window_close(handle).expect("allow close");
        // SAFETY: `handle` is still live and `WM_CLOSE` carries no pointer arguments.
        unsafe {
            SendMessageW(handle as Handle, WM_CLOSE, 0, 0);
        }
        assert!(is_window(handle));
        assert!(
            take_task_window_close_requests().contains(&handle),
            "allowed WM_CLOSE must reach the previous window procedure"
        );
    }

    #[test]
    fn a_swipe_up_posts_to_a_live_display_window_and_rejects_stale_handles() {
        use std::sync::atomic::{AtomicU32, Ordering};

        static NEXT_TITLE: AtomicU32 = AtomicU32::new(0);

        struct TaskWindowGuard(isize);
        impl Drop for TaskWindowGuard {
            fn drop(&mut self) {
                let _ = destroy_task_window(self.0);
            }
        }

        assert!(post_swipe_up(0).is_err());
        let title = format!(
            "Serapis swipe test {} {}",
            std::process::id(),
            NEXT_TITLE.fetch_add(1, Ordering::Relaxed)
        );
        let handle = create_task_window(&title, 320, 480).expect("create host window");
        let _guard = TaskWindowGuard(handle);
        post_swipe_up(handle).expect("post swipe to live window");
    }

    #[test]
    fn task_window_title_can_be_updated_to_the_real_app_label() {
        use std::sync::atomic::{AtomicU32, Ordering};

        static NEXT_TITLE: AtomicU32 = AtomicU32::new(0);

        struct TaskWindowGuard(isize);
        impl Drop for TaskWindowGuard {
            fn drop(&mut self) {
                let _ = destroy_task_window(self.0);
            }
        }

        let title = format!(
            "Serapis neutral title test {} {}",
            std::process::id(),
            NEXT_TITLE.fetch_add(1, Ordering::Relaxed)
        );
        let handle = create_task_window(&title, 320, 480).expect("create host window");
        let _guard = TaskWindowGuard(handle);
        set_window_title(handle, "VLC").expect("update title");
        assert_eq!(window_info(handle).expect("window info").title, "VLC");
        assert!(set_window_title(handle, "   ").is_err());
        assert!(set_window_title(0, "VLC").is_err());
    }

    #[test]
    fn task_window_close_is_queued_and_destroy_clears_a_live_window() {
        use std::sync::atomic::{AtomicU32, Ordering};

        static NEXT_TITLE: AtomicU32 = AtomicU32::new(0);

        let _serial = CLOSE_QUEUE_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        struct TaskWindowGuard(isize);
        impl Drop for TaskWindowGuard {
            fn drop(&mut self) {
                let _ = destroy_task_window(self.0);
            }
        }

        let title = format!(
            "Serapis task window test {} {}",
            std::process::id(),
            NEXT_TITLE.fetch_add(1, Ordering::Relaxed)
        );
        let handle = create_task_window(&title, 536, 960).expect("create host window");
        let guard = TaskWindowGuard(handle);
        let info = window_info(handle).expect("window info");
        assert_eq!(info.title, title);
        assert_eq!(info.class_name, TASK_WINDOW_CLASS_NAME);
        assert!(info.visible);
        let client = client_rect(handle).expect("client rect");
        // Windows may clamp the height to the monitor work area, so only the width and positive
        // height are guaranteed across hosts.
        assert_eq!(client.width(), 536);
        assert!(client.height() > 0 && client.height() <= 960);

        // SAFETY: `handle` is live and `WM_CLOSE` carries no pointer arguments.
        unsafe {
            SendMessageW(handle as Handle, WM_CLOSE, 0, 0);
        }
        assert!(
            is_window(handle),
            "WM_CLOSE must not destroy the host window"
        );
        let requests = take_task_window_close_requests();
        assert!(
            requests.contains(&handle),
            "WM_CLOSE must queue the window handle"
        );

        destroy_task_window(handle).expect("destroy live window");
        assert!(!is_window(handle));
        assert!(window_info(handle).is_err());
        assert!(
            destroy_task_window(handle).is_err(),
            "a stale handle must fail closed"
        );
        drop(guard);
    }
}
