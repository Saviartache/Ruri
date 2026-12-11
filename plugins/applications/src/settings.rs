use ruri_plugin_sdk::{RpcError, Settings, tr};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(super) struct Options {
    pub roots: Vec<PathBuf>,
    pub rules: Vec<String>,
    pub aliases: BTreeMap<String, String>,
    pub shortcuts: Vec<(String, PathBuf)>,
    pub action: String,
    pub minutes: u64,
    pub executables: Vec<PathBuf>,
}

fn lines<'a>(settings: &'a Settings, key: &str) -> impl Iterator<Item = &'a str> {
    settings
        .get(key)
        .into_iter()
        .flat_map(|text| text.lines())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn pair(line: &str) -> Result<(&str, &str), RpcError> {
    line.split_once('=')
        .map(|(key, value)| (key.trim(), value.trim()))
        .filter(|(k, v)| !k.is_empty() && !v.is_empty())
        .ok_or_else(|| {
            RpcError::new(tr(
                "Use one name = value per line",
                "Укажите по одной паре «имя = значение» в строке",
            ))
        })
}

fn local(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
        use windows_sys::Win32::System::WindowsProgramming::DRIVE_FIXED;
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return false;
        };
        let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
            return false;
        };
        let drive = [letter as u16, b':' as u16, b'\\' as u16, 0];
        // SAFETY: drive is a terminated local drive name.
        if unsafe { GetDriveTypeW(drive.as_ptr()) } != DRIVE_FIXED {
            return false;
        }
    }
    path.is_absolute()
        && !path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
}

pub(super) fn executable(value: &str, rules: &[String]) -> Result<PathBuf, RpcError> {
    let path = Path::new(value);
    if local(path)
        && valid_executable(path, value)
        && !path
            .iter()
            .any(|name| ruri_app_catalog::excluded(&name.to_string_lossy().to_lowercase(), rules))
    {
        return Ok(path.to_owned());
    }
    Err(RpcError::new(tr(
        "Choose a local application outside excluded folders (.exe, .app or Linux executable)",
        "Выберите локальное приложение вне исключённых папок (.exe, .app или файл запуска Linux)",
    )))
}

#[cfg(not(target_os = "linux"))]
fn valid_executable(path: &Path, value: &str) -> bool {
    let bundle = cfg!(target_os = "macos");
    ruri_storage::import_path(value, if bundle { "app" } else { "exe" }).is_some()
        && ruri_app_catalog::valid_path(path, bundle)
}

#[cfg(target_os = "linux")]
fn valid_executable(path: &Path, _: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    ruri_app_catalog::valid_path(path, false)
        && ruri_app_catalog::trusted(path)
        && path.metadata().is_ok_and(|m| m.mode() & 0o111 != 0)
}

fn protected(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default();
    [
        "explorer.exe",
        "ruri.exe",
        "dwm.exe",
        "sihost.exe",
        "Finder.app",
        "Dock.app",
        "SystemUIServer.app",
        "Ruri.app",
        "ruri",
        "gnome-shell",
        "plasmashell",
        "xfdesktop",
        "cinnamon",
    ]
    .iter()
    .any(|blocked| name.eq_ignore_ascii_case(blocked))
}

impl Options {
    pub fn shortcut_path(&self, action: &str) -> Result<PathBuf, RpcError> {
        let (_, path) = action
            .strip_prefix("shortcut.")
            .and_then(|s| s.parse::<usize>().ok())
            .and_then(|i| self.shortcuts.get(i))
            .ok_or_else(|| RpcError::new(tr("Unknown shortcut", "Неизвестное сочетание клавиш")))?;
        executable(&path.to_string_lossy(), &self.rules)
    }

    pub fn parse(settings: &Settings) -> Result<Self, RpcError> {
        let mut roots = if settings.get("start_menu").is_none_or(|v| v == "true") {
            ruri_app_catalog::roots()
        } else {
            Vec::new()
        };
        for line in lines(settings, "roots") {
            let path = Path::new(line);
            if !local(path) || !ruri_app_catalog::valid_path(path, true) {
                return Err(RpcError::new(tr(
                    "Choose an existing absolute local folder",
                    "Укажите полный путь к существующей локальной папке",
                )));
            }
            if !roots.iter().any(|p| p == path) {
                roots.push(path.to_owned());
            }
        }
        let rules: Vec<_> = lines(settings, "exclusions")
            .map(str::to_lowercase)
            .collect();
        let mut aliases = BTreeMap::new();
        for line in lines(settings, "aliases") {
            let (alias, app) = pair(line)?;
            if aliases
                .insert(alias.to_lowercase(), app.to_owned())
                .is_some()
            {
                return Err(RpcError::new(tr(
                    "Duplicate application alias",
                    "Псевдоним приложения уже используется",
                )));
            }
        }
        let shortcuts = lines(settings, "hotkeys")
            .map(|line| {
                let (key, app) = pair(line)?;
                Ok((key.to_owned(), executable(app, &rules)?))
            })
            .collect::<Result<Vec<_>, RpcError>>()?;
        let action = settings
            .get("hotkey_action")
            .map_or("Activate", String::as_str);
        let mut executables = Vec::new();
        let minutes = if settings.get("auto_quit").is_some_and(|v| v == "true") {
            for value in lines(settings, "executables") {
                let path = executable(value, &rules)?;
                if protected(&path) {
                    return Err(RpcError::new(tr(
                        "Auto Quit cannot close the desktop or Ruri",
                        "Автозакрытие недоступно для рабочего стола и Ruri",
                    )));
                }
                if !executables.contains(&path) {
                    executables.push(path);
                }
            }
            if executables.is_empty() {
                return Err(RpcError::new(tr(
                    "Choose at least one application for Auto Quit",
                    "Выберите хотя бы одно приложение для автозакрытия",
                )));
            }
            settings
                .get("minutes")
                .map_or("15", String::as_str)
                .parse::<u64>()
                .ok()
                .filter(|v| matches!(v, 5 | 10 | 15 | 30 | 60 | 120))
                .ok_or_else(|| {
                    RpcError::new(tr(
                        "Invalid Auto Quit delay",
                        "Неверная задержка автозакрытия",
                    ))
                })?
        } else {
            0
        };
        if roots.len() > 32
            || aliases.len() > 256
            || rules.len() > 256
            || shortcuts.len() > 64
            || executables.len() > 64
        {
            return Err(RpcError::new(tr(
                "Too many application folders, aliases or rules",
                "Слишком много папок приложений, псевдонимов или правил",
            )));
        }
        Ok(Self {
            roots,
            rules,
            aliases,
            shortcuts,
            action: action.to_owned(),
            minutes,
            executables,
        })
    }
}
