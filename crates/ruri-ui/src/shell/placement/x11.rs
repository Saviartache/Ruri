use super::{RawWindowHandle, Size, centered, window};
use window::raw_window_handle::RawDisplayHandle;
use x11_dl::{xlib, xrandr};

pub(super) fn place(window: &dyn window::Window, size: Size, scale: f32) -> Option<()> {
    let RawWindowHandle::Xlib(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    let RawDisplayHandle::Xlib(display) = window.display_handle().ok()?.as_raw() else {
        return None;
    };
    let x = xlib::Xlib::open().ok()?;
    let dpy = display.display?.cast::<xlib::Display>().as_ptr();
    let (mut left, mut top, mut child) = (0, 0, 0);
    // SAFETY: both Xlib handles belong to this window and stay live for window::run.
    let root = unsafe { (x.XRootWindow)(dpy, display.screen) };
    // SAFETY: all out-pointers are valid and the root is from the same display.
    let translated = unsafe {
        (x.XTranslateCoordinates)(
            dpy,
            handle.window,
            root,
            0,
            0,
            &mut left,
            &mut top,
            &mut child,
        )
    };
    if translated == 0 {
        return None;
    }
    let width = (size.width * scale).round() as i32;
    let height = (size.height * scale).round() as i32;
    let (x0, y0, w, h) = monitor_at(dpy, root, left + width / 2, top + height / 2)?;
    let axis = |origin: i32, span: i32, length: i32| {
        centered(origin.into(), span.into(), length.into()).round() as i32
    };
    let target_x = axis(x0, w, width);
    let target_y = axis(y0, h, height);
    if target_x != left || target_y != top {
        // SAFETY: the display and window are still borrowed by this callback.
        unsafe {
            (x.XMoveWindow)(dpy, handle.window, target_x, target_y);
            (x.XFlush)(dpy);
        }
    }
    Some(())
}

fn monitor_at(
    display: *mut xlib::Display,
    root: xlib::Window,
    x: i32,
    y: i32,
) -> Option<(i32, i32, i32, i32)> {
    let randr = xrandr::Xrandr::open().ok()?;
    let (mut major, mut minor, mut count) = (0, 0, 0);
    // SAFETY: the display is live throughout window::run. XRRGetMonitors
    // requires RandR 1.5 and owns the returned array until XRRFreeMonitors.
    unsafe {
        if (randr.XRRQueryVersion)(display, &mut major, &mut minor) == 0 || (major, minor) < (1, 5)
        {
            return None;
        }
        let ptr = (randr.XRRGetMonitors)(display, root, 1, &mut count);
        if ptr.is_null() {
            return None;
        }
        let monitors = std::slice::from_raw_parts(ptr, count.max(0) as usize);
        let current = monitors
            .iter()
            .find(|m| (m.x..m.x + m.width).contains(&x) && (m.y..m.y + m.height).contains(&y));
        let selected = current
            .or_else(|| monitors.iter().find(|m| m.primary != 0))
            .or_else(|| monitors.first())
            .map(|m| (m.x, m.y, m.width, m.height));
        (randr.XRRFreeMonitors)(ptr);
        selected
    }
}
