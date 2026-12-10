use crate::Control;
use interprocess::local_socket::tokio::{Stream, prelude::*};
use std::fs::{File, TryLockError};
use std::io::{self, ErrorKind};
use std::path::Path;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc::Sender;
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix::Endpoint;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Endpoint;

const PREFIX: [u8; 2] = [b'R', 1];
const ACK: u8 = 0x06;

/// Exclusive session lease. Keep it alive until the socket listener has closed.
pub struct Instance {
    endpoint: Endpoint,
    _lease: File,
}

/// Call once before starting threads. Long Unix socket paths require the private
/// project directory to stay current for the lifetime of the process.
/// Only the forwarding CLI needs a temporary reactor.
/// A stopped daemon stays stopped for quit and version commands.
pub fn acquire(command: Control) -> Result<Option<Instance>, String> {
    if command == Control::Version {
        return Ok(None);
    }
    ruri_storage::root()
        .and_then(|dir| claim(command, "ruri", &dir))
        .map_err(|error| format!("Local instance: {error}"))
}

fn claim(command: Control, name: &str, dir: &Path) -> io::Result<Option<Instance>> {
    let endpoint = Endpoint::new(name, dir)?;
    if endpoint.lock.is_symlink() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let lease = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&endpoint.lock)?;
    match lease.try_lock() {
        Ok(()) if command == Control::Quit => Ok(None),
        Ok(()) => Ok(Some(Instance {
            endpoint,
            _lease: lease,
        })),
        Err(TryLockError::Error(error)) => Err(error),
        Err(TryLockError::WouldBlock) => {
            tokio::runtime::Builder::new_current_thread()
                .enable_io()
                .enable_time()
                .build()?
                .block_on(async {
                    timeout(Duration::from_secs(3), forward(&endpoint, command)).await?
                })?;
            Ok(None)
        }
    }
}

async fn forward(endpoint: &Endpoint, command: Control) -> io::Result<()> {
    // The owner takes the lease before Iced starts serving. Retry only connection
    // establishment, never a possibly delivered toggle.
    let mut delay = Duration::from_millis(10);
    let mut stream = loop {
        match Stream::connect(endpoint.name()?).await {
            Ok(stream) => break stream,
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::NotFound | ErrorKind::ConnectionRefused | ErrorKind::WouldBlock
                ) =>
            {
                sleep(delay).await;
                delay = (delay * 2).min(Duration::from_millis(100));
            }
            Err(error) => return Err(error),
        }
    };
    endpoint.check(&stream)?;
    stream
        .write_all(&[PREFIX[0], PREFIX[1], command as u8])
        .await?;
    if stream.read_u8().await? != ACK {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(())
}

impl Instance {
    /// Serves at most eight clients on the Iced reactor. Closing the receiver
    /// cancels pending clients and releases the endpoint before the lease.
    pub async fn serve(self, sender: Sender<Control>) -> Result<(), String> {
        let listener = self.endpoint.listen().map_err(|error| error.to_string())?;
        let mut clients = JoinSet::new();
        loop {
            tokio::select! {
                _ = sender.closed() => return Ok(()),
                accepted = listener.accept(), if clients.len() < 8 => {
                    let stream = accepted.map_err(|error| error.to_string())?;
                    if self.endpoint.check(&stream).is_ok() {
                        clients.spawn(timeout(Duration::from_secs(1), receive(stream, sender.clone())));
                    }
                }
                Some(result) = clients.join_next(), if !clients.is_empty() => {
                    // Invalid, disconnected or slow clients are isolated from the listener.
                    if let Err(error) = result {
                        return Err(error.to_string());
                    }
                }
            }
        }
    }
}

async fn receive(mut stream: Stream, sender: Sender<Control>) -> io::Result<()> {
    let mut frame = [0; 3];
    stream.read_exact(&mut frame).await?;
    if frame[..2] != PREFIX {
        return Err(ErrorKind::InvalidData.into());
    }
    let command = Control::decode(frame[2]).ok_or(ErrorKind::InvalidData)?;
    let permit = sender.reserve().await.map_err(|_| ErrorKind::BrokenPipe)?;
    stream.write_u8(ACK).await?;
    permit.send(command);
    Ok(())
}

#[cfg(test)]
mod tests;
