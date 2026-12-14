//! The ADR-0007 window-ownership spike harness (Windows only).
//!
//! It measures the two things ADR-0007 says the decision needs: whether crosvm's window can be
//! reparented into a host window without losing input, and what that costs. The harness is
//! deliberately an `example`, not a shipped binary: it creates its own throwaway host window, and
//! no product code runs it.
//!
//! Usage:
//!
//! ```text
//! adr0007_reparent probe    --pid N [--pid N ...]
//! adr0007_reparent watch    --pid N ... [--timeout-ms N]
//! adr0007_reparent baseline --pid N ... [--reps N]
//! adr0007_reparent attach   --pid N ... [--handle N] [--hold-ms N] [--width N] [--height N]
//!                           [--input-test] [--snap-test] [--show]
//! adr0007_reparent gone     --handle N
//! ```
//!
//! Output is tab-separated `record` lines, so the evidence file can quote them verbatim without a
//! JSON dependency. Durations are in milliseconds unless the field says otherwise.
//!
//! `unsafe` is confined to this file's Win32 declarations and calls; each block carries a
//! `// SAFETY:` comment. No new crate is added: the Win32 entry points are declared here the same
//! way `serapis-vmm-control` declares its own.
#![allow(
    unsafe_code,
    reason = "the ADR-0007 spike harness is the isolated Win32 surface"
)]

use std::process::ExitCode;

#[cfg(windows)]
mod spike {

    use std::cell::Cell;
    use std::ffi::c_void;
    use std::io::Write;
    use std::process::ExitCode;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::time::{Duration, Instant};

    use serapis_vmm_control::win32_window::{
        self, Handle, Rect, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
        WS_POPUP, WS_SYSMENU, WS_THICKFRAME, WindowInfo, pick_main_window,
    };

    type Bool = i32;
    type Dword = u32;
    type Lparam = isize;
    type Wparam = usize;
    type Lresult = isize;
    type Uint = u32;

    const WM_DESTROY: u32 = 0x0002;
    const WM_SIZE: u32 = 0x0005;
    const SW_SHOW: i32 = 5;
    const PM_REMOVE: u32 = 1;
    const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;
    const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
    const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
    const VK_DOWN: u8 = 0x28;
    const VK_LEFT: u8 = 0x25;
    const VK_LWIN: u8 = 0x5B;

    /// The guest window the host procedure resizes on `WM_SIZE`. `0` means "not attached yet".
    static GUEST_WINDOW: AtomicIsize = AtomicIsize::new(0);

    #[repr(C)]
    #[derive(Default)]
    struct WndClassW {
        style: u32,
        wnd_proc: Option<extern "system" fn(Handle, u32, Wparam, Lparam) -> Lresult>,
        cls_extra: i32,
        wnd_extra: i32,
        instance: *mut c_void,
        icon: *mut c_void,
        cursor: *mut c_void,
        background: *mut c_void,
        menu_name: *const u16,
        class_name: *const u16,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Msg {
        hwnd: *mut c_void,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        point_x: i32,
        point_y: i32,
        private: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClassW(class: *const WndClassW) -> u16;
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
            menu: *mut c_void,
            instance: *mut c_void,
            param: *mut c_void,
        ) -> Handle;
        fn DefWindowProcW(
            window: Handle,
            message: u32,
            w_param: Wparam,
            l_param: Lparam,
        ) -> Lresult;
        fn DestroyWindow(window: Handle) -> Bool;
        fn ShowWindow(window: Handle, command: i32) -> Bool;
        fn UpdateWindow(window: Handle) -> Bool;
        fn PeekMessageW(
            message: *mut Msg,
            window: Handle,
            filter_min: Uint,
            filter_max: Uint,
            remove: Uint,
        ) -> Bool;
        fn TranslateMessage(message: *const Msg) -> Bool;
        fn DispatchMessageW(message: *const Msg) -> Lresult;
        fn PostQuitMessage(exit_code: i32);
        fn SetProcessDpiAwarenessContext(context: isize) -> Bool;
        fn SetCursorPos(x: i32, y: i32) -> Bool;
        fn mouse_event(flags: Dword, dx: Dword, dy: Dword, data: Dword, extra: usize);
        fn keybd_event(key: u8, scan: u8, flags: Dword, extra: usize);
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }

    /// Prints one structured record. Fields are `key=value`; tabs and newlines are replaced so a
    /// foreign window title cannot corrupt the tab-separated stream.
    fn record(scope: &str, fields: &[(&str, String)]) {
        let mut line = format!("record\t{scope}");
        for (key, value) in fields {
            line.push('\t');
            line.push_str(key);
            line.push('=');
            line.push_str(&value.replace(['\t', '\r', '\n'], " "));
        }
        println!("{line}");
        if let Err(error) = std::io::stdout().flush() {
            eprintln!("error: cannot flush a record: {error}");
        }
    }

