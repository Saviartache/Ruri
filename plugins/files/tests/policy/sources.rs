use super::*;
use std::fs;

#[cfg(unix)]
#[test]
fn unix_external_volumes_and_low_space_guard_are_explicit() {
    use std::os::unix::fs::MetadataExt;
    let mount = if cfg!(target_os = "macos") {
        Path::new("/Volumes/External")
    } else {
        Path::new("/run/media/External")
    };
    assert!(!super::super::volume::allowed_drive(mount, false));
    assert!(super::super::volume::allowed_drive(mount, true));
    let absent = std::env::temp_dir().join(format!("ruri-no-storage-{}", std::process::id()));
    let mut policy = Policy::new("", "", &absent).unwrap();
    assert!(policy.check_space().is_ok());
    policy.guard_space = true;
    assert!(policy.check_space().is_err());
    let meta = fs::metadata(std::env::temp_dir()).unwrap();
    let mut device = Some(meta.dev().wrapping_add(1));
    policy.hidden = true;
    assert!(!policy.accept_metadata(&meta, &mut device));
    policy.external = true;
    assert!(policy.accept_metadata(&meta, &mut device));
}

#[test]
fn automatic_roots_skip_broad_missing_excluded_and_overlapping_folders() {
    let home = std::env::temp_dir().join(format!("ruri-sources-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let home = home.canonicalize().unwrap();
    let docs = home.join("Documents");
    let child = docs.join("nested");
    let project = home.join("storage");
    let private = home.join("Private");
    fs::create_dir_all(&child).unwrap();
    fs::create_dir(&project).unwrap();
    fs::create_dir(&private).unwrap();
    let mut policy = Policy::new("", "private", &project).unwrap();
    for path in [
        &home,
        home.parent().unwrap(),
        &home.join("missing"),
        &private,
        &project,
    ] {
        policy.add_standard(path, &home);
    }
    assert!(policy.roots.is_empty());
    #[cfg(unix)]
    {
        let link = home.join("Desktop");
        std::os::unix::fs::symlink(&docs, &link).unwrap();
        policy.add_standard(&link, &home);
        assert!(policy.roots.is_empty());
    }
    policy.add_standard(&child, &home);
    let nested_key = policy.cache_key();
    policy.add_standard(&docs, &home);
    assert_ne!(nested_key, policy.cache_key());
    let docs_key = policy.cache_key();
    policy.add_standard(&child, &home);
    policy.add_standard(&docs, &home);
    assert_eq!(policy.cache_key(), docs_key);
    assert_eq!(policy.roots, std::slice::from_ref(&docs));
    let manual = Settings::from([("roots".into(), docs.to_str().unwrap().into())]);
    let policy = Policy::from_settings(&manual, &project).unwrap();
    assert!(!policy.applications);
    assert_eq!(policy.roots, [docs]);
    assert_ne!(policy.cache_key(), docs_key);
    fs::remove_dir_all(&home).unwrap();
}
