use super::{Error, Recording, capture, wait};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::process::{Signal, getpid, getppid, set_parent_process_death_signal};
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LIMIT: usize = 65536;

struct Watch(Child);

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub(super) fn listen(stop: UnixStream, data: &Mutex<Recording>) -> Result<(), Error> {
    let mut command = Command::new("wl-paste");
    command
        .args(["--type", "text", "--watch"])
        .arg(std::env::current_exe()?)
        .arg("clipboard-relay")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let parent = getpid();
    // SAFETY: Only direct, allocation-free syscalls run after fork. Never leave
    // a clipboard watcher behind if the host forcibly stops the plugin.
    unsafe {
        command.pre_exec(move || {
            set_parent_process_death_signal(Some(Signal::KILL))?;
            if getppid() != Some(parent) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Ok(())
        });
    }
    let mut watch = Watch(command.spawn()?);
    let mut input = watch.0.stdout.take().ok_or("Missing watch output")?;
    let mut bytes = vec![0_u8; LIMIT];
    let start = Instant::now();
    let mut first = true;
    while wait(&input, &stop, data)? {
        let mut header = [0; 4];
        input.read_exact(&mut header)?;
        let count = u32::from_le_bytes(header) as usize;
        if count > LIMIT {
            return Err("Invalid clipboard event".into());
        }
        input.read_exact(&mut bytes[..count])?;
        // Some compositors report the selection that predates the subscription.
        if std::mem::take(&mut first) && start.elapsed() < Duration::from_secs(1) {
            continue;
        }
        if count != 0
            && let Ok(text) = std::str::from_utf8(&bytes[..count])
        {
            capture(data, text.to_owned());
        }
    }
    Ok(())
}

// wl-paste invokes the same executable for each offer. Its stdout goes only to
// the listener's anonymous pipe, never the RPC stream or a file on disk.
pub(crate) fn relay() -> io::Result<()> {
    let mut bytes = Vec::new();
    if std::env::var("CLIPBOARD_STATE").as_deref() == Ok("data") {
        let mut input = io::stdin().lock();
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut buffer = [0; 4096];
        loop {
            let timeout = Timespec::try_from(deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| io::ErrorKind::TimedOut)?;
            if poll(&mut [PollFd::new(&input, PollFlags::IN)], Some(&timeout))? == 0 {
                bytes.clear();
                break;
            }
            let n = input.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            if bytes.len() + n > LIMIT {
                bytes.clear();
                break;
            }
            bytes.extend_from_slice(&buffer[..n]);
        }
    }
    let mut out = io::stdout().lock();
    out.write_all(&(bytes.len() as u32).to_le_bytes())?;
    out.write_all(&bytes)
}
