use super::{Desktop, Display, Rect, Window};
use crate::native::Manager;
use ruri_plugin_sdk::{RpcError, tr};
use std::rc::Rc;

mod sway;
mod x11;

pub(super) enum Session {
    X11(Rc<x11::X11>),
    Sway(sway::Tree),
}

pub(super) enum Native {
    X11(Rc<x11::X11>, u32),
    Sway(u64),
}

fn unavailable() -> RpcError {
    RpcError::new(tr(
        "Cannot access the window manager or the selected window",
        "Нет доступа к диспетчеру окон или выбранному окну",
    ))
}

impl Desktop {
    pub(crate) fn new(manager: &Manager) -> Result<Self, RpcError> {
        let taskbar = manager.options.taskbar;
        if std::env::var_os("SWAYSOCK").is_some() {
            let (tree, displays) = sway::Tree::read(taskbar)?;
            return Ok(Self {
                session: Session::Sway(tree),
                displays,
            });
        }
        if std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland")
        {
            return Err(RpcError::new(tr(
                "Window management supports X11 and Sway. This Wayland compositor is unsupported.",
                "Управление окнами доступно в X11 и Sway. Этот композитор Wayland не поддерживается.",
            )));
        }
        let x = x11::X11::open()?;
        let displays = x.displays(taskbar)?;
        Ok(Self {
            session: Session::X11(Rc::new(x)),
            displays,
        })
    }

    pub(in crate::native) fn target(&self, handle: Option<u64>) -> Result<Window, RpcError> {
        match &self.session {
            Session::X11(x) => {
                let id = handle
                    .and_then(|id| id.try_into().ok())
                    .ok_or_else(unavailable)?;
                let (_, w) = x.window(self, id).ok_or_else(unavailable)?;
                Ok(w)
            }
            Session::Sway(tree) => tree.target(self),
        }
    }

    pub(in crate::native) fn windows(&self) -> Result<Vec<(String, Window)>, RpcError> {
        match &self.session {
            Session::X11(x) => x.windows(self),
            Session::Sway(tree) => tree.windows(self),
        }
    }

    pub(crate) fn switch_workspace(&self, next: bool) -> Result<(), RpcError> {
        match &self.session {
            Session::X11(x) => x.switch_workspace(next),
            Session::Sway(_) => sway::command(if next {
                "workspace next"
            } else {
                "workspace prev"
            }),
        }
    }
}

impl Native {
    pub(super) fn minimize(&self) -> Result<(), RpcError> {
        match self {
            Self::X11(x, id) => x.minimize(*id),
            Self::Sway(id) => sway::command(&format!("[con_id={id}] move scratchpad")),
        }
    }

    pub(super) fn position(&self, rect: Rect) -> Result<(), RpcError> {
        match self {
            Self::X11(x, id) => x.position(*id, rect),
            Self::Sway(id) => {
                let Rect { x, y, w, h } = rect;
                sway::command(&format!(
                    "[con_id={id}] fullscreen disable, floating enable, resize set width {w} px height {h} px, move absolute position {x} px {y} px"
                ))
            }
        }
    }
}
