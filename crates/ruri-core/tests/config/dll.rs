use super::super::discovery::discover_windows;
use super::{Config, MANIFEST_LIMIT, manifest};
use serde_json::json;
use std::fs;
use std::io::Cursor;

const SECTION: usize = 64 + 24 + 240;

fn image(bytes: &[u8]) -> Vec<u8> {
    let mut data = vec![0; 512];
    data[..2].copy_from_slice(b"MZ");
    data[60] = 64;
    data[64..68].copy_from_slice(b"PE\0\0");
    let machine: u16 = if cfg!(target_arch = "aarch64") {
        0xaa64
    } else {
        0x8664
    };
    data[68..70].copy_from_slice(&machine.to_le_bytes());
    data[70] = 1;
    data[84] = 240;
    data[87] = 0x20;
    data[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
    let section = &mut data[SECTION..];
    section[..5].copy_from_slice(b".ruri");
    let len = (bytes.len() as u32).to_le_bytes();
    section[8..12].copy_from_slice(&len);
    section[16..20].copy_from_slice(&len);
    section[20..24].copy_from_slice(&512u32.to_le_bytes());
    data.extend_from_slice(bytes);
    data
}

#[test]
fn reads_only_a_single_valid_bounded_manifest_section() {
    let good = image(b"{}");
    assert_eq!(manifest(Cursor::new(&good)).unwrap(), b"{}");
    for len in 0..good.len() {
        assert!(manifest(Cursor::new(&good[..len])).is_err());
    }
    for (offset, value) in [
        (0, 0),
        (64, 0),
        (68, 0),
        (70, 97),
        (84, 0),
        (87, 0),
        (88, 0),
        (SECTION, 0),
        (SECTION + 16, 1),
        (SECTION + 21, 0),
    ] {
        let mut bad = good.clone();
        bad[offset] = value;
        assert!(manifest(Cursor::new(bad)).is_err(), "offset {offset}");
    }
    let mut duplicate = good.clone();
    duplicate[70] = 2;
    duplicate.copy_within(SECTION..SECTION + 40, SECTION + 40);
    assert!(manifest(Cursor::new(duplicate)).is_err());
    assert!(manifest(Cursor::new(image(&vec![0; MANIFEST_LIMIT + 1]))).is_err());
}

fn descriptor(id: &str, file: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "id": id, "name": id, "description": "", "version": "1",
        "entrypoint": {(std::env::consts::OS): file},
        "protocol_version": 1, "lifecycle": "on_demand", "global_search": true
    }))
    .unwrap()
}

#[test]
fn split_applications_inherits_files_options_only_on_first_install() {
    let dir = std::env::temp_dir().join(format!("ruri-split-{}", std::process::id()));
    let bundled = dir.join("bundled");
    fs::create_dir_all(&bundled).unwrap();
    let files = include_bytes!("../../../../plugins/files/manifest.json");
    let mut apps: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../plugins/applications/manifest.json"
    ))
    .unwrap();
    apps["entrypoint"][std::env::consts::OS] = json!("ruri-applications.dll");
    let apps = serde_json::to_vec(&apps).unwrap();
    let mut files: serde_json::Value = serde_json::from_slice(files).unwrap();
    files["entrypoint"][std::env::consts::OS] = json!("ruri-files.dll");
    let files = serde_json::to_vec(&files).unwrap();
    fs::write(bundled.join("ruri-files.dll"), image(&files)).unwrap();
    let discover = |config: &Config| {
        let (found, errors) = discover_windows(config, &dir, &dir.join("none"));
        assert!(errors.is_empty(), "{errors:?}");
        found
    };
    let mut config = Config::default();
    let mut old = discover(&config);
    old[0].global = false;
    old[0]
        .settings
        .insert("applications".into(), "false".into());
    old[0].settings.insert("exclusions".into(), "*.bak".into());
    config.remember(&old);
    fs::write(bundled.join("ruri-applications.dll"), image(&apps)).unwrap();
    let mut split = discover(&config);
    assert_eq!(split[0].manifest.id, "ruri.applications");
    assert!(!split[0].enabled && !split[0].global);
    assert_eq!(split[0].settings["exclusions"], "*.bak");
    assert!(
        split[1]
            .manifest
            .settings
            .iter()
            .all(|f| f.id != "applications")
    );
    assert_eq!(split[1].initial_settings()["applications"], "false");
    split[0].enabled = true;
    config.remember(&split);
    assert!(discover(&config)[0].enabled);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reads_dll_metadata_without_execution_and_limits_trust_to_the_bundle() {
    let dir = std::env::temp_dir().join(format!("ruri-dll-{}", std::process::id()));
    let bundled = dir.join("bundled");
    let external = dir.join("plugins");
    fs::create_dir_all(&bundled).unwrap();
    fs::create_dir(&external).unwrap();
    let trusted = descriptor("stock", "stock.dll");
    let others = [
        ("a.dll", descriptor("stock", "a.dll")),
        ("other.dll", descriptor("other", "other.dll")),
        ("mismatch.dll", descriptor("redirect", "other.dll")),
        ("copy.dll", trusted.clone()),
    ];
    fs::write(bundled.join("stock.dll"), image(&trusted)).unwrap();
    for (file, bytes) in others {
        fs::write(external.join(file), image(&bytes)).unwrap();
    }
    let user = dir.join("absent");
    let mut config = Config::default();
    let (mut found, errors) = discover_windows(&config, &dir, &user);
    assert_eq!(errors.len(), 3);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].manifest.id, "other");
    assert!(!found[0].enabled && !found[0].global);
    assert!(found[1].executable.ends_with("stock.dll"));
    assert!(found[1].enabled && found[1].global);
    let authorize = |config: &Config, plugin: &super::Plugin| {
        let path = &plugin.executable;
        config.authorize_library(
            path,
            &fs::File::open(path).unwrap(),
            &dir.canonicalize().unwrap(),
        )
    };
    assert!(authorize(&config, &found[0]).is_err());
    assert!(authorize(&config, &found[1]).is_ok());
    found[0].enabled = true;
    found[1].enabled = false;
    config.remember(&found);
    assert!(authorize(&config, &found[0]).is_ok());
    assert!(authorize(&config, &found[1]).is_err());
    let mut old = serde_json::to_value(&config).unwrap();
    old["plugins"]["other"]
        .as_object_mut()
        .unwrap()
        .remove("bundled");
    let old = serde_json::from_value(old).unwrap();
    assert!(authorize(&old, &found[0]).is_err());
    let (upgraded, _) = discover_windows(&old, &dir, &user);
    assert!(!upgraded[0].enabled && !upgraded[0].global);
    fs::remove_dir_all(dir).unwrap();
}
