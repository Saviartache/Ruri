use super::PLUGINS;
use ruri_protocol::Manifest;
use std::collections::BTreeSet;

#[cfg(unix)]
#[test]
fn unix_discovery_uses_one_application_source_and_native_commands() {
    use ruri_core::config::{Config, discover};
    use std::fs;
    use std::os::unix::fs::OpenOptionsExt;
    let root = std::env::temp_dir().join(format!("ruri-discovery-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let user = root.join("plugins");
    let bundled = PLUGINS.map(|bytes| (root.as_path(), bytes));
    for name in include_str!("../../../../scripts/plugins.txt").lines() {
        fs::File::options()
            .mode(0o700)
            .create_new(true)
            .write(true)
            .open(root.join(format!("ruri-{name}")))
            .unwrap();
    }
    let mut config = Config::default();
    let (mut original, warnings) = discover(&config, &bundled[..1], &user);
    assert!(warnings.is_empty());
    original[0]
        .settings
        .insert("exclusions".into(), "Private".into());
    config.remember(&original);
    let (plugins, warnings) = discover(&config, &bundled, &user);
    fs::remove_dir_all(&root).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(plugins.len(), 10);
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

#[test]
fn packaged_workers_match_the_trusted_manifests_on_every_os() {
    let names = include_str!("../../../../scripts/plugins.txt");
    let mut ids = BTreeSet::new();
    let mut aliases = BTreeSet::new();
    assert_eq!(names.lines().count(), PLUGINS.len());
    for (name, bytes) in names.lines().zip(PLUGINS) {
        let m: Manifest = serde_json::from_slice(bytes).unwrap();
        assert_eq!(m.id, format!("ruri.{name}"));
        assert!(ids.insert(m.id.clone()));
        assert!(m.aliases.iter().all(|s| aliases.insert(s.to_lowercase())));
        let dll = format!("ruri-{name}.dll");
        assert_eq!(m.entrypoint["windows"], dll);
        for os in ["linux", "macos"] {
            assert_eq!(m.entrypoint[os], format!("ruri-{name}"));
        }
        assert_eq!(m.validate().unwrap(), m.entrypoint[std::env::consts::OS]);
        assert!(!m.commands.is_empty());
    }
}
