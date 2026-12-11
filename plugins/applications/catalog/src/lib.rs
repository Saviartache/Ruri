//! Shared launcher catalogue for standalone Files and the Applications worker.
use ruri_plugin_sdk::{Action, Icon, SearchResult, tr};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[cfg(target_os = "linux")]
mod desktop;
#[cfg(target_os = "linux")]
pub use desktop::{launch, trusted};
#[cfg(test)]
#[path = "../tests/applications/mod.rs"]
mod tests;

const BUNDLES: bool = cfg!(target_os = "macos");
const EXTENSION: &str = if BUNDLES {
    "app"
} else if cfg!(windows) {
    "lnk"
} else {
    "desktop"
};

#[cfg(target_os = "macos")]
fn candidates() -> impl Iterator<Item = PathBuf> {
    [
        PathBuf::from("/Applications"),
        "/System/Applications".into(),
        "/System/Library/CoreServices/Applications".into(),
    ]
    .into_iter()
    .chain(dirs::home_dir().map(|home| home.join("Applications")))
}

#[cfg(windows)]
fn candidates() -> impl Iterator<Item = PathBuf> {
    use std::path::{Component, Prefix};
    [
        dirs::data_dir(),
        std::env::var_os("ProgramData").map(PathBuf::from),
    ]
    .into_iter()
    .flatten()
    .filter(|root| {
        matches!(root.components().next(), Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    })
    .map(|root| root.join(r"Microsoft\Windows\Start Menu\Programs"))
}

#[cfg(target_os = "linux")]
fn candidates() -> impl Iterator<Item = PathBuf> {
    let data = std::env::var_os("XDG_DATA_DIRS")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let system: Vec<_> = std::env::split_paths(&data).take(24).collect();
    dirs::data_dir()
        .into_iter()
        .chain(system)
        .map(|dir| dir.join("applications"))
}

pub fn roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for root in candidates() {
        if valid_path(&root, true) && !roots.contains(&root) {
            roots.push(root);
        }
    }
    roots
}

struct App {
    path: PathBuf,
    folded: String,
    #[cfg(target_os = "linux")]
    title: String,
    #[cfg(target_os = "linux")]
    desktop_id: String,
}

#[derive(Default)]
pub struct Applications(Vec<App>);

impl Applications {
    pub fn discover(rules: &[String]) -> Self {
        Self::collect(roots(), rules)
    }

