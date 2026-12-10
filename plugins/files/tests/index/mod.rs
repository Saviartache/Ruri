use crate::index::{Index, Record};
use crate::policy::Policy;
use crate::query;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[cfg(feature = "benchmark")]
mod benchmark;
mod options;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("ruri-files-{}-{id}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(fs::canonicalize(path).unwrap())
    }

    fn open(&self) -> Index {
        Index::open(&self.0.join("db.sqlite")).unwrap()
    }

    fn root(&self) -> PathBuf {
        self.0.join("tree")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn find(db: &Index, q: &str) -> Vec<PathBuf> {
    query::search(&db.connection, q, 50)
        .unwrap()
        .into_iter()
        .map(|hit| hit.path)
        .collect()
}

fn policy(root: &Path) -> Policy {
    Policy::new(
        root.to_str().unwrap(),
        "*.skip\nprivate",
        &root.join("cache"),
    )
    .unwrap()
}

#[test]
fn unicode_fts_prefix_filters_and_reconciliation() {
    let temp = Fixture::new();
    let root = temp.root();
    let folder = root.join("Проекты");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("ОтЧёТ.PDF");
    fs::write(&file, "data").unwrap();
    fs::write(root.join("Другой отчёт.docx"), "").unwrap();
    fs::create_dir(root.join("private")).unwrap();
    fs::write(root.join("private/отчёт.pdf"), "").unwrap();
    fs::write(root.join("отчёт.skip"), "").unwrap();
    let mut db = temp.open();
    let policy = policy(&root);
    let stop = AtomicBool::new(false);
    db.reconcile(&policy, &stop).unwrap();
    for q in ["о", "от", "ОТЧЁТ ext:pdf", "чёт type:file ext:PDF"] {
        assert_eq!(find(&db, q), std::slice::from_ref(&file));
    }
    assert_eq!(find(&db, "проекты type:folder"), [folder]);
    assert_eq!(find(&db, "проек type:file"), std::slice::from_ref(&file));
    assert_eq!(find(&db, "ОТЧЁТ")[0], file);
    assert!(find(&db, "abc\" OR *").is_empty());
    let id = query::search(&db.connection, "от", 1).unwrap()[0].id;
    db.reconcile(&policy, &stop).unwrap();
    assert_eq!(db.resolve(id).unwrap(), file);
    fs::remove_file(file).unwrap();
    db.reconcile(&policy, &stop).unwrap();
    assert!(db.resolve(id).is_err());
}

#[test]
fn subtree_changes_preserve_namesakes_and_restart_repairs_lost_events() {
    let temp = Fixture::new();
    let root = temp.root();
    let old = root.join("work");
    let new = root.join("moved");
    let other = root.join("workbook");
    fs::create_dir_all(&old).unwrap();
    fs::write(&other, "").unwrap();
    fs::write(old.join("report"), "").unwrap();
    let mut db = temp.open();
    let policy = policy(&root);
    let stop = AtomicBool::new(false);
    db.reconcile(&policy, &stop).unwrap();
    fs::rename(&old, &new).unwrap();
    db.refresh(&policy, &[old, new.clone()], &stop).unwrap();
    assert_eq!(find(&db, "report"), [new.join("report")]);
    assert_eq!(find(&db, "work"), [other]);
    fs::remove_dir_all(&new).unwrap();
    drop(db);
    let mut db = temp.open();
    db.reconcile(&policy, &stop).unwrap();
    assert!(find(&db, "report").is_empty());
}

#[cfg(unix)]
#[test]
fn non_utf8_names_round_trip_and_links_are_skipped() {
    use std::os::unix::{ffi::OsStrExt, fs::symlink};

    let temp = Fixture::new();
    let root = temp.root();
    fs::create_dir(&root).unwrap();
    let path = root.join(std::ffi::OsStr::from_bytes(b"sample-\xff"));
    #[cfg(target_os = "linux")]
    fs::write(&path, "").unwrap();
    symlink(&temp.0, root.join("loop")).unwrap();
    let mut db = temp.open();
    let stop = AtomicBool::new(false);
    db.reconcile(&policy(&root), &stop).unwrap();
    db.refresh(&policy(&root), &[root.join("loop/db.sqlite")], &stop)
        .unwrap();
    // APFS requires well-formed UTF-8. Exercise the native storage format directly.
    #[cfg(not(target_os = "linux"))]
    db.upsert(&[Record::new(path.clone(), false, 1, 0)], 1)
        .unwrap();
    assert_eq!(find(&db, "sample"), [path]);
    assert!(find(&db, "loop").is_empty());
}

#[test]
fn cancelled_scan_keeps_previous_results() {
    let temp = Fixture::new();
    fs::create_dir(temp.root()).unwrap();
    let mut db = temp.open();
    let path = temp.root().join("existing");
    db.upsert(&[Record::new(path.clone(), false, 1, 0)], 0)
        .unwrap();
    db.reconcile(&policy(&temp.root()), &AtomicBool::new(true))
        .unwrap();
    assert_eq!(find(&db, "existing"), [path]);
}

#[test]
fn settings_change_hides_previous_scope_before_background_scan() {
    let temp = Fixture::new();
    let root = temp.root();
    fs::create_dir(&root).unwrap();
    fs::write(root.join("private.pdf"), "").unwrap();
    let mut db = temp.open();
    db.configure("old").unwrap();
    db.reconcile(&policy(&root), &AtomicBool::new(false))
        .unwrap();
    let id = query::search(&db.connection, "private", 1).unwrap()[0].id;
    db.configure("new").unwrap();
    assert!(db.resolve(id).is_err());
    assert!(find(&db, "private").is_empty());
}

#[test]
fn replacing_directory_with_file_removes_old_children() {
    let temp = Fixture::new();
    let root = temp.root();
    let folder = root.join("parent");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("stale"), "").unwrap();
    let mut db = temp.open();
    let stop = AtomicBool::new(false);
    db.reconcile(&policy(&root), &stop).unwrap();
    fs::remove_dir_all(&folder).unwrap();
    fs::write(&folder, "").unwrap();
    db.refresh(&policy(&root), std::slice::from_ref(&folder), &stop)
        .unwrap();
    assert!(find(&db, "stale").is_empty());
    assert_eq!(find(&db, "parent type:file"), [folder]);
}

