use super::*;
use window::Event::{Focused, Unfocused};

#[test]
fn losing_focus_hides_search_once_and_preserves_the_query() {
    let mut app = app();
    let _ = app.control(Control::Show);
    let id = app.window.id.unwrap();
    assert_eq!(app.update(Message::Window(id, Unfocused)).units(), 0);
    let _ = app.update(Message::Window(id, Focused));
    let _ = app.query("report".into());
    assert!(app.search_busy());

    assert!(app.update(Message::Window(id, Unfocused)).units() > 0);
    assert!(!app.search_busy());
    assert_eq!(app.update(Message::Window(id, Unfocused)).units(), 0);
    let _ = app.control(Control::Toggle);
    let _ = app.update(Message::Window(app.window.id.unwrap(), Focused));
    assert!(app.window.focused);
    assert_eq!(app.session.search.query, "report");
}

#[test]
fn unfocused_event_from_a_closed_window_cannot_hide_its_replacement() {
    let mut app = app();
    app.config.keep_window = false;
    let _ = app.control(Control::Show);
    let old = app.window.id.unwrap();
    let _ = app.update(Message::Window(old, Focused));
    let _ = app.update(Message::Window(old, Unfocused));
    assert!(app.window.id.is_none());

    let _ = app.control(Control::Show);
    let current = app.window.id.unwrap();
    let _ = app.update(Message::Window(current, Focused));
    let _ = app.update(Message::Window(old, Unfocused));
    assert_eq!(app.window.id, Some(current));
    assert!(app.window.focused);
}

#[test]
fn settings_and_plugin_forms_stay_open_when_switching_apps() {
    let mut app = app();
    app.config.keep_window = false;
    let _ = app.control(Control::Settings);
    let id = app.window.id.unwrap();
    let _ = app.update(Message::Window(id, Focused));
    let _ = app.update(Message::Window(id, Unfocused));
    assert!(!app.window.focused);
    assert_eq!(app.window.id, Some(id));
    assert!(app.preferences.is_some());

    let _ = app.update(Message::Window(id, Focused));
    let _ = app.back();
    push_form(&mut app);
    let _ = app.update(Message::Window(id, Unfocused));
    assert!(!app.window.focused);
    assert_eq!(app.window.id, Some(id));
}
