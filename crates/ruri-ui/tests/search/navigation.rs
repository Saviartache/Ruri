use super::*;
use iced::advanced::subscription::{self, into_recipes};
use iced::event::Status;
use iced::futures::{StreamExt, stream};
use iced::keyboard::{Key, Modifiers, key::Named};
use ruri_protocol::{Command, Mode};

#[test]
fn emoji_grid_uses_the_configured_width_and_resets_paging_on_input() {
    let mut app = app(&["example.symbols"]);
    app.plugins[0].manifest.host.grid = Some(ruri_protocol::SymbolGrid {
        columns: "columns".into(),
        categories: vec!["All".into(), "Arrows".into()],
    });
    app.plugins[0].settings.insert("columns".into(), "6".into());
    app.config.debounce_ms = 0;
    let mut item = app.session.search.results[0].item.clone();
    let _ = app.execute(0);
    let id = app.next_id;
    let entries = (0..30)
        .map(|n| {
            item.id = format!("{n:02}");
            item.metadata = (n == 29).then_some(true.into());
            item.clone()
        })
        .collect();
    reply(&mut app, "example.symbols", batch(id, entries));
    let _ = app.step(1, 0);
    let _ = app.step(0, 1);
    assert_eq!(app.session.search.selected, 7);
    let _ = app.key(Key::Named(Named::PageDown), Modifiers::NONE);
    assert_eq!(app.emoji, (0, 1));
    let _ = app.query("smile".into());
    assert_eq!(app.emoji, (0, 0));
    let mut requests = Vec::new();
    while let Ok(message) = app.receiver.as_mut().unwrap().try_recv() {
        if let Instruction::Call { request, .. } = message
            && let Method::Search(s) = request.method
        {
            assert_eq!(s.limit, 30);
            requests.push(s.context.unwrap());
        }
    }
    assert_eq!(requests, ["grid:0:0", "grid:0:30", "grid:0:0"]);
}

#[test]
fn plugin_and_search_command_share_the_plugin_prompt() {
    let mut app = app(&["ruri.files"]);
    let manifest = &mut app.plugins[0].manifest;
    manifest.name = "Files".into();
    manifest.commands.push(Command {
        id: "search".into(),
        title: "Search Files".into(),
        description: String::new(),
        mode: Mode::Search,
        binding: Default::default(),
    });
    let _ = app.query(String::new());
    for (row, command) in [(0, None), (1, Some("search"))] {
        app.select(row, 0);
        let _ = app.execute(0);
        let scope = app.session.search.scope.as_ref().unwrap();
        assert_eq!(scope.title, tr("Files Search…", "Поиск в «Files»…"));
        assert_eq!(scope.command.as_deref(), command);
        let _ = app.back();
    }
}

fn backspace(app: &App, repeat: bool, modifiers: Modifiers, status: Status) -> Option<Message> {
    let event = subscription::Event::Interaction {
        window: app.window.id.unwrap(),
        event: iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Named(Named::Backspace),
            modified_key: Key::Named(Named::Backspace),
            physical_key: keyboard::key::Physical::Code(keyboard::key::Code::Backspace),
            location: keyboard::Location::Standard,
            modifiers,
            repeat,
            text: None,
        }),
        status,
    };
    let recipe = into_recipes(app.scope_navigation()).pop()?;
    let mut messages = recipe.stream(stream::iter([event]).boxed());
    iced::futures::executor::block_on(messages.next())
}

#[test]
fn only_a_new_backspace_on_an_already_empty_plugin_query_goes_back() {
    let mut app = app(&["one", "two"]);
    app.config.keep_window = false;
    let _ = app.control(Control::Show);
    let press = |app: &App| backspace(app, false, Modifiers::NONE, Status::Captured);
    assert!(press(&app).is_none());
    app.select(1, 0);
    let _ = app.execute(0);
    let _ = app.update(Message::Query("я".into()));
    assert!(press(&app).is_none());
    let _ = app.update(Message::Query(String::new()));
    let id = app.next_id;
    assert!(backspace(&app, true, Modifiers::NONE, Status::Captured).is_none());
    assert!(backspace(&app, false, Modifiers::COMMAND, Status::Captured).is_none());
    assert!(backspace(&app, false, Modifiers::NONE, Status::Ignored).is_none());
    let _ = app.update(Message::Query(String::new()));
    assert_eq!(app.next_id, id);
    let exit = press(&app).unwrap();
    let _ = app.update(exit.clone());
    assert!(app.showing_quick_access());
    assert_eq!(app.session.search.selected, 1);
    assert!(!app.search_busy());
    let _ = app.update(exit);
    assert!(app.window.id.is_some());
    assert!(press(&app).is_none());
}

#[test]
fn plugin_backspace_does_not_close_settings_or_actions() {
    let mut app = app(&["one"]);
    let _ = app.control(Control::Show);
    let _ = app.execute(0);
    let exit = backspace(&app, false, Modifiers::NONE, Status::Captured).unwrap();
    app.menu = Some(0);
    let _ = app.update(exit.clone());
    assert_eq!(app.menu, Some(0));
    app.open_preferences();
    let _ = app.update(exit);
    assert!(app.preferences.is_some());
    assert!(app.session.search.scope.is_some());
}
