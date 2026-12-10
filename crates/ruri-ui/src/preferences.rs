use super::*;
use iced::widget::{button, column, row, scrollable, slider, space, text, text_input, toggler};
use iced::{Center, Fill};
use ruri_protocol::Kind;

mod keys;

pub(super) struct Draft {
    config: Config,
    plugins: Vec<Plugin>,
    pub editors: Editors,
    saving: bool,
    selected: usize,
}

#[derive(Clone, Debug)]
pub(super) enum Change {
    Shortcut(String),
    Dark(bool),
    Retain(bool),
    Enabled(usize, bool),
    Global(usize, bool),
    Delay(u16),
    Step(isize),
    Adjust(isize),
    Save,
    Command(usize, String),
}

impl Draft {
    pub fn set(&mut self, id: String, value: String) {
        if let Some((index, key)) = id.split_once('/')
            && let Ok(i) = index.parse::<usize>()
            && let Some(p) = self.plugins.get_mut(i)
            && !self.saving
        {
            p.settings.insert(key.into(), value);
        }
    }

    pub fn view(&self) -> Element<'_> {
        let config = &self.config;
        let section = |s: &'static str| text(s).size(19);
        let mut content = column![
            section("General"),
            text("Ruri stays available from the tray and the command line.").size(14),
            section("Appearance"),
            toggler(config.dark)
                .label("Dark theme")
                .on_toggle(|v| msg(Change::Dark(v))),
            section("Shortcuts"),
            text_input("Alt+Space", &config.shortcut)
                .padding(9)
                .on_input(|s| msg(Change::Shortcut(s))),
            section("Plugins"),
            text("Enable only trusted native programs. Global search shares your queries.")
                .size(14)
        ]
        .padding(16)
        .spacing(14);
        for (i, p) in self.plugins.iter().enumerate() {
            let m = &p.manifest;
            content = content
                .push(
                    row![
                        text(format!("{}   {}", m.name, m.version)).size(17),
                        space().width(Fill),
                        toggler(p.enabled)
                            .label("Enabled")
                            .on_toggle(move |v| msg(Change::Enabled(i, v))),
                        toggler(p.global)
                            .label("Global search")
                            .on_toggle(move |v| msg(Change::Global(i, v))),
                    ]
                    .spacing(16)
                    .align_y(Center),
                )
                .push(text(format!("{} · {:?}", m.id, m.permissions)).size(13))
                .push(text(p.executable.display().to_string()).size(12));
            for f in &m.settings {
                content = content.push(fields::field(
                    f,
                    format!("{i}/{}", f.id),
                    &p.settings,
                    &self.editors,
                ));
            }
            for c in m
                .commands
                .iter()
                .filter(|c| c.mode == ruri_protocol::Mode::Action)
            {
                content = content.push(
                    button(text(&c.title).size(14))
                        .style(button::secondary)
                        .on_press_maybe(p.enabled.then(|| msg(Change::Command(i, c.id.clone())))),
                );
            }
        }
        content = content
            .push(section("Search"))
            .push(text(format!("Input delay · {} ms", config.debounce_ms)).size(14))
            .push(slider(0..=500, config.debounce_ms as u16, |v| {
                msg(Change::Delay(v))
            }))
            .push(section("Advanced"))
            .push(
                toggler(config.keep_window)
                    .label("Keep window in memory when hidden")
                    .on_toggle(|v| msg(Change::Retain(v))),
            );
        scrollable(content).height(Fill).into()
    }
}

fn msg(change: Change) -> Message {
    Message::Preferences(change)
}

impl App {
    pub(super) fn open_preferences(&mut self) {
        if self.preferences.is_some() {
            return;
        }
        self.cancel();
        self.notice.clear();
        self.menu = None;
        self.confirmation = None;
        let mut editors = Editors::new();
        for (i, plugin) in self.plugins.iter().enumerate() {
            for f in &plugin.manifest.settings {
                if f.kind == Kind::Multiline {
                    editors.insert(
                        format!("{i}/{}", f.id),
                        text_editor::Content::with_text(&plugin.settings[&f.id]),
                    );
                }
            }
        }
        self.preferences = Some(Draft {
            config: self.config.clone(),
            plugins: self.plugins.clone(),
            editors,
            saving: false,
            selected: 0,
        });
    }

    pub(super) fn saving(&self) -> bool {
        self.preferences.as_ref().is_some_and(|p| p.saving)
    }

    pub(super) fn preferences(&mut self, change: Change) -> Task<Message> {
        let Some(draft) = self.preferences.as_mut().filter(|d| !d.saving) else {
            return Task::none();
        };
        match change {
            Change::Step(delta) => {
                self.notice.clear();
                draft.step(delta);
                return operation::focus("settings-choice");
            }
            Change::Adjust(delta) => {
                self.notice.clear();
                draft.adjust(delta);
            }
            Change::Shortcut(s) => draft.config.shortcut = s,
            Change::Dark(v) => draft.config.dark = v,
            Change::Retain(v) => draft.config.keep_window = v,
            Change::Enabled(i, v) => draft.plugins[i].enabled = v,
            Change::Global(i, v) => draft.plugins[i].global = v,
            Change::Delay(v) => draft.config.debounce_ms = u64::from(v),
            Change::Command(i, action_id) => {
                let plugin = &self.plugins[i];
                if !plugin.enabled || plugin.settings != draft.plugins[i].settings {
                    self.notice = "Save settings before running this command".into();
                } else {
                    self.invoke(
                        plugin.manifest.id.clone(),
                        Method::CommandExecute(Invocation {
                            action_id,
                            session_id: 1,
                            ..Invocation::default()
                        }),
                    );
                }
            }
            Change::Save => return self.save(),
        }
        Task::none()
    }

    fn save(&mut self) -> Task<Message> {
        let Some(draft) = self.preferences.as_mut() else {
            return Task::none();
        };
        for p in &draft.plugins {
            if let Err(e) = fields::validate(&p.manifest.settings, &p.settings) {
                self.notice = e;
                return Task::none();
            }
        }
        if draft.config.shortcut != self.config.shortcut
            && let Some(integration) = self.integration.as_mut()
            && let Err(e) = integration.set_shortcut(&draft.config.shortcut)
        {
            self.notice = e;
            return Task::none();
        }
        draft.saving = true;
        draft.config.remember(&draft.plugins);
        let config = draft.config.clone();
        let path = self.config_path.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || config.save(&path))
                    .await
                    .map_err(|_| "Save interrupted".to_string())?
                    .map_err(|e| e.to_string())
            },
            Message::Saved,
        )
    }

    pub(super) fn saved(&mut self, result: Result<(), String>) -> Task<Message> {
        let Some(mut draft) = self.preferences.take() else {
            return Task::none();
        };
        if let Err(e) = result {
            draft.saving = false;
            self.notice = e;
            if draft.config.shortcut != self.config.shortcut
                && let Some(integration) = self.integration.as_mut()
                && let Err(e) = integration.set_shortcut(&self.config.shortcut)
            {
                self.notice.push_str(&e);
            }
            self.preferences = Some(draft);
            return Task::none();
        }
        let reload = self
            .plugins
            .iter()
            .zip(&draft.plugins)
            .any(|(a, b)| a.enabled != b.enabled || a.settings != b.settings);
        self.config = draft.config;
        self.plugins = draft.plugins;
        self.cancel();
        self.editors.clear();
        self.session = Session::default();
        self.notice = "Settings saved".into();
        if reload {
            self.send(Instruction::Reload(self.plugins.clone()));
        }
        self.dispatch(self.next_id);
        self.resize()
    }
}
