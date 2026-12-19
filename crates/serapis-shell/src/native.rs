//! Platform bridge for moving crosvm scanout windows into shell-owned windows.

#[cfg(windows)]
mod imp {
    use std::io;

    use serapis_vmm_control::win32_window::{
        AttachedWindow, activate_window as win32_activate_window, attach_window, client_rect,
        find_unique_by_title, focus_child as win32_focus_child,
        foreground_window as win32_foreground_window, guest_windows_by_area,
        hide_window as win32_hide_window, move_window, windows_for_process,
        windows_with_class_prefix,
    };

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

    pub fn attach(title: &str, guest: isize) -> io::Result<Attachment> {
        let shell_windows = windows_for_process(std::process::id())?;
        let host = find_unique_by_title(&shell_windows, title)?.handle;
        let bounds = client_rect(host)?;
        let inner = attach_window(guest, host, bounds)?;
        Ok(Attachment {
            inner,
            host_window: host,
            guest_window: guest,
        })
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

    pub fn guest_windows() -> io::Result<Vec<isize>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "window embedding is implemented for Windows only",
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

    pub fn attach(_title: &str, _guest: isize) -> io::Result<Attachment> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "window embedding is implemented for Windows only",
        ))
    }
}

pub use imp::{
    Attachment, activate_window, attach, client_size, focus_child, foreground_window,
    guest_windows, hide_window, resize_child,
};
