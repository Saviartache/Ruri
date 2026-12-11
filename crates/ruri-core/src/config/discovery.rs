use super::{Config, MANIFEST_LIMIT, compatibility, plain, read};
use crate::Plugin;
use ruri_protocol::tr;
use std::collections::{BTreeMap, btree_map::Entry};
use std::io;
use std::path::{Path, PathBuf};

const ENTRY_LIMIT: usize = 64;

#[derive(Clone, Copy)]
enum Format {
    Package,
    #[cfg(any(windows, test))]
    Dll,
}

/// Inspect direct children of the installation and user roots, without executing plugins.
pub fn discover(config: &Config, install: &Path, user: &Path) -> (Vec<Plugin>, Vec<String>) {
    #[cfg(windows)]
    {
        discover_windows(config, install, user)
    }
    #[cfg(not(windows))]
    {
        let mut registry = Registry::default();
        registry.scan(config, &install.join("bundled"), true, Format::Package);
        registry.scan(config, user, false, Format::Package);
        registry.finish(config)
    }
}

#[cfg(any(windows, test))]
pub(super) fn discover_windows(
    config: &Config,
    install: &Path,
    user: &Path,
) -> (Vec<Plugin>, Vec<String>) {
    let mut registry = Registry::default();
    registry.scan(config, &install.join("bundled"), true, Format::Dll);
    registry.scan(config, &install.join("plugins"), false, Format::Dll);
    registry.scan(config, user, false, Format::Package);
    registry.finish(config)
}

#[derive(Default)]
struct Registry {
    plugins: BTreeMap<String, Plugin>,
    warnings: Vec<String>,
}

impl Registry {
    fn scan(&mut self, config: &Config, root: &Path, bundled: bool, format: Format) {
        let entries = match entries(root, bundled) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return,
            Err(error) => {
                self.warn(root, error);
                return;
            }
        };
        for path in entries {
            match candidate(config, &path, bundled, format) {
                Ok(Some(plugin)) => {
                    if let Entry::Vacant(slot) =
                        self.plugins.entry(plugin.manifest.id.to_ascii_lowercase())
                    {
                        slot.insert(plugin);
                    } else {
                        let error = tr("Duplicate plugin", "Дубликат плагина");
                        self.warn(&path, format_args!("{error} {}", plugin.manifest.id));
                    }
                }
                Ok(None) => {}
                Err(error) => self.warn(&path, error),
            }
        }
    }

    fn warn(&mut self, path: &Path, error: impl std::fmt::Display) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.warnings
            .push(format!("{}: {error}", name.escape_debug()));
    }

    fn finish(mut self, config: &Config) -> (Vec<Plugin>, Vec<String>) {
        compatibility::apply(config, &mut self.plugins, &mut self.warnings);
        (self.plugins.into_values().collect(), self.warnings)
    }
}

fn entries(root: &Path, bundled: bool) -> io::Result<Vec<PathBuf>> {
    // macOS places Resources beside the canonical executable's directory.
    // Check that boundary before following a child of the distribution root.
    if bundled && !plain(root.parent().ok_or(io::ErrorKind::InvalidInput)?)?.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if !plain(root)?.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut paths = root
        .canonicalize()?
        .read_dir()?
        .take(ENTRY_LIMIT + 1)
        .map(|entry| entry.map(|e| e.path()))
        .collect::<io::Result<Vec<_>>>()?;
    if paths.len() > ENTRY_LIMIT {
        return Err(io::Error::other(tr(
            "Too many entries in plugins folder",
            "В папке плагинов слишком много файлов",
        )));
    }
    paths.sort_unstable();
    Ok(paths)
}

fn candidate(
    config: &Config,
    path: &Path,
    bundled: bool,
    format: Format,
) -> Result<Option<Plugin>, String> {
    match format {
        Format::Package => {
            let metadata = plain(path).map_err(|_| {
                tr(
                    "Invalid plugin directory entry",
                    "Некорректный объект в папке плагинов",
                )
            })?;
            if !metadata.is_dir() {
                return Ok(None);
            }
            let bytes = read(&path.join("manifest.json"), MANIFEST_LIMIT).map_err(|_| {
                tr(
                    "Unreadable plugin manifest",
                    "Не удалось прочитать манифест плагина",
                )
            })?;
            config.resolve(path, &bytes, bundled, None).map(Some)
        }
        #[cfg(any(windows, test))]
        Format::Dll => {
            if !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("dll"))
            {
                return Ok(None);
            }
            if !plain(path).is_ok_and(|m| m.is_file()) {
                return Err(tr(
                    "Expected a regular plugin DLL",
                    "DLL плагина должна быть обычным файлом",
                )
                .into());
            }
            let file = std::fs::File::open(path)
                .map_err(|_| tr("Cannot open plugin DLL", "Не удалось открыть DLL плагина"))?;
            super::dll::resolve_library(config, path, &file, bundled).map(Some)
        }
    }
}
