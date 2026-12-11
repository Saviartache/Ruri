use super::display::Display;
use crate::geometry::Rect;
use ruri_plugin_sdk::{RpcError, tr};
use std::collections::BTreeMap;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(super) struct Window {
    hwnd: HWND,
    pid: u32,
    pub display: usize,
    pub bounds: Rect,
}

fn failed() -> RpcError {
    RpcError::new(tr(
        "Cannot manage this window. Check its permissions and state.",
        "Не удалось изменить окно. Проверьте права доступа и состояние окна.",
    ))
}

fn shell_surface(hwnd: HWND) -> bool {
    let mut class = [0u8; 64];
    let len = unsafe { GetClassNameA(hwnd, class.as_mut_ptr(), class.len() as i32) };
    len == 0
        || matches!(
            &class[..len as usize],
            b"Shell_TrayWnd" | b"Shell_SecondaryTrayWnd" | b"WorkerW" | b"Progman"
        )
}

fn cloaked(hwnd: HWND) -> bool {
    let mut value = 0u32;
    let result = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&mut value as *mut u32).cast(),
            size_of::<u32>() as u32,
        )
    };
    result >= 0 && value != 0
}

fn bounds(hwnd: HWND) -> Result<(Rect, Rect), RpcError> {
    let mut outer = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut outer) } == 0 {
        return Err(failed());
    }
    let mut frame = RECT::default();
    let result = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut frame as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        )
    };
    if result < 0 {
        frame = outer;
    }
    Ok((outer.into(), frame.into()))
}

impl Window {
    pub fn read(hwnd: HWND, screens: &[Display]) -> Result<Self, RpcError> {
        let mut pid = 0;
        if hwnd.is_null()
            || unsafe {
                IsWindowVisible(hwnd) == 0
                    || GetAncestor(hwnd, GA_ROOT) != hwnd
                    || hwnd == GetShellWindow()
                    || hwnd == GetDesktopWindow()
                    || GetWindowThreadProcessId(hwnd, &mut pid) == 0
                    || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
                    || IsHungAppWindow(hwnd) != 0
            }
            || shell_surface(hwnd)
            || cloaked(hwnd)
        {
            return Err(RpcError::new(tr(
                "Select a regular application window first",
                "Сначала выберите обычное окно приложения",
            )));
        }
        Ok(Self {
            hwnd,
            pid,
            display: Display::index(screens, hwnd)?,
            bounds: bounds(hwnd)?.1,
        })
    }

    pub fn app(&self) -> Option<String> {
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, self.pid) };
        if handle.is_null() {
            return None;
        }
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut len) };
        unsafe { CloseHandle(handle) };
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16(&path[..len as usize]).ok()?;
        let name = path.rsplit('\\').next()?.to_lowercase();
        (name != "ruri.exe").then_some(name)
    }

    pub fn minimize(&self) -> Result<(), RpcError> {
        self.show(SW_MINIMIZE)
    }

    fn show(&self, state: SHOW_WINDOW_CMD) -> Result<(), RpcError> {
        (unsafe { ShowWindowAsync(self.hwnd, state) } != 0)
            .then_some(())
            .ok_or_else(failed)
    }

    fn position(&self, r: Rect) -> Result<(), RpcError> {
        if unsafe { IsZoomed(self.hwnd) != 0 || IsIconic(self.hwnd) != 0 } {
            let result = unsafe {
                SendMessageTimeoutW(
                    self.hwnd,
                    WM_SYSCOMMAND,
                    SC_RESTORE as usize,
                    0,
                    SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                    150,
                    null_mut(),
                )
            };
            if result == 0 {
                return Err(failed());
            }
        }
        // The resize border is invisible. Align visible frames with the requested gap.
        let (outer, frame) = bounds(self.hwnd)?;
        let ok = unsafe {
            SetWindowPos(
                self.hwnd,
                null_mut(),
                r.x + outer.x - frame.x,
                r.y + outer.y - frame.y,
                r.w + outer.w - frame.w,
                r.h + outer.h - frame.h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            )
        };
        (ok != 0).then_some(()).ok_or_else(failed)
    }
}

#[derive(Default)]
pub(super) struct History(BTreeMap<(usize, u32), WINDOWPLACEMENT>);

impl History {
    pub fn apply(&mut self, win: &Window, area: Option<Rect>) -> Result<(), RpcError> {
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        if unsafe { GetWindowPlacement(win.hwnd, &mut placement) } == 0 {
            return Err(failed());
        }
        if let Some(area) = area {
            win.position(area)?;
        } else {
            win.show(SW_MAXIMIZE)?;
        }
        let key = (win.hwnd as usize, win.pid);
        if self.0.len() >= 128 && !self.0.contains_key(&key) {
            self.0.pop_first();
        }
        self.0.entry(key).or_insert(placement);
        Ok(())
    }

    pub fn restore(&mut self, win: &Window) -> Result<(), RpcError> {
        let key = (win.hwnd as usize, win.pid);
        let Some(mut placement) = self.0.get(&key).copied() else {
            return win.show(SW_RESTORE);
        };
        placement.flags |= WPF_ASYNCWINDOWPLACEMENT;
        if unsafe { SetWindowPlacement(win.hwnd, &placement) } == 0 {
            return Err(failed());
        }
        self.0.remove(&key);
        Ok(())
    }
}
