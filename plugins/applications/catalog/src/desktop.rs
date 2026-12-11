use ruri_plugin_sdk::{Language, Outcome, RpcError, language, tr};
use rustix::fs::{Mode, OFlags, open};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::{Command, Stdio};

pub fn trusted(path: &Path) -> bool {
    let uid = rustix::process::geteuid().as_raw();
    path.ancestors().all(|part| {
        part.symlink_metadata().is_ok_and(|meta| {
            !meta.is_symlink() && (meta.uid() == 0 || meta.uid() == uid) && meta.mode() & 0o022 == 0
        })
    })
}

// Limit reads even if a desktop file grows during discovery. Never interpret Exec ourselves.
pub(super) fn title(path: &Path) -> Option<String> {
    const LIMIT: u64 = 128 * 1024;
    let mut text = String::new();
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let file = std::fs::File::from(open(path, flags, Mode::empty()).ok()?);
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    file.take(LIMIT + 1).read_to_string(&mut text).ok()?;
    if text.len() as u64 > LIMIT {
        return None;
    }
    let mut entry = false;
    let mut name = None;
    let mut localized = None;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            entry = line == "[Desktop Entry]";
        } else if entry && let Some((key, value)) = line.split_once('=') {
            match key {
                "Hidden" | "NoDisplay" if value == "true" => return None,
                "Type" if value != "Application" => return None,
                "Name" if !value.is_empty() && value.len() <= 256 => name = Some(value),
                "Name[ru]" if !value.is_empty() && value.len() <= 256 => localized = Some(value),
                _ => {}
            }
        }
    }
    let name = localized
        .filter(|_| language() == Language::Ru)
        .or(name)
        .unwrap_or(path.file_stem()?.to_str()?);
    (!name.chars().any(char::is_control)).then(|| name.to_owned())
}

/// Only launch a validated catalogue selection, never an arbitrary file search hit.
pub fn launch(path: &Path) -> Result<Outcome, RpcError> {
    if !trusted(path) || !path.is_file() || path.extension().is_none_or(|s| s != "desktop") {
        return Err(RpcError::new(tr(
            "Choose a trusted desktop entry outside shared writable folders",
            "Выберите безопасный файл .desktop вне общедоступных папок с правом записи",
        )));
    }
    if Command::new("/usr/bin/gio")
        .arg("launch")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
    {
        return Ok(Outcome::None);
    }
    Err(RpcError::new(tr(
        "Cannot launch this desktop entry. Check gio and the application",
        "Не удалось запустить приложение. Проверьте gio и файл .desktop",
    )))
}
