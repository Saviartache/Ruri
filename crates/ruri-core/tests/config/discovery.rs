use super::{Config, Fixture, discover, fs, json, manifest, write_manifest};
use std::os::unix::fs::symlink;

#[test]
fn rescanning_adds_and_removes_unlisted_packages_without_inheriting_consent() {
    let root = Fixture::new("rescan");
    let user = root.0.join("external");
    let scan = |config: &Config| discover(config, &root.0, &user);
    let mut config = Config::default();
    assert!(scan(&config).0.is_empty());
    let stock = root.install("bundled/arbitrary-folder");
    let (mut plugins, warnings) = scan(&config);
    assert!(warnings.is_empty());
    assert_eq!(plugins.len(), 1);
    assert!(plugins[0].enabled && plugins[0].bundled);
    plugins[0]
        .settings
        .insert("folder".into(), "private".into());
    config.remember(&plugins);
    let copy = root.install("external/copy");
    let mut alias = manifest();
    alias["id"] = json!("Lookup");
    write_manifest(&copy, alias);
    let (plugins, warnings) = scan(&config);
    assert_eq!(warnings.len(), 1);
    assert_eq!(plugins.len(), 1);
    assert_eq!(plugins[0].settings["folder"], "private");

    fs::remove_dir_all(stock).unwrap();
    write_manifest(&copy, manifest());
    let (plugins, warnings) = scan(&config);
    assert!(warnings.is_empty());
    assert_eq!(plugins.len(), 1);
    assert!(!plugins[0].enabled && !plugins[0].global && !plugins[0].bundled);
    assert_eq!(plugins[0].settings["folder"], "initial");
}

#[test]
fn legacy_bundle_disabled_choice_survives_relocation_and_permission_expansion() {
    let root = Fixture::new("bundle-upgrade");
    let stock = root.install("bundled/package");
    let user = root.0.join("user");
    let (mut plugins, _) = discover(&Config::default(), &root.0, &user);
    let mut config = Config::default();
    plugins[0].settings.insert("folder".into(), "saved".into());
    config.remember(&plugins);
    let mut old = serde_json::to_value(&config).unwrap();
    let pref = &mut old["plugins"]["lookup"];
    pref.as_object_mut().unwrap().remove("bundled");
    pref["enabled"] = json!(false);
    pref["executable"] = json!(root.0.canonicalize().unwrap().join("lookup.exe"));
    let mut relocated = old.clone();
    relocated["plugins"]["lookup"]["executable"] = json!(root.0.join("old-install/lookup.exe"));
    let relocated = serde_json::from_value(relocated).unwrap();
    let (found, warnings) = discover(&relocated, &root.0, &user);
    assert!(warnings.is_empty());
    assert!(!found[0].enabled && !found[0].global);
    assert_eq!(found[0].settings["folder"], "initial");
    let config = serde_json::from_value(old).unwrap();
    let (plugins, _) = discover(&config, &root.0, &user);
    assert!(!plugins[0].enabled);
    assert_eq!(plugins[0].settings["folder"], "saved");

    let mut saved = Config::default();
    let mut plugins = plugins;
    plugins[0].enabled = true;
    saved.remember(&plugins);
    let mut expanded = manifest();
    expanded["version"] = json!("2");
    expanded["permissions"] = json!(["host.open_path"]);
    write_manifest(&stock, expanded);
    let (plugins, warnings) = discover(&saved, &root.0, &user);
    assert!(warnings.is_empty());
    assert!(!plugins[0].enabled && !plugins[0].global);
    assert_eq!(plugins[0].settings["folder"], "saved");

    let updated = stock.join("renamed");
    fs::rename(stock.join("lookup.exe"), &updated).unwrap();
    let mut renamed = manifest();
    renamed["entrypoint"][std::env::consts::OS] = json!("renamed");
    write_manifest(&stock, renamed);
    let (plugins, warnings) = discover(&saved, &root.0, &user);
    assert!(warnings.is_empty());
    assert!(!plugins[0].enabled && !plugins[0].global);
}

#[test]
fn oversized_directory_and_symlinked_roots_cannot_supply_trusted_code() {
    let root = Fixture::new("directory-limits");
    let external = root.install("user/valid");
    let bundled = root.0.join("bundled");
    let user = external.parent().unwrap();
    symlink(user, &bundled).unwrap();
    let scan = || discover(&Config::default(), &root.0, user);
    let (found, warnings) = scan();
    assert_eq!(warnings.len(), 1);
    assert!(!found[0].enabled);
    fs::remove_file(bundled).unwrap();
    let stock = root.install("bundled/valid");
    for i in 0..64 {
        fs::File::create_new(stock.parent().unwrap().join(i.to_string())).unwrap();
    }
    let (found, warnings) = scan();
    assert_eq!(warnings.len(), 1);
    assert_eq!(found.len(), 1);
    assert!(!found[0].enabled);
}

#[test]
fn symlinked_installation_resources_cannot_supply_a_bundled_package() {
    let root = Fixture::new("linked-install");
    root.install("other/bundled/package");
    let resources = root.0.join("Resources");
    symlink(root.0.join("other"), &resources).unwrap();
    let (found, warnings) = discover(&Config::default(), &resources, &root.0.join("user"));
    assert!(found.is_empty());
    assert_eq!(warnings.len(), 1);
}

#[test]
fn delegation_never_copies_bundled_preferences_to_an_external_package() {
    let root = Fixture::new("bundle-delegate");
    let stock = root.install("bundled/source");
    let user = root.install("user/delegate");
    let mut source = manifest();
    source["id"] = json!("source");
    source["settings"].as_array_mut().unwrap().push(json!({
        "id": "use_feature", "title": "Feature", "kind": "toggle", "default": "true"
    }));
    source["compatibility"] = json!({
        "delegate": {"plugin": "delegate", "toggle": "use_feature", "copy_settings": ["folder"]}
    });
    write_manifest(&stock, source.clone());
    let mut delegate = manifest();
    delegate["id"] = json!("delegate");
    write_manifest(&user, delegate);
    let scan = |config: &Config| discover(config, &root.0, user.parent().unwrap());
    let (mut plugins, warnings) = scan(&Config::default());
    assert!(warnings.is_empty());
    plugins[1].settings.insert("folder".into(), "secret".into());
    let mut config = Config::default();
    config.remember(&plugins[1..]);
    let (plugins, warnings) = scan(&config);
    assert!(warnings.is_empty());
    assert!(!plugins[0].enabled);
    assert_eq!(plugins[0].settings["folder"], "initial");
    assert_eq!(plugins[1].initial_settings()["use_feature"], "true");

    source["compatibility"]["delegate"]["toggle"] = json!("unknown");
    write_manifest(&stock, source);
    let (plugins, warnings) = scan(&config);
    assert_eq!(warnings.len(), 1);
    assert_eq!(plugins.len(), 1);
    assert_eq!(plugins[0].manifest.id, "delegate");
}
