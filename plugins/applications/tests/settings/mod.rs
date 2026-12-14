use super::*;

#[test]
fn localized_rules_keep_hotkey_values_and_user_paths_intact() {
    let mut options = Options::parse(&Settings::from([
        ("start_menu".into(), "false".into()),
        ("hotkey_action".into(), "Toggle visibility".into()),
    ]))
    .unwrap();
    options.minutes = 15;
    options.executables.push("Мои программы/Launch.exe".into());
    let View::Detail { fields, .. } = rules(&options) else {
        panic!("expected application rule details");
    };
    let expected = match language() {
        Language::En => ("After 15 minutes", "0 · Toggle visibility"),
        Language::Ru => ("Через 15 мин", "0 · Показать или скрыть"),
    };
    assert!(matches!(&fields[0].1, Value::Text(value) if value == expected.0));
    assert!(matches!(&fields[1].1, Value::List(paths) if paths == &["Мои программы/Launch.exe"]));
    assert!(matches!(&fields[3].1, Value::Text(value) if value == expected.1));
    assert_eq!(options.action, "Toggle visibility");
}

#[test]
fn native_manifest_and_default_settings_are_safe() {
    let manifest: ruri_plugin_sdk::Manifest =
        serde_json::from_slice(include_bytes!("../../manifest.json")).unwrap();
    assert_eq!(manifest.entrypoint["windows"], "ruri-applications.dll");
    for os in ["linux", "macos"] {
        assert_eq!(manifest.entrypoint[os], "ruri-applications");
    }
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

#[cfg(not(target_os = "linux"))]
#[test]
fn auto_quit_respects_disabled_apps_and_never_targets_the_desktop() {
    let root = std::env::temp_dir().join(format!("ruri-rules-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    #[cfg(unix)]
    let root = root.canonicalize().unwrap();
    #[cfg(windows)]
    let (app, shell) = (root.join("notes.exe"), root.join("explorer.exe"));
    #[cfg(target_os = "macos")]
    let (app, shell) = (root.join("Notes.app"), root.join("Finder.app"));
    for path in [&app, &shell] {
        #[cfg(windows)]
        std::fs::File::create_new(path).unwrap();
        #[cfg(target_os = "macos")]
        std::fs::create_dir(path).unwrap();
    }
    let mut settings = Settings::from([
        ("auto_quit".into(), "true".into()),
        ("executables".into(), shell.display().to_string()),
    ]);
    assert!(Options::parse(&settings).is_err());
    settings.insert("executables".into(), app.display().to_string());
    settings.insert("hotkeys".into(), format!("Ctrl+N = {}", app.display()));
    let options = Options::parse(&settings).unwrap();
    assert_eq!(options.executables, std::slice::from_ref(&app));
    assert_eq!(options.shortcut_path("shortcut.0").unwrap(), app);
    assert!(options.shortcut_path("shortcut.1").is_err());
    settings.insert(
        "exclusions".into(),
        app.file_name().unwrap().to_string_lossy().to_uppercase(),
    );
    assert!(Options::parse(&settings).is_err());
    std::fs::remove_dir_all(&root).unwrap();
    assert!(options.shortcut_path("shortcut.0").is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_executables_reject_command_strings_and_exclusions() {
    // Some distributions install coreutils commands as symlinks.
    let app = std::fs::canonicalize("/usr/bin/true").unwrap();
    let mut settings = Settings::from([
        ("auto_quit".into(), "true".into()),
        ("executables".into(), app.display().to_string()),
        ("hotkeys".into(), format!("Ctrl+Alt+N = {}", app.display())),
    ]);
    let options = Options::parse(&settings).unwrap();
    assert_eq!(options.executables, std::slice::from_ref(&app));
    assert_eq!(options.shortcuts.len(), 1);
    assert_eq!(options.shortcut_path("shortcut.0").unwrap(), app);
    settings.insert(
        "exclusions".into(),
        app.file_name().unwrap().to_string_lossy().into_owned(),
    );
    assert!(Options::parse(&settings).is_err());
    settings.remove("exclusions");
    settings.insert("executables".into(), format!("{} --help", app.display()));
    assert!(Options::parse(&settings).is_err());
    settings.insert("executables".into(), "/proc/self/exe".into());
    assert!(Options::parse(&settings).is_err());
}
