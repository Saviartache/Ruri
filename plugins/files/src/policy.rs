use std::path::{Path, PathBuf};

mod sources;

pub(crate) struct Policy {
    pub roots: Vec<PathBuf>,
    pub rules: Vec<String>,
    pub applications: bool,
    project: PathBuf,
}

impl Policy {
    pub fn new(roots: &str, exclusions: &str, project: &Path) -> Result<Self, &'static str> {
        let rules: Vec<_> = lines(exclusions).map(str::to_lowercase).collect();
        if rules.len() > 256 {
            return Err("Use up to 256 exclusion rules");
        }
        let mut policy = Self {
            roots: Vec::new(),
            rules,
            applications: false,
            project: project.to_owned(),
        };
        for line in lines(roots) {
            let path = Path::new(line);
            if !path.is_absolute() || path.is_symlink() || !path.is_dir() {
                return Err("Choose an existing absolute directory without a symbolic link");
            }
            let path = path.canonicalize().map_err(|_| "Cannot access directory")?;
            if !policy.valid_root(&path) {
                return Err("Choose a folder outside system and excluded directories");
            }
            policy.insert(path);
            if policy.roots.len() > 64 {
                return Err("Choose up to 64 root directories");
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
        let mut key = String::from("v2:");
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
        !apply_rules || !excluded(&name, &self.rules)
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
        path.ancestors()
            .take_while(|part| part.starts_with(root))
            .all(|part| self.included(part) && !part.is_symlink())
    }
}

pub(crate) fn excluded(name: &str, rules: &[String]) -> bool {
    rules.iter().any(|rule| match rule.strip_prefix('*') {
        Some(suffix) => name.ends_with(suffix),
        None => name == *rule,
    })
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|line| !line.is_empty())
}
