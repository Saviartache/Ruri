use super::{Config, plain, read};
use serde::de::value::StringDeserializer;
use serde::{Deserialize, Deserializer, Serialize};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

/// Names match the shared UI-kit theme file without linking the window system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    Dark,
    LightBlue,
    LightGreen,
    LightOrange,
    LightPurple,
}

pub(super) fn local<'de, D: Deserializer<'de>>(input: D) -> Result<Theme, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Preference {
        Named(Theme),
        LegacyDark(bool),
    }

    match Preference::deserialize(input)? {
        Preference::Named(theme) => Ok(theme),
        Preference::LegacyDark(true) => Ok(Theme::Dark),
        Preference::LegacyDark(false) => Ok(Theme::LightBlue),
    }
}

pub(super) fn load(path: &Path) -> io::Result<Theme> {
    check_directory(path, false)?;
    // Serde also accepts objects for enum variants. The shared file requires a string.
    let name = serde_json::from_slice::<String>(&read(path, 128)?)?;
    let input = StringDeserializer::<serde_json::Error>::new(name);
    Ok(Theme::deserialize(input)?)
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

pub(super) fn save(path: &Path, theme: Theme, changed: bool) -> io::Result<()> {
    // The old settings file could be the only record of a non-default light theme.
    if !changed && (theme == Theme::Dark || path.try_exists()?) {
        return Ok(());
    }
    check_directory(path, true)?;
    match plain(path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err(ErrorKind::InvalidInput.into()),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let data = serde_json::to_vec(&theme)?;
    Config::write_file(path, &data, |tmp| {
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
            Some(path) => save(&path, self.theme, true),
            None => self.save(settings),
        }
    }
}
