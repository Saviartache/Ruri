use super::LIMIT;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use zeroize::Zeroizing;

const NONCE: usize = 24;
const TAG: usize = 16;
type Key = Zeroizing<[u8; 32]>;

fn random(bytes: &mut [u8]) -> io::Result<()> {
    getrandom::fill(bytes).map_err(|_| io::Error::other("Secure randomness unavailable"))
}

fn read_key(path: &Path) -> io::Result<Key> {
    let mut file = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o077 != 0
        || meta.len() != 32
    {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let mut key = Key::default();
    file.read_exact(key.as_mut())?;
    Ok(key)
}

fn load_key(path: &Path, create: bool) -> io::Result<Key> {
    match read_key(path) {
        Err(e) if create && e.kind() == ErrorKind::NotFound => {}
        result => return result,
    }
    let mut key = Key::default();
    random(key.as_mut())?;
    let mut suffix = [0; 8];
    random(&mut suffix)?;
    let tmp = path.with_extension(format!("{:016x}.tmp", u64::from_ne_bytes(suffix)));
    let mut file = File::options()
        .mode(0o600)
        .create_new(true)
        .write(true)
        .open(&tmp)?;
    // Concurrent plugin processes can only publish a complete key, never replace one.
    let result = (|| {
        file.write_all(key.as_ref())?;
        file.sync_all()?;
        match fs::hard_link(&tmp, path) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => read_key(path),
            other => other.map(|()| key),
        }
    })();
    fs::remove_file(tmp)?;
    result
}

pub(super) fn crypt(path: &Path, name: &str, data: &[u8], protect: bool) -> io::Result<Vec<u8>> {
    if data.is_empty() || data.len() > LIMIT || (protect && data.len() > LIMIT - TAG - NONCE) {
        return Err(ErrorKind::InvalidData.into());
    }
    let key = load_key(path, protect)?;
    let cipher = XChaCha20Poly1305::new((&*key).into());
    let aad = name.as_bytes();
    if protect {
        let mut nonce = XNonce::default();
        random(&mut nonce)?;
        let encrypted = cipher
            .encrypt(&nonce, Payload { msg: data, aad })
            .map_err(|_| ErrorKind::InvalidData)?;
        return Ok([nonce.as_slice(), &encrypted].concat());
    }
    let (nonce, msg) = data
        .split_first_chunk::<NONCE>()
        .ok_or(ErrorKind::InvalidData)?;
    cipher
        .decrypt(nonce.into(), Payload { msg, aad })
        .map_err(|_| ErrorKind::InvalidData.into())
}

#[cfg(test)]
#[path = "../../tests/storage/unix.rs"]
mod tests;
