//! Private runtime storage shared by the desktop, plugin host and Files.
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

const PROJECTS: &str = "Saviartache's Projects";
const PROJECT_ID: &str = "k7m4q9x2";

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
