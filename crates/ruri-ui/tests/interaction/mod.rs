use super::*;
use iced::keyboard::{Key, Modifiers, key::Named};
use ruri_core::session::Page;
use ruri_protocol::{Action, Field, Kind, Outcome, Response, View};

mod focus;
mod notices;

fn app() -> App {
    App::new(PathBuf::new(), Config::default(), Vec::new())
}

#[test]
fn launcher_loads_and_selects_the_kit_font() {
    let settings = iced::Program::settings(&launcher(app()));
    assert_eq!(settings.default_font, uikit::font::NERD_FONT);
    assert!(
        settings
            .fonts
            .iter()
            .any(|font| font.as_ref() == uikit::font::NERD_FONT_BYTES)
    );
}

#[test]
fn theme_preview_follows_the_draft_and_back_discards_it() {
    let mut app = app();
    let id = window::Id::unique();
    let initial = theme::palette(&app, id).palette();
    app.open_preferences();
    let _ = app.update(Message::SwitchTheme);
    assert_ne!(
        initial.background,
        theme::palette(&app, id).palette().background
    );
    assert!(app.config.dark);
    let _ = app.back();
    assert_eq!(
        initial.background,
        theme::palette(&app, id).palette().background
    );
}

#[test]
fn theme_write_is_serialized_and_failure_restores_the_saved_theme() {
    let mut app = app();
    let _ = app.update(Message::SwitchTheme);
    assert!(!app.config.dark);
    let _ = app.update(Message::SwitchTheme);
    assert!(!app.config.dark);
    let _ = app.update(Message::ThemeSaved(Err("write failed".into())));
    assert!(app.config.dark);
    let notice = app.notice.current.as_ref().unwrap();
    assert_eq!(notice.text, "write failed");
    assert_eq!(notice.status, NeonStatus::Error);
    assert!(!app.saving());
}

fn field(id: &str, kind: Kind) -> Field {
    Field {
        id: id.into(),
        title: id.into(),
        kind,
        default: String::new(),
        required: true,
        on_change: false,
    }
}

fn push_form(app: &mut App) {
    let page = Page::new(
        "example".into(),
        View::Form {
            id: "form".into(),
            title: "Test form".into(),
            fields: vec![field("body", Kind::Multiline), field("ok", Kind::Toggle)],
            actions: vec![Action::new("submit", "Submit")],
        },
    );
    app.editors.push(fields::editors(&page));
    app.session.pages.push(page);
}

#[test]
fn keyboard_form_preserves_input_and_submits_once() {
    let mut app = app();
    push_form(&mut app);
    let mut commands = app.receiver.take().unwrap();
    let _ = app.execute(0);
    assert!(commands.is_empty());
    app.edit(
        "body".into(),
        text_editor::Action::Edit(text_editor::Edit::Paste("α\nБ".to_owned().into())),
    );
    let _ = app.key(Key::Named(Named::Tab), Modifiers::NONE);
    let _ = app.key(Key::Named(Named::Space), Modifiers::NONE);
    let _ = app.key(Key::Named(Named::Enter), Modifiers::NONE);
    assert!(commands.is_empty());
    let _ = app.key(Key::Named(Named::Enter), Modifiers::COMMAND);
    let Instruction::Call { request, .. } = commands.try_recv().unwrap() else {
        panic!("missing form submission");
    };
    let Method::ActionExecute(call) = request.method else {
        panic!("incorrect submission method");
    };
    assert_eq!(call.values["ok"], "true");
    assert_eq!(call.values["body"], "α\nБ");
    assert!(commands.is_empty());
    let _ = app.receive(Event::Message {
        plugin: "example".into(),
        response: Response::Success {
            id: request.id,
            result: Outcome::PushView(View::Detail {
                id: "preview".into(),
                title: "Preview".into(),
                fields: vec![],
                actions: vec![],
            }),
        },
    });
    assert_eq!(app.session.pages.len(), 2);
    let _ = app.back();
    assert_eq!(app.editors[0]["body"].text(), "α\nБ");
    assert_eq!(app.session.pages[0].selected, 1);
}

#[test]
fn dismissed_confirmation_and_late_reply_cannot_navigate() {
    let mut app = app();
    let mut commands = app.receiver.take().unwrap();
    let mut action = Action::new("delete", "Delete");
    action.confirm = true;
    app.session.pages.push(Page::new(
        "test".into(),
        View::Detail {
            id: "detail".into(),
            title: "Object".into(),
            fields: vec![],
            actions: vec![action],
        },
    ));
    let _ = app.execute(0);
    let _ = app.back();
    assert!(commands.is_empty());
    let _ = app.execute(0);
    let _ = app.update(Message::Confirm);
    let Instruction::Call { request, .. } = commands.try_recv().unwrap() else {
        panic!("missing confirmed action");
    };
    let _ = app.back();
    assert!(matches!(commands.try_recv(), Ok(Instruction::Cancel(id)) if id == request.id));
    let _ = app.receive(Event::Message {
        plugin: "test".into(),
        response: Response::Success {
            id: request.id,
            result: Outcome::Notification("stale".into()),
        },
    });
    assert!(app.notice.current.is_none());
}
