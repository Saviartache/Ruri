use super::*;
use ruri_plugin_sdk::Settings;

fn settings(root: &Path) -> Settings {
    Settings::from([("roots".into(), root.display().to_string())])
}

#[test]
fn content_is_opt_in_filtered_deduplicated_and_refreshed() {
    let temp = Fixture::new();
    let root = temp.root();
    fs::create_dir(&root).unwrap();
    let file = root.join("notes.txt");
    fs::write(&file, "Проверка уникального слова").unwrap();
    fs::write(root.join("secret.bin"), "Проверка").unwrap();
    fs::write(root.join("binary.txt"), "Проверка\0").unwrap();
    fs::write(root.join("large.md"), "Проверка".repeat(8192)).unwrap();
    let mut db = temp.open();
    let stop = AtomicBool::new(false);
    let mut settings = settings(&root);
    let project = root.join("data");
    let disabled = Policy::from_settings(&settings, &project).unwrap();
    db.configure(&disabled.cache_key()).unwrap();
    db.reconcile(&disabled, &stop).unwrap();
    assert!(find(&db, "проверка").is_empty());
    settings.insert("content".into(), "true".into());
    let enabled = Policy::from_settings(&settings, &project).unwrap();
    db.configure(&enabled.cache_key()).unwrap();
    db.reconcile(&enabled, &stop).unwrap();
    assert_eq!(find(&db, "ПРОВЕРКА"), std::slice::from_ref(&file));
    assert!(find(&db, "ext:md проверка").is_empty());
    assert!(find(&db, "type:folder проверка").is_empty());
    fs::write(&file, "notes changed").unwrap();
    db.refresh(&enabled, std::slice::from_ref(&file), &stop)
        .unwrap();
    assert_eq!(find(&db, "notes"), [file]);
    assert!(find(&db, "проверка").is_empty());
    assert_eq!(find(&db, "changed").len(), 1);
    db.configure(&disabled.cache_key()).unwrap();
    let rows: i64 = db
        .connection
        .query_row("SELECT count(*) FROM bodies", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 0);
    db.reconcile(&disabled, &stop).unwrap();
    assert!(find(&db, "changed").is_empty());
}

#[test]
fn restrictive_changes_hide_persisted_hits_before_scanning() {
    let temp = Fixture::new();
    let root = temp.root();
    fs::create_dir(&root).unwrap();
    fs::write(root.join(".old.txt"), "searchable").unwrap();
    let project = root.join("data");
    for key in ["hidden", "external", "ignore_files", "content"] {
        let mut settings = settings(&root);
        settings.insert("hidden".into(), "true".into());
        settings.insert(key.into(), "true".into());
        let policy = Policy::from_settings(&settings, &project).unwrap();
        let mut db = temp.open();
        db.configure(&policy.cache_key()).unwrap();
        db.reconcile(&policy, &AtomicBool::new(false)).unwrap();
        let id = query::search(&db.connection, ".old", 1).unwrap()[0].id;
        drop(db);
        let db = temp.open();
        settings.insert(key.into(), "false".into());
        let policy = Policy::from_settings(&settings, &project).unwrap();
        db.configure(&policy.cache_key()).unwrap();
        assert!(find(&db, ".old").is_empty());
        assert!(db.resolve(id).is_err());
    }
}

#[cfg(windows)]
#[test]
fn hidden_attributes_never_opt_in_to_reparse_points_or_unc_hosts() {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT,
    };
    let temp = Fixture::new();
    let mut policy = Policy::new("", "", &temp.0).unwrap();
    assert!(!policy.attributes_allowed(FILE_ATTRIBUTE_HIDDEN));
    policy.hidden = true;
    assert!(policy.attributes_allowed(FILE_ATTRIBUTE_HIDDEN));
    assert!(!policy.attributes_allowed(FILE_ATTRIBUTE_REPARSE_POINT));
    let mut unc = settings(Path::new(r"\\server\share\folder"));
    unc.insert("external".into(), "true".into());
    assert!(Policy::from_settings(&unc, &temp.0).is_err());
}

#[test]
fn hidden_globs_and_nested_ignore_files_apply_to_scans_and_events() {
    let temp = Fixture::new();
    let root = temp.root();
    fs::create_dir_all(root.join("nested")).unwrap();
    fs::write(root.join(".gitignore"), "*.txt\n!public.txt\n").unwrap();
    fs::write(root.join("nested/.ignore"), "*.log\n").unwrap();
    fs::write(root.join("nested/.ruriignore"), "private.md\n").unwrap();
    let names = [
        ".hidden.md",
        "nested/private.md",
        "nested/one.log",
        "nested/private.txt",
        "nested/temp.csv",
    ];
    let paths = names.map(|name| root.join(name));
    for path in &paths {
        fs::write(path, "data").unwrap();
    }
    let public = root.join("public.txt");
    fs::write(&public, "data").unwrap();
    let stop = AtomicBool::new(false);
    let mut settings = settings(&root);
    settings.insert("exclusions".into(), "**/temp.*".into());
    let mut db = temp.open();
    let project = root.join("data");
    let policy = Policy::from_settings(&settings, &project).unwrap();
    db.reconcile(&policy, &stop).unwrap();
    db.refresh(&policy, &paths, &stop).unwrap();
    assert_eq!(find(&db, "type:file"), [public]);
    settings.insert("hidden".into(), "true".into());
    settings.insert("ignore_files".into(), "false".into());
    let enabled = Policy::from_settings(&settings, &project).unwrap();
    assert_ne!(policy.cache_key(), enabled.cache_key());
    db.reconcile(&enabled, &stop).unwrap();
    assert_eq!(find(&db, ".hidden"), [paths[0].clone()]);
    assert_eq!(find(&db, "ext:log"), [paths[2].clone()]);
    assert!(find(&db, "ext:csv").is_empty());
}
