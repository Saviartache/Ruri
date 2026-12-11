use super::*;
use ruri_protocol::{Field, Lifecycle, Manifest, Settings};

mod application_rows;
mod shortcut;

fn plugin(id: &str) -> Plugin {
    Plugin {
        bundled: false,
        manifest: Manifest {
            id: id.into(),
            name: id.into(),
            ru: Default::default(),
            en: Default::default(),
            description: String::new(),
            version: "1".into(),
            protocol_version: ruri_protocol::VERSION,
            entrypoint: BTreeMap::new(),
            architectures: vec![],
            lifecycle: Lifecycle::OnDemand,
            host: Default::default(),
            compatibility: Default::default(),
            global_search: false,
            aliases: vec![],
            permissions: vec![],
            commands: vec![],
            settings: vec![Field {
                id: "body".into(),
                title: "Body".into(),
                kind: Kind::Multiline,
                default: "initial".into(),
                required: true,
                on_change: false,
            }],
        },
        executable: PathBuf::from(id),
        settings: Settings::from([("body".into(), "initial".into())]),
        enabled: false,
        global: false,
    }
}

fn app() -> App {
    let mut app = App::new(
        PathBuf::new(),
        Config::default(),
        vec![plugin("one"), plugin("two")],
    );
    app.open_preferences();
    app
}

#[test]
fn launch_shortcuts_send_only_the_configured_index_without_opening_search() {
    let mut launcher = plugin("example.shortcuts");
    launcher.manifest.host.shortcut_list = Some("hotkeys".into());
    launcher
        .manifest
        .permissions
        .push(ruri_protocol::Permission::ShortcutList);
    launcher.settings.insert(
        "hotkeys".into(),
        "\nCtrl+Alt+N = /apps/Notes\n\n Ctrl+Alt+M = /apps/Mail".into(),
    );
    assert!(!commands::has_shortcuts(std::slice::from_ref(&launcher)));
    launcher.enabled = true;
    assert!(commands::has_shortcuts(std::slice::from_ref(&launcher)));
    let mut app = App::new(PathBuf::new(), Config::default(), vec![launcher]);
    let _ = app.run_command(0, 2);
    assert!(app.pending.is_none());
    let _ = app.run_command(0, 1);
    let (_, plugin, call) = app.pending.as_ref().unwrap();
    assert_eq!(plugin, "example.shortcuts");
    assert_eq!(call.action_id, "shortcut.1");
    assert!(call.values.is_empty());
    assert!(!app.window.visible);
}

#[test]
fn navigation_preserves_plugin_edits_until_cancel() {
    let mut app = app();
    let _ = app.preferences(Change::Open(Some(1)));
    let _ = app.preferences(Change::Enabled(1, true));
    app.edit(
        "1/body".into(),
        text_editor::Action::Edit(text_editor::Edit::Insert('!')),
    );
    let _ = app.preferences(Change::Open(None));
    let _ = app.preferences(Change::Open(Some(0)));
    let _ = app.preferences(Change::Open(Some(1)));
    let draft = app.preferences.as_ref().unwrap();
    assert_eq!(draft.selected.plugin(), Some(1));
    assert!(draft.plugins[1].enabled);
    assert_eq!(
        draft.plugins[1].settings["body"],
        draft.editors["1/body"].text()
    );
    assert_ne!(
        draft.plugins[0].settings["body"],
        draft.plugins[1].settings["body"]
    );
    let _ = app.back();
    assert!(!app.plugins[1].enabled);
    assert_eq!(app.plugins[1].settings["body"], "initial");
}

