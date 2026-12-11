use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::PathBuf;

const LIMIT: usize = 8 * 1024 * 1024;

#[cfg(unix)]
mod unix;

/// Per-user data outside the synchronized Documents tree.
#[derive(Clone, Copy)]
pub enum PrivateFile {
    Calculator,
    Clipboard,
    Snippets,
    Windows,
}

impl PrivateFile {
    fn name(self) -> &'static str {
        match self {
            Self::Calculator => "calculator-v1.bin",
            Self::Clipboard => "clipboard-v1.bin",
            Self::Snippets => "snippets-v1.bin",
            Self::Windows => "windows-v1.bin",
        }
    }

    fn path(self) -> io::Result<PathBuf> {
        let local = dirs::data_local_dir()
            .filter(|p| p.is_absolute())
            .ok_or(ErrorKind::NotFound)?;
        Ok(super::prepare(&local)?.join(self.name()))
    }

    /// Missing data means first launch. Damaged data must never be treated as empty.
    pub fn load(self) -> io::Result<Option<Vec<u8>>> {
        let path = self.path()?;
        let meta = match path.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            other => other?,
        };
        if !meta.is_file() || meta.len() > LIMIT as u64 {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut bytes = Vec::new();
        File::open(path)?
            .take(LIMIT as u64 + 1)
            .read_to_end(&mut bytes)?;
        self.crypt(&bytes, false).map(Some)
    }

    /// Encrypt before opening the temporary file. Only replace after a durable write.
    pub fn save(self, data: &[u8]) -> io::Result<()> {
        let path = self.path()?;
        let bytes = self.crypt(data, true)?;
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut options = File::options();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.create_new(true).write(true).open(&tmp)?;
        let result = (|| {
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }

    #[cfg(unix)]
    fn crypt(self, data: &[u8], protect: bool) -> io::Result<Vec<u8>> {
        let dir = dirs::config_local_dir()
            .filter(|p| p.is_absolute())
            .ok_or(ErrorKind::NotFound)?;
        let key = super::prepare(&dir)?.join("private-v1.key");
        unix::crypt(&key, self.name(), data, protect)
    }

    #[cfg(windows)]
    fn crypt(self, data: &[u8], protect: bool) -> io::Result<Vec<u8>> {
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        };

        if data.is_empty() || data.len() > LIMIT {
            return Err(ErrorKind::InvalidData.into());
        }
        let blob = |bytes: &[u8]| CRYPT_INTEGER_BLOB {
            cbData: bytes.len() as u32,
            pbData: bytes.as_ptr().cast_mut(),
        };
        let input = blob(data);
        let entropy = blob(self.name().as_bytes());
        let flags = CRYPTPROTECT_UI_FORBIDDEN;
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: Input and per-file entropy remain readable throughout the call.
        // DPAPI allocates the result with LocalAlloc for the current Windows user.
        unsafe {
            let ok = if protect {
                CryptProtectData(&input, null(), &entropy, null(), null(), flags, &mut out)
            } else {
                CryptUnprotectData(
                    &input,
                    null_mut(),
                    &entropy,
                    null(),
                    null(),
                    flags,
                    &mut out,
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            let size = out.cbData as usize;
            let result = if !out.pbData.is_null() && (1..=LIMIT).contains(&size) {
                Ok(std::slice::from_raw_parts(out.pbData, size).to_vec())
            } else {
                Err(ErrorKind::InvalidData.into())
            };
            LocalFree(out.pbData.cast());
            result
        }
    }
}

#[cfg(all(test, windows))]
#[path = "../tests/storage/private.rs"]
mod tests;
