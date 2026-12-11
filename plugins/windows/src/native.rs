#[cfg(windows)]
mod display;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod window;

use crate::geometry::{Options, Rect};
use crate::layouts::{Entry, Slot, UNITS};
#[cfg(windows)]
use display::{Display, Dpi};
use ruri_plugin_sdk::{Language, Outcome, RpcError, language, tr};
#[cfg(unix)]
pub(crate) use unix::Desktop;
#[cfg(unix)]
use unix::History;
#[cfg(windows)]
use window::{History, Window};
#[cfg(windows)]
use windows_sys::Win32::Foundation::HWND;
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Default)]
pub(crate) struct Manager {
    pub options: Options,
    history: History,
}

#[cfg(windows)]
pub(crate) struct Desktop {
    displays: Vec<Display>,
    _dpi: Dpi,
}

impl Desktop {
    #[cfg(windows)]
    pub fn new(manager: &Manager) -> Result<Self, RpcError> {
        let dpi = Dpi::physical_pixels();
        let displays = Display::all(manager.options.taskbar)?;
        Ok(Self {
            displays,
            _dpi: dpi,
        })
    }

    #[cfg(windows)]
    fn windows(&self) -> Result<Vec<(String, Window)>, RpcError> {
        let mut handles = Vec::with_capacity(64);
        let data = (&mut handles as *mut Vec<HWND>) as isize;
        if unsafe { EnumWindows(Some(collect), data) } == 0 {
            return Err(RpcError::new(tr(
                "Cannot list Windows applications",
                "Не удалось получить список приложений Windows",
            )));
        }
        Ok(handles
            .into_iter()
            .filter_map(|h| Window::read(h, &self.displays).ok())
            .filter_map(|w| Some((w.app()?, w)))
            .collect())
    }

    pub fn capture(&self) -> Result<Vec<Slot>, RpcError> {
        let windows = self.windows()?;
        if !(1..=64).contains(&windows.len()) {
            return Err(RpcError::new(tr(
                "A layout requires 1 to 64 visible windows",
                "Для макета требуется от 1 до 64 видимых окон",
            )));
        }
        Ok(windows
            .into_iter()
            .map(|(app, window)| {
                let display = window.display;
                let bounds = window.bounds.project(self.displays[display].area, UNITS);
                Slot {
                    app,
                    display,
                    bounds,
                }
            })
            .collect())
    }

    #[cfg(windows)]
    fn target(&self, handle: Option<u64>) -> Result<Window, RpcError> {
        Window::read(handle.unwrap_or_default() as HWND, &self.displays)
    }

    pub fn bounds(&self, handle: Option<u64>) -> Result<Rect, RpcError> {
        Ok(self.target(handle)?.bounds)
    }

    pub fn manual(
        &self,
        manager: &mut Manager,
        handle: Option<u64>,
        rect: Rect,
    ) -> Result<Outcome, RpcError> {
        let w = self.target(handle)?;
        let rect = rect.fit(self.displays[w.display].area);
        manager.history.apply(&w, Some(rect))?;
        Ok(Outcome::None)
    }

    pub fn apply(
        &self,
        manager: &mut Manager,
        handle: Option<u64>,
        entry: &Entry,
    ) -> Result<Outcome, RpcError> {
        let slots = match entry {
            Entry::Layout(slots) => slots,
            Entry::Command(rect) => {
                let w = self.target(handle)?;
                let target = rect.project(UNITS, self.displays[w.display].area);
                manager.history.apply(&w, Some(target))?;
                return Ok(Outcome::None);
            }
        };
        let mut windows = self.windows()?;
        let mut applied = 0;
        for slot in slots {
            let Some(i) = windows
                .iter()
                .position(|(app, _)| app.eq_ignore_ascii_case(&slot.app))
            else {
                continue;
            };
            let (_, w) = windows.remove(i);
            let screen = self
                .displays
                .get(slot.display)
                .unwrap_or(&self.displays[w.display]);
            let rect = slot.bounds.project(UNITS, screen.area);
            if manager.history.apply(&w, Some(rect)).is_ok() {
                applied += 1;
            }
        }
        if applied != slots.len() {
            let total = slots.len();
            return Ok(Outcome::Notification(if language() == Language::Ru {
                format!("Макет применён к {applied} из {total} окон · остальные недоступны")
            } else {
                format!("Applied {applied} of {total} windows · others unavailable")
            }));
        }
        Ok(Outcome::None)
    }

    pub fn run(
        &self,
        manager: &mut Manager,
        handle: Option<u64>,
        id: &str,
    ) -> Result<Outcome, RpcError> {
        let w = self.target(handle)?;
        let screen = &self.displays[w.display];
        let history = &mut manager.history;
        match id {
            "restore" => history.restore(&w)?,
            "minimize" => w.minimize()?,
            "minimize_display" => {
                for (_, other) in self.windows()? {
                    if other.display == w.display {
                        other.minimize()?;
                    }
                }
            }
            "maximize" => history.apply(&w, None)?,
            "fullscreen" if w.bounds == screen.full => history.restore(&w)?,
            "fullscreen" => history.apply(&w, Some(screen.full))?,
            "next_display" | "previous_display" => {
                let count = self.displays.len();
                if count < 2 {
                    return Err(RpcError::new(tr(
                        "Connect another display first",
                        "Сначала подключите ещё один монитор",
                    )));
                }
                let delta = if id == "next_display" { 1 } else { count - 1 };
                let other = &self.displays[(w.display + delta) % count];
                history.apply(&w, Some(w.bounds.project(screen.area, other.area)))?;
            }
            _ => {
                let area = manager
                    .options
                    .place(id, screen.area, w.bounds)
                    .ok_or_else(|| {
                        RpcError::new(tr("Unknown window action", "Неизвестное действие с окном"))
                    })?;
                history.apply(&w, Some(area))?;
            }
        }
        Ok(Outcome::None)
    }
}

#[cfg(windows)]
unsafe extern "system" fn collect(hwnd: HWND, data: isize) -> i32 {
    // EnumWindows calls synchronously, with exclusive access to the caller's vector.
    let handles = unsafe { &mut *(data as *mut Vec<HWND>) };
    if handles.len() < 256
        && unsafe {
            IsWindowVisible(hwnd) != 0
                && IsIconic(hwnd) == 0
                && GetWindow(hwnd, GW_OWNER).is_null()
                && GetWindowTextLengthW(hwnd) > 0
                && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION != 0
        }
    {
        handles.push(hwnd);
    }
    1
}
