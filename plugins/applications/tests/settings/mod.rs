use super::*;

#[test]
fn windows_manifest_and_default_settings_are_safe() {
    let manifest: ruri_plugin_sdk::Manifest =
        serde_json::from_slice(include_bytes!("../../manifest.json")).unwrap();
    assert_eq!(manifest.entrypoint["windows"], "ruri-applications.dll");
    assert_eq!(manifest.id, "ruri.applications");
    let settings = manifest
        .settings
        .into_iter()
        .map(|field| (field.id, field.default))
        .collect();
    let options = Options::parse(&settings).unwrap();
    assert!(options.executables.is_empty());
    assert!(options.shortcuts.is_empty());
    assert_eq!(options.minutes, 0);
}

#[test]
fn malformed_rules_and_unscoped_auto_quit_are_rejected() {
    for (field, value) in [
        ("aliases", "office"),
        ("aliases", "a = Office\nA = Browser"),
        ("auto_quit", "true"),
        ("hotkeys", "Alt+X = relative.exe"),
        ("roots", "../relative"),
    ] {
        assert!(Options::parse(&Settings::from([(field.into(), value.into())])).is_err());
    }
    let settings = Settings::from([("aliases".into(), "CODE = Editor".into())]);
    let options = Options::parse(&settings).unwrap();
    assert_eq!(options.aliases["code"], "Editor");
}

#[test]
fn auto_quit_respects_disabled_apps_and_never_targets_the_desktop() {
    let root = std::env::temp_dir().join(format!("ruri-rules-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    #[cfg(unix)]
    let root = root.canonicalize().unwrap();
    let app = root.join("notes.exe");
    let shell = root.join("explorer.exe");
    std::fs::File::create_new(&app).unwrap();
    std::fs::File::create_new(&shell).unwrap();
    let mut settings = Settings::from([
        ("auto_quit".into(), "true".into()),
        ("executables".into(), shell.display().to_string()),
    ]);
    assert!(Options::parse(&settings).is_err());
    settings.insert("executables".into(), app.display().to_string());
    let options = Options::parse(&settings).unwrap();
    assert_eq!(options.executables, [app]);
    settings.insert("exclusions".into(), "NOTES.exe".into());
    assert!(Options::parse(&settings).is_err());
    std::fs::remove_dir_all(&root).unwrap();
}
