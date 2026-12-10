use interprocess::local_socket::{
    GenericFilePath, ListenerOptions, Name,
    tokio::{Listener, Stream, prelude::*},
};
use rustix::process::geteuid;
use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};

pub(super) struct Endpoint {
    pub lock: PathBuf,
    socket: PathBuf,
}

impl Endpoint {
    pub fn new(name: &str, dir: &Path) -> io::Result<Self> {
        let base = dir.join(format!("{name}-{}", session()));
        let lock = base.with_extension("lock");
        let mut socket = base.with_extension("sock");
        // sun_path is only 104 bytes on macOS. Startup precedes all worker threads.
        if socket.as_os_str().len() >= 104 {
            std::env::set_current_dir(dir)?;
            socket = PathBuf::from(socket.file_name().ok_or(ErrorKind::InvalidInput)?);
        }
        Ok(Self { lock, socket })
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