    /// Pumps every pending window message without blocking.
    fn pump() {
        let mut message = Msg::default();
        // SAFETY: `message` is a live, correctly sized out parameter; `PM_REMOVE` asks the API to take
        // the message out of the queue. The loop stops when the queue is empty.
        while unsafe { PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            // SAFETY: `message` was filled by `PeekMessageW` above.
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    /// Polls `probe` until it answers, pumping messages between attempts.
    fn wait_until<T>(timeout: Duration, mut probe: impl FnMut() -> Option<T>) -> Option<T> {
        let deadline = Instant::now() + timeout;
        loop {
            pump();
            if let Some(answer) = probe() {
                return Some(answer);
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The host window procedure: on `WM_SIZE` it resizes the attached guest window, the way a shell
    /// that embeds a guest surface has to. `WM_DESTROY` ends the message loop.
    extern "system" fn host_window_proc(
        window: Handle,
        message: u32,
        w_param: Wparam,
        l_param: Lparam,
    ) -> Lresult {
        match message {
            WM_SIZE => {
                let width = (l_param & 0xFFFF) as i32;
                let height = ((l_param >> 16) & 0xFFFF) as i32;
                let guest = GUEST_WINDOW.load(Ordering::Relaxed);
                if guest != 0 && width > 0 && height > 0 {
                    // A window procedure has no error channel. The harness reads the guest geometry
                    // back after every resize, so a failed move surfaces as `guest_followed=false`
                    // instead of being swallowed.
                    let _moved = win32_window::move_window(guest, 0, 0, width, height);
                }
                0
            }
            WM_DESTROY => {
                // SAFETY: posts the quit message for this thread's message loop.
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => {
                // SAFETY: delegates every other message to the default procedure.
                unsafe { DefWindowProcW(window, message, w_param, l_param) }
            }
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Creates a visible host window that behaves like a minimal shell surface.
    fn create_host_window(width: i32, height: i32) -> Result<isize, String> {
        // SAFETY: declares this process per-monitor-v2 DPI aware so physical pixels are used. A
        // failure only means the process keeps its inherited awareness; the result is recorded.
        let aware =
            unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        record(
            "dpi_awareness",
            &[("per_monitor_v2", (aware != 0).to_string())],
        );

        let class_name = wide("SerapisAdr0007SpikeHost");
        // SAFETY: the instance handle for the current module is a plain read.
        let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
        let class = WndClassW {
            style: 0,
            wnd_proc: Some(host_window_proc),
            cls_extra: 0,
            wnd_extra: 0,
            instance,
            icon: std::ptr::null_mut(),
            cursor: std::ptr::null_mut(),
            background: std::ptr::null_mut(),
            menu_name: std::ptr::null(),
            class_name: class_name.as_ptr(),
        };
        // SAFETY: `class` is a live, correctly laid out `WNDCLASSW`; `class_name` outlives the call.
        let atom = unsafe { RegisterClassW(&class) };
        if atom == 0 {
            return Err(format!(
                "RegisterClassW failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let title = wide("Serapis ADR-0007 spike host");
        // SAFETY: both wide strings are NUL-terminated and live for the call; the size is positive and
        // the parent/menu handles are null, which the API documents as "top-level window".
        let window = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                0x00CF_0000, // WS_OVERLAPPEDWINDOW
                80,
                80,
                width,
                height,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null_mut(),
            )
        };
        if window.is_null() {
            return Err(format!(
                "CreateWindowExW failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        // SAFETY: `window` is the live handle just created.
        unsafe {
            ShowWindow(window, SW_SHOW);
            UpdateWindow(window);
        }
        Ok(window as isize)
    }

    fn destroy_host_window(window: isize) {
        // SAFETY: the handle was created by `create_host_window` in this process.
        unsafe { DestroyWindow(window as Handle) };
    }

    /// Converts a window's client area to a screen-space rectangle.
    fn client_screen_rect(window: isize) -> Result<Rect, String> {
        let client = win32_window::client_rect(window).map_err(|error| error.to_string())?;
        let origin =
            win32_window::client_to_screen(window, 0, 0).map_err(|error| error.to_string())?;
        Ok(Rect {
            left: origin.x,
            top: origin.y,
            right: origin.x.saturating_add(client.width()),
            bottom: origin.y.saturating_add(client.height()),
        })
    }

    /// Reads the current client area of a host window in screen pixels.
    fn host_client_rect(window: isize) -> Result<Rect, String> {
        client_screen_rect(window)
    }

    fn rect_distance(a: Rect, b: Rect) -> i32 {
        let deltas = [
            a.left.saturating_sub(b.left),
            a.top.saturating_sub(b.top),
            a.right.saturating_sub(b.right),
            a.bottom.saturating_sub(b.bottom),
        ];
        deltas
            .iter()
            .map(|value| value.saturating_abs())
            .max()
            .unwrap_or(0)
    }

    fn window_fields(window: &WindowInfo) -> Vec<(&'static str, String)> {
        vec![
            ("handle", window.handle.to_string()),
            ("pid", window.process_id.to_string()),
            ("class", window.class_name.clone()),
            ("title", window.title.clone()),
            ("left", window.rect.left.to_string()),
            ("top", window.rect.top.to_string()),
            ("width", window.rect.width().to_string()),
            ("height", window.rect.height().to_string()),
            ("dpi", window.dpi.to_string()),
            ("visible", window.visible.to_string()),
        ]
    }

    fn all_windows(pids: &[u32]) -> Result<Vec<WindowInfo>, String> {
        let mut windows = Vec::new();
        for pid in pids {
            let mut found = win32_window::windows_for_process(*pid)
                .map_err(|error| format!("cannot enumerate the windows of pid {pid}: {error}"))?;
            windows.append(&mut found);
        }
        Ok(windows)
    }

    /// The windows that can plausibly hold the guest surface: every enumerated window except the
    /// console windows crosvm's device processes own.
    fn guest_windows(pids: &[u32]) -> Result<Vec<WindowInfo>, String> {
        Ok(all_windows(pids)?
            .into_iter()
            .filter(|window| {
                window.class_name != "ConsoleWindowClass"
                    && window.class_name != "PseudoConsoleWindow"
            })
            .collect())
    }

    fn main_window(pids: &[u32]) -> Result<Option<WindowInfo>, String> {
        let windows = guest_windows(pids)?;
        Ok(pick_main_window(&windows).cloned())
    }

    struct Args {
        mode: String,
        pids: Vec<u32>,
        handle: Option<isize>,
        reps: u32,
        hold_ms: u64,
        timeout_ms: u64,
        width: i32,
        height: i32,
        input_test: bool,
        snap_test: bool,
        show: bool,
    }

    fn parse_args() -> Result<Args, String> {
        let mut args = std::env::args().skip(1);
        let mode = args.next().ok_or("missing mode")?;
        let mut parsed = Args {
            mode,
            pids: Vec::new(),
            handle: None,
            reps: 3,
            hold_ms: 0,
            timeout_ms: 180_000,
            width: 900,
            height: 700,
            input_test: false,
            snap_test: false,
            show: false,
        };
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--pid" => {
                    let value = args.next().ok_or("--pid needs a value")?;
                    parsed
                        .pids
                        .push(value.parse::<u32>().map_err(|_| "--pid must be a number")?);
                }
                "--handle" => {
                    let value = args.next().ok_or("--handle needs a value")?;
                    parsed.handle = Some(
                        value
                            .parse::<isize>()
                            .map_err(|_| "--handle must be a number")?,
                    );
                }
                "--reps" => {
                    let value = args.next().ok_or("--reps needs a value")?;
                    parsed.reps = value
                        .parse::<u32>()
                        .map_err(|_| "--reps must be a number")?;
                }
                "--hold-ms" => {
                    let value = args.next().ok_or("--hold-ms needs a value")?;
                    parsed.hold_ms = value
                        .parse::<u64>()
                        .map_err(|_| "--hold-ms must be a number")?;
                }
                "--timeout-ms" => {
                    let value = args.next().ok_or("--timeout-ms needs a value")?;
                    parsed.timeout_ms = value
                        .parse::<u64>()
                        .map_err(|_| "--timeout-ms must be a number")?;
                }
                "--width" => {
                    let value = args.next().ok_or("--width needs a value")?;
                    parsed.width = value
                        .parse::<i32>()
                        .map_err(|_| "--width must be a number")?;
                }
                "--height" => {
                    let value = args.next().ok_or("--height needs a value")?;
                    parsed.height = value
                        .parse::<i32>()
                        .map_err(|_| "--height must be a number")?;
                }
                "--input-test" => parsed.input_test = true,
                "--snap-test" => parsed.snap_test = true,
                "--show" => parsed.show = true,
                other => return Err(format!("unknown argument {other}")),
            }
        }
        match parsed.mode.as_str() {
            "gone" => {
                if parsed.handle.is_none() {
                    return Err("gone needs --handle".to_owned());
                }
            }
            "attach" => {
                if parsed.pids.is_empty() && parsed.handle.is_none() {
                    return Err("attach needs --pid, or a --handle".to_owned());
                }
            }
            _ => {
                if parsed.pids.is_empty() {
                    return Err("this mode needs at least one --pid".to_owned());
                }
            }
        }
        if parsed.width <= 0 || parsed.height <= 0 {
            return Err("--width and --height must be positive".to_owned());
        }
        // `wait_until` adds the timeout to `Instant`; an unbounded value panics on overflow.
        const MAX_WAIT_MS: u64 = 3_600_000;
        if parsed.hold_ms > MAX_WAIT_MS || parsed.timeout_ms > MAX_WAIT_MS {
            return Err("--hold-ms and --timeout-ms must be at most 3600000".to_owned());
        }
        Ok(parsed)
    }

    fn run_probe(args: &Args) -> Result<(), String> {
        let windows = all_windows(&args.pids)?;
        for window in &windows {
            record("window", &window_fields(window));
        }
        match pick_main_window(&guest_windows(&args.pids)?) {
            Some(window) => record("main", &window_fields(window)),
            None => record("main", &[("found", "false".to_owned())]),
        }
        Ok(())
    }

    fn run_watch(args: &Args) -> Result<(), String> {
        let started = Instant::now();
        let timeout = Duration::from_millis(args.timeout_ms);
        // Fail fast on an enumeration error; the waiting closure treats a transient error as
        // "not visible yet" so a pid that disappears mid-watch does not abort the whole run.
        let _ = main_window(&args.pids)?;
        let found = wait_until(timeout, || main_window(&args.pids).ok().flatten());
        match found {
            Some(window) => {
                // Re-enumerate for the full record: the probe above only returned the chosen window.
                let mut fields = window_fields(&window);
                fields.push(("first_window_ms", started.elapsed().as_millis().to_string()));
                record("watch", &fields);
                Ok(())
            }
            None => {
                record(
                    "watch",
                    &[
                        ("found", "false".to_owned()),
                        ("elapsed_ms", started.elapsed().as_millis().to_string()),
                    ],
                );
                Err("no visible window appeared before the timeout".to_owned())
            }
        }
    }

    fn run_baseline(args: &Args) -> Result<(), String> {
        let window = main_window(&args.pids)?.ok_or("no visible window to measure")?;
        record("baseline_window", &window_fields(&window));
        let (style, ex_style) = win32_window::style_bits(window.handle)
            .map_err(|error| format!("style bits: {error}"))?;
        record(
            "baseline_style",
            &[
                ("style", format!("0x{style:08x}")),
                ("ex_style", format!("0x{ex_style:08x}")),
                ("child", (style & WS_CHILD != 0).to_string()),
            ],
        );
        let original = window.rect;
        let measured = measure_baseline(&window, args.reps);
        // The loop moves another process's window, so the restore must run even when a step fails.
        let restored = win32_window::move_window(
            window.handle,
            original.left,
            original.top,
            original.width(),
            original.height(),
        );
        if let Err(error) = &restored {
            eprintln!(
                "warning: the baseline restore failed: {error}; the window may be left resized"
            );
        }
        measured?;
        restored.map_err(|error| format!("restore: {error}"))?;
        record(
            "baseline_restored",
            &[("handle", window.handle.to_string())],
        );
        Ok(())
    }

    /// Measures resize and focus on a top-level window without changing its style.
    ///
    /// `MoveWindow` sizes the outer frame, so the expected rectangle is the outer one as well; the
    /// earlier client-origin form compared a client point with a frame rectangle and reported
    /// `settled=false` on successful resizes.
    fn measure_baseline(window: &WindowInfo, reps: u32) -> Result<(), String> {
        let origin = window.rect;
        let sizes = [(900, 700), (1280, 700), (600, 500)];
        for rep in 1..=reps {
            for (width, height) in sizes {
                let started = Instant::now();
                win32_window::move_window(window.handle, origin.left, origin.top, width, height)
                    .map_err(|error| format!("move: {error}"))?;
                let call_ms = started.elapsed().as_millis();
                let target = Rect {
                    left: origin.left,
                    top: origin.top,
                    right: origin.left.saturating_add(width),
                    bottom: origin.top.saturating_add(height),
                };
                let settle = wait_until(Duration::from_secs(3), || {
                    let current = win32_window::window_rect(window.handle).ok()?;
                    if rect_distance(current, target) <= 2 {
                        Some(current.width().to_string())
                    } else {
                        None
                    }
                });
                record(
                    "baseline_resize",
                    &[
                        ("rep", rep.to_string()),
                        ("target", format!("{width}x{height}")),
                        ("call_ms", call_ms.to_string()),
                        ("total_ms", started.elapsed().as_millis().to_string()),
                        ("settled", settle.is_some().to_string()),
                    ],
                );
            }
            let started = Instant::now();
            let raised = win32_window::set_foreground(window.handle)
                .map_err(|error| format!("foreground: {error}"))?;
            let focused = wait_until(Duration::from_secs(2), || {
                if win32_window::foreground_window() == Some(window.handle) {
                    Some("true".to_owned())
                } else {
                    None
                }
            });
            record(
                "baseline_focus",
                &[
                    ("rep", rep.to_string()),
                    ("api_ok", raised.to_string()),
                    ("reached", focused.is_some().to_string()),
                    ("ms", started.elapsed().as_millis().to_string()),
                ],
            );
        }
        Ok(())
    }

    /// The window `attach` should use: the visible main window if there is one, otherwise the
    /// largest window with area. The pinned crosvm never shows its display window, so a
    /// visible-only rule would make the seam unreachable without a handle.
    fn attach_target(pids: &[u32]) -> Result<Option<WindowInfo>, String> {
        let windows = guest_windows(pids)?;
        Ok(pick_main_window(&windows).cloned().or_else(|| {
            windows
                .into_iter()
                .filter(|window| window.rect.area() > 0)
                .max_by_key(|window| window.rect.area())
        }))
    }

    /// Owns the host window for a whole attach run, so an early `?` cannot leave it behind.
    struct HostWindow {
        handle: isize,
        alive: bool,
        safe_to_destroy: Rc<Cell<bool>>,
    }

    impl HostWindow {
        fn create(width: i32, height: i32) -> Result<Self, String> {
            Ok(Self {
                handle: create_host_window(width, height)?,
                alive: true,
                safe_to_destroy: Rc::new(Cell::new(true)),
            })
        }

        fn destroy(&mut self) {
            if self.alive {
                self.alive = false;
                destroy_host_window(self.handle);
            }
        }
    }

    impl Drop for HostWindow {
        fn drop(&mut self) {
            if self.alive && !self.safe_to_destroy.get() {
                eprintln!(
                    "critical: not destroying host window {}; guest may still be its child",
                    self.handle
                );
                return;
            }
            self.destroy();
        }
    }

    /// The Win32 fallback path is best-effort. `Drop` retries restoration after ordinary errors and
    /// keeps the host alive instead of explicitly destroying it when the guest may still be a
    /// child. It covers clean unwinds only: Ctrl-C, `TerminateProcess`, and `panic = "abort"` skip
    /// `Drop`, and Windows then destroys the host HWND together with the cross-process guest child,
    /// so crosvm must be restarted. After `Drop` gives up, process shutdown can reclaim the host the
    /// same way; the harness reports that as a critical cleanup failure instead of claiming the
    /// guest was preserved.
    struct RestoreGuard {
        handle: isize,
        original_parent: Option<isize>,
        style: u32,
        ex_style: u32,
        rect: Rect,
        host_safe_to_destroy: Rc<Cell<bool>>,
        armed: bool,
    }

    impl RestoreGuard {
        fn new(
            handle: isize,
            original_parent: Option<isize>,
            style: u32,
            ex_style: u32,
            rect: Rect,
            host_safe_to_destroy: Rc<Cell<bool>>,
        ) -> Self {
            Self {
                handle,
                original_parent,
                style,
                ex_style,
                rect,
                host_safe_to_destroy,
                armed: false,
            }
        }

        fn arm(&mut self) {
            self.armed = true;
        }

        /// The documented detach order: `SetParent(NULL)` first, then clear `WS_CHILD`, then let the
        /// frame be recalculated. The guard stays armed until the whole sequence succeeds, so `Drop`
        /// can retry once if a step fails.
        fn restore(&mut self) -> Result<(), String> {
            if !self.armed {
                return Ok(());
            }
            GUEST_WINDOW.store(0, Ordering::Relaxed);
            win32_window::reparent(self.handle, self.original_parent)
                .map_err(|error| format!("detach: {error}"))?;
            win32_window::set_style_bits(self.handle, self.style, self.ex_style)
                .map_err(|error| format!("restore style: {error}"))?;
            win32_window::refresh_frame(self.handle)
                .map_err(|error| format!("refresh frame: {error}"))?;
            win32_window::move_window(
                self.handle,
                self.rect.left,
                self.rect.top,
                self.rect.width(),
                self.rect.height(),
            )
            .map_err(|error| format!("restore position: {error}"))?;
            self.host_safe_to_destroy.set(true);
            self.armed = false;
            Ok(())
        }
    }

    impl Drop for RestoreGuard {
        fn drop(&mut self) {
            if self.armed {
                if let Err(error) = self.restore() {
                    eprintln!(
                        "critical: cannot restore the guest window: {error}; process shutdown may still destroy the host HWND"
                    );
                }
            }
        }
    }

    fn attach(args: &Args) -> Result<(), String> {
        let mut host = HostWindow::create(args.width, args.height)?;
        record(
            "host",
            &[
                ("handle", host.handle.to_string()),
                ("width", args.width.to_string()),
                ("height", args.height.to_string()),
            ],
        );
        if let Ok(client) = host_client_rect(host.handle) {
            record(
                "host_client",
                &[
                    ("left", client.left.to_string()),
                    ("top", client.top.to_string()),
                    ("width", client.width().to_string()),
                    ("height", client.height().to_string()),
                ],
            );
        }

        let window = match args.handle {
            Some(handle) => win32_window::window_info(handle)
                .map_err(|error| format!("cannot read window {handle}: {error}"))?,
            None => attach_target(&args.pids)?
                .ok_or("no guest window to attach: none of the given pids owns a window")?,
        };
        // This process is about to restyle and reparent a foreign window. When the caller supplied
        // the expected owners, refuse a handle that does not belong to one of them, so a typo or a
        // recycled HWND cannot corrupt an unrelated application's window.
        if !args.pids.is_empty() && !args.pids.contains(&window.process_id) {
            return Err(format!(
                "refusing to attach window {}: it belongs to pid {}, not to any --pid",
                window.handle, window.process_id
            ));
        }
        record("guest_before", &window_fields(&window));
        let (guest_style, guest_ex_style) = win32_window::style_bits(window.handle)
            .map_err(|error| format!("guest style: {error}"))?;
        record(
            "guest_before_style",
            &[
                ("style", format!("0x{guest_style:08x}")),
                ("ex_style", format!("0x{guest_ex_style:08x}")),
                (
                    "parent",
                    format!("{:?}", win32_window::parent_of(window.handle)),
                ),
            ],
        );

        let mut guard = RestoreGuard::new(
            window.handle,
            win32_window::parent_of(window.handle),
            guest_style,
            guest_ex_style,
            window.rect,
            Rc::clone(&host.safe_to_destroy),
        );
        // Arm before the first mutation: a failed style write still needs the restore path, because
        // `set_style_bits` may already have changed one of the two style words.
        guard.arm();
        host.safe_to_destroy.set(false);
        let strip =
            WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
        let embedded_style = (guest_style & !strip) | WS_CHILD | WS_CLIPCHILDREN;
        win32_window::set_style_bits(window.handle, embedded_style, guest_ex_style)
            .map_err(|error| format!("set style: {error}"))?;
        // `SetWindowLongW` only writes cached data; without this the style does not take effect.
        win32_window::refresh_frame(window.handle)
            .map_err(|error| format!("refresh frame after style: {error}"))?;
        record(
            "guest_style_set",
            &[
                ("style", format!("0x{embedded_style:08x}")),
                ("refreshed", "true".to_owned()),
            ],
        );

        let started = Instant::now();
        let previous = win32_window::reparent(window.handle, Some(host.handle))
            .map_err(|error| format!("set parent: {error}"))?;
        let call_ms = started.elapsed().as_millis();
        GUEST_WINDOW.store(window.handle, Ordering::Relaxed);
        // Recalculate the frame once the window is a child, so the reported style is the one the
        // window system uses.
        win32_window::refresh_frame(window.handle)
            .map_err(|error| format!("refresh frame after attach: {error}"))?;

        let client = host_client_rect(host.handle)?;
        // A child window's `MoveWindow` coordinates are relative to the parent's client area, so the
        // guest goes to (0, 0) and takes the client size; `GetWindowRect` below still reports screen
        // pixels, which is what the fit check compares.
        win32_window::move_window(window.handle, 0, 0, client.width(), client.height())
            .map_err(|error| format!("place guest: {error}"))?;
        let fit = wait_until(Duration::from_secs(2), || {
            let current = win32_window::window_rect(window.handle).ok()?;
            if rect_distance(current, client) <= 2 {
                Some(current.width().to_string())
            } else {
                None
            }
        });
        record(
            "attach",
            &[
                ("previous_parent", format!("{previous:?}")),
                ("call_ms", call_ms.to_string()),
                ("total_ms", started.elapsed().as_millis().to_string()),
                (
                    "parent_now",
                    format!("{:?}", win32_window::parent_of(window.handle)),
                ),
                ("fits_client", fit.is_some().to_string()),
                (
                    "distance_px",
                    win32_window::window_rect(window.handle)
                        .map(|current| rect_distance(current, client).to_string())
                        .unwrap_or_else(|_| "unknown".to_owned()),
                ),
                (
                    "dpi",
                    win32_window::dpi_for_window(window.handle)
                        .map(|dpi| dpi.to_string())
                        .unwrap_or_else(|_| "unknown".to_owned()),
                ),
            ],
        );

        let (style_after, _) = win32_window::style_bits(window.handle)
            .map_err(|error| format!("style after: {error}"))?;
        record(
            "attach_style",
            &[
                ("style", format!("0x{style_after:08x}")),
                ("child", (style_after & WS_CHILD != 0).to_string()),
            ],
        );

        let started = Instant::now();
        let raised = win32_window::set_foreground(host.handle)
            .map_err(|error| format!("foreground host: {error}"))?;
        let focused = wait_until(Duration::from_secs(2), || {
            if win32_window::foreground_window() == Some(host.handle) {
                Some("true".to_owned())
            } else {
                None
            }
        });
        record(
            "attach_focus",
            &[
                ("api_ok", raised.to_string()),
                ("host_foreground", focused.is_some().to_string()),
                ("ms", started.elapsed().as_millis().to_string()),
            ],
        );
        record(
            "host_z_order",
            &[
                (
                    "previous_window",
                    win32_window::previous_z_order_window(host.handle)
                        .map(|window| window.map_or("none".to_owned(), |value| value.to_string()))
                        .unwrap_or_else(|error| format!("error:{error}")),
                ),
                (
                    "foreground_is_host",
                    (win32_window::foreground_window() == Some(host.handle)).to_string(),
                ),
            ],
        );

        let mut snap_error: Option<String> = None;
        if args.snap_test {
            let host_is_foreground = win32_window::foreground_window() == Some(host.handle);
            let (status, host_changed, guest_follows, host_rect, parent_is_host) =
                if !host_is_foreground {
                    ("skipped", "not-run", "not-run", None, "not-run")
                } else {
                    let original_host_rect = win32_window::window_rect(host.handle)
                        .map_err(|error| format!("read host before snap: {error}"))?;
                    // Ask the Windows shell to snap the foreground host left. The wait below pumps
                    // the host's queue so WM_SIZE is handled before guest geometry is checked.
                    // SAFETY: these calls synthesize keyboard events only; they pass no buffers.
                    unsafe {
                        keybd_event(VK_LWIN, 0, 0, 0);
                        keybd_event(VK_LEFT, 0, KEYEVENTF_EXTENDEDKEY, 0);
                        keybd_event(VK_LEFT, 0, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP, 0);
                        keybd_event(VK_LWIN, 0, KEYEVENTF_KEYUP, 0);
                    }
                    let changed_host = wait_until(Duration::from_secs(3), || {
                        let current = win32_window::window_rect(host.handle).ok()?;
                        if rect_distance(current, original_host_rect) > 2 {
                            Some(current)
                        } else {
                            None
                        }
                    });
                    let host_changed = if changed_host.is_some() {
                        "true"
                    } else {
                        "false"
                    };
                    let guest_followed = if changed_host.is_some() {
                        wait_until(Duration::from_secs(3), || {
                            let host_client = host_client_rect(host.handle).ok()?;
                            let guest_frame = win32_window::window_rect(window.handle).ok()?;
                            if rect_distance(guest_frame, host_client) <= 2 {
                                Some(())
                            } else {
                                None
                            }
                        })
                        .is_some()
                    } else {
                        false
                    };
                    let guest_follows = if changed_host.is_none() {
                        "not-run"
                    } else if guest_followed {
                        "true"
                    } else {
                        "false"
                    };
                    let parent_is_host =
                        win32_window::parent_of(window.handle) == Some(host.handle);
                    let host_rect = win32_window::window_rect(host.handle)
                        .map_err(|error| format!("read snapped host: {error}"))?;
                    (
                        "tested",
                        host_changed,
                        guest_follows,
                        Some(host_rect),
                        if parent_is_host { "true" } else { "false" },
                    )
                };
            record(
                "snap",
                &[
                    ("status", status.to_owned()),
                    ("host_foreground", host_is_foreground.to_string()),
                    ("host_changed", host_changed.to_owned()),
                    (
                        "host_left",
                        host_rect.map_or("not-run".to_owned(), |rect| rect.left.to_string()),
                    ),
                    (
                        "host_top",
                        host_rect.map_or("not-run".to_owned(), |rect| rect.top.to_string()),
                    ),
                    (
                        "host_width",
                        host_rect.map_or("not-run".to_owned(), |rect| rect.width().to_string()),
                    ),
                    (
                        "host_height",
                        host_rect.map_or("not-run".to_owned(), |rect| rect.height().to_string()),
                    ),
                    ("guest_follows", guest_follows.to_owned()),
                    ("parent_is_host", parent_is_host.to_owned()),
                ],
            );
            if status == "skipped" {
                // Keep the record stream complete: the detach still happens below, and the error is
                // returned after the guest has been restored.
                snap_error = Some(
                    "snap probe requested but the host did not become foreground; guest was restored"
                        .to_owned(),
                );
            }
        }

        // Resizing the host must drag the guest with it.
        for (index, (width, height)) in [(768, 700), (1280, 720)].iter().enumerate() {
            let started = Instant::now();
            win32_window::move_window(host.handle, 80, 80, *width, *height)
                .map_err(|error| format!("resize host: {error}"))?;
            let expected = host_client_rect(host.handle)?;
            let followed = wait_until(Duration::from_secs(2), || {
                let guest_frame = win32_window::window_rect(window.handle).ok()?;
                if rect_distance(guest_frame, expected) <= 2 {
                    Some("true".to_owned())
                } else {
                    None
                }
            });
            record(
                "host_resize",
                &[
                    ("step", (index + 1).to_string()),
                    ("target", format!("{width}x{height}")),
                    ("guest_followed", followed.is_some().to_string()),
                    ("ms", started.elapsed().as_millis().to_string()),
                ],
            );
        }

        if args.input_test {
            // Synthesized input goes to whatever holds the foreground, not to `host.handle`. Re-check
            // it right before injecting, or the click and DPAD presses would land in another window
            // while the records still claim the guest received them.
            if win32_window::foreground_window() != Some(host.handle) {
                record(
                    "input",
                    &[
                        ("status", "skipped".to_owned()),
                        ("reason", "host is not the foreground window".to_owned()),
                    ],
                );
            } else {
                let client = host_client_rect(host.handle)?;
                let center_x = client.left.saturating_add(client.width() / 2);
                let center_y = client.top.saturating_add(client.height() / 2);
                // SAFETY: the calls only move the cursor and synthesize an input event; no memory is
                // passed across the boundary.
                let moved = unsafe { SetCursorPos(center_x, center_y) };
                if moved == 0 {
                    // Clicking now would hit wherever the cursor actually is while the record claimed
                    // the guest centre, so the sample is dropped instead.
                    record(
                        "input",
                        &[
                            ("status", "skipped".to_owned()),
                            ("reason", "SetCursorPos was refused".to_owned()),
                        ],
                    );
                } else {
                    // SAFETY: the calls only synthesize an input event; no memory is passed.
                    unsafe {
                        mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
                        mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
                    }
                    record(
                        "input_click",
                        &[("x", center_x.to_string()), ("y", center_y.to_string())],
                    );
                    std::thread::sleep(Duration::from_millis(300));
                }
            }
        }

        record("hold_begin", &[("ms", args.hold_ms.to_string())]);
        if args.show {
            // Forces the HWND visible. The guest window stays hidden because this crosvm pin never calls
            // `ShowWindow` on it; whether pixels appear after this is exactly what the capture checks.
            // SAFETY: `window.handle` names a live window; `SW_SHOW` only changes visibility.
            let shown = unsafe { ShowWindow(window.handle as Handle, SW_SHOW) };
            record("show", &[("previous_visible", (shown != 0).to_string())]);
            pump();
        }
        let until = Instant::now() + Duration::from_millis(args.hold_ms);
        while Instant::now() < until {
            pump();
            std::thread::sleep(Duration::from_millis(5));
        }

        if args.input_test {
            if win32_window::foreground_window() != Some(host.handle) {
                record(
                    "input_keys",
                    &[
                        ("status", "skipped".to_owned()),
                        ("reason", "host is not the foreground window".to_owned()),
                    ],
                );
            } else {
                // Two DPAD_down presses; the caller compares guest screenshots before and after.
                // SAFETY: the calls only synthesize key events for the current input desktop.
                unsafe {
                    keybd_event(VK_DOWN, 0, 0, 0);
                    keybd_event(VK_DOWN, 0, KEYEVENTF_KEYUP, 0);
                    keybd_event(VK_DOWN, 0, 0, 0);
                    keybd_event(VK_DOWN, 0, KEYEVENTF_KEYUP, 0);
                }
                record("input_keys", &[("vk_down", "2".to_owned())]);
                std::thread::sleep(Duration::from_millis(800));
            }
        }

        let detach_started = Instant::now();
        let restored = guard.restore();
        if let Err(error) = &restored {
            eprintln!("warning: detach failed; the guard will retry during cleanup: {error}");
        }
        restored?;
        let detach_ms = detach_started.elapsed().as_millis();
        let (restored_style, _) = win32_window::style_bits(window.handle)
            .map_err(|error| format!("style restored: {error}"))?;
        record(
            "detach",
            &[
                ("ms", detach_ms.to_string()),
                (
                    "parent_now",
                    format!("{:?}", win32_window::parent_of(window.handle)),
                ),
                (
                    "style_restored",
                    (restored_style == guest_style).to_string(),
                ),
                (
                    "still_alive",
                    win32_window::is_window(window.handle).to_string(),
                ),
            ],
        );

        host.destroy();
        record("host_destroyed", &[("handle", host.handle.to_string())]);
        if let Some(error) = snap_error {
            return Err(error);
        }
        Ok(())
    }

    fn run_gone(args: &Args) -> Result<(), String> {
        let handle = args.handle.ok_or("gone needs --handle")?;
        let alive = win32_window::is_window(handle);
        record(
            "gone",
            &[
                ("handle", handle.to_string()),
                ("gone", (!alive).to_string()),
            ],
        );
        if alive {
            return Err(format!("window {handle} is still alive"));
        }
        Ok(())
    }

    fn run() -> Result<(), String> {
        let args = parse_args()?;
        match args.mode.as_str() {
            "probe" => run_probe(&args),
            "watch" => run_watch(&args),
            "baseline" => run_baseline(&args),
            "attach" => attach(&args),
            "gone" => run_gone(&args),
            other => Err(format!("unknown mode {other}")),
        }
    }

    pub fn entry() -> ExitCode {
        match run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        }
    }
} // mod spike

#[cfg(windows)]
fn main() -> ExitCode {
    spike::entry()
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("the ADR-0007 harness is Windows only");
    ExitCode::FAILURE
}
