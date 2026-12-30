//! Platform bridge for moving crosvm scanout windows into shell-owned windows.

#[cfg(windows)]
mod imp {
    use std::io;

    use serapis_vmm_control::win32_window::{
        AttachedWindow, OwnedIcon, activate_window as win32_activate_window,
        allow_window_close as win32_allow_window_close, attach_window, client_rect,
        create_task_window as win32_create_task_window,
        destroy_task_window as win32_destroy_task_window,
        disable_close_button as win32_disable_close_button, find_unique_by_title,
        focus_child as win32_focus_child, foreground_window as win32_foreground_window,
        guest_windows_by_area, hide_guest_windows as win32_hide_guest_windows,
        hide_window as win32_hide_window, move_window, post_swipe_up as win32_post_swipe_up,
        prevent_window_close as win32_prevent_window_close,
        set_app_user_model_id as win32_set_app_id, set_foreground as win32_set_foreground,
        set_window_icon as win32_set_window_icon, set_window_title as win32_set_window_title,
        show_window as win32_show_window,
        take_task_window_close_requests as win32_take_task_window_close_requests,
        take_window_close_requests as win32_take_window_close_requests, task_app_user_model_id,
        windows_for_process, windows_with_class_prefix,
    };

    /// An icon owned by one task window; clear it before that window is destroyed.
    pub type IconHandle = OwnedIcon;

    /// Gives the management window the explicit `Serapis.Launcher` taskbar identity.
    pub fn set_launcher_app_user_model_id() -> io::Result<()> {
        let windows = windows_for_process(std::process::id())?;
        let main = find_unique_by_title(&windows, crate::launcher::LAUNCHER_WINDOW_TITLE)?;
        win32_set_app_id(main.handle, crate::launcher::LAUNCHER_APP_USER_MODEL_ID)
    }

    pub fn set_window_icon(
        host: isize,
        bgra: &[u8],
        width: u32,
        height: u32,
    ) -> io::Result<IconHandle> {
        win32_set_window_icon(host, bgra, width, height)
    }

    pub fn clear_window_icon(icon: IconHandle) -> io::Result<()> {
        icon.clear()
    }

    /// Gives the task window its own `Serapis.App.<package>` taskbar identity.
    pub fn set_app_user_model_id(host: isize, package: &str) -> io::Result<()> {
        let app_id = task_app_user_model_id(package)?;
        win32_set_app_id(host, &app_id)
    }

    /// A live attachment that restores the crosvm window when dropped explicitly.
    #[derive(Debug)]
    pub struct Attachment {
        inner: AttachedWindow,
        pub host_window: isize,
        pub guest_window: isize,
    }

    impl Attachment {
        pub fn detach(self) -> io::Result<()> {
            self.inner.detach()
        }
    }

    pub fn guest_windows() -> io::Result<Vec<isize>> {
        let crosvm_windows = windows_with_class_prefix("CROSVM")?;
        guest_windows_by_area(&crosvm_windows)
    }

    pub fn hide_guest_windows() -> io::Result<usize> {
        win32_hide_guest_windows()
    }

    pub fn foreground_window() -> Option<isize> {
        win32_foreground_window()
    }

    pub fn focus_child(child: isize) -> io::Result<()> {
        win32_focus_child(child)
    }

    pub fn activate_window(host: isize, child: isize) -> io::Result<()> {
        win32_activate_window(host, child)
    }

    pub fn client_size(host: isize) -> io::Result<(i32, i32)> {
        let rect = client_rect(host)?;
        Ok((rect.width(), rect.height()))
    }

    pub fn resize_child(guest: isize, width: i32, height: i32) -> io::Result<()> {
        move_window(guest, 0, 0, width, height)
    }

    pub fn hide_window(guest: isize) -> io::Result<()> {
        win32_hide_window(guest)
    }

    pub fn show_window(handle: isize) -> io::Result<()> {
        win32_show_window(handle)
    }

    pub fn set_foreground(handle: isize) -> io::Result<bool> {
        win32_set_foreground(handle)
    }

    pub fn disable_close_button(handle: isize) -> io::Result<()> {
        win32_disable_close_button(handle)
    }

    pub fn prevent_window_close(handle: isize) -> io::Result<()> {
        win32_prevent_window_close(handle)
    }

    pub fn allow_window_close(handle: isize) -> io::Result<()> {
        win32_allow_window_close(handle)
    }

    pub fn attach(host: isize, guest: isize) -> io::Result<Attachment> {
        let bounds = client_rect(host)?;
        let inner = attach_window(guest, host, bounds)?;
        Ok(Attachment {
            inner,
            host_window: host,
            guest_window: guest,
        })
    }

