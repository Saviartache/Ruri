use super::*;
use ruri_protocol::{Command, Mode};

fn launch(plugin: &str, action: &str) -> App {
    let mut app = app(&[plugin]);
    let manifest = &mut app.plugins[0].manifest;
    manifest.host.background_commands = true;
    manifest
        .permissions
        .push(ruri_protocol::Permission::ForegroundWindow);
    if matches!(action, "clipboard" | "snap_layouts") {
        manifest
            .host
            .previous_focus
            .insert(action.into(), vec![std::env::consts::OS.into()]);
    }
    app.plugins[0].manifest.commands.push(Command {
        id: action.into(),
        title: action.into(),
        description: String::new(),
        mode: Mode::Action,
        binding: Default::default(),
    });
    let _ = app.run_command(0, 0);
    assert!(!app.window.visible);
    assert!(app.pending.is_some());
    app
}

#[test]
fn window_hotkey_does_not_flash_launcher_but_errors_are_visible() {
    let mut app = launch("ruri.windows", "left_half");
    let id = app.next_id;
    reply(
        &mut app,
        "ruri.windows",
        Response::Success {
            id,
            result: Outcome::None,
        },
    );
    assert!(!app.window.visible);
    let mut app = launch("ruri.windows", "right_half");
    let id = app.next_id;
    let _ = app.receive(Event::Failed {
        plugin: "ruri.windows".into(),
        id,
        message: "Window unavailable".into(),
    });
    assert!(app.window.visible);
    assert!(app.notice.current.is_some());
}

#[test]
fn completed_window_form_leaves_the_launcher_ready_for_another_hotkey() {
    let mut app = launch("ruri.windows", "resize");
    let id = app.next_id;
    let view = View::Form {
        id: "resize".into(),
        title: "Resize".into(),
        fields: vec![],
        actions: vec![ruri_protocol::Action::new("submit", "Resize")],
    };
    reply(
        &mut app,
        "ruri.windows",
        Response::Success {
            id,
            result: Outcome::PushView(view),
        },
    );
    assert!(app.window.visible && !app.in_search());
    let _ = app.execute(0);
    let id = app.next_id;
    reply(
        &mut app,
        "ruri.windows",
        Response::Success {
            id,
            result: Outcome::None,
        },
    );
    assert!(!app.window.visible && app.in_search());
    assert!(app.editors.is_empty());
}

#[test]
fn windows_overlays_release_focus_before_the_command_runs() {
    for action in ["clipboard", "snap_layouts"] {
        let mut app = launch("ruri.system", action);
        let _ = app.control(Control::Show);
        let _ = app.run_command(0, 0);
        assert!(!app.window.visible);
        assert!(app.pending.is_some());
        let _ = app.control(Control::Show);
        let _ = app.query(action.into());
        let _ = app.dispatch(app.next_id);
        let _ = app.execute(0);
        assert!(!app.window.visible);
        assert!(app.pending.is_some());
    }
}

#[test]
fn hidden_command_waits_for_explicit_confirmation() {
    let mut app = launch("ruri.system", "empty");
    let id = app.next_id;
    reply(
        &mut app,
        "ruri.system",
        Response::Success {
            id,
            result: Outcome::RequestConfirmation {
                message: "Empty?".into(),
                action_id: "empty".into(),
            },
        },
    );
    assert!(app.window.visible);
    assert!(app.pending.is_none());
    assert!(app.confirmation.is_some());
    let _ = app.back();
    assert!(app.confirmation.is_none());
    assert!(app.pending.is_none());
}
