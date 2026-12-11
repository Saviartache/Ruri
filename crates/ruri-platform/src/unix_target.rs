/// Save the frontmost application's PID before the launcher takes focus.
#[cfg(target_os = "macos")]
pub fn foreground_window() -> Option<u64> {
    let app = objc2_app_kit::NSWorkspace::sharedWorkspace().frontmostApplication()?;
    let pid = u32::try_from(app.processIdentifier()).ok()?;
    (pid > 0 && pid != std::process::id()).then_some(pid.into())
}

/// X11 identifies the active client with an XID. Sway maintains its own focus stack.
#[cfg(target_os = "linux")]
pub fn foreground_window() -> Option<u64> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};

    if crate::wayland() || std::env::var_os("SWAYSOCK").is_some() {
        return None;
    }
    let (connection, screen) = x11rb::connect(None).ok()?;
    let root = connection.setup().roots.get(screen)?.root;
    let active = connection
        .intern_atom(true, b"_NET_ACTIVE_WINDOW")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let reply = connection
        .get_property(false, root, active, AtomEnum::WINDOW, 0, 1)
        .ok()?
        .reply()
        .ok()?;
    let window = reply.value32()?.next()?;
    (window != 0 && window != root).then_some(window.into())
}
