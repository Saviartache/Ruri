//! Private runtime storage shared by the desktop, plugin host and Files.
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

mod private;
pub use private::PrivateFile;

const PROJECTS: &str = "Saviartache's Projects";
const PROJECT_ID: &str = "k7m4q9x2";

/// Only Ruri's standard settings file participates in the shared desktop theme.
pub fn shared_theme(settings: &Path) -> Option<PathBuf> {
    let app = settings.parent()?;
    let projects = app.parent()?;
    (settings.file_name()? == "settings.json"
        && app.file_name()? == PROJECT_ID
        && projects.file_name()? == PROJECTS)
        .then(|| projects.join("Shared/theme.json"))
}

/// Validate explicit import/export paths before any filesystem lookup.
pub fn import_path<'a>(value: &'a str, extension: &str) -> Option<&'a Path> {
    use std::path::Component;
    let path = Path::new(value.trim());
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(extension))
        || path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return None;
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        if !matches!(path.components().next(), Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::Disk(_)))
        {
            return None;
        }
        for component in path.components() {
            if let Component::Normal(name) = component {
                let part = name.to_string_lossy();
                let stem = part.split('.').next()?.trim_end().to_ascii_uppercase();
                if part.contains(':')
                    || ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str())
                    || (stem.starts_with("COM") || stem.starts_with("LPT"))
                        && stem.len() == 4
                        && stem.as_bytes()[3].is_ascii_digit()
                {
                    return None;
                }
            }
        }
    }
    Some(path)
}

/// Resolve the system Documents folder, including redirected Windows profiles.
pub fn root() -> io::Result<PathBuf> {
    let documents = dirs::document_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join("Documents")))
        .filter(|path| path.is_absolute())
        .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "Cannot locate Documents"))?;
    prepare(&documents)
}

fn prepare(documents: &Path) -> io::Result<PathBuf> {
    let projects = documents.join(PROJECTS);
    let root = projects.join(PROJECT_ID);
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true);
    for path in [&projects, &root] {
        builder.create(path)?;
        let meta = path.symlink_metadata()?;
        if !meta.is_dir() {
            return Err(ErrorKind::PermissionDenied.into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let forbidden = if path == &root { 0o077 } else { 0o022 };
            if meta.uid() != rustix::process::geteuid().as_raw() || meta.mode() & forbidden != 0 {
                return Err(ErrorKind::PermissionDenied.into());
            }
        }
    }
    Ok(root)
}

#[cfg(test)]
#[path = "../tests/storage/mod.rs"]
mod tests;
