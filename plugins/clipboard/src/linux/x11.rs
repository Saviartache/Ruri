use super::{Error, Options, Recording, capture, wait};
use crate::x11_identity::ProcessIdentity;
use std::os::unix::net::UnixStream;
use std::sync::Mutex;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::res::{ClientIdMask, ClientIdSpec, ConnectionExt as _};
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt as _, CreateWindowAux, SelectionNotifyEvent, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;

struct Watch {
    conn: RustConnection,
    window: Window,
    clipboard: Atom,
    targets: Atom,
    utf8: Atom,
    private: Atom,
    has_res: bool,
    owner: Window,
    timestamp: u32,
}

impl Watch {
    fn new() -> Result<Self, Error> {
        let (conn, screen) = x11rb::connect(None)?;
        conn.xfixes_query_version(5, 0)?.reply()?;
        let has_res = conn
            .res_query_version(1, 2)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .is_some_and(|version| (version.server_major, version.server_minor) >= (1, 2));
        let window = conn.generate_id()?;
        let root = conn.setup().roots[screen].root;
        conn.create_window(
            0,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::default(),
        )?
        .check()?;
        let atom = |name| -> Result<_, Error> { Ok(conn.intern_atom(false, name)?.reply()?.atom) };
        let clipboard = atom(b"CLIPBOARD")?;
        conn.xfixes_select_selection_input(
            window,
            clipboard,
            SelectionEventMask::SET_SELECTION_OWNER,
        )?
        .check()?;
        Ok(Self {
            clipboard,
            targets: atom(b"TARGETS")?,
            utf8: atom(b"UTF8_STRING")?,
            private: atom(b"x-kde-passwordManagerHint")?,
            has_res,
            conn,
            window,
            owner: 0,
            timestamp: 0,
        })
    }

    fn owner_pid(&self) -> Option<u32> {
        // Toolkit clipboard windows are often anonymous. XRes identifies their
        // local client even when WM_CLASS isn't set on that particular window.
        if !self.has_res {
            return None;
        }
        let reply = self
            .conn
            .res_query_client_ids(&[ClientIdSpec {
                client: self.owner,
                mask: ClientIdMask::LOCAL_CLIENT_PID,
            }])
            .ok()?
            .reply()
            .ok()?;
        reply.ids.first()?.value.first().copied()
    }

    fn owner_allowed(&self, options: &Options) -> bool {
        let mut identified = false;
        if let Some(pid) = self.owner_pid() {
            let executable = std::fs::read_link(format!("/proc/{pid}/exe")).ok();
            let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok();
            let process =
                ProcessIdentity::from_proc(options, executable.as_deref(), comm.as_deref());
            identified = match process {
                ProcessIdentity::Excluded => return false,
                ProcessIdentity::Identified => true,
                ProcessIdentity::Unknown => false,
            };
        }
        let classes = self
            .conn
            .get_property(
                false,
                self.owner,
                AtomEnum::WM_CLASS,
                AtomEnum::STRING,
                0,
                256,
            )
            .ok()
            .and_then(|cookie| cookie.reply().ok());
        let Some(reply) = classes else { return false };
        for token in reply.value.split(|&b| b == 0).filter(|s| !s.is_empty()) {
            if !std::str::from_utf8(token).is_ok_and(|s| options.allows(s)) {
                return false;
            }
            identified = true;
        }
        identified && reply.bytes_after == 0
    }

    fn request(&self, target: Atom) -> Result<(), Error> {
        self.conn
            .convert_selection(self.window, self.clipboard, target, target, self.timestamp)?;
        self.conn.flush()?;
        Ok(())
    }

    fn receive(&self, event: SelectionNotifyEvent) -> Result<Option<String>, Error> {
        if self.owner == 0
            || event.requestor != self.window
            || event.selection != self.clipboard
            || event.time != self.timestamp
            || event.property != event.target
            || ![self.targets, self.utf8].contains(&event.target)
            || self
                .conn
                .get_selection_owner(self.clipboard)?
                .reply()?
                .owner
                != self.owner
        {
            return Ok(None);
        }
        let reply = self
            .conn
            .get_property(true, self.window, event.property, AtomEnum::ANY, 0, 16384)?
            .reply()?;
        if reply.bytes_after != 0 {
            self.conn.delete_property(self.window, event.property)?;
            self.conn.flush()?;
            return Ok(None);
        }
        if event.target == self.targets && reply.type_ == Atom::from(AtomEnum::ATOM) {
            if let Some(types) = reply.value32() {
                let mut text = false;
                for kind in types {
                    if kind == self.private {
                        return Ok(None);
                    }
                    text |= kind == self.utf8;
                }
                if text {
                    self.request(self.utf8)?;
                }
            }
        } else if event.target == self.utf8 && reply.type_ == self.utf8 && reply.format == 8 {
            return Ok(String::from_utf8(reply.value).ok());
        }
        Ok(None)
    }
}

pub(super) fn listen(
    stop: UnixStream,
    data: &Mutex<Recording>,
    options: &Options,
) -> Result<(), Error> {
    let mut watch = Watch::new()?;
    loop {
        while let Some(event) = watch.conn.poll_for_event()? {
            match event {
                Event::XfixesSelectionNotify(e) if e.selection == watch.clipboard => {
                    watch.owner = e.owner;
                    watch.timestamp = e.timestamp;
                    if e.owner != 0 && watch.owner_allowed(options) {
                        watch.request(watch.targets)?;
                    } else {
                        watch.owner = 0;
                    }
                }
                Event::SelectionNotify(e) => {
                    if let Some(text) = watch.receive(e)? {
                        capture(data, text);
                    }
                }
                _ => {}
            }
        }
        if !wait(watch.conn.stream(), &stop, data)? {
            return Ok(());
        }
    }
}
