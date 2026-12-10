use std::path::Path;

/// Opens an existing local file or directory, or its parent when revealing.
/// Run on a blocking worker, following a user action and a host permission check.
pub fn open_path(path: &Path, reveal: bool) -> Result<(), String> {
    if !local(path) {
        return Err("Expected an absolute local path".into());
    }
    let target = if reveal {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    let target = target
        .canonicalize()
        .map_err(|_| "The item is missing or inaccessible")?;
    if !local(&target) || !(target.is_dir() || target.is_file()) {
        return Err("Unsupported file type".into());
    }
    open::that(target).map_err(|_| "The system could not open this item".into())
}

#[cfg(unix)]
fn local(path: &Path) -> bool {
    path.is_absolute()
}

#[cfg(windows)]
fn local(path: &Path) -> bool {
    use std::path::{Component, Prefix};

    path.is_absolute()
        && matches!(
            path.components().next(),
            Some(Component::Prefix(prefix))
                if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_urls_and_shell_fragments_before_dispatch() {
        for input in ["", "--help", "../a", "file:///tmp", "https://example.org"] {
            assert!(open_path(Path::new(input), false).is_err());
        }
    }
}
