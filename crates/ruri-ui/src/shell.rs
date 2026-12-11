use super::*;
use iced::futures::{SinkExt, Stream};
use iced::keyboard::{
    Key, Modifiers,
    key::{Code, Named, Physical},
};
use iced::{Size, Subscription, event, stream};
use preferences::Change;
use uikit::window::frame;

mod placement;

#[derive(Default)]
pub(super) struct Window {
    pub id: Option<window::Id>,
    pub focused: bool,
    pub(super) visible: bool,
    showing: Option<std::time::Instant>,
    #[cfg(target_os = "linux")]
    centering: Option<iced::task::Handle>,
}

fn external() -> impl Stream<Item = Message> {
    stream::channel(16, async |mut out| {
        let (controls, mut input) = mpsc::channel(16);
        let (events, mut output) = mpsc::channel(32);
        let (keys, mut shortcuts) = mpsc::channel(16);
        if out
            .send(Message::Start(controls, events, keys))
            .await
            .is_err()
        {
            return;
        }
        loop {
            let message = tokio::select! {
                Some(c) = input.recv() => Message::Control(c),
                Some(id) = shortcuts.recv() => Message::Shortcut(id),
                Some(e) = output.recv() => Message::Engine(Box::new(e)),
                else => break,
            };
            if out.send(message).await.is_err() {
                break;
            }
        }
    })
}

fn keyboard_message(event: keyboard::Event, status: event::Status) -> Option<(Key, Modifiers)> {
    use Named::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, PageDown, PageUp};

    let keyboard::Event::KeyPressed {
        key,
        physical_key,
        modifiers,
        repeat,
        ..
    } = event
    else {
        return None;
    };
    let command = modifiers == Modifiers::COMMAND;
    let ignored = status == event::Status::Ignored;
    let key = match key {
        // TextInput captures Escape to unfocus. The launcher also uses it for Back.
        Key::Named(Named::Escape) if !repeat => key,
        Key::Named(ArrowDown | ArrowUp) if command && !repeat => key,
        Key::Named(ArrowDown | ArrowUp | ArrowLeft | ArrowRight)
            if ignored && (!repeat || !command) =>
        {
            key
        }
        Key::Named(Named::Tab | Named::Enter | PageDown | PageUp | Named::Space)
            if !repeat && ignored =>
        {
            key
        }
        Key::Character(_) if command && !repeat => match key.to_latin(physical_key) {
            Some('k') => Key::Character("k".into()),
            Some('s') => Key::Character("s".into()),
            Some('c') if ignored => Key::Character("c".into()),
            Some(',') => Key::Character(",".into()),
            _ if physical_key == Physical::Code(Code::Comma) => Key::Character(",".into()),
            _ => return None,
        },
        _ => return None,
    };
    Some((key, modifiers))
}

impl App {
    pub(super) fn initial_window(&mut self) -> Task<Message> {
        if self.startup == Control::Background
            && self.config.keep_window
            && !ruri_platform::wayland()
        {
            return self.create_window(false);
        }
        self.control(self.startup)
    }

