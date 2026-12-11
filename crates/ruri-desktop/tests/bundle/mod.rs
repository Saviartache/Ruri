use ruri_protocol::Manifest;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

fn source_manifests() -> Vec<(String, PathBuf)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let mut manifests = Vec::new();
    for package in root.read_dir().unwrap() {
        let package = package.unwrap();
        let manifest = package.path().join("manifest.json");
        if manifest.is_file() {
            manifests.push((package.file_name().into_string().unwrap(), manifest));
        }
    }
    assert!(!manifests.is_empty());
    manifests.sort_unstable();
    manifests
}

#[test]
fn distribution_manifests_match_the_packaged_workers() {
    let mut ids = BTreeSet::new();
    let mut aliases = BTreeSet::new();
    for (name, path) in source_manifests() {
        let m: Manifest = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert!(ids.insert(m.id.to_lowercase()));
        assert!(m.aliases.iter().all(|s| aliases.insert(s.to_lowercase())));
        assert_eq!(m.entrypoint["windows"], format!("ruri-{name}.dll"));
        for os in ["linux", "macos"] {
            assert_eq!(m.entrypoint[os], format!("ruri-{name}"));
        }
        assert_eq!(m.validate().unwrap(), m.entrypoint[std::env::consts::OS]);
    }
}

#[cfg(unix)]
#[test]
fn discovers_the_unix_bundle_and_preserves_existing_source_preferences() {
    use ruri_core::config::{Config, discover};
    use std::os::unix::fs::OpenOptionsExt;
    let root = std::env::temp_dir().join(format!("ruri-discovery-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let user = root.join("plugins");
    let manifests = source_manifests();
    let stage = |name: &str, path: &Path| {
        let directory = root.join("bundled").join(name);
        fs::create_dir_all(&directory).unwrap();
        fs::copy(path, directory.join("manifest.json")).unwrap();
        fs::File::options()
            .mode(0o700)
            .create_new(true)
            .write(true)
            .open(directory.join(format!("ruri-{name}")))
            .unwrap();
    };
    let (files_name, files_manifest) = manifests.iter().find(|(n, _)| n == "files").unwrap();
    stage(files_name, files_manifest);
    let mut config = Config::default();
    let (mut original, warnings) = discover(&config, &root, &user);
    assert!(warnings.is_empty(), "{warnings:?}");
    original[0]
        .settings
        .insert("exclusions".into(), "Private".into());
    config.remember(&original);
    for (name, path) in &manifests {
        if name != files_name {
            stage(name, path);
        }
    }
    let (plugins, warnings) = discover(&config, &root, &user);
    fs::remove_dir_all(&root).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(plugins.len(), manifests.len());
    assert!(plugins.iter().all(|p| p.enabled));
    let plugin = |id| plugins.iter().find(|p| p.manifest.id == id).unwrap();
    assert_eq!(
        plugin("ruri.applications").settings["exclusions"],
        "Private"
    );
    let files = &plugin("ruri.files").manifest;
    assert!(!files.settings.iter().any(|f| f.id == "applications"));
    let system = &plugin("ruri.system").manifest;
    assert!(
        system
            .commands
            .iter()
            .all(|c| !matches!(c.id.as_str(), "clipboard" | "snap_layouts"))
    );
}
