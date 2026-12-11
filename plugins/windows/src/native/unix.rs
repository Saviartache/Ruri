use crate::geometry::Rect;
use ruri_plugin_sdk::{RpcError, tr};
use std::collections::BTreeMap;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
use linux::Native;
#[cfg(target_os = "macos")]
use macos::Native;

fn launcher(pid: u64) -> bool {
    rustix::process::getppid().is_some_and(|p| p.as_raw_nonzero().get() as u64 == pid)
}

#[derive(Clone, Copy)]
pub(crate) struct Display {
    pub(super) full: Rect,
    pub(super) area: Rect,
}

pub(crate) struct Desktop {
    pub(super) displays: Vec<Display>,
    #[cfg(target_os = "linux")]
    session: linux::Session,
}

impl Desktop {
    pub(crate) fn minimize_others(&self, handle: Option<u64>) -> Result<(), RpcError> {
        let keep = self.target(handle)?.key;
        let windows = self.windows()?;
        if !windows.iter().any(|(_, w)| w.key == keep) {
            return Err(RpcError::new(tr(
                "The active window changed",
                "Активное окно изменилось",
            )));
        }
        for (_, w) in windows {
            if w.key != keep {
                w.minimize()?;
            }
        }
        Ok(())
    }

    fn window(&self, key: (u64, u64), handle: Native, bounds: Rect) -> Result<Window, RpcError> {
        let display = self
            .displays
            .iter()
            .enumerate()
            .max_by_key(|(_, screen)| intersection(screen.full, bounds))
            .map(|(index, _)| index)
            .ok_or_else(|| RpcError::new(tr("No display available", "Нет доступных мониторов")))?;
        Ok(Window {
            key,
            handle,
            bounds,
            display,
            area: self.displays[display].area,
        })
    }
}

fn intersection(a: Rect, b: Rect) -> i64 {
    let span = |x: i32, w: i32, y: i32, h: i32| {
        let right = (i64::from(x) + i64::from(w)).min(i64::from(y) + i64::from(h));
        (right - i64::from(x.max(y))).max(0)
    };
    span(a.x, a.w, b.x, b.w) * span(a.y, a.h, b.y, b.h)
}

pub(super) struct Window {
    key: (u64, u64),
    handle: Native,
    pub(super) display: usize,
    pub(super) bounds: Rect,
    area: Rect,
}

impl Window {
    pub(super) fn minimize(&self) -> Result<(), RpcError> {
        self.handle.minimize()
    }
}

#[derive(Default)]
pub(super) struct History(BTreeMap<(u64, u64), Rect>);

impl History {
    pub(super) fn apply(&mut self, win: &Window, area: Option<Rect>) -> Result<(), RpcError> {
        win.handle.position(area.unwrap_or(win.area))?;
        if self.0.len() >= 128 && !self.0.contains_key(&win.key) {
            self.0.pop_first();
        }
        self.0.entry(win.key).or_insert(win.bounds);
        Ok(())
    }

    pub(super) fn restore(&mut self, win: &Window) -> Result<(), RpcError> {
        let rect = self.0.get(&win.key).ok_or_else(|| {
            RpcError::new(tr(
                "No previous position for this window in the current session",
                "В этом сеансе нет данных о предыдущем положении окна",
            ))
        })?;
        win.handle.position(*rect)?;
        self.0.remove(&win.key);
        Ok(())
    }
}
