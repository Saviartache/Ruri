use crate::geometry::Rect;
use ruri_plugin_sdk::{RpcError, tr};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::*;

pub(super) struct Dpi(DPI_AWARENESS_CONTEXT);

impl Dpi {
    pub fn physical_pixels() -> Self {
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for Dpi {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

impl From<RECT> for Rect {
    fn from(r: RECT) -> Self {
        Self {
            x: r.left,
            y: r.top,
            w: r.right - r.left,
            h: r.bottom - r.top,
        }
    }
}

pub(super) struct Display {
    id: HMONITOR,
    pub full: Rect,
    pub area: Rect,
}

impl Display {
    fn read(id: HMONITOR, taskbar: bool) -> Option<Self> {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(id, &mut info) } == 0 {
            return None;
        }
        let full = Rect::from(info.rcMonitor);
        let area = if taskbar { info.rcWork.into() } else { full };
        (area.w > 0 && area.h > 0).then_some(Self { id, full, area })
    }

    pub fn all(taskbar: bool) -> Result<Vec<Self>, RpcError> {
        let mut ids = Vec::<HMONITOR>::with_capacity(4);
        // The callback cannot outlive this synchronous enumeration.
        let param = (&mut ids as *mut Vec<HMONITOR>) as isize;
        if unsafe { EnumDisplayMonitors(null_mut(), null(), Some(collect), param) } == 0 {
            return Err(RpcError::new(tr(
                "Cannot list Windows displays",
                "Не удалось получить список мониторов Windows",
            )));
        }
        let mut displays: Vec<_> = ids
            .into_iter()
            .filter_map(|h| Self::read(h, taskbar))
            .collect();
        displays.sort_by_key(|d| (d.full.x, d.full.y));
        Ok(displays)
    }

    pub fn index(displays: &[Self], hwnd: HWND) -> Result<usize, RpcError> {
        let id = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        displays.iter().position(|d| d.id == id).ok_or_else(|| {
            RpcError::new(tr(
                "Display no longer available",
                "Монитор больше недоступен",
            ))
        })
    }
}

unsafe extern "system" fn collect(id: HMONITOR, _: HDC, _: *mut RECT, data: isize) -> i32 {
    let ids = unsafe { &mut *(data as *mut Vec<HMONITOR>) };
    if ids.len() < 32 {
        ids.push(id);
    }
    1
}
