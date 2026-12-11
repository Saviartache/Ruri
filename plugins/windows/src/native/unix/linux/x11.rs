use super::{Desktop, Display, Native, Rect, RpcError, Window, unavailable};
use std::rc::Rc;
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, MapState};
use x11rb::rust_connection::RustConnection;

x11rb::atom_manager! {
    Atoms: Cookies {
        _NET_CLIENT_LIST_STACKING,
        _NET_CURRENT_DESKTOP,
        _NET_NUMBER_OF_DESKTOPS,
        _NET_WORKAREA,
        _NET_WM_PID,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_NORMAL,
        _NET_WM_STATE,
        _NET_WM_STATE_MAXIMIZED_VERT,
        _NET_WM_STATE_MAXIMIZED_HORZ,
        _NET_WM_STATE_FULLSCREEN,
        _NET_MOVERESIZE_WINDOW,
        WM_CHANGE_STATE,
    }
}

pub(in crate::native::unix) struct X11 {
    conn: RustConnection,
    atoms: Atoms,
    root: u32,
}

impl X11 {
    pub(super) fn open() -> Result<Self, RpcError> {
        let (conn, screen) = x11rb::connect(None).map_err(|_| unavailable())?;
        let root = conn.setup().roots.get(screen).ok_or_else(unavailable)?.root;
        let atoms = Atoms::new(&conn)
            .map_err(|_| unavailable())?
            .reply()
            .map_err(|_| unavailable())?;
        Ok(Self { conn, root, atoms })
    }

    fn property(&self, id: u32, key: u32) -> Option<Vec<u32>> {
        let reply = self
            .conn
            .get_property(false, id, key, AtomEnum::ANY, 0, 256)
            .ok()?
            .reply()
            .ok()?;
        Some(reply.value32()?.collect())
    }

    fn cardinal(&self, key: u32) -> Result<u32, RpcError> {
        self.property(self.root, key)
            .and_then(|v| v.first().copied())
            .ok_or_else(unavailable)
    }

    fn work_area(&self) -> Option<Rect> {
        let current = self.cardinal(self.atoms._NET_CURRENT_DESKTOP).ok()? as usize;
        let work = self.property(self.root, self.atoms._NET_WORKAREA)?;
        let coords = work.as_chunks::<4>().0.get(current)?;
        let [x, y, w, h] = coords.map(|n| n as i32);
        (w > 0 && h > 0 && w < 1_000_000 && h < 1_000_000).then_some(Rect { x, y, w, h })
    }

    pub(super) fn displays(&self, taskbar: bool) -> Result<Vec<Display>, RpcError> {
        let mut monitors = Vec::new();
        if let Ok(cookie) = self.conn.randr_get_monitors(self.root, true)
            && let Ok(reply) = cookie.reply()
        {
            for m in reply.monitors.into_iter().take(32) {
                if m.width > 0 && m.height > 0 {
                    monitors.push(Rect {
                        x: m.x.into(),
                        y: m.y.into(),
                        w: m.width.into(),
                        h: m.height.into(),
                    });
                }
            }
        }
        if monitors.is_empty() {
            let g = self
                .conn
                .get_geometry(self.root)
                .map_err(|_| unavailable())?
                .reply()
                .map_err(|_| unavailable())?;
            monitors.push(Rect {
                x: 0,
                y: 0,
                w: g.width.into(),
                h: g.height.into(),
            });
        }
        monitors.sort_by_key(|r| (r.x, r.y));
        let work = taskbar.then(|| self.work_area()).flatten();
        Ok(monitors
            .into_iter()
            .map(|full| {
                let area = work.and_then(|r| intersect(full, r)).unwrap_or(full);
                Display { full, area }
            })
            .collect())
    }