    pub(super) fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            Subscription::run(external),
            if self.practice.is_some() && self.window.visible && self.window.focused {
                practice::events()
            } else {
                Subscription::none()
            },
            self.scope_navigation(),
            self.grid_navigation(),
            if self.window.visible && self.confirmation.is_none() {
                self.notice.expiry()
            } else {
                Subscription::none()
            },
            if self.recording_shortcut() {
                Subscription::none()
            } else {
                event::listen_with(|event, status, _| match event {
                    iced::Event::Keyboard(event) => keyboard_message(event, status),
                    _ => None,
                })
                .with(self.keyboard_generation)
                .map(|(generation, (key, mods))| Message::WindowKey(generation, key, mods))
            },
            event::listen_with(|event, _, id| match event {
                iced::Event::Window(
                    event @ (window::Event::CloseRequested
                    | window::Event::Focused
                    | window::Event::Unfocused),
                ) => Some(Message::Window(id, event)),
                _ => None,
            }),
        ])
    }

    fn grid_navigation(&self) -> Subscription<Message> {
        if !self.window.visible
            || self.menu.is_some()
            || self.confirmation.is_some()
            || self.emoji_columns().is_none()
        {
            return Subscription::none();
        }
        event::listen_with(|event, status, _| match event {
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: key @ Key::Named(Named::ArrowLeft | Named::ArrowRight),
                modifiers,
                ..
            }) if status == event::Status::Captured && modifiers.is_empty() => {
                Some(Message::Key(key, modifiers))
            }
            _ => None,
        })
    }

    fn empty_plugin_search(&self) -> bool {
        self.window.visible
            && self.in_search()
            && self.menu.is_none()
            && self.confirmation.is_none()
            && self.session.search.scope.is_some()
            && self.session.search.query.is_empty()
    }

    pub(super) fn scope_navigation(&self) -> Subscription<Message> {
        // Subscribe before the keystroke. The input also emits Query("") when
        // deleting the final character, which must keep the plugin open.
        if !self.empty_plugin_search() {
            return Subscription::none();
        }
        event::listen_with(|event, status, _| match event {
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: key @ Key::Named(Named::Backspace),
                modifiers,
                repeat: false,
                ..
            }) if status == event::Status::Captured && modifiers.is_empty() => {
                Some(Message::Key(key, modifiers))
            }
            _ => None,
        })
    }

    pub(super) fn control(&mut self, command: Control) -> Task<Message> {
        match command {
            Control::Quit => {
                self.quitting = true;
                self.integration.take();
                let tx = self.engine.clone();
                return Task::perform(async move { tx.send(Instruction::Shutdown).await }, |r| {
                    if r.is_err() {
                        Message::Engine(Box::new(Event::Stopped))
                    } else {
                        Message::Idle
                    }
                });
            }
            Control::Background | Control::Version => return Task::none(),
            Control::Hide => return self.hide(),
            Control::Toggle if self.window.visible && self.window.focused => return self.hide(),
            Control::Settings => self.open_preferences(),
            _ => {}
        }
        if !self.window.focused {
            self.target = ruri_platform::Target::foreground();
        }
        let resume = self.resume_search();
        self.window.visible = true;
        if std::env::var_os("RURI_PROFILE").is_some() {
            self.window.showing = Some(std::time::Instant::now());
        }
        if let Some(id) = self.window.id {
            return window::set_mode(id, window::Mode::Windowed)
                .chain(window::minimize(id, false))
                .chain(window::resize(id, self.size()))
                .chain(self.activate())
                .chain(resume);
        }
        self.create_window(true).chain(resume)
    }

    fn create_window(&mut self, visible: bool) -> Task<Message> {
        let (id, task) = window::open(window::Settings {
            size: self.size(),
            #[cfg(not(target_os = "macos"))]
            icon: Some(
                window::icon::from_rgba(ruri_platform::APP_ICON.to_vec(), 64, 64)
                    .expect("64 × 64 RGBA icon"),
            ),
            #[cfg(target_os = "linux")]
            platform_specific: window::settings::PlatformSpecific {
                application_id: "ruri".into(),
                ..frame::platform()
            },
            #[cfg(not(target_os = "linux"))]
            platform_specific: frame::platform(),
            visible,
            min_size: Some(frame::outer(Size::new(520., 320.))),
            position: window::Position::Centered,
            decorations: false,
            transparent: true,
            level: window::Level::AlwaysOnTop,
            exit_on_close_request: false,
            ..Default::default()
        });
        self.window.id = Some(id);
        task.map(Message::Opened)
    }

    pub(super) fn activate(&mut self) -> Task<Message> {
        match self.window.id {
            Some(id) if self.window.visible => Task::batch([
                self.window.center(id, self.size()),
                window::gain_focus(id).chain(self.focus()),
            ]),
            _ => Task::none(),
        }
    }

    pub(super) fn focused(&mut self, focused: bool) -> Task<Message> {
        if !focused {
            self.cancel_shortcut_recording();
        }
        if !focused && self.window.focused && self.in_search() {
            return self.hide();
        }
        self.window.focused = focused && self.window.visible;
        if self.window.focused
            && let Some(start) = self.window.showing.take()
        {
            eprintln!("focus_us={}", start.elapsed().as_micros());
            return operation::is_focused("query").map(|active| {
                eprintln!("query_focus={active}");
                Message::Idle
            });
        }
        Task::none()
    }

    pub(super) fn in_search(&self) -> bool {
        self.preferences.is_none() && self.session.pages.is_empty() && self.practice.is_none()
    }

    fn size(&self) -> Size {
        let inner = if self.in_search() {
            Size::new(740., 450.)
        } else {
            Size::new(850., 590.)
        };
        frame::outer(inner)
    }

    pub(super) fn resize(&mut self) -> Task<Message> {
        let Some(id) = self.window.id else {
            return self.focus();
        };
        let size = self.size();
        window::resize(id, size).chain(Task::batch([self.window.center(id, size), self.focus()]))
    }

    fn hide(&mut self) -> Task<Message> {
        self.cancel_shortcut_recording();
        self.cancel();
        self.notice.clear();
        self.menu = None;
        self.confirmation = None;
        self.window.visible = false;
        self.window.focused = false;
        self.window.showing = None;
        #[cfg(target_os = "linux")]
        self.window.centering.take();
        match self.window.id {
            Some(id) if self.config.keep_window && !ruri_platform::wayland() => {
                window::set_mode(id, window::Mode::Hidden)
            }
            Some(id) => {
                self.window.id = None;
                window::close(id)
            }
            None => Task::none(),
        }
    }

    pub(super) fn back(&mut self) -> Task<Message> {
        if self.practice.take().is_some() {
            return self.resize();
        }
        if self.confirmation.take().is_some() || self.menu.take().is_some() {
            return self.focus();
        }
        if self.preferences.is_some() {
            if !self.saving() {
                self.preferences = None;
                self.notice.clear();
                return self.resume_search().chain(self.resize());
            }
            return Task::none();
        }
        self.cancel();
        self.notice.clear();
        if self.session.back() {
            self.discard_search();
            self.editors.truncate(self.session.pages.len());
            self.resize()
        } else {
            self.hide()
        }
    }

    pub(super) fn key(&mut self, key: Key, mods: Modifiers) -> Task<Message> {
        if self.recording_shortcut() {
            return Task::none();
        }
        if self.practice.is_some() && key != Key::Named(Named::Escape) {
            return Task::none();
        }
        if key == Key::Named(Named::Escape)
            || (key == Key::Named(Named::Backspace) && self.empty_plugin_search())
        {
            return self.back();
        }
        let form = self.preferences.is_none()
            && self.menu.is_none()
            && self.confirmation.is_none()
            && self
                .session
                .pages
                .last()
                .is_some_and(|p| matches!(p.view, ruri_protocol::View::Form { .. }));
        if key == Key::Named(Named::Tab) && !form {
            let focus = if mods.shift() {
                operation::focus_previous()
            } else {
                operation::focus_next()
            };
            return if self.preferences.is_some() {
                focus.chain(preferences::reveal_focus())
            } else {
                focus
            };
        }
        if self.confirmation.is_some() {
            return if key == Key::Named(Named::Enter) {
                self.update(Message::Confirm)
            } else {
                Task::none()
            };
        }
        if self.preferences.is_some() {
            return settings_key(key, mods)
                .map(|change| self.preferences(change))
                .unwrap_or_default();
        }
        if let Key::Character(c) = key {
            return match c.as_str() {
                "," => self.control(Control::Settings),
                "k" => self.update(Message::Menu),
                "c" => self.copy_cell(),
                _ => Task::none(),
            };
        }
        let submit = mods == Modifiers::COMMAND && key == Key::Named(Named::Enter);
        if form && !submit {
            return self.form_key(key, mods);
        }
        if self.emoji_columns().is_some() && self.menu.is_none() {
            let (group, page) = self.emoji;
            match key {
                Key::Named(Named::PageUp) if page > 0 => return self.emoji_page(group, page - 1),
                Key::Named(Named::PageDown) if self.more_emoji() => {
                    return self.emoji_page(group, page + 1);
                }
                _ => {}
            }
        }
        match key {
            Key::Named(Named::ArrowUp) => self.step(-1, 0),
            Key::Named(Named::ArrowDown) => self.step(1, 0),
            Key::Named(Named::ArrowLeft) => self.step(0, -1),
            Key::Named(Named::ArrowRight) => self.step(0, 1),
            Key::Named(Named::PageDown) => self.update(Message::Page),
            Key::Named(Named::Enter) => self.execute(self.menu.unwrap_or(0)),
            _ => Task::none(),
        }
    }
}

