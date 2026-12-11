use super::{Applications, BUNDLES, EXTENSION};
use std::fs;
use std::path::{Path, PathBuf};

struct Fixture(PathBuf);

impl Fixture {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("ruri-apps-{name}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        Self(root.canonicalize().unwrap())
    }

    fn index(&self, rules: &[String]) -> Applications {
        Applications::collect([self.0.clone()], rules)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn install(root: &Path, name: &str) -> PathBuf {
    let path = root.join(format!("{name}.{EXTENSION}"));
    if BUNDLES {
        fs::create_dir(&path).unwrap();
    } else {
        fs::File::create_new(&path).unwrap();
    }
    path
}

#[test]
fn ranks_exact_prefix_and_substring_and_preserves_identity_across_rebuilds() {
    let root = Fixture::new("order");
    let path = install(&root.0, "Код");
    install(&root.0, "Кодекс");
    install(&root.0, "Академия кода");
    let apps = root.index(&[]);
    let results = apps.search("  КОД ", 3);
    assert_eq!(results.len(), 3);
    assert_eq!(results[0].title, "Код");
    assert_eq!(results[0].actions[0].id, "open");
    let (label, action) = match ruri_plugin_sdk::language() {
        ruri_plugin_sdk::Language::En => ("Application", "Open"),
        ruri_plugin_sdk::Language::Ru => ("Приложение", "Открыть"),
    };
    assert_eq!(results[0].actions[0].title, action);
    assert_eq!(results[0].subtitle, format!("{label} · {}", path.display()));
    assert_eq!(results[1].title, "Кодекс");
    assert!(results[0].score > results[1].score && results[1].score > results[2].score);
    assert_eq!(apps.search("код", 1).len(), 1);
    assert_eq!(apps.exact("КОД", 10).len(), 1);
    assert!(apps.exact("Ко", 10).is_empty());
    assert!(apps.search(" ", 50).is_empty());
    assert!(apps.search("код", 0).is_empty());
    assert!(apps.resolve("app:0").is_none());
    let added = install(&root.0, "А");
    assert!(apps.resolve(&format!("app:{}", added.display())).is_none());
    let rebuilt = root.index(&[]);
    assert_eq!(rebuilt.resolve(&results[0].id), Some(path.as_path()));
    fs::rename(&path, root.0.join("removed")).unwrap();
    assert!(rebuilt.resolve(&results[0].id).is_none());
    assert!(root.index(&[]).resolve(&results[0].id).is_none());
}

#[test]
fn skips_excluded_entries_hidden_names_and_bundle_internals() {
    let root = Fixture::new("exclude");
    let public = install(&root.0, "Public");
    if BUNDLES {
        install(&public, "Public Helper");
    }
    install(&root.0, ".Public Hidden");
    install(&root.0, "Public Test");
    fs::create_dir(root.0.join("Excluded")).unwrap();
    install(&root.0.join("Excluded"), "Public Secret");
    fs::File::create_new(root.0.join("Public.txt")).unwrap();
    let rules = ["excluded".into(), format!("*test.{EXTENSION}")];
    let apps = root.index(&rules);
    assert!(apps.exact("Public Test", 10).is_empty());
    let results = apps.search("public", 10);
    assert_eq!(results.len(), 1);
    assert_eq!(apps.resolve(&results[0].id), Some(public.as_path()));
}

#[cfg(target_os = "linux")]
#[test]
fn linux_uses_desktop_names_and_skips_hidden_or_non_app_entries() {
    let root = Fixture::new("desktop");
    for (name, value) in [
        ("editor", "Type=Application"),
        ("hidden", "Hidden=true"),
        ("helper", "NoDisplay=true"),
        ("url", "Type=Link"),
    ] {
        let file = install(&root.0, name);
        fs::write(
            file,
            format!("[Desktop Entry]\nName=Note Pad\n{value}\n[Desktop Action New]\nName=New"),
        )
        .unwrap();
    }
    let entries = root.index(&[]);
    let results = entries.exact("Note Pad", 5);
    assert_eq!(results.len(), 1);
    assert!(results[0].id.ends_with("editor.desktop"));
    assert_eq!(entries.search("editor", 5)[0].title, "Note Pad");
    let user = Fixture::new("desktop-override");
    fs::write(install(&user.0, "editor"), "[Desktop Entry]\nHidden=true").unwrap();
    let combined = Applications::collect([user.0.clone(), root.0.clone()], &[]);
    assert!(combined.search("editor", 5).is_empty());
}

#[cfg(unix)]
#[test]
fn ignores_links_and_rechecks_application_and_parent_before_launch() {
    use std::os::unix::fs::symlink;
    let root = Fixture::new("links");
    let parent = root.0.join("Programs");
    fs::create_dir(&parent).unwrap();
    let path = install(&parent, "Editor");
    let target = install(&root.0, "Other");
    symlink(&target, parent.join(format!("Editor Alias.{EXTENSION}"))).unwrap();
    let apps = Applications::collect([parent.clone()], &[]);
    let results = apps.search("editor", 5);
    assert_eq!(results.len(), 1);
    let id = &results[0].id;
    let moved = root.0.join("moved");
    fs::rename(&parent, &moved).unwrap();
    symlink(&moved, &parent).unwrap();
    assert!(apps.resolve(id).is_none());
    assert!(Applications::collect([parent.clone()], &[]).0.is_empty());
    fs::remove_file(&parent).unwrap();
    fs::rename(&moved, &parent).unwrap();
    fs::rename(&path, root.0.join("backup")).unwrap();
    symlink(&target, &path).unwrap();
    assert!(apps.resolve(id).is_none());
}
