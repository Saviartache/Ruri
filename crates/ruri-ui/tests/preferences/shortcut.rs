use super::*;
use crate::preferences::shortcut::Binding;
use ruri_protocol::{Command, Mode};

#[test]
fn recording_commits_to_the_selected_draft_field() {
    let mut plugin = plugin("example");
    plugin.manifest.commands.push(Command {
        id: "open".into(),
        title: "Open".into(),
        description: String::new(),
        mode: Mode::Action,
        binding: Default::default(),
    });
    let mut app = App::new(PathBuf::new(), Config::default(), vec![plugin]);
    app.open_preferences();
    let launcher = Binding::Launcher;
    let command = Binding::Command(0, 0);
    let _ = app.preferences(Change::Record(launcher, true));
    let _ = app.preferences(Change::Captured(launcher, "Ctrl+Space".into()));
    let draft = app.preferences.as_ref().unwrap();
    assert_eq!(draft.config.shortcut, "Ctrl+Space");
    assert_eq!(app.config.shortcut, "Alt+Space");
    assert!(!app.recording_shortcut());

    let _ = app.preferences(Change::Open(Some(0)));
    let _ = app.preferences(Change::Record(command, true));
    let _ = app.preferences(Change::Record(launcher, false));
    let _ = app.preferences(Change::Captured(launcher, "Alt+Tab".into()));
    let _ = app.preferences(Change::Captured(command, "Ctrl+S".into()));
    let draft = app.preferences.as_ref().unwrap();
    let binding = &draft.plugins[0].manifest.commands[0].binding;
    assert_eq!(binding.shortcut, "Ctrl+S");
    assert_eq!(draft.config.shortcut, "Ctrl+Space");
    assert!(!app.saving());

    let _ = app.preferences(Change::Record(command, true));
    let _ = app.preferences(Change::Captured(command, String::new()));
    let draft = app.preferences.as_ref().unwrap();
    let binding = &draft.plugins[0].manifest.commands[0].binding;
    assert!(binding.shortcut.is_empty());
}

#[test]
fn cancel_or_leave_the_field_keeps_the_current_shortcut() {
    let mut app = app();
    let launcher = Binding::Launcher;
    for finish in [Change::Record(launcher, false), Change::Open(Some(0))] {
        let _ = app.preferences(Change::Record(launcher, true));
        let _ = app.preferences(finish);
        let _ = app.preferences(Change::Captured(launcher, "Ctrl+K".into()));
        let draft = app.preferences.as_ref().unwrap();
        assert_eq!(draft.config.shortcut, "Alt+Space");
        assert!(!app.recording_shortcut());
    }
}

#[test]
fn recording_rejects_shell_shortcuts_queued_before_the_click_and_stops_on_focus_loss() {
    use uikit::keyboard::{Key, Modifiers, key::Named};

    let mut app = app();
    let binding = Binding::Launcher;
    let generation = app.keyboard_generation;
    let _ = app.preferences(Change::Record(binding, true));
    let _ = app.preferences(Change::Captured(binding, "Ctrl+S".into()));
    let _ = app.update(Message::WindowKey(
        generation,
        Key::Character("s".into()),
        Modifiers::COMMAND,
    ));
    let _ = app.update(Message::WindowKey(
        generation,
        Key::Named(Named::Escape),
        Modifiers::NONE,
    ));
    assert!(app.preferences.is_some());
    assert!(!app.saving());

    let _ = app.preferences(Change::Record(binding, true));
    let _ = app.focused(false);
    assert!(!app.recording_shortcut());
    let _ = app.preferences(Change::Record(binding, true));
    let _ = app.control(Control::Hide);
    assert!(!app.recording_shortcut());
}

#[test]
fn native_launch_preserves_settings_and_in_flight_work_and_requires_grants() {
    use ruri_protocol::{Outcome, Permission, Response};

    let mut app = app();
    app.window.visible = true;
    app.pending = Some((1, "other".into(), Invocation::default()));
    let p = &mut app.plugins[0];
    p.enabled = true;
    p.bundled = true;
    p.manifest.host.shortcut_list = Some("rules".into());
    p.settings
        .insert("rules".into(), "Ctrl+N = Notes.exe".into());
    assert!(!app.native_launch(0, 0));
    app.plugins[0].manifest.permissions =
        vec![Permission::ShortcutList, Permission::ForegroundWindow];
    assert!(!app.native_launch(0, 1));
    let mut receiver = app.receiver.take().unwrap();
    for sequence in 0..2 {
        assert!(app.native_launch(0, 0));
        let Instruction::Call { plugin, request } = receiver.try_recv().unwrap() else {
            panic!("expected application launch");
        };
        assert_eq!(request.id, engine::NATIVE_LAUNCH + sequence);
        assert!(
            matches!(request.method, Method::CommandExecute(call) if call.action_id == "shortcut.0")
        );
        let _ = app.receive(Event::Message {
            plugin,
            response: Response::Success {
                id: request.id,
                result: Outcome::None,
            },
        });
        assert!(app.preferences.is_some() && app.window.visible);
        assert_eq!(app.pending.as_ref().unwrap().1, "other");
    }
}

#[test]
fn search_ids_stay_below_the_native_launch_range() {
    let mut app = app();
    app.next_id = engine::NATIVE_LAUNCH - 2;
    app.cancel();
    assert_eq!(app.next_id, engine::NATIVE_LAUNCH - 1);
    app.cancel();
    assert_eq!(app.next_id, 1);
}
