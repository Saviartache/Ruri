use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ConnectionExt, KEY_PRESS_EVENT, KEY_RELEASE_EVENT, KeyButMask, Window,
};
use x11rb::protocol::xtest::ConnectionExt as _;

fn owner(conn: &impl Connection) -> Option<Window> {
    let atom = conn
        .intern_atom(true, b"CLIPBOARD")
        .ok()?
        .reply()
        .ok()?
        .atom;
    Some(conn.get_selection_owner(atom).ok()?.reply().ok()?.owner)
}

pub(super) fn sequence() -> u32 {
    x11rb::connect(None)
        .ok()
        .and_then(|(conn, _)| owner(&conn))
        .unwrap_or_default()
}

fn has_focus(conn: &impl Connection, target: Window) -> Option<()> {
    let mut focus = conn.get_input_focus().ok()?.reply().ok()?.focus;
    for _ in 0..32 {
        if focus == target {
            return Some(());
        }
        if focus <= 1 {
            break;
        }
        focus = conn.query_tree(focus).ok()?.reply().ok()?.parent;
    }
    None
}

pub(super) fn send(target: u64, revision: u32) -> Option<()> {
    let (conn, screen) = x11rb::connect(None).ok()?;
    let setup = conn.setup();
    let root = setup.roots.get(screen)?.root;
    let first = setup.min_keycode;
    let count = (setup.max_keycode - first).checked_add(1)?;
    let keys = conn.get_keyboard_mapping(first, count).ok()?.reply().ok()?;
    let width = usize::from(keys.keysyms_per_keycode);
    if width == 0 {
        return None;
    }
    let code = |symbol| {
        let offset = keys
            .keysyms
            .chunks_exact(width)
            .position(|k| k[0] == symbol)?;
        first.checked_add(u8::try_from(offset).ok()?)
    };
    let ctrl = code(0xffe3)?;
    let v = code(u32::from(b'v'))?;
    let mask = conn.query_pointer(root).ok()?.reply().ok()?.mask;
    let modifiers = KeyButMask::CONTROL | KeyButMask::SHIFT | KeyButMask::MOD1 | KeyButMask::MOD4;
    if mask.intersects(modifiers) || owner(&conn)? != revision {
        return None;
    }
    has_focus(&conn, u32::try_from(target).ok()?)?;
    let chord = [
        (KEY_PRESS_EVENT, ctrl),
        (KEY_PRESS_EVENT, v),
        (KEY_RELEASE_EVENT, v),
        (KEY_RELEASE_EVENT, ctrl),
    ];
    // Queue both releases before checking the server's replies.
    let requests = chord.map(|(kind, key)| conn.xtest_fake_input(kind, key, 0, root, 0, 0, 0));
    for request in requests {
        request.ok()?.check().ok()?;
    }
    Some(())
}
