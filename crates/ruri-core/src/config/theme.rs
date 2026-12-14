use super::{Config, plain, read};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

pub(super) fn load(path: &Path) -> io::Result<bool> {
    check_directory(path, false)?;
    let data = read(path, 128)?;
    match serde_json::from_slice::<String>(&data)?.as_str() {
        "Dark" => Ok(true),
        "LightBlue" | "LightGreen" | "LightOrange" | "LightPurple" => Ok(false),
        _ => Err(ErrorKind::InvalidData.into()),
    }
}

fn check_directory(path: &Path, create: bool) -> io::Result<()> {
    let shared = path.parent().ok_or(ErrorKind::InvalidInput)?;
    let projects = shared.parent().ok_or(ErrorKind::InvalidInput)?;
    if !plain(projects)?.is_dir() {
        return Err(ErrorKind::InvalidInput.into());
    }
    if create {
        match fs::create_dir(shared) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            other => other?,
        }
    }
    if !plain(shared)?.is_dir() {
        return Err(ErrorKind::InvalidInput.into());
    }
    Ok(())
}

pub(super) fn save(path: &Path, dark: bool, changed: bool) -> io::Result<()> {
    // The old settings file could be the only record of a non-default light theme.
    if !changed && (dark || path.try_exists()?) {
        return Ok(());
    }
    check_directory(path, true)?;
    match plain(path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err(ErrorKind::InvalidInput.into()),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let data: &[u8] = if dark {
        br#""Dark""#
    } else {
        br#""LightBlue""#
    };
    Config::write_file(path, data, |tmp| {
        if changed {
            return fs::rename(tmp, path);
        }
        // A concurrent save must win even if it arrived after the existence check.
        match fs::hard_link(tmp, path) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            other => other?,
        }
        fs::remove_file(tmp)
    })
}

impl Config {
    /// The title bar changes the theme without rewriting plugin preferences.
    pub fn save_theme(&self, settings: &Path) -> io::Result<()> {
        match ruri_storage::shared_theme(settings) {
            Some(path) => save(&path, self.dark, true),
            None => self.save(settings),
        }
    }
}
