use super::WINDOWS_PLUGINS;
use ruri_protocol::Manifest;
use std::collections::BTreeSet;

#[test]
fn packaged_dlls_match_the_trusted_manifests() {
    let names = include_str!("../../../../scripts/windows-plugins.txt");
    let mut ids = BTreeSet::new();
    let mut aliases = BTreeSet::new();
    assert_eq!(names.lines().count(), WINDOWS_PLUGINS.len());
    for (name, bytes) in names.lines().zip(WINDOWS_PLUGINS) {
        let mut m: Manifest = serde_json::from_slice(bytes).unwrap();
        assert_eq!(m.id, format!("ruri.{name}"));
        assert!(ids.insert(m.id.clone()));
        assert!(m.aliases.iter().all(|s| aliases.insert(s.to_lowercase())));
        let dll = format!("ruri-{name}.dll");
        assert_eq!(m.entrypoint["windows"], dll);
        m.entrypoint
            .insert(std::env::consts::OS.into(), dll.clone());
        assert_eq!(m.validate().unwrap(), dll);
        assert!(!m.commands.is_empty());
    }
}
