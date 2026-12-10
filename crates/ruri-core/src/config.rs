//! Bounded configuration files and plugin discovery before daemon startup.
use crate::Plugin;
use ruri_protocol::{Binding, Manifest, Permission, Settings};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

#[cfg(any(windows, test))]
mod dll;
#[cfg(windows)]
pub use dll::discover_windows;

const CONFIG_LIMIT: usize = 1024 * 1024;
const MANIFEST_LIMIT: usize = 64 * 1024;

/// Persist only explicit choices. Changing a plugin's contract requires fresh consent.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Preference {
    version: String,
    executable: PathBuf,
    permissions: Vec<Permission>,
    enabled: bool,
    global: bool,
    settings: Settings,
    #[serde(default)]
    bindings: BTreeMap<String, Binding>,
}

/// Versioned, per-user preferences. Contains no credentials.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    version: u32,
    pub shortcut: String,
    pub dark: bool,
    pub keep_window: bool,
    pub debounce_ms: u64,
    plugins: BTreeMap<String, Preference>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            shortcut: "Alt+Space".into(),
            dark: true,
            keep_window: true,
            debounce_ms: 120,
            plugins: BTreeMap::new(),
        }
    }
}

fn read(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    if !path.symlink_metadata()?.is_file() {
        return Err(io::Error::other("expected regular file"));
    }
    let mut buffer = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut buffer)?;
    if buffer.len() > limit {
        return Err(io::Error::other("file too large"));
    }
    Ok(buffer)
}

impl Config {
    /// Recover malformed JSON without silently overwriting the original.
    pub fn load(path: &Path) -> io::Result<(Self, Option<String>)> {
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
            Ok(_) => Err(io::Error::other("unsupported settings version")),
            Err(_) => {
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                fs::rename(path, path.with_extension(format!("invalid-{stamp}")))?;
                Ok((Self::default(), Some("Damaged settings backed up".into())))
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

    /// Commit by same-directory rename after a successful durable write.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let data = serde_json::to_vec_pretty(self)?;
        if data.len() > CONFIG_LIMIT {
            return Err(io::Error::other("settings too large"));
        }
        fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut options = File::options();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.write(true).create_new(true).open(&tmp)?;
        let result = (|| {
            file.write_all(&data)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }

    fn resolve(
        &self,
        dir: &Path,
        bytes: &[u8],
        bundled: bool,
        library: Option<&std::ffi::OsStr>,
    ) -> Result<Plugin, String> {
        let mut manifest: Manifest =
            serde_json::from_slice(bytes).map_err(|_| "Invalid manifest JSON")?;
        let file = manifest.validate()?;
        let base = dir.canonicalize().map_err(|_| "Missing plugin folder")?;
        let executable = base.join(file);
        let valid_entry = match library {
            Some(name) => name == file && file.ends_with(".dll"),
            None => !cfg!(windows) || file.ends_with(".exe"),
        };
        if !valid_entry
            || !executable.symlink_metadata().is_ok_and(|m| m.is_file())
            || executable.canonicalize().ok().as_ref() != Some(&executable)
        {
            return Err(format!("Missing or unsafe executable for {}", manifest.id));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if library.is_none()
                && !executable
                    .metadata()
                    .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
            {
                return Err("Plugin is not executable".into());
            }
        }
        let bundled_files = bundled && manifest.id == "ruri.files";
        if bundled_files && !cfg!(windows) {
            manifest
                .settings
                .retain(|f| !matches!(f.id.as_str(), "external" | "guard_space"));
        }
        let pref = self.plugins.get(&manifest.id).filter(|p| {
            // Moving a trusted bundle must not re-enable disabled sources or drop exclusions.
            (p.executable == executable
                || (bundled && p.executable.file_name() == executable.file_name()))
                && p.version == manifest.version
                && p.permissions == manifest.permissions
        });
        let mut settings = Settings::new();
        if let Some(pref) = pref {
            for command in &mut manifest.commands {
                if let Some(binding) = pref.bindings.get(&command.id) {
                    command.binding = binding.clone();
                }
            }
        }
        // Existing custom-only Files installations must not gain additional search sources.
        let custom_files = bundled_files
            && pref
                .and_then(|p| p.settings.get("roots"))
                .is_some_and(|roots| !roots.trim().is_empty());
        for field in &manifest.settings {
            let saved = pref.and_then(|p| p.settings.get(&field.id));
            let default = if custom_files
                && matches!(
                    field.id.as_str(),
                    "applications" | "desktop" | "documents" | "downloads"
                ) {
                "false"
            } else {
                &field.default
            };
            let value = saved.map_or(default, String::as_str);
            settings.insert(field.id.clone(), value.to_owned());
        }
        Ok(Plugin {
            enabled: pref.map_or(bundled, |p| p.enabled),
            global: pref.map_or(bundled && manifest.global_search, |p| p.global),
            manifest,
            executable,
            settings,
        })
    }
}

/// Scan direct children only. External installations are disabled until explicitly enabled.
pub fn discover(
    config: &Config,
    bundled: &[(&Path, &[u8])],
    user: &Path,
) -> (Vec<Plugin>, Vec<String>) {
    let installed = bundled
        .iter()
        .map(|(dir, bytes)| config.resolve(dir, bytes, true, None));
    collect_plugins(config, installed, user)
}

fn collect_plugins(
    config: &Config,
    installed: impl IntoIterator<Item = Result<Plugin, String>>,
    user: &Path,
) -> (Vec<Plugin>, Vec<String>) {
    let mut warnings = Vec::new();
    let mut plugins = BTreeMap::new();
    let mut add = |result: Result<Plugin, String>| match result {
        Ok(p) if plugins.contains_key(&p.manifest.id) => {
            warnings.push(format!("Duplicate plugin {}", p.manifest.id));
        }
        Ok(p) => {
            plugins.insert(p.manifest.id.clone(), p);
        }
        Err(e) => warnings.push(e),
    };
    for plugin in installed {
        add(plugin);
    }
    match user.read_dir() {
        Ok(entries) => {
            let mut entries: Vec<_> = entries.take(65).collect();
            entries.sort_by_key(|e| e.as_ref().ok().map(|d| d.file_name()));
            if entries.len() > 64 {
                add(Err("Too many plugin directories".into()));
            } else {
                for entry in entries {
                    match entry {
                        Ok(dir) if dir.file_type().is_ok_and(|t| t.is_dir()) => {
                            let path = dir.path();
                            add(read(&path.join("manifest.json"), MANIFEST_LIMIT)
                                .map_err(|_| "Unreadable plugin manifest".to_string())
                                .and_then(|bytes| config.resolve(&path, &bytes, false, None)));
                        }
                        Err(_) => add(Err("Cannot inspect plugin directory".into())),
                        _ => {}
                    }
                }
            }
        }
        Err(e) if e.kind() != io::ErrorKind::NotFound => add(Err("Cannot read plugins".into())),
        _ => {}
    }
    (plugins.into_values().collect(), warnings)
}

/// User settings and standalone plugins share the application's private directory.
pub fn paths() -> io::Result<(PathBuf, PathBuf)> {
    let root = ruri_storage::root()?;
    Ok((root.join("settings.json"), root.join("plugins")))
}