    pub(super) fn window(self: &Rc<Self>, desktop: &Desktop, id: u32) -> Option<(String, Window)> {
        if id == 0 || id == self.root {
            return None;
        }
        let attrs = self.conn.get_window_attributes(id).ok()?.reply().ok()?;
        if attrs.override_redirect || attrs.map_state != MapState::VIEWABLE {
            return None;
        }
        let types = self.property(id, self.atoms._NET_WM_WINDOW_TYPE);
        if types.is_some_and(|v| !v.contains(&self.atoms._NET_WM_WINDOW_TYPE_NORMAL)) {
            return None;
        }
        let class = self
            .conn
            .get_property(false, id, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 128)
            .ok()?
            .reply()
            .ok()?;
        let name = class.value.split(|&v| v == 0).rfind(|s| !s.is_empty())?;
        let app = String::from_utf8_lossy(name).to_lowercase();
        if app == "ruri" || app == "app.ruri.search" {
            return None;
        }
        let pid = self
            .property(id, self.atoms._NET_WM_PID)
            .unwrap_or_default();
        let key = (pid.first().copied().unwrap_or_default().into(), id.into());
        if super::super::launcher(key.0) {
            return None;
        }
        let geo = self.conn.get_geometry(id).ok()?;
        let origin = self
            .conn
            .translate_coordinates(id, self.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        let geo = geo.reply().ok()?;
        let bounds = Rect {
            x: origin.dst_x.into(),
            y: origin.dst_y.into(),
            w: geo.width.into(),
            h: geo.height.into(),
        };
        Some((
            app,
            desktop
                .window(key, Native::X11(self.clone(), id), bounds)
                .ok()?,
        ))
    }

    pub(super) fn windows(
        self: &Rc<Self>,
        desktop: &Desktop,
    ) -> Result<Vec<(String, Window)>, RpcError> {
        let ids = self
            .property(self.root, self.atoms._NET_CLIENT_LIST_STACKING)
            .ok_or_else(unavailable)?;
        Ok(ids
            .into_iter()
            .rev()
            .filter_map(|id| self.window(desktop, id))
            .collect())
    }

    fn send(&self, id: u32, atom: u32, values: [u32; 5]) -> Result<(), RpcError> {
        let event = ClientMessageEvent::new(32, id, atom, values);
        let mask = EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT;
        self.conn
            .send_event(false, self.root, mask, event)
            .map_err(|_| unavailable())?
            .check()
            .map_err(|_| unavailable())
    }

    pub(super) fn minimize(&self, id: u32) -> Result<(), RpcError> {
        self.send(id, self.atoms.WM_CHANGE_STATE, [3, 0, 0, 0, 0])
    }

    pub(super) fn position(&self, id: u32, r: Rect) -> Result<(), RpcError> {
        let a = &self.atoms;
        self.send(
            id,
            a._NET_WM_STATE,
            [0, a._NET_WM_STATE_FULLSCREEN, 0, 2, 0],
        )?;
        self.send(
            id,
            a._NET_WM_STATE,
            [
                0,
                a._NET_WM_STATE_MAXIMIZED_HORZ,
                a._NET_WM_STATE_MAXIMIZED_VERT,
                2,
                0,
            ],
        )?;
        // EWMH StaticGravity and the four coordinate flags, sent by a pager.
        self.send(
            id,
            a._NET_MOVERESIZE_WINDOW,
            [10 | 0x2f00, r.x as u32, r.y as u32, r.w as u32, r.h as u32],
        )
    }

    pub(super) fn switch_workspace(&self, next: bool) -> Result<(), RpcError> {
        let count = self.cardinal(self.atoms._NET_NUMBER_OF_DESKTOPS)?;
        let current = self.cardinal(self.atoms._NET_CURRENT_DESKTOP)?;
        if count < 2 || current >= count {
            return Err(unavailable());
        }
        let dest = if next {
            (current + 1) % count
        } else {
            current.checked_sub(1).unwrap_or(count - 1)
        };
        self.send(
            self.root,
            self.atoms._NET_CURRENT_DESKTOP,
            [dest, 0, 0, 0, 0],
        )
    }
}

fn intersect(a: Rect, b: Rect) -> Option<Rect> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let w = (a.x + a.w).min(b.x.saturating_add(b.w)).saturating_sub(x);
    let h = (a.y + a.h).min(b.y.saturating_add(b.h)).saturating_sub(y);
    (w > 0 && h > 0).then_some(Rect { x, y, w, h })
}
