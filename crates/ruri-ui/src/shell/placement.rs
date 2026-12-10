//! Iced exposes the monitor size but not its desktop offset. Keep both
//! measurements in the same native coordinate space, including on mixed DPI.
use super::{Message, Size, Task, window};
use window::raw_window_handle::RawWindowHandle;

#[cfg(target_os = "linux")]
mod x11;

impl super::Window {
    #[cfg(not(target_os = "linux"))]
    pub(super) fn center(&mut self, id: window::Id, _: Size) -> Task<Message> {
        window::run(id, |window| {
            if place(window).is_none() {
                eprintln!("Could not center the launcher window");
            }
        })
        .discard()
    }

    #[cfg(target_os = "linux")]
    pub(super) fn center(&mut self, id: window::Id, size: Size) -> Task<Message> {
        if ruri_platform::wayland() {
            return Task::none();
        }
        // X11 may report old dimensions until ConfigureNotify. Cancel any
        // pending scale query when another transition supersedes its target.
        let (task, handle) = window::scale_factor(id)
            .then(move |scale| {
                window::run(id, move |window| {
                    if x11::place(window, size, scale).is_none() {
                        eprintln!("Could not center the launcher window");
                    }
                })
            })
            .discard()
            .abortable();
        self.centering = Some(handle.abort_on_drop());
        task
    }
}

fn centered(origin: f64, span: f64, length: f64) -> f64 {
    origin + (span - length).max(0.0) / 2.0
}

#[cfg(target_os = "macos")]
fn place(window: &dyn window::Window) -> Option<()> {
    use objc2_app_kit::NSView;

    let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    // SAFETY: window::run lends the live AppKit view on the main thread.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let native = view.window()?;
    let screen = native.screen()?.frame();
    let frame = native.frame();
    let mut origin = screen.origin;
    origin.x = centered(origin.x, screen.size.width, frame.size.width);
    origin.y = centered(origin.y, screen.size.height, frame.size.height);
    if origin != frame.origin {
        native.setFrameOrigin(origin);
    }
    Some(())
}

#[cfg(windows)]
fn place(window: &dyn window::Window) -> Option<()> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    };

    let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    let hwnd = handle.hwnd.get() as *mut _;
    let mut bounds = RECT::default();
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: the HWND is borrowed only for this callback. Both out-pointers
    // refer to writable structures of the size expected by the native APIs.
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(monitor, &mut info) == 0 || GetWindowRect(hwnd, &mut bounds) == 0 {
            return None;
        }
    }
    let screen = info.rcMonitor;
    let axis = |start: i32, end: i32, length: i32| {
        centered(start.into(), (end - start).into(), length.into()).round() as i32
    };
    let x = axis(screen.left, screen.right, bounds.right - bounds.left);
    let y = axis(screen.top, screen.bottom, bounds.bottom - bounds.top);
    if x == bounds.left && y == bounds.top {
        return Some(());
    }
    let flags = SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER;
    // SAFETY: the HWND is still live. SWP_NOZORDER ignores the null insert-after handle.
    let moved = unsafe { SetWindowPos(hwnd, std::ptr::null_mut(), x, y, 0, 0, flags) };
    (moved != 0).then_some(())
}

#[cfg(test)]
#[path = "../../tests/placement/mod.rs"]
mod tests;
