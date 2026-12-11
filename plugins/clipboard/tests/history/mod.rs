use crate::history::{History, Options};
use ruri_plugin_sdk::{HostOperation, Outcome, Settings};

#[test]
fn rosetta_interpreter_does_not_override_an_excluded_linux_process_name() {
    use crate::x11_identity::ProcessIdentity;
    use std::path::Path;

    let options = Options::from(&Settings::from([
        ("record".into(), "true".into()),
        ("exclude".into(), "ruri-excluded".into()),
    ]));
    let interpreter = Some(Path::new("/media/rosetta/rosetta"));
    let identity = |exe, comm| ProcessIdentity::from_proc(&options, exe, Some(comm));

    assert_eq!(
        identity(interpreter, "xclip\n"),
        ProcessIdentity::Identified
    );
    assert_eq!(
        identity(interpreter, "ruri-excluded\n"),
        ProcessIdentity::Excluded
    );
    assert_eq!(identity(None, "xclip\n"), ProcessIdentity::Unknown);
}

#[test]
fn recording_is_opt_in_and_excludes_ruri_and_password_managers() {
    let m: ruri_plugin_sdk::Manifest =
        serde_json::from_str(include_str!("../../manifest.json")).unwrap();
    let mut settings: Settings = m.settings.into_iter().map(|f| (f.id, f.default)).collect();
    assert!(!m.global_search);
    assert!(!Options::from(&settings).record);
    settings.insert("record".into(), "true".into());
    let options = Options::from(&settings);
    assert!(options.allows("notepad.exe"));
    assert!(!options.allows("KeePassXC.EXE"));
    assert!(!options.allows("Ruri.exe"));
    assert!(!options.allows("Ruri"));
    assert!(!options.allows("app.ruri.search"));
    assert!(!options.allows("keepassxc"));
    assert!(!options.allows("1Password"));
    assert!(!options.allows("com.apple.Passwords"));
    assert!(options.allows("TextEdit"));
    assert!(!options.allows(""));
}

#[test]
fn sequence_deduplicates_and_reset_starts_at_newest() {
    let mut h = History::default();
    h.record("first".into(), 1);
    h.record("second".into(), 2);
    h.record("first".into(), 3);
    for expected in ["first", "second", "first"] {
        assert!(matches!(h.next().unwrap(),
            Outcome::HostOperation(HostOperation::Paste(text)) if text == expected));
    }
    h.reset();
    assert!(matches!(h.next().unwrap(),
        Outcome::HostOperation(HostOperation::Paste(text)) if text == "first"));
    assert!(h.expire(4, 2));
    assert_eq!(h.search("", 10, false).len(), 1);
    assert!(h.expire(5, 2));
    assert!(h.next().is_err());
}

#[test]
fn filtered_results_preserve_exact_text_and_stale_ids_are_rejected() {
    let mut h = History::default();
    let value = "Текст\n🙂";
    h.record(value.into(), 5);
    let item = h.search("текст", 1, true).pop().unwrap();
    assert_eq!(item.actions[0].id, "copy");
    assert_eq!(h.resolve(&item.id).unwrap(), value);
    assert!(h.search("abc", 10, true).is_empty());
    h.record(value.into(), 6);
    assert!(h.resolve(&item.id).is_err());
    h.record("a".repeat(65537), 7);
    h.record("".into(), 8);
    assert_eq!(h.search("", 10, false).len(), 1);
}

#[test]
fn history_limits_and_delete_are_enforced_before_output() {
    let mut h = History::default();
    for i in 0..250 {
        h.record(format!("item {i}"), 5);
    }
    assert!(h.resolve("50").is_err());
    assert_eq!(h.resolve("51").unwrap(), "item 50");
    h.delete("51").unwrap();
    assert!(h.delete("51").is_err());
    assert!(h.resolve("51").is_err());
    for i in 0..17 {
        h.record(format!("{i:0>65535}"), 6);
    }
    assert_eq!(h.search("", 50, false).len(), 16);
    h.clear();
    assert!(h.search("", 50, false).is_empty());
}
