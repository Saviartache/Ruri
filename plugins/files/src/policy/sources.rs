use super::Policy;
use ruri_plugin_sdk::{Manifest, Settings, tr};
use std::path::Path;

#[cfg(test)]
#[path = "../../tests/policy/sources.rs"]
mod tests;

impl Policy {
    pub fn from_settings(settings: &Settings, project: &Path) -> Result<Self, &'static str> {
        let roots = settings.get("roots").map_or("", String::as_str);
        let external = settings.get("external").is_some_and(|v| v == "true");
        #[cfg(windows)]
        if super::lines(roots).any(|p| !super::windows::allowed_drive(Path::new(p), external)) {
            return Err(tr(
                "Choose a local folder or allow mapped and removable drives",
                "Выберите локальную папку или разрешите сетевые и съёмные диски",
            ));
        }
        let exclusions = match settings.get("exclusions") {
            Some(rules) => rules,
            None if !roots.trim().is_empty() => "",
            None => &default_exclusions()?,
        };
        let mut policy = Self::new(roots, exclusions, project)?;
        #[cfg(windows)]
        if policy
            .roots
            .iter()
            .any(|p| !super::windows::allowed_drive(p, external))
        {
            return Err(tr(
                "The selected folder resolves to an unsupported drive",
                "Выбранная папка находится на неподдерживаемом диске",
            ));
        }
        policy.content = settings.get("content").is_some_and(|v| v == "true");
        policy.hidden = settings.get("hidden").is_some_and(|v| v == "true");
        policy.ignore_files = settings.get("ignore_files").is_none_or(|v| v == "true");
        policy.external = external;
        policy.guard_space = settings.get("guard_space").is_some_and(|v| v == "true");
        let automatic = policy.roots.is_empty();
        let enabled = |key: &str| {
            settings
                .get(key)
                .map_or(automatic && key != "media", |v| v == "true")
        };
        policy.applications = enabled("applications");
        if !["desktop", "downloads", "documents", "media"]
            .into_iter()
            .any(enabled)
        {
            return Ok(policy);
        }
        let Some(home) = dirs::home_dir().filter(|p| p.is_absolute()) else {
            return Ok(policy);
        };
        let Ok(canonical_home) = home.canonicalize() else {
            return Ok(policy);
        };
        // An existing XDG configuration can explicitly disable a folder by mapping it to HOME.
        #[cfg(target_os = "linux")]
        let fallback_allowed = dirs::config_dir()
            .is_none_or(|dir| matches!(dir.join("user-dirs.dirs").try_exists(), Ok(false)));
        #[cfg(not(target_os = "linux"))]
        let fallback_allowed = true;
        for (key, fallback, resolve) in [
            ("desktop", "Desktop", dirs::desktop_dir as fn() -> _),
            ("downloads", "Downloads", dirs::download_dir),
            ("documents", "Documents", dirs::document_dir),
            ("media", "Pictures", dirs::picture_dir),
            ("media", "Music", dirs::audio_dir),
            ("media", "Videos", dirs::video_dir),
        ] {
            if enabled(key)
                && let Some(path) =
                    resolve().or_else(|| fallback_allowed.then(|| home.join(fallback)))
            {
                policy.add_standard(&path, &canonical_home);
            }
        }
        Ok(policy)
    }

    fn add_standard(&mut self, path: &Path, home: &Path) {
        #[cfg(windows)]
        if !super::windows::allowed_drive(path, self.external) {
            return;
        }
        if !path.is_absolute() || !path.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return;
        }
        let Ok(path) = path.canonicalize() else {
            return;
        };
        // A disabled or redirected known folder must never expand to an entire profile or disk.
        if path.parent().is_none() || home.starts_with(&path) || !self.valid_root(&path) {
            return;
        }
        #[cfg(windows)]
        if !super::windows::allowed_drive(&path, self.external) {
            return;
        }
        self.insert(path);
    }
}

// Standalone SDK clients can omit the defaults supplied by the desktop host.
fn default_exclusions() -> Result<String, &'static str> {
    let manifest: Manifest = serde_json::from_slice(include_bytes!("../../manifest.json"))
        .map_err(|_| {
            tr(
                "Invalid Files manifest",
                "Неверный манифест плагина «Файлы»",
            )
        })?;
    manifest
        .settings
        .into_iter()
        .find(|f| f.id == "exclusions")
        .map(|f| f.default)
        .ok_or_else(|| {
            tr(
                "Missing Files exclusions",
                "В плагине «Файлы» не заданы исключения",
            )
        })
}
