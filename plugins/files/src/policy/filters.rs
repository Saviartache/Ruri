use super::Policy;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use ruri_plugin_sdk::tr;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const NAMES: [&str; 3] = [".gitignore", ".ignore", ".ruriignore"];

pub(crate) fn ignore_file(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| NAMES.iter().any(|key| name.eq_ignore_ascii_case(key)))
}

pub(super) fn patterns(rules: &[String]) -> Result<Gitignore, &'static str> {
    let mut builder = GitignoreBuilder::new("");
    let error = tr(
        "Invalid file exclusion pattern",
        "Неверный шаблон исключения файлов",
    );
    builder.case_insensitive(true).map_err(|_| error)?;
    for pattern in rules {
        builder.add_line(None, pattern).map_err(|_| error)?;
    }
    builder.build().map_err(|_| error)
}

// Keep only the matchers along the current traversal path, not one per directory.
pub(crate) struct Filters<'a> {
    policy: &'a Policy,
    root: &'a Path,
    stack: Vec<(PathBuf, Gitignore)>,
}

impl<'a> Filters<'a> {
    pub fn new(policy: &'a Policy, root: &'a Path) -> Self {
        Self {
            policy,
            root,
            stack: Vec::new(),
        }
    }

    pub fn scan(policy: &'a Policy, path: &Path) -> io::Result<Self> {
        let root = policy
            .roots
            .iter()
            .find(|r| path.starts_with(r))
            .ok_or(io::ErrorKind::PermissionDenied)?;
        let mut filters = Self::new(policy, root);
        if policy.ignore_files {
            let parents: Vec<_> = path
                .ancestors()
                .skip(1)
                .take_while(|p| p.starts_with(root))
                .collect();
            for parent in parents.into_iter().rev() {
                filters.enter(parent)?;
            }
        }
        Ok(filters)
    }

    pub fn check(&mut self, path: &Path, directory: bool) -> io::Result<bool> {
        if path != self.root {
            if !self.policy.hidden
                && path
                    .file_name()
                    .is_some_and(|v| v.as_encoded_bytes().starts_with(b"."))
            {
                return Ok(false);
            }
            let relative = path.strip_prefix(self.root).map_err(io::Error::other)?;
            if self
                .policy
                .patterns
                .matched(relative, directory)
                .is_ignore()
            {
                return Ok(false);
            }
            while self
                .stack
                .last()
                .is_some_and(|(dir, _)| !path.starts_with(dir))
            {
                self.stack.pop();
            }
            for (_, rules) in self.stack.iter().rev() {
                let result = rules.matched(path, directory);
                if result.is_ignore() {
                    return Ok(false);
                }
                if result.is_whitelist() {
                    break;
                }
            }
        }
        if directory && self.policy.ignore_files {
            self.enter(path)?;
        }
        Ok(true)
    }

    fn enter(&mut self, directory: &Path) -> io::Result<()> {
        let mut builder = None;
        for name in NAMES {
            let path = directory.join(name);
            match path.symlink_metadata() {
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
                Ok(meta) if !meta.is_file() => continue,
                Ok(_) => {}
            }
            let mut text = String::new();
            File::open(path)?.take(65_537).read_to_string(&mut text)?;
            if text.len() > 65_536 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let builder = builder.get_or_insert_with(|| GitignoreBuilder::new(directory));
            for line in text.lines() {
                builder.add_line(None, line).map_err(io::Error::other)?;
            }
        }
        if let Some(builder) = builder {
            let rules = builder.build().map_err(io::Error::other)?;
            self.stack.push((directory.to_owned(), rules));
        }
        Ok(())
    }
}
