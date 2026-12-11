use ignore::gitignore::Gitignore;
use ruri_plugin_sdk::tr;
use std::path::{Path, PathBuf};

mod filters;
mod sources;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;
pub(crate) use filters::{Filters, ignore_file};
#[cfg(unix)]
use unix as volume;
#[cfg(windows)]
use windows as volume;

pub(crate) struct Policy {
    pub roots: Vec<PathBuf>,
    pub rules: Vec<String>,
    pub applications: bool,
    pub content: bool,
    pub hidden: bool,
    pub ignore_files: bool,
    pub external: bool,
    pub guard_space: bool,
    patterns: Gitignore,
    project: PathBuf,
}

impl Policy {
    pub fn new(roots: &str, exclusions: &str, project: &Path) -> Result<Self, &'static str> {
        let rules: Vec<_> = lines(exclusions).map(str::to_lowercase).collect();
        if rules.len() > 256 {
            return Err(tr(
                "Use up to 256 exclusion rules",
                "Допускается до 256 правил исключения",
            ));
        }
        let mut policy = Self {
            roots: Vec::new(),
            patterns: filters::patterns(&rules)?,
            rules,
            applications: false,
            content: false,
            hidden: false,
            ignore_files: true,
            external: false,
            guard_space: false,
            project: project.to_owned(),
        };
        for line in lines(roots) {
            let path = Path::new(line);
            if !path.is_absolute() || path.is_symlink() || !path.is_dir() {
                return Err(tr(
                    "Choose an existing absolute directory without a symbolic link",
                    "Укажите полный путь к существующей папке без символических ссылок",
                ));
            }
            let path = path
                .canonicalize()
                .map_err(|_| tr("Cannot access directory", "Нет доступа к папке"))?;
            if !policy.valid_root(&path) {
                return Err(tr(
                    "Choose a folder outside system and excluded directories",
                    "Выберите папку за пределами системных и исключённых каталогов",
                ));
            }
            policy.insert(path);
            if policy.roots.len() > 64 {
                return Err(tr(
                    "Choose up to 64 root directories",
                    "Выберите не более 64 корневых папок",
                ));
            }
        }
        Ok(policy)
    }

    fn valid_root(&self, path: &Path) -> bool {
        self.included(path) && path.ancestors().skip(1).all(|p| self.accept(p, false))
    }

    fn insert(&mut self, path: PathBuf) {
        if !self.roots.iter().any(|root| path.starts_with(root)) {
            self.roots.retain(|root| !root.starts_with(&path));
            self.roots.push(path);
        }
    }

    pub fn cache_key(&self) -> String {
        // Native path bytes distinguish non-Unicode names that display identically.
        let mut key = format!(
            "v4:{}:{}:{}:{}:",
            self.hidden, self.ignore_files, self.content, self.external
        );
        for root in &self.roots {
            use std::fmt::Write;
            for byte in root.as_os_str().as_encoded_bytes() {
                write!(key, "{byte:02x}").expect("writing to a String");
            }
            key.push('/');
        }
        key.push(':');
        key.push_str(&self.rules.join("\n"));
        key
    }

    pub fn included(&self, path: &Path) -> bool {
        self.accept(path, true)
    }

    fn accept(&self, path: &Path, apply_rules: bool) -> bool {
        if path.starts_with(&self.project) {
            return false;
        }
        let Some(name) = path.file_name() else {
            return true;
        };
        let name = name.to_string_lossy().to_lowercase();
        if matches!(
            name.as_str(),
            ".git" | ".trash" | ".ds_store" | "$recycle.bin" | "system volume information"
        ) || name.starts_with("~$")
            || name.ends_with('~')
            || name.ends_with(".tmp")
            || name.ends_with(".swp")
        {
            return false;
        }
        #[cfg(unix)]
        if matches!(
            path.to_str(),
            Some("/dev" | "/sys" | "/proc" | "/System" | "/private/var/vm")
        ) {
            return false;
        }
        #[cfg(windows)]
        if name == "windows" && path.parent().is_some_and(|p| p.parent().is_none()) {
            return false;
        }
        !apply_rules || !ruri_app_catalog::excluded(&name, &self.rules)
    }

    // Events can point below excluded directories or a newly substituted symlink.
    pub fn allows(&self, path: &Path) -> bool {
        if path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
        {
            return false;
        }
        let Some(root) = self.roots.iter().find(|r| path.starts_with(r)) else {
            return false;
        };
        let parents = path
            .ancestors()
            .take_while(|part| part.starts_with(root))
            .collect::<Vec<_>>();
        let mut filters = Filters::new(self, root);
        #[cfg(unix)]
        let mut device = None;
        parents.into_iter().rev().all(|part| {
            let Ok(meta) = part.symlink_metadata() else {
                return false;
            };
            #[cfg(unix)]
            if !self.accept_metadata(&meta, &mut device) {
                return false;
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if !self.attributes_allowed(meta.file_attributes()) {
                    return false;
                }
            }
            !meta.is_symlink()
                && self.included(part)
                && filters.check(part, meta.is_dir()).unwrap_or(false)
        })
    }

    pub fn check_space(&self) -> rusqlite::Result<()> {
        if self.guard_space && !volume::enough_space(&self.project) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok(())
    }
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|line| !line.is_empty())
}
