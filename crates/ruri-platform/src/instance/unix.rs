use interprocess::local_socket::{
    GenericFilePath, ListenerOptions, Name,
    tokio::{Listener, Stream, prelude::*},
};
use rustix::process::geteuid;
use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt};
use std::path::PathBuf;

pub(super) struct Endpoint {
    pub lock: PathBuf,
    socket: PathBuf,
}

impl Endpoint {
    pub fn new(name: &str) -> io::Result<Self> {
        let uid = geteuid().as_raw();
        // Keep sun_path short even when the home or TMPDIR path is very long.
        let dir = PathBuf::from(format!("/tmp/ruri-{uid}"));
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        let meta = dir.symlink_metadata()?;
        if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let base = dir.join(format!("{name}-{}", session()));
        Ok(Self {
            lock: base.with_extension("lock"),
            socket: base.with_extension("sock"),
        })
    }

    pub fn name(&self) -> io::Result<Name<'_>> {
        self.socket.as_path().to_fs_name::<GenericFilePath>()
    }

    pub fn check(&self, stream: &Stream) -> io::Result<()> {
        if stream.peer_creds()?.euid() != Some(geteuid().as_raw()) {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }

    pub fn listen(&self) -> io::Result<Listener> {
        // Only the owner of the file lock may reclaim a crashed daemon's socket.
        match self.socket.symlink_metadata() {
            Ok(meta) if meta.file_type().is_socket() && meta.uid() == geteuid().as_raw() => {
                fs::remove_file(&self.socket)?;
            }
            Ok(_) => return Err(ErrorKind::PermissionDenied.into()),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        ListenerOptions::new().name(self.name()?).create_tokio()
    }
}

#[cfg(target_os = "linux")]
fn session() -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    ["XDG_SESSION_ID", "WAYLAND_DISPLAY", "DISPLAY"]
        .into_iter()
        .find_map(std::env::var_os)
        .hash(&mut hash);
    format!("{:x}", hash.finish())
}

#[cfg(not(target_os = "linux"))]
fn session() -> &'static str {
    "desktop"
}
