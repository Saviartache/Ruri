use ruri_core::config::{Config, discover};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

#[path = "config/theme.rs"]
mod theme;

#[cfg(unix)]
#[path = "config/discovery.rs"]
mod discovery;

struct Fixture(PathBuf);

impl Fixture {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ruri-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn install(&self, name: &str) -> PathBuf {
        let dir = self.0.join(name);
        fs::create_dir_all(&dir).unwrap();
        let executable = dir.join("lookup.exe");
        fs::File::create_new(&executable).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(executable, fs::Permissions::from_mode(0o700)).unwrap();
        }
        write_manifest(&dir, manifest());
        dir
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn manifest() -> Value {
    json!({
        "id":"lookup", "name":"Test", "description":"test", "version":"1",
        "protocol_version":1, "lifecycle":"persistent", "global_search":true,
        "entrypoint":{(std::env::consts::OS):"lookup.exe"},
        "commands":[{"id":"find","title":"Find","mode":"search","binding":{"shortcut":"Ctrl+Z"}}],
        "settings":[{"id":"folder","kind":"text","title":"Folder","default":"initial"}]
    })
}

fn write_manifest(dir: &Path, value: Value) {
    fs::write(dir.join("manifest.json"), value.to_string()).unwrap();
}

#[test]
fn third_party_consent_is_bound_to_path_version_and_permissions() {
    let root = Fixture::new("consent");
    let dir = root.install("плагин");
    let mut config = Config::default();
    let (mut plugins, warnings) = discover(&config, &root.0.join("absent"), &root.0);
    assert!(warnings.is_empty());
    assert_eq!(plugins.len(), 1);
    let plugin = &mut plugins[0];
    assert!(!plugin.enabled && !plugin.global);
    assert_eq!(plugin.settings["folder"], "initial");
    let binding = &mut plugin.manifest.commands[0].binding;
    assert!(binding.shortcut.is_empty());
    binding.alias = "lookup".into();
    binding.shortcut = "Ctrl+Alt+L".into();
    plugin.enabled = true;
    plugin.global = true;
    plugin.settings.insert("folder".into(), "архив".into());
    config.remember(&plugins);
    let settings = root.0.join("settings.json");
    config.save(&settings).unwrap();
    let (restored, warning) = Config::load(&settings).unwrap();
    assert!(warning.is_none());
    let (stored, _) = discover(&restored, &root.0.join("absent"), &root.0);
    assert!(stored[0].enabled && stored[0].global);
    assert_eq!(stored[0].settings["folder"], "архив");
    let binding = &stored[0].manifest.commands[0].binding;
    assert_eq!(binding.alias, "lookup");
    assert_eq!(binding.shortcut, "Ctrl+Alt+L");

    for (field, value) in [
        ("version", json!("2")),
        ("permissions", json!(["host.open_path"])),
    ] {
        let mut changed = manifest();
        changed[field] = value;
        write_manifest(&dir, changed);
        let (found, _) = discover(&restored, &root.0.join("absent"), &root.0);
        assert!(!found[0].enabled && !found[0].global);
        assert_eq!(found[0].settings["folder"], "initial");
        assert_eq!(found[0].manifest.commands[0].binding, Default::default());
    }
    write_manifest(&dir, manifest());
    fs::rename(&dir, root.0.join("moved")).unwrap();
    let (moved, _) = discover(&restored, &root.0.join("absent"), &root.0);
    assert!(!moved[0].enabled);
}

#[cfg(unix)]
#[test]
fn bundled_files_starts_automatically_and_respects_existing_custom_roots() {
    let root = Fixture::new("files-defaults");
    let dir = root.install("bundled/files");
    let mut files: Value =
        serde_json::from_slice(include_bytes!("../../../plugins/files/manifest.json")).unwrap();
    files["entrypoint"][std::env::consts::OS] = json!("lookup.exe");
    write_manifest(&dir, files);
    let load = |config: &Config| {
        let (mut plugins, warnings) = discover(config, &root.0, &root.0.join("absent"));
        assert!(warnings.is_empty());
        plugins.pop().unwrap()
    };
    let mut config = Config::default();
    let mut files = load(&config);
    assert!(files.enabled && files.global);
    let sources = ["applications", "desktop", "documents", "downloads"];
    for key in sources {
        assert_eq!(files.settings[key], "true");
    }
    files
        .settings
        .retain(|key, _| key == "roots" || key == "exclusions");
    config.remember(&[files.clone()]);
    assert_eq!(load(&config).settings["desktop"], "true");
    files.settings.insert("roots".into(), "/custom".into());
    files.settings.insert("exclusions".into(), "*.bak".into());
    config.remember(&[files]);
    let mut migrated = load(&config);
    for key in sources {
        assert_eq!(migrated.settings[key], "false");
    }
    assert_eq!(migrated.settings["roots"], "/custom");
    assert_eq!(migrated.settings["exclusions"], "*.bak");
    migrated.settings.insert("desktop".into(), "true".into());
    migrated.enabled = false;
    config.remember(&[migrated]);
    assert_eq!(load(&config).settings["desktop"], "true");
    let updated = root.0.join("updated");
    fs::create_dir(&updated).unwrap();
    fs::rename(root.0.join("bundled"), updated.join("bundled")).unwrap();
    let (found, warnings) = discover(&config, &updated, &root.0.join("absent"));
    assert!(warnings.is_empty());
    assert!(!found[0].enabled);
    assert_eq!(found[0].settings["roots"], "/custom");
    assert_eq!(found[0].settings["downloads"], "false");
}

#[cfg(unix)]
#[test]
fn bundled_identity_wins_over_duplicates_and_invalid_entries_are_isolated() {
    let root = Fixture::new("discover");
    let bundled = root.install("bundled/stock");
    let external = root.0.join("plugins");
    fs::create_dir(&external).unwrap();
    let other = Fixture(external);
    other.install("duplicate");
    let unsafe_dir = other.install("escape");
    let mut invalid = manifest();
    invalid["id"] = json!("escape");
    invalid["entrypoint"][std::env::consts::OS] = json!("../lookup.exe");
    write_manifest(&unsafe_dir, invalid);
    let huge = other.install("oversize");
    fs::write(huge.join("manifest.json"), vec![b' '; 65537]).unwrap();
    let (found, warnings) = discover(&Config::default(), &root.0, &other.0);
    assert_eq!(warnings.len(), 3);
    assert_eq!(found.len(), 1);
    assert!(found[0].enabled && found[0].global);
    assert!(
        found[0]
            .executable
            .starts_with(bundled.canonicalize().unwrap())
    );
}

#[cfg(unix)]
#[test]
fn executable_symlink_is_rejected_even_with_a_safe_filename() {
    let root = Fixture::new("symlink");
    let dir = root.install("plugin");
    let file = dir.join("lookup.exe");
    let outside = root.0.join("target");
    fs::rename(&file, &outside).unwrap();
    std::os::unix::fs::symlink(outside, file).unwrap();
    let (found, warnings) = discover(&Config::default(), &root.0.join("absent"), &root.0);
    assert!(found.is_empty());
    assert_eq!(warnings.len(), 1);
}

#[test]
fn damaged_settings_are_preserved_and_future_versions_are_not_overwritten() {
    let root = Fixture::new("damage");
    let path = root.0.join("settings.json");
    fs::write(&path, b"{bad").unwrap();
    let (mut config, warning) = Config::load(&path).unwrap();
    assert!(warning.is_some());
    assert!(!path.exists());
    let backup = root.0.read_dir().unwrap().next().unwrap().unwrap().path();
    assert_eq!(fs::read(backup).unwrap(), b"{bad");
    config.save(&path).unwrap();
    config.shortcut = "Ctrl+Space".into();
    config.debounce_ms = u64::MAX;
    config.save(&path).unwrap();
    let (loaded, _) = Config::load(&path).unwrap();
    assert_eq!(loaded.shortcut, "Ctrl+Space");
    assert_eq!(loaded.debounce_ms, 500);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
    let future = br#"{"version":99}"#;
    fs::write(&path, future).unwrap();
    assert!(Config::load(&path).is_err());
    assert_eq!(fs::read(path).unwrap(), future);
}
