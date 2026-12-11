use super::{Config, File, MANIFEST_LIMIT, Path, Plugin, Read, io};
use ruri_protocol::tr;
use std::io::{BufReader, Seek, SeekFrom};

fn word(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([data[offset], data[offset + 1]])
}

fn dword(data: &[u8], offset: usize) -> u32 {
    u32::from(word(data, offset)) | (u32::from(word(data, offset + 2)) << 16)
}

// Inspect the PE section table as data. Never load a plugin during discovery.
fn manifest(mut reader: impl Read + Seek) -> io::Result<Vec<u8>> {
    let invalid = io::ErrorKind::InvalidData;
    let mut dos = [0; 64];
    reader.read_exact(&mut dos)?;
    if &dos[..2] != b"MZ" {
        return Err(invalid.into());
    }
    reader.seek(SeekFrom::Start(dword(&dos, 60).into()))?;
    let mut pe = [0; 26];
    reader.read_exact(&mut pe)?;
    let count = word(&pe, 6);
    let optional = word(&pe, 20);
    let machine = match std::env::consts::ARCH {
        "x86_64" => 0x8664,
        "aarch64" => 0xaa64,
        _ => return Err(io::ErrorKind::Unsupported.into()),
    };
    if &pe[..4] != b"PE\0\0"
        || word(&pe, 4) != machine
        || !(1..=96).contains(&count)
        || !(112..=4096).contains(&optional)
        || word(&pe, 22) & 0x2000 == 0 // IMAGE_FILE_DLL
        || word(&pe, 24) != 0x20b
    {
        return Err(invalid.into());
    }
    reader.seek_relative(i64::from(optional - 2))?;
    let mut location = None;
    for _ in 0..count {
        let mut section = [0; 40];
        reader.read_exact(&mut section)?;
        if &section[..8] == b".ruri\0\0\0" {
            let size = dword(&section, 8);
            if location.is_some()
                || !(1..=MANIFEST_LIMIT).contains(&(size as usize))
                || size > dword(&section, 16)
            {
                return Err(invalid.into());
            }
            location = Some((dword(&section, 20), size));
        }
    }
    let (offset, size) = location.ok_or(invalid)?;
    if u64::from(offset) < reader.stream_position()? {
        return Err(invalid.into());
    }
    reader.seek(SeekFrom::Start(offset.into()))?;
    let mut bytes = vec![0; size as usize];
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}

pub(super) fn resolve_library(
    config: &Config,
    path: &Path,
    file: &File,
    bundled: bool,
) -> Result<Plugin, String> {
    let name = path
        .file_name()
        .ok_or(tr("Missing plugin filename", "Нет имени файла плагина"))?;
    let dir = path
        .parent()
        .ok_or(tr("Missing plugin directory", "Нет папки плагина"))?;
    let bytes = manifest(BufReader::new(file))
        .map_err(|_| tr("Invalid plugin DLL", "Некорректная DLL плагина"))?;
    config.resolve(dir, &bytes, bundled, Some(name))
}

impl Config {
    /// Recheck consent against the locked DLL immediately before loading its code.
    pub fn authorize_library(
        &self,
        path: &Path,
        file: &File,
        install: &Path,
    ) -> Result<(), String> {
        let parent = path.parent();
        let bundled = parent == Some(install.join("bundled").as_path());
        if !bundled && parent != Some(install.join("plugins").as_path()) {
            return Err(tr("Unexpected plugin directory", "Недопустимая папка плагина").into());
        }
        let plugin = resolve_library(self, path, file, bundled)?;
        if !plugin.enabled {
            return Err(tr("Plugin is disabled", "Плагин отключён").into());
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/config/dll.rs"]
mod tests;
