use super::{Config, File, MANIFEST_LIMIT, Path, Plugin, Read, collect_plugins, io};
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

fn resolve_library(
    config: &Config,
    path: &Path,
    file: &File,
    bundled: &[&[u8]],
) -> Result<(bool, Plugin), String> {
    let name = path
        .file_name()
        .ok_or(tr("Missing plugin filename", "Нет имени файла плагина"))?;
    let dir = path
        .parent()
        .ok_or(tr("Missing plugin directory", "Нет папки плагина"))?;
    let bytes = manifest(BufReader::new(file)).map_err(|_| {
        let error = tr("Invalid plugin DLL", "Некорректная DLL плагина");
        format!("{error}: {}", name.to_string_lossy())
    })?;
    let trusted = bundled.contains(&bytes.as_slice());
    let plugin = config.resolve(dir, &bytes, trusted, Some(name))?;
    Ok((trusted, plugin))
}

impl Config {
    /// Recheck consent against the locked DLL immediately before loading its code.
    pub fn authorize_library(
        &self,
        path: &Path,
        file: &File,
        bundled: &[&[u8]],
    ) -> Result<(), String> {
        let (_, plugin) = resolve_library(self, path, file, bundled)?;
        if !plugin.enabled {
            return Err(tr("Plugin is disabled", "Плагин отключён").into());
        }
        Ok(())
    }
}

fn libraries(
    config: &Config,
    dir: &Path,
    bundled: &[&[u8]],
) -> io::Result<Vec<Result<Plugin, String>>> {
    if !dir.symlink_metadata()?.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut entries = dir.read_dir()?.take(65).collect::<io::Result<Vec<_>>>()?;
    if entries.len() > 64 {
        let error = tr(
            "Too many entries in plugins folder",
            "В папке плагинов слишком много файлов",
        );
        return Ok(vec![Err(error.into())]);
    }
    entries.sort_by_key(|e| e.file_name());
    let mut results = Vec::new();
    for entry in entries {
        let path = entry.path();
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("dll"))
        {
            continue;
        }
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            results.push(Err(tr(
                "Expected a regular plugin DLL",
                "DLL плагина должна быть обычным файлом",
            )
            .into()));
            continue;
        }
        let result = File::open(&path)
            .map_err(|_| tr("Cannot open plugin DLL", "Не удалось открыть DLL плагина").to_string())
            .and_then(|file| resolve_library(config, &path, &file, bundled));
        results.push(result);
    }
    let mut trusted = Vec::new();
    let mut external = Vec::new();
    for result in results {
        match result {
            Ok((true, plugin)) => trusted.push(plugin),
            other => external.push(other.map(|(_, p)| p)),
        }
    }
    migrate_applications(config, &mut trusted);
    Ok(trusted.into_iter().map(Ok).chain(external).collect())
}

/// Read DLLs beside the desktop executable, then independent user installations.
pub fn discover_windows(
    config: &Config,
    dir: &Path,
    bundled: &[&[u8]],
    user: &Path,
) -> (Vec<Plugin>, Vec<String>) {
    let installed = match libraries(config, dir, bundled) {
        Ok(items) => items,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(_) => vec![Err(tr(
            "Cannot inspect DLL directory",
            "Не удалось проверить папку с DLL",
        )
        .into())],
    };
    collect_plugins(config, installed, user)
}

fn migrate_applications(config: &Config, plugins: &mut [Plugin]) {
    let find = |id| plugins.iter().position(|p| p.manifest.id == id);
    let (Some(files), Some(apps)) = (find("ruri.files"), find("ruri.applications")) else {
        return;
    };
    let Ok([files, apps]) = plugins.get_disjoint_mut([files, apps]) else {
        return;
    };
    if !config.plugins.contains_key("ruri.applications") && apps.enabled {
        apps.enabled = files.enabled
            && files
                .settings
                .get("applications")
                .is_some_and(|s| s == "true");
        apps.global = files.global;
        if let Some(exclusions) = files.settings.get("exclusions") {
            apps.settings
                .insert("exclusions".into(), exclusions.clone());
        }
    }
    files.manifest.settings.retain(|f| f.id != "applications");
    files.manifest.description = ruri_protocol::tr(
        "Search indexed files and folders",
        "Поиск по проиндексированным файлам и папкам",
    )
    .into();
}

#[cfg(test)]
#[path = "../../tests/config/dll.rs"]
mod tests;
