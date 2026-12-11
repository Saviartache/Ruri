mod wayland;
mod x11;

use crate::{Options, Recording};
use ruri_plugin_sdk::{RpcError, tr};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::io;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
pub(super) use wayland::relay;

pub(super) struct Listener {
    stop: UnixStream,
    worker: Option<JoinHandle<()>>,
}

type Error = Box<dyn std::error::Error>;

impl Listener {
    pub fn start(options: Arc<Options>, data: Arc<Mutex<Recording>>) -> Result<Self, RpcError> {
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland");
        if wayland && !options.wayland {
            return Err(RpcError::new(tr(
                "Wayland cannot identify source apps. Enable recording without exclusions in Settings.",
                "Wayland не определяет источник. Разрешите запись без исключений в настройках.",
            )));
        }
        let (stop, signal) = UnixStream::pair().map_err(|_| crate::unavailable())?;
        let worker = thread::Builder::new()
            .name("clipboard-events".into())
            .spawn(move || {
                let result = if wayland {
                    wayland::listen(signal, &data)
                } else {
                    x11::listen(signal, &data, &options)
                };
                if result.is_err() {
                    eprintln!("Clipboard event listener stopped");
                }
            })
            .map_err(|_| crate::unavailable())?;
        Ok(Self {
            stop,
            worker: Some(worker),
        })
    }

    pub fn stopped(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.stop.shutdown(std::net::Shutdown::Both);
        if self
            .worker
            .take()
            .is_some_and(|worker| worker.join().is_err())
        {
            eprintln!("Clipboard listener stopped unexpectedly");
        }
    }
}

fn wait(source: &impl AsFd, stop: &UnixStream, data: &Mutex<Recording>) -> io::Result<bool> {
    let timeout = Timespec {
        tv_sec: 60,
        tv_nsec: 0,
    };
    loop {
        let mut fds = [
            PollFd::new(stop, PollFlags::IN),
            PollFd::new(source, PollFlags::IN),
        ];
        match poll(&mut fds, Some(&timeout)) {
            Err(rustix::io::Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
            Ok(0) => {
                if let Ok(mut state) = data.lock()
                    && state.expire().is_err()
                {
                    eprintln!("Cannot expire clipboard history");
                }
            }
            Ok(_) => return Ok(fds[0].revents().is_empty()),
        }
    }
}

fn capture(data: &Mutex<Recording>, text: String) {
    if let Ok(mut state) = data.lock()
        && state.capture(text).is_err()
    {
        eprintln!("Cannot save clipboard history");
    }
}
