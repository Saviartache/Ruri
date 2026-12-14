//! Bounded configuration files and plugin discovery before daemon startup.
use crate::Plugin;
use ruri_protocol::{Binding, Permission, Settings, tr};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

mod compatibility;
mod discovery;
#[cfg(any(windows, test))]
mod dll;
mod resolve;
mod theme;
pub use discovery::discover;
pub use theme::Theme;
#[cfg(all(test, target_os = "macos"))]
#[path = "../tests/config/macos.rs"]
mod macos_tests;

const CONFIG_LIMIT: usize = 1024 * 1024;
const MANIFEST_LIMIT: usize = 64 * 1024;

/// Persist only explicit choices. Changing an external contract requires fresh consent.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Preference {
    version: String,
    executable: PathBuf,
    permissions: Vec<Permission>,
    enabled: bool,
    global: bool,
    settings: Settings,
    #[serde(default)]
    bundled: Option<bool>,
    #[serde(default)]
    bindings: BTreeMap<String, Binding>,
}

/// Versioned, per-user preferences. Contains no credentials.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    version: u32,
    pub shortcut: String,
    #[serde(skip_serializing, alias = "dark", deserialize_with = "theme::local")]
    pub theme: Theme,
    pub keep_window: bool,
    pub debounce_ms: u64,
    plugins: BTreeMap<String, Preference>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            shortcut: "Alt+Space".into(),
            theme: Theme::Dark,
            keep_window: true,
            debounce_ms: 120,
            plugins: BTreeMap::new(),
        }
    }
}

fn plain(path: &Path) -> io::Result<fs::Metadata> {
    let metadata = path.symlink_metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    if metadata.is_symlink() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(metadata)
}

fn read(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let metadata = plain(path)?;
    if !metadata.is_file() || metadata.len() > limit as u64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut buffer = Vec::with_capacity(metadata.len() as usize);
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut buffer)?;
    if buffer.len() > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(buffer)
}

impl Config {
    /// Recover malformed JSON without silently overwriting the original.
    pub fn load(path: &Path) -> io::Result<(Self, Option<String>)> {
        let (mut config, mut warning) = Self::load_settings(path)?;
        if let Some(shared) = ruri_storage::shared_theme(path) {
            match theme::load(&shared) {
                Ok(theme) => config.theme = theme,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(_) => {
                    let message = tr(
                        "Cannot load shared theme",
                        "Не удалось загрузить общую тему",
                    );
                    warning = Some(match warning {
                        Some(previous) => format!("{previous} · {message}"),
                        None => message.to_string(),
                    });
                }
            }
        }
        Ok((config, warning))
    }

    fn load_settings(path: &Path) -> io::Result<(Self, Option<String>)> {
        let data = match read(path, CONFIG_LIMIT) {
            Ok(data) => data,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Self::default(), None)),
            Err(e) => return Err(e),
        };
        match serde_json::from_slice::<Self>(&data) {
            Ok(mut config) if config.version == 1 => {
                config.debounce_ms = config.debounce_ms.min(500);
                Ok((config, None))
            }
            Ok(_) => Err(io::Error::other(tr(
                "unsupported settings version",
                "версия настроек не поддерживается",
            ))),
            Err(_) => {
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                fs::rename(path, path.with_extension(format!("invalid-{stamp}")))?;
                let warning = tr(
                    "Damaged settings backed up",
                    "Создана резервная копия повреждённых настроек",
                );
                Ok((Self::default(), Some(warning.into())))
            }
        }
    }

    /// Capture the exact capabilities shown on the settings page.
    pub fn remember(&mut self, plugins: &[Plugin]) {
        for plugin in plugins {
            let m = &plugin.manifest;
            self.plugins.insert(
                m.id.clone(),
                Preference {
                    version: m.version.clone(),
                    executable: plugin.executable.clone(),
                    permissions: m.permissions.clone(),
                    enabled: plugin.enabled,
                    global: plugin.global,
                    settings: plugin.settings.clone(),
                    bundled: Some(plugin.bundled),
                    bindings: m
                        .commands
                        .iter()
                        .filter(|c| c.binding != Binding::default())
                        .map(|c| (c.id.clone(), c.binding.clone()))
                        .collect(),
                },
            );
        }
    }

    /// Store local settings. Standalone configuration files retain their own theme.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        self.save_preferences(path, self.theme)
    }

    /// Only an explicit change may replace another application's shared theme.
    pub fn save_preferences(&self, path: &Path, previous_theme: Theme) -> io::Result<()> {
        #[derive(Serialize)]
        struct SettingsFile<'a> {
            #[serde(flatten)]
            config: &'a Config,
            #[serde(skip_serializing_if = "Option::is_none")]
            theme: Option<Theme>,
        }
        let shared = ruri_storage::shared_theme(path);
        let data = serde_json::to_vec_pretty(&SettingsFile {
            config: self,
            theme: shared.is_none().then_some(self.theme),
        })?;
        if data.len() > CONFIG_LIMIT {
            return Err(io::Error::other(tr(
                "settings too large",
                "слишком большой файл настроек",
            )));
        }
        fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        Self::write_file(path, &data, |tmp| {
            if let Some(shared) = shared {
                theme::save(&shared, self.theme, self.theme != previous_theme)?;
            }
            fs::rename(tmp, path)
        })
    }

    /// Publish a same-directory temporary file after a successful durable write.
    fn write_file(
        path: &Path,
        data: &[u8],
        commit: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<()> {
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut options = File::options();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.write(true).create_new(true).open(&tmp)?;
        let result = (|| {
            file.write_all(data)?;
            file.sync_all()?;
            drop(file);
            commit(&tmp)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}

#[cfg(target_os = "macos")]
fn app_contents<'a>(directory: &'a Path, leaf: &str) -> Option<&'a Path> {
    let contents = directory.parent()?;
    (directory.file_name()? == leaf
        && contents.file_name()? == "Contents"
        && contents.parent()?.extension()? == "app")
        .then_some(contents)
}

fn installation_root(exe: &Path) -> io::Result<PathBuf> {
    let directory = exe.parent().ok_or(io::ErrorKind::InvalidInput)?;
    #[cfg(target_os = "macos")]
    if let Some(contents) = app_contents(directory, "MacOS") {
        return Ok(contents.join("Resources"));
    }
    Ok(directory.to_owned())
}

/// Plugin installation root. Signed macOS packages stage plugins as app resources.
pub fn installation_dir() -> io::Result<PathBuf> {
    installation_root(&std::env::current_exe()?.canonicalize()?)
}

/// User settings and standalone plugins share the application's private directory.
pub fn paths() -> io::Result<(PathBuf, PathBuf)> {
    let root = ruri_storage::root()?;
    Ok((root.join("settings.json"), root.join("plugins")))
}