    pub fn set_window_title(host: isize, title: &str) -> io::Result<()> {
        win32_set_window_title(host, title)
    }

    pub fn swipe_up(handle: isize) -> io::Result<()> {
        win32_post_swipe_up(handle)
    }

    pub fn create_task_window(title: &str, width: i32, height: i32) -> io::Result<isize> {
        win32_create_task_window(title, width, height)
    }

    pub fn destroy_task_window(handle: isize) -> io::Result<()> {
        win32_destroy_task_window(handle)
    }

    pub fn take_task_window_close_requests() -> Vec<isize> {
        win32_take_task_window_close_requests()
    }

    pub fn take_window_close_requests() -> Vec<isize> {
        win32_take_window_close_requests()
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io;

    #[derive(Debug)]
    pub struct Attachment {
        pub host_window: isize,
        pub guest_window: isize,
    }

    impl Attachment {
        pub fn detach(self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Taskbar icons are a Windows-only capability; this stub keeps the type available.
    #[derive(Debug)]
    pub struct IconHandle;

    impl IconHandle {
        pub fn clear(self) -> io::Result<()> {
            Ok(())
        }
    }

    pub fn set_window_icon(
        _host: isize,
        _bgra: &[u8],
        _width: u32,
        _height: u32,
    ) -> io::Result<IconHandle> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "taskbar icons are implemented for Windows only",
        ))
    }

    pub fn clear_window_icon(icon: IconHandle) -> io::Result<()> {
        icon.clear()
    }

    pub fn set_app_user_model_id(_host: isize, _package: &str) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "taskbar identities are implemented for Windows only",
        ))
    }

    pub fn set_launcher_app_user_model_id() -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "launcher taskbar identities are implemented for Windows only",
        ))
    }

    pub fn guest_windows() -> io::Result<Vec<isize>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "window embedding is implemented for Windows only",
        ))
    }

    pub fn hide_guest_windows() -> io::Result<usize> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "window hiding is implemented for Windows only",
        ))
    }

    pub fn foreground_window() -> Option<isize> {
        None
    }

    pub fn focus_child(_child: isize) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "window focus is implemented for Windows only",
        ))
    }

    pub fn activate_window(_host: isize, _child: isize) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "window focus is implemented for Windows only",
        ))
    }

    pub fn client_size(_host: isize) -> io::Result<(i32, i32)> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "window client size is implemented for Windows only",
        ))
    }

    pub fn resize_child(_guest: isize, _width: i32, _height: i32) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "window resize is implemented for Windows only",
        ))
    }

    pub fn hide_window(_guest: isize) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "window hiding is implemented for Windows only",
        ))
    }

    pub fn show_window(_handle: isize) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "window showing is implemented for Windows only",
        ))
    }

    pub fn set_foreground(_handle: isize) -> io::Result<bool> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "window focus is implemented for Windows only",
        ))
    }

    pub fn disable_close_button(_handle: isize) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "window frame styles are implemented for Windows only",
        ))
    }

    pub fn prevent_window_close(_handle: isize) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "window close guards are implemented for Windows only",
        ))
    }

    pub fn allow_window_close(_handle: isize) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "window close guards are implemented for Windows only",
        ))
    }

    pub fn attach(_host: isize, _guest: isize) -> io::Result<Attachment> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "window embedding is implemented for Windows only",
        ))
    }

    pub fn set_window_title(_host: isize, _title: &str) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "task window titles are implemented for Windows only",
        ))
    }

    pub fn swipe_up(_handle: isize) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "guest unlock swipes are implemented for Windows only",
        ))
    }

    pub fn create_task_window(_title: &str, _width: i32, _height: i32) -> io::Result<isize> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "task host windows are implemented for Windows only",
        ))
    }

    pub fn destroy_task_window(_handle: isize) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "task host windows are implemented for Windows only",
        ))
    }

    pub fn take_task_window_close_requests() -> Vec<isize> {
        Vec::new()
    }

    pub fn take_window_close_requests() -> Vec<isize> {
        Vec::new()
    }
}

pub use imp::{
    Attachment, IconHandle, activate_window, allow_window_close, attach, clear_window_icon,
    client_size, create_task_window, destroy_task_window, disable_close_button, focus_child,
    foreground_window, guest_windows, hide_guest_windows, hide_window, prevent_window_close,
    resize_child, set_app_user_model_id, set_foreground, set_launcher_app_user_model_id,
    set_window_icon, set_window_title, show_window, swipe_up, take_task_window_close_requests,
    take_window_close_requests,
};