#[test]
fn rescan_keeps_unsaved_changes_and_applies_a_clean_scan_to_engine_and_settings() {
    let mut app = app();
    let _ = app.preferences(Change::Enabled(1, true));
    let _ = app.preferences(Change::Rescan);
    assert!(!app.saving());
    assert!(app.preferences.as_ref().unwrap().plugins[1].enabled);

    let _ = app.back();
    app.open_preferences();
    let _ = app.preferences(Change::Rescan);
    assert!(app.saving());
    let _ = app.rescanned(Ok((vec![plugin("new")], vec!["invalid manifest".into()])));
    assert!(!app.saving());
    assert_eq!(app.plugins.len(), 1);
    assert_eq!(
        app.preferences.as_ref().unwrap().plugins[0].manifest.id,
        "new"
    );
    let mut incoming = app.receiver.take().unwrap();
    assert!(
        matches!(incoming.try_recv(), Ok(Instruction::Reload(rows)) if rows.len() == 1 && !rows[0].enabled)
    );
    assert_eq!(
        app.notice.current.as_ref().unwrap().text,
        "invalid manifest"
    );
}

#[test]
fn saving_plugin_consent_reserves_the_engine_update_before_persisting() {
    let mut app = app();
    let (engine, mut input) = mpsc::channel(1);
    app.engine = engine;
    let _ = app.preferences(Change::Enabled(0, true));
    app.engine.try_send(Instruction::Cancel(42)).unwrap();
    let _ = app.preferences(Change::Save);
    assert!(!app.saving());
    assert!(!app.plugins[0].enabled);
    assert!(matches!(input.try_recv(), Ok(Instruction::Cancel(42))));

    let _ = app.preferences(Change::Save);
    assert!(app.saving());
    assert_eq!(app.engine.capacity(), 0);
    let _ = app.saved(Ok(()));
    assert!(matches!(input.try_recv(), Ok(Instruction::Reload(rows)) if rows[0].enabled));
}

#[test]
fn keyboard_follows_the_visible_section_and_wraps() {
    let mut app = app();
    let _ = app.preferences(Change::Open(Some(1)));
    let _ = app.preferences(Change::Step(1));
    let _ = app.preferences(Change::Adjust(1));
    let draft = app.preferences.as_ref().unwrap();
    assert!(draft.plugins[1].global);
    assert!(!draft.plugins[0].global);
    let _ = app.preferences(Change::Step(1));
    assert_eq!(app.preferences.as_ref().unwrap().selected, Choice::Theme);
    let _ = app.preferences(Change::Step(-1));
    assert_eq!(
        app.preferences.as_ref().unwrap().selected,
        Choice::Global(1)
    );
}

#[test]
fn validation_returns_to_the_plugin_with_the_invalid_field() {
    let mut app = app();
    app.change("1/body".into(), String::new());
    let _ = app.preferences(Change::Open(None));
    let _ = app.preferences(Change::Save);
    assert_eq!(
        app.preferences.as_ref().unwrap().selected,
        Choice::Field(1, 0)
    );
    assert!(!app.saving());
    let notice = app.notice.current.as_ref().unwrap();
    assert_eq!(notice.status, NeonStatus::Error);
    assert!(notice.text.contains("Body"));
    let _ = app.preferences(Change::Step(-1));
    assert_eq!(
        app.preferences.as_ref().unwrap().selected,
        Choice::Global(1)
    );
}

#[test]
fn localized_selection_keeps_the_wire_value_and_reset_default() {
    let mut app = app();
    let draft = app.preferences.as_mut().unwrap();
    let p = &mut draft.plugins[0];
    let field = &mut p.manifest.settings[0];
    field.kind = Kind::Select(vec!["Paste".into(), "Copy".into()]);
    field.default = "Paste".into();
    p.manifest.ru.insert("Copy".into(), "Копировать".into());
    p.manifest = p.manifest.clone().localized(Language::Ru);
    p.settings.insert("body".into(), "Paste".into());
    draft.selected = Choice::Field(0, 0);
    draft.adjust(1);
    let p = &draft.plugins[0];
    let choice = fields::SelectOption::new(&p.settings["body"], Some(&p.manifest));
    assert_eq!(choice.to_string(), "Копировать");
    assert_eq!(choice.value, "Copy");
    assert_eq!(fields::SelectOption::new("Copy", None).to_string(), "Copy");
    assert!(fields::validate(&p.manifest.settings, &p.settings).is_ok());
    let _ = app.preferences(Change::Reset(0));
    assert_eq!(
        app.preferences.unwrap().plugins[0].settings["body"],
        "Paste"
    );
}
