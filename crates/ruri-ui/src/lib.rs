//! Native launcher built with rust-ui-kit.
mod actions;
mod commands;
mod display;
mod fields;
mod notice;
mod pages;
mod practice;
mod preferences;
mod search;
mod shell;
#[cfg(test)]
#[path = "../tests/interaction/mod.rs"]
mod tests;
mod theme;

use iced::widget::{operation, text_editor};
use iced::{Task, Theme, keyboard, window};
use ruri_core::Plugin;
use ruri_core::config::{Config, Theme as AppTheme};
use ruri_core::engine::{self, Event, Instruction};
use ruri_core::session::Session;
use ruri_platform::{Control, Instance, Integration};
use ruri_protocol::{Invocation, Language, Method, language, tr};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use tokio::sync::mpsc;
use uikit::iced;
use uikit::widgets::NeonStatus;

type Editors = BTreeMap<String, text_editor::Content>;
type Element<'a> = iced::Element<'a, Message>;

#[derive(Debug, Clone)]
enum Message {
    Start(
        mpsc::Sender<Control>,
        mpsc::Sender<Event>,
        mpsc::Sender<u32>,
    ),
    Shortcut(u32),
    Paste(search::Paste),
    Control(Control),
    PlatformError(String),
    Engine(Box<Event>),
    Window(window::Id, window::Event),
    Opened(window::Id),
    WindowKey(u64, keyboard::Key, keyboard::Modifiers),
    Key(keyboard::Key, keyboard::Modifiers),
    Query(String),
    Emoji(usize, usize),
    Practice(practice::Change),
    Dispatch(u64),
    Pick(usize),
    Cell(usize, usize),
    Execute(usize),
    Menu,
    Back,
    Confirm,
    Page,
    Field(String, String),
    Edit(String, text_editor::Action),
    Preferences(preferences::Change),
    Rescanned(Result<(Vec<Plugin>, Vec<String>), String>),
    Saved(Result<(), String>),
    SwitchTheme,
    ThemeSaved(Result<(), String>),
    OpenedPath(Result<(), String>),
    Copy(String),
    DismissNotice,
    NoticeExpired(u64),
    Drag,
    Minimize,
    Resize,
    Idle,
}

struct App {
    instance: Option<Instance>,
    integration: Option<Integration>,
    startup: Control,
    window: shell::Window,
    target: Option<ruri_platform::Target>,
    engine: mpsc::Sender<Instruction>,
    receiver: Option<mpsc::Receiver<Instruction>>,
    quitting: bool,
    config_path: PathBuf,
    config: Config,
    previous_theme: Option<AppTheme>,
    plugins: Vec<Plugin>,
    preferences: Option<preferences::Draft>,
    session: Session,
    emoji: (usize, usize),
    practice: Option<practice::Practice>,
    editors: Vec<Editors>,
    next_id: u64,
    keyboard_generation: u64,
    #[cfg(any(windows, test))]
    native_launch_sequence: u64,
    refresh: Option<search::Refresh>,
    searching: BTreeSet<String>,
    pending: Option<(u64, String, Invocation)>,
    confirmation: Option<(String, String, Method)>,
    menu: Option<usize>,
    notice: notice::Notices,
}

/// Start the native event loop on the main thread after acquiring the session lease.
pub fn run(
    instance: Instance,
    startup: Control,
    config_path: PathBuf,
    config: Config,
    plugins: Vec<Plugin>,
    warnings: Vec<String>,
) -> iced::Result {
    let mut app = App::new(config_path, config, plugins);
    app.instance = Some(instance);
    app.startup = startup;
    app.notice.startup_warnings(warnings);
    launcher(app).run()
}

fn launcher(app: App) -> iced::Daemon<impl iced::Program<State = App, Message = Message>> {
    let state = RefCell::new(Some(app));
    iced::daemon(
        move || state.borrow_mut().take().expect("single daemon boot"),
        App::update,
        App::view,
    )
    .title("Ruri")
    .theme(theme::palette)
    .style(theme::root)
    .font(uikit::font::NERD_FONT_BYTES)
    .default_font(uikit::font::NERD_FONT)
    .subscription(App::subscription)
}

impl App {
    fn new(config_path: PathBuf, config: Config, plugins: Vec<Plugin>) -> Self {
        let (engine, receiver) = mpsc::channel(64);
        Self {
            instance: None,
            integration: None,
            startup: Control::Background,
            window: shell::Window::default(),
            target: None,
            engine,
            receiver: Some(receiver),
            quitting: false,
            config_path,
            config,
            previous_theme: None,
            plugins,
            preferences: None,
            session: Session::default(),
            emoji: (0, 0),
            practice: None,
            editors: Vec::new(),
            next_id: 1,
            keyboard_generation: 0,
            #[cfg(any(windows, test))]
            native_launch_sequence: 0,
            refresh: None,
            searching: BTreeSet::new(),
            pending: None,
            confirmation: None,
            menu: None,
            notice: notice::Notices::default(),
        }
    }