fn settings_key(key: Key, mods: Modifiers) -> Option<Change> {
    if mods != Modifiers::COMMAND {
        return None;
    }
    match key.as_ref() {
        Key::Named(Named::ArrowUp) => Some(Change::Step(-1)),
        Key::Named(Named::ArrowDown) => Some(Change::Step(1)),
        Key::Named(Named::ArrowLeft) => Some(Change::Adjust(-1)),
        Key::Named(Named::ArrowRight | Named::Enter) => Some(Change::Adjust(1)),
        Key::Character("s") => Some(Change::Save),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_accept_non_latin_layouts_and_respect_editor_capture() {
        let press = |key: Key, modifiers, repeat| keyboard::Event::KeyPressed {
            modified_key: key.clone(),
            key,
            modifiers,
            repeat,
            physical_key: Physical::Code(Code::KeyK),
            location: keyboard::Location::Standard,
            text: None,
        };
        let letter = |mods| press(Key::Character("л".into()), mods, false);
        assert!(keyboard_message(letter(Modifiers::NONE), event::Status::Ignored).is_none());
        assert!(matches!(
            keyboard_message(letter(Modifiers::COMMAND), event::Status::Ignored),
            Some((Key::Character(c), _)) if c == "k"
        ));
        let enter = |repeat| press(Key::Named(Named::Enter), Modifiers::NONE, repeat);
        assert!(keyboard_message(enter(false), event::Status::Captured).is_none());
        assert!(keyboard_message(enter(true), event::Status::Ignored).is_none());
        for direction in [Named::ArrowLeft, Named::ArrowRight] {
            let arrow = press(Key::Named(direction), Modifiers::COMMAND, false);
            assert!(keyboard_message(arrow.clone(), event::Status::Captured).is_none());
            assert!(keyboard_message(arrow, event::Status::Ignored).is_some());
        }
    }
}
