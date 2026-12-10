use super::*;

#[test]
fn import_and_export_require_direct_absolute_paths() {
    assert!(import_path("relative.json", "json").is_none());
    assert!(import_path("https://example.test/a.ics", "ics").is_none());
    let file = std::env::temp_dir().join("calendar.ICS");
    let valid = file.to_str().unwrap();
    assert_eq!(import_path(valid, "ics"), Some(file.as_path()));
    assert!(import_path(valid, "json").is_none());
    #[cfg(windows)]
    for path in [
        r"\\remote\share\example.ics",
        r"C:\NUL.ics",
        r"C:\folder\file:stream.ics",
        r"C:\a\..\file.ics",
    ] {
        assert!(import_path(path, "ics").is_none());
    }
}

struct Documents(PathBuf);

impl Documents {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("ruri-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Documents {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn repeated_launches_share_a_fixed_private_directory() {
    let home = Documents::new("storage");
    let documents = home.0.join("Мои документы");
    let root = prepare(&documents).unwrap();
    assert_eq!(root, documents.join("Saviartache's Projects/k7m4q9x2"));
    assert!(root.is_dir());
    assert_eq!(prepare(&documents).unwrap(), root);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(root.metadata().unwrap().mode() & 0o777, 0o700);
    }
}

#[cfg(unix)]
#[test]
fn rejects_redirected_or_shared_project_directories() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let documents = Documents::new("redirect");
    let outside = Documents::new("other");
    let projects = documents.0.join(PROJECTS);
    symlink(&outside.0, &projects).unwrap();
    assert!(prepare(&documents.0).is_err());
    assert!(outside.0.read_dir().unwrap().next().is_none());
    fs::remove_file(&projects).unwrap();
    let root = prepare(&documents.0).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(prepare(&documents.0).is_err());
    fs::remove_dir(&root).unwrap();
    symlink(&outside.0, &root).unwrap();
    assert!(prepare(&documents.0).is_err());
}
