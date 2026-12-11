use super::{Config, Preference, plain};
use crate::Plugin;
use ruri_protocol::{Manifest, Settings, language, tr};
use std::ffi::OsStr;
use std::path::Path;

impl Config {
    pub(super) fn resolve(
        &self,
        dir: &Path,
        bytes: &[u8],
        bundled: bool,
        library: Option<&OsStr>,
    ) -> Result<Plugin, String> {
        let mut manifest: Manifest = serde_json::from_slice(bytes)
            .map_err(|_| tr("Invalid manifest JSON", "Ошибка JSON в манифесте плагина"))?;
        let filename = manifest.validate()?;
        let executable = dir.join(filename);
        let valid_type = match library {
            Some(name) => {
                name == filename
                    && executable
                        .extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case("dll"))
            }
            None => {
                !cfg!(windows)
                    || executable
                        .extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
            }
        };
        let metadata = plain(&executable).ok().filter(|m| m.is_file());
        if !valid_type
            || metadata.is_none()
            || executable.canonicalize().ok().as_ref() != Some(&executable)
        {
            return Err(tr(
                "Missing or unsafe plugin executable",
                "Исполняемый файл плагина отсутствует или небезопасен",
            )
            .into());
        }
        #[cfg(unix)]
        if library.is_none() {
            use std::os::unix::fs::PermissionsExt;
            if !metadata.is_some_and(|m| m.permissions().mode() & 0o111 != 0) {
                return Err(tr("Plugin is not executable", "Нет прав на запуск плагина").into());
            }
        }

        manifest.apply_platform();
        let recorded = self.plugins.get(&manifest.id);
        let pref = recorded.filter(|p| {
            if bundled {
                match p.bundled {
                    Some(origin) => origin,
                    None => legacy_bundle(&p.executable, dir, library.is_some()),
                }
            } else {
                p.bundled != Some(true)
                    && p.executable == executable
                    && p.version == manifest.version
                    && p.permissions.len() == manifest.permissions.len()
                    && manifest
                        .permissions
                        .iter()
                        .all(|v| p.permissions.contains(v))
            }
        });
        if let Some(pref) = pref {
            for command in &mut manifest.commands {
                if let Some(binding) = pref.bindings.get(&command.id) {
                    command.binding.clone_from(binding);
                }
            }
        }
        let settings = settings(&manifest, pref, bundled);
        let approved = match pref {
            // An unmarked record from a different installation could belong to an external
            // plugin. Preserve its privacy and require a decision about the new bundle.
            None => !bundled || recorded.is_none_or(|p| p.bundled.is_some()),
            Some(p) => {
                // Old flat DLL settings could come from an automatically enabled bundle.
                (bundled || library.is_none() || p.bundled.is_some())
                    && p.executable.file_name() == executable.file_name()
                    && manifest
                        .permissions
                        .iter()
                        .all(|v| p.permissions.contains(v))
            }
        };
        Ok(Plugin {
            bundled,
            enabled: approved && pref.map_or(bundled, |p| p.enabled),
            global: approved && pref.map_or(bundled && manifest.global_search, |p| p.global),
            manifest: manifest.localized(language()),
            executable,
            settings,
        })
    }
}

fn legacy_bundle(saved: &Path, directory: &Path, library: bool) -> bool {
    if library {
        directory
            .parent()
            .is_some_and(|install| saved.parent() == Some(install.join("plugins").as_path()))
    } else {
        let install = directory.parent().and_then(Path::parent);
        #[cfg(target_os = "macos")]
        if let Some(contents) = install.and_then(|dir| super::app_contents(dir, "Resources")) {
            return saved.parent() == Some(contents.join("MacOS").as_path());
        }
        // Unix workers in the original layout sat immediately beside the desktop binary.
        saved.parent() == install
    }
}

fn settings(manifest: &Manifest, pref: Option<&Preference>, bundled: bool) -> Settings {
    let mut settings: Settings = manifest
        .settings
        .iter()
        .map(|field| {
            let value = pref
                .and_then(|p| p.settings.get(&field.id))
                .unwrap_or(&field.default);
            (field.id.clone(), value.clone())
        })
        .collect();
    if let Some(pref) = pref.filter(|_| bundled) {
        for (key, toggles) in &manifest.compatibility.defaults_off_when_set {
            if pref.settings.get(key).is_some_and(|s| !s.trim().is_empty()) {
                for id in toggles.iter().filter(|id| !pref.settings.contains_key(*id)) {
                    if let Some(value) = settings.get_mut(id) {
                        "false".clone_into(value);
                    }
                }
            }
        }
    }
    settings
}