    pub fn collect(roots: impl IntoIterator<Item = PathBuf>, rules: &[String]) -> Self {
        let mut apps = Vec::new();
        #[cfg(target_os = "linux")]
        let mut seen = std::collections::HashSet::new();
        for root in roots {
            if !valid_path(&root, true) {
                continue;
            }
            let mut walker = WalkDir::new(root)
                .follow_root_links(false)
                .max_depth(if cfg!(target_os = "linux") { 1 } else { 4 })
                .into_iter();
            for _ in 0..4096 {
                let Some(entry) = walker.next() else { break };
                let Ok(entry) = entry else { continue };
                let path = entry.path();
                let kind = entry.file_type();
                let name = entry.file_name().to_string_lossy().to_lowercase();
                let skip = name.starts_with('.') || excluded(&name, rules) || reparse(&entry);
                let launcher = path.extension().is_some_and(|s| {
                    s.eq_ignore_ascii_case(EXTENSION)
                        || (cfg!(windows) && s.eq_ignore_ascii_case("exe"))
                });
                if kind.is_dir() && (skip || launcher) {
                    walker.skip_current_dir();
                }
                let valid = if BUNDLES {
                    kind.is_dir()
                } else {
                    kind.is_file()
                };
                if skip || !launcher || !valid {
                    continue;
                }
                if path
                    .to_str()
                    .is_none_or(|s| s.len() > 2048 || s.chars().any(char::is_control))
                {
                    continue;
                }
                #[cfg(target_os = "linux")]
                if !seen.insert(entry.file_name().to_owned()) {
                    continue;
                }
                #[cfg(target_os = "linux")]
                let Some(title) = desktop::title(path) else {
                    continue;
                };
                #[cfg(not(target_os = "linux"))]
                let title = path.file_stem().unwrap_or_default().to_string_lossy();
                apps.push(App {
                    folded: title.to_lowercase(),
                    #[cfg(target_os = "linux")]
                    title,
                    #[cfg(target_os = "linux")]
                    desktop_id: name.trim_end_matches(".desktop").to_owned(),
                    path: entry.into_path(),
                });
            }
        }
        apps.sort_unstable_by(|a, b| a.folded.cmp(&b.folded).then_with(|| a.path.cmp(&b.path)));
        apps.dedup_by(|a, b| a.path == b.path);
        Self(apps)
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchResult> {
        if self.0.is_empty() || limit == 0 {
            return Vec::new();
        }
        let term = query.trim().to_lowercase();
        if term.is_empty() {
            return Vec::new();
        }
        let start = self.0.partition_point(|app| app.folded < term);
        let prefix = self.0[start..]
            .iter()
            .take_while(|app| app.folded.starts_with(&term));
        let other = self.0.iter().filter(|app| match app.folded.find(&term) {
            Some(offset) => offset > 0,
            #[cfg(target_os = "linux")]
            None => app.desktop_id.contains(&term),
            #[cfg(not(target_os = "linux"))]
            None => false,
        });
        prefix
            .chain(other)
            .take(limit.min(100))
            .map(|app| app.hit(&term))
            .collect()
    }

    pub fn first(&self, limit: usize) -> Vec<SearchResult> {
        self.0
            .iter()
            .take(limit.min(100))
            .map(|app| app.hit(""))
            .collect()
    }

    /// An alias for a removed or excluded app must never launch a similarly named one.
    pub fn exact(&self, name: &str, limit: usize) -> Vec<SearchResult> {
        let term = name.trim().to_lowercase();
        let start = self.0.partition_point(|app| app.folded < term);
        self.0[start..]
            .iter()
            .take_while(|app| app.folded == term)
            .take(limit.min(100))
            .map(|app| app.hit(&term))
            .collect()
    }

    pub fn resolve(&self, id: &str) -> Option<&Path> {
        let key = id.strip_prefix("app:")?;
        let path = &self.0.iter().find(|app| app.path.as_os_str() == key)?.path;
        valid_path(path, BUNDLES).then_some(path)
    }
}

pub fn valid_path(path: &Path, directory: bool) -> bool {
    path.is_absolute()
        && !path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
        && path.ancestors().skip(1).all(|p| regular(p, true))
        && regular(path, directory)
}

fn reparse(_entry: &walkdir::DirEntry) -> bool {
    #[cfg(windows)]
    {
        use walkdir::os::windows::MetadataExt;
        !_entry
            .metadata()
            .is_ok_and(|m| m.file_attributes() & 0x400 == 0)
    }
    #[cfg(not(windows))]
    false
}

pub fn excluded(name: &str, rules: &[String]) -> bool {
    rules.iter().any(|rule| match rule.strip_prefix('*') {
        Some(suffix) => name.ends_with(suffix),
        None => name == rule,
    })
}

fn regular(path: &Path, directory: bool) -> bool {
    let Ok(meta) = path.symlink_metadata() else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & REPARSE_POINT != 0 {
            return false;
        }
    }
    if directory {
        meta.is_dir()
    } else {
        meta.is_file()
    }
}

impl App {
    fn hit(&self, term: &str) -> SearchResult {
        let path = self.path.display();
        SearchResult {
            id: format!("app:{path}"),
            #[cfg(target_os = "linux")]
            title: self.title.clone(),
            #[cfg(not(target_os = "linux"))]
            title: self
                .path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            subtitle: format!("{} · {path}", tr("Application", "Приложение")),
            icon: Icon::Command,
            score: if self.folded == term {
                1.0
            } else if self.folded.starts_with(term) {
                0.98
            } else {
                0.85
            },
            actions: vec![
                Action::new("open", tr("Open", "Открыть")),
                Action::new("reveal", tr("Show in folder", "Показать в папке")),
                Action::new(
                    "copy",
                    tr("Copy application path", "Скопировать путь к приложению"),
                ),
            ],
            metadata: None,
            group: None,
        }
    }
}
