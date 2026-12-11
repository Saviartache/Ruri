use super::*;
use crate::preferences::shortcut::Binding;

const LEGACY: &str = "\n Alt+Space=/Apps/Notes = Work\n\nCtrl+M = /Apps/Mail";

fn with_rules(value: &str) -> App {
    let mut p = plugin("example.shortcuts");
    p.manifest.host.shortcut_list = Some("body".into());
    p.manifest.settings[0].required = false;
    p.manifest.settings[0].default.clear();
    p.settings.insert("body".into(), value.into());
    let mut app = App::new(PathBuf::new(), Config::default(), vec![p]);
    app.open_preferences();
    app
}

fn value(app: &App) -> &str {
    &app.preferences.as_ref().unwrap().plugins[0].settings["body"]
}

fn record(app: &mut App, row: usize, key: &str) {
    let binding = Binding::Application(0, row);
    let _ = app.preferences(Change::Record(binding, true));
    let _ = app.preferences(Change::Captured(binding, key.into()));
}

#[test]
fn recording_replaces_only_the_key_and_removal_preserves_other_paths() {
    let mut app = with_rules(LEGACY);
    let draft = app.preferences.as_ref().unwrap();
    assert!(!draft.editors.contains_key("0/body"));
    record(&mut app, 0, "Ctrl+\n=");
    assert_eq!(
        value(&app),
        "Ctrl+Equal = /Apps/Notes = Work\nCtrl+M = /Apps/Mail"
    );
    let first = Binding::Application(0, 0);
    let _ = app.preferences(Change::Record(first, true));
    let _ = app.preferences(Change::RemoveShortcut(0, 0));
    let _ = app.preferences(Change::Captured(first, "Alt+X".into()));
    assert_eq!(value(&app), "Ctrl+M = /Apps/Mail");
    let _ = app.preferences(Change::Reset(0));
    assert_eq!(value(&app), "");
    assert_eq!(app.plugins[0].settings["body"], LEGACY);
}

#[test]
fn adding_rows_allows_either_input_first_and_requires_both_to_save() {
    let mut app = with_rules("");
    let _ = app.preferences(Change::ShortcutPath(0, 0, "/Apps/First App".into()));
    let _ = app.preferences(Change::Save);
    assert!(!app.saving());
    assert_eq!(
        app.preferences.as_ref().unwrap().selected,
        Choice::Field(0, 0)
    );
    record(&mut app, 0, "Super+F");
    record(&mut app, 1, "Alt+S");
    let _ = app.preferences(Change::Save);
    assert!(!app.saving());
    let _ = app.preferences(Change::ShortcutPath(0, 1, "/Apps/Second".into()));
    assert_eq!(
        value(&app),
        "Super+F = /Apps/First App\nAlt+S = /Apps/Second"
    );
    let _ = app.preferences(Change::Save);
    assert!(app.saving());
}

#[test]
fn adding_or_pasting_cannot_exceed_the_supported_row_limit() {
    let rules = (0..64)
        .map(|i| format!("Ctrl+N = /Apps/{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut app = with_rules(&rules);
    record(&mut app, 64, "Alt+Y");
    let _ = app.preferences(Change::ShortcutPath(
        0,
        63,
        "/Apps/One\nAlt+Y = /Apps/Two".into(),
    ));
    assert_eq!(value(&app), rules);
}
