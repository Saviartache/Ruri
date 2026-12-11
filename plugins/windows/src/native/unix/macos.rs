use super::{Desktop, Display, Rect, Window};
use crate::native::Manager;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplicationActivationPolicy, NSScreen, NSWorkspace};
use ruri_plugin_sdk::{RpcError, tr};
use std::time::{Duration, Instant};

mod access;
pub(super) use access::Native;

impl Desktop {
    // AppKit requires the main thread. Only the plain rectangles cross to the worker.
    pub(crate) fn screens() -> Result<Vec<Display>, RpcError> {
        let error = || RpcError::new(tr("No screen available", "Не найден монитор"));
        let screens = NSScreen::screens(MainThreadMarker::new().ok_or_else(error)?);
        let top = screens.firstObject().ok_or_else(error)?.frame().size.height;
        let mut displays = Vec::new();
        for i in 0..screens.count().min(32) {
            let screen = screens.objectAtIndex(i);
            let [full, area] = [screen.frame(), screen.visibleFrame()].map(|r| Rect {
                x: r.origin.x.round() as i32,
                y: (top - r.origin.y - r.size.height).round() as i32,
                w: r.size.width.round() as i32,
                h: r.size.height.round() as i32,
            });
            if area.w > 0 && area.h > 0 {
                displays.push(Display { full, area });
            }
        }
        displays.sort_by_key(|d| (d.full.x, d.full.y));
        Ok(displays)
    }

    pub(crate) fn new(manager: &Manager, mut displays: Vec<Display>) -> Self {
        if !manager.options.taskbar {
            for d in &mut displays {
                d.area = d.full;
            }
        }
        Self { displays }
    }

    pub(in crate::native) fn target(&self, handle: Option<u64>) -> Result<Window, RpcError> {
        let pid = handle
            .and_then(|v| i32::try_from(v).ok())
            .filter(|&v| v > 0 && !super::launcher(v as u64))
            .ok_or_else(access::unavailable)?;
        let element = Native::application(pid)?.focused()?;
        let bounds = element.bounds()?;
        self.window((pid as u64, element.id()), element, bounds)
    }

    pub(in crate::native) fn windows(&self) -> Result<Vec<(String, Window)>, RpcError> {
        let mut windows = Vec::new();
        let apps = NSWorkspace::sharedWorkspace().runningApplications();
        let deadline = Instant::now() + Duration::from_secs(5);
        for i in 0..apps.count().min(256) {
            let app = apps.objectAtIndex(i);
            let pid = app.processIdentifier();
            if pid <= 0
                || super::launcher(pid as u64)
                || app.isHidden()
                || app.activationPolicy() != NSApplicationActivationPolicy::Regular
            {
                continue;
            }
            let Some(name) = app.bundleIdentifier().or_else(|| app.localizedName()) else {
                continue;
            };
            let name = name.to_string();
            if name == "app.ruri.search" || name.eq_ignore_ascii_case("ruri") {
                continue;
            }
            let application = Native::application(pid)?;
            for element in application.windows() {
                if Instant::now() >= deadline || windows.len() == 256 {
                    return Err(access::unavailable());
                }
                if let Ok(bounds) = element.bounds() {
                    let window = self.window((pid as u64, element.id()), element, bounds)?;
                    windows.push((name.clone(), window));
                }
            }
        }
        Ok(windows)
    }
}
