use super::Target;
use ruri_plugin_sdk::{Outcome, RpcError, tr};
use std::path::Path;
use std::process::{Command, Stdio};
use x11rb::connection::Connection;
use x11rb::protocol::res::{ClientIdMask, ClientIdSpec, ConnectionExt as _};
use x11rb::protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt, EventMask};
use x11rb::rust_connection::RustConnection;

pub(super) struct Desktop {
    connection: RustConnection,
    root: u32,
    focus: u32,
}

fn unavailable() -> RpcError {
    RpcError::new(tr(
        "Window tracking requires X11 with XRes 1.2",
        "Для отслеживания окон требуется X11 с XRes 1.2",
    ))
}

impl Desktop {
    pub fn connect() -> Result<Self, RpcError> {
        if std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var_os("WAYLAND_SOCKET").is_some()
            || std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s.eq_ignore_ascii_case("wayland"))
            || !std::env::var("DISPLAY").is_ok_and(|s| s.starts_with(':') || s.starts_with("unix:"))
        {
            return Err(unavailable());
        }
        let (connection, screen) = x11rb::connect(None).map_err(|_| unavailable())?;
        let version = connection
            .res_query_version(1, 2)
            .map_err(|_| unavailable())?
            .reply()
            .map_err(|_| unavailable())?;
        if (version.server_major, version.server_minor) < (1, 2) {
            return Err(unavailable());
        }
        let root = connection.setup().roots[screen].root;
        let focus = atom(&connection, b"_NET_ACTIVE_WINDOW").ok_or_else(unavailable)?;
        Ok(Self {
            connection,
            root,
            focus,
        })
    }

    fn identify(&self, window: u32) -> Option<Target> {
        // Ask the X server, not the client-controlled _NET_WM_PID property.
        let ids = self
            .connection
            .res_query_client_ids(&[ClientIdSpec {
                client: window,
                mask: ClientIdMask::LOCAL_CLIENT_PID,
            }])
            .ok()?
            .reply()
            .ok()?;
        let pid = *ids.ids.first()?.value.first()?;
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let started = stat
            .rsplit_once(") ")?
            .1
            .split_whitespace()
            .nth(19)?
            .parse()
            .ok()?;
        let path = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
        Some(Target {
            path,
            pid,
            started,
            window,
        })
    }

    fn windows(&self, property: u32, limit: u32) -> Option<Vec<u32>> {
        let reply = self
            .connection
            .get_property(false, self.root, property, AtomEnum::WINDOW, 0, limit)
            .ok()?
            .reply()
            .ok()?;
        Some(reply.value32()?.filter(|&id| id != 0).collect())
    }

    pub fn active(&self) -> Option<Target> {
        self.identify(*self.windows(self.focus, 1)?.first()?)
    }

    fn send(&self, window: u32, name: &[u8], data: [u32; 5]) -> bool {
        let Some(kind) = atom(&self.connection, name) else {
            return false;
        };
        let mask = EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT;
        let event = ClientMessageEvent::new(32, window, kind, data);
        self.connection
            .send_event(false, self.root, mask, event)
            .is_ok_and(|cookie| cookie.check().is_ok())
    }

    pub fn close(&self, target: &Target) {
        if self.identify(target.window).as_ref() == Some(target)
            && self
                .active()
                .is_some_and(|active| active.path != target.path)
        {
            self.send(target.window, b"_NET_CLOSE_WINDOW", [0, 2, 0, 0, 0]);
        }
    }

    fn activate(&self, path: &Path, toggle: bool) -> bool {
        if let Some(active) = self.active()
            && active.path == path
        {
            return !toggle || self.send(active.window, b"WM_CHANGE_STATE", [3, 0, 0, 0, 0]);
        }
        atom(&self.connection, b"_NET_CLIENT_LIST")
            .and_then(|property| self.windows(property, 512))
            .and_then(|windows| {
                windows
                    .into_iter()
                    .filter_map(|window| self.identify(window))
                    .find(|app| app.path == path)
            })
            .is_some_and(|app| self.send(app.window, b"_NET_ACTIVE_WINDOW", [2, 0, 0, 0, 0]))
    }
}

fn atom(connection: &RustConnection, name: &[u8]) -> Option<u32> {
    let id = connection.intern_atom(true, name).ok()?.reply().ok()?.atom;
    (id != 0).then_some(id)
}

pub(crate) fn shortcut(path: &Path, action: &str) -> Result<Outcome, RpcError> {
    if action != "Launch" && Desktop::connect()?.activate(path, action == "Toggle visibility") {
        return Ok(Outcome::None);
    }
    spawn(path)
}

pub(crate) fn uninstall() -> Result<Outcome, RpcError> {
    for path in [
        "/usr/bin/gnome-software",
        "/usr/bin/plasma-discover",
        "/usr/bin/mintinstall",
        "/usr/bin/pamac-manager",
    ] {
        if Path::new(path).is_file() {
            return spawn(Path::new(path));
        }
    }
    Err(RpcError::new(tr(
        "Open your distribution's software manager to remove applications",
        "Для удаления приложений откройте менеджер пакетов вашего дистрибутива",
    )))
}

fn spawn(path: &Path) -> Result<Outcome, RpcError> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static RUNNING: AtomicUsize = AtomicUsize::new(0);
    let failed = || {
        RpcError::new(tr(
            "Cannot start this application",
            "Не удалось запустить приложение",
        ))
    };
    let mut command = Command::new(path);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Keep application lifetimes independent of the plugin's RPC runtime and reap each child.
    if RUNNING.fetch_add(1, Ordering::Relaxed) >= 64 {
        RUNNING.fetch_sub(1, Ordering::Relaxed);
        return Err(failed());
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("app-wait".into())
        .stack_size(128 * 1024)
        .spawn(move || {
            let child = command.spawn();
            let _ = tx.send(child.is_ok());
            if let Ok(mut child) = child {
                let _ = child.wait();
            }
            RUNNING.fetch_sub(1, Ordering::Relaxed);
        })
        .map_err(|_| {
            RUNNING.fetch_sub(1, Ordering::Relaxed);
            failed()
        })?;
    if rx.recv() == Ok(true) {
        Ok(Outcome::None)
    } else {
        Err(failed())
    }
}