    fn start(
        &mut self,
        controls: mpsc::Sender<Control>,
        output: mpsc::Sender<Event>,
        keys: mpsc::Sender<u32>,
    ) -> Task<Message> {
        let Some(instance) = self.instance.take() else {
            return Task::none();
        };
        let (mut integration, mut warnings) =
            Integration::new(controls.clone(), keys, &self.config.shortcut);
        if commands::has_shortcuts(&self.plugins)
            && let Err(error) = commands::register(&mut integration, &self.config, &self.plugins)
        {
            warnings.push(error);
        }
        self.integration = Some(integration);
        if std::env::var_os("RURI_PROFILE").is_some() {
            eprintln!("platform_warnings={}", warnings.len());
        }
        self.notice.startup_warnings(warnings);
        let receiver = self.receiver.take().expect("unique engine receiver");
        let runner = engine::run(self.plugins.clone(), receiver, output);
        if let Err(e) = self.session.search.route(&self.plugins, self.next_id) {
            self.notice.show(NeonStatus::Error, e);
        }
        Task::batch([
            Task::perform(instance.serve(controls), |r| match r {
                Err(e) => Message::PlatformError(e),
                Ok(()) => Message::Idle,
            }),
            Task::perform(runner, |()| Message::Engine(Box::new(Event::Stopped))),
            self.initial_window(),
        ])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        if self.quitting && !matches!(message, Message::Engine(_)) {
            return Task::none();
        }
        match message {
            Message::Start(input, output, keys) => return self.start(input, output, keys),
            Message::Shortcut(id) => return self.shortcut(id),
            Message::Paste(paste) => return paste.update(self),
            Message::Control(control) => return self.control(control),
            Message::PlatformError(error) => {
                eprintln!("Local control failed: {error}");
                return self.control(Control::Quit);
            }
            Message::Engine(event) => return self.receive(*event),
            Message::Window(id, event) if self.window.id == Some(id) => match event {
                window::Event::Focused => return self.focused(true),
                window::Event::Unfocused => return self.focused(false),
                window::Event::CloseRequested => return self.control(Control::Hide),
                _ => {}
            },
            Message::Opened(id) if self.window.id == Some(id) => return self.activate(),
            Message::WindowKey(generation, key, modifiers) => {
                if generation == self.keyboard_generation {
                    return self.key(key, modifiers);
                }
            }
            Message::Key(key, modifiers) => return self.key(key, modifiers),
            Message::Query(query) if query.is_empty() && self.session.search.query.is_empty() => {}
            Message::Query(query) => return self.query(query),
            Message::Emoji(group, page) => return self.emoji_page(group, page),
            Message::Practice(change) => {
                if let Some(p) = self.practice.as_mut() {
                    p.update(change, std::time::Instant::now());
                }
            }
            Message::Dispatch(generation) => return self.debounced(generation),
            Message::Pick(_) if self.search_stale() => {}
            Message::Pick(row) => {
                self.select(row, 0);
                return self.execute(0);
            }
            Message::Cell(row, col) => self.select(row, col),
            Message::Execute(index) => return self.execute(index),
            Message::Menu if self.menu.take().is_some() => return self.focus(),
            Message::Menu if !self.actions().is_empty() => self.menu = Some(0),
            Message::Back => return self.back(),
            Message::Confirm => {
                if let Some((_, plugin, method)) = self.confirmation.take() {
                    self.invoke(plugin, method);
                }
            }
            Message::Page => self.page(),
            Message::Field(id, value) => self.change(id, value),
            Message::Edit(id, action) => self.edit(id, action),
            Message::Preferences(change) => return self.preferences(change),
            Message::Rescanned(result) => return self.rescanned(result),
            Message::Saved(result) => return self.saved(result),
            Message::SwitchTheme => return self.switch_theme(),
            Message::ThemeSaved(result) => self.theme_saved(result),
            Message::OpenedPath(Ok(())) => return self.control(Control::Hide),
            Message::OpenedPath(Err(e)) => self.notice.show(NeonStatus::Error, e),
            Message::Copy(text) => return iced::clipboard::write(text),
            Message::DismissNotice => {
                self.notice.clear();
                if self.in_search() && self.menu.is_none() {
                    return operation::is_focused("query").then(|focused| {
                        if focused {
                            Task::none()
                        } else {
                            operation::focus("query")
                        }
                    });
                }
            }
            Message::NoticeExpired(generation) => self.notice.expire(generation),
            Message::Drag => return self.window.id.map(window::drag).unwrap_or_default(),
            Message::Minimize => {
                if let Some(id) = self.window.id {
                    return window::minimize(id, true);
                }
            }
            Message::Resize => {
                if let Some(id) = self.window.id {
                    return window::drag_resize(id, window::Direction::SouthEast);
                }
            }
            Message::Opened(_) | Message::Window(..) | Message::Menu | Message::Idle => {}
        }
        Task::none()
    }

    fn focus(&self) -> Task<Message> {
        if self.in_search() {
            operation::focus("query")
        } else if self.preferences.is_none()
            && let Some(page) = self.session.pages.last()
            && let ruri_protocol::View::Form { fields, .. } = &page.view
            && let Some(field) = fields.get(page.selected)
        {
            operation::focus(field.id.clone())
        } else {
            operation::focus_next()
        }
    }
}