#[test]
fn long_unicode_paths_keep_names_and_stable_ids_in_small_frames() {
    let path = PathBuf::from("проект/".repeat(4_000)).join("данные");
    let result = ruri_plugin_sdk::SearchResult::from(query::Hit {
        id: 51,
        path,
        folder: false,
        score: 1.0,
    });
    assert_eq!(result.id, "51");
    assert_eq!(result.title, "данные");
    assert!(result.subtitle.len() <= 2_051);
    assert!(result.subtitle.ends_with("данные"));
}

#[test]
fn filename_beats_extension_before_truncation() {
    let temp = Fixture::new();
    let mut db = temp.open();
    let records = ["a.pdf", "reportpdf.txt", "workpdf.pdf", "pdf/budget.txt"]
        .map(|name| Record::new(temp.root().join(name), false, 1, 0));
    db.upsert(&records, 0).unwrap();
    let hits = query::search(&db.connection, "pdf", 1).unwrap();
    assert_eq!(hits[0].path, records[1].path);
    let hits = query::search(&db.connection, "pdf ext:pdf", 1).unwrap();
    assert_eq!(hits[0].path, records[2].path);
    assert_eq!(
        find(&db, "pdf"),
        [1, 2, 0, 3].map(|i| records[i].path.clone())
    );
}

#[test]
fn cannot_select_a_descendant_of_a_protected_directory() {
    let temp = Fixture::new();
    let root = temp.0.join(".git/objects");
    fs::create_dir_all(&root).unwrap();
    assert!(Policy::new(root.to_str().unwrap(), "", &temp.0.join("cache")).is_err());
    #[cfg(target_os = "linux")]
    assert!(Policy::new("/proc/1", "", &temp.0).is_err());
    #[cfg(target_os = "macos")]
    assert!(Policy::new("/System/Library", "", &temp.0).is_err());
}
