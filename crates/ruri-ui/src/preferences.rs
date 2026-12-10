use super::*;
use iced::widget::{column, row, scrollable, text};
use iced::{Center, Fill};
use ruri_protocol::{Kind, Mode};
use uikit::layout::gap;
use uikit::scrollbar;
use uikit::tokens::type_scale;
use uikit::widgets::{Badge, Button, Card, Slider, TextInput, Toggle};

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
    pub(super) fn dark(&self) -> bool {
        self.config.dark
    }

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
        let delay = config.debounce_ms as u16;
        let general = column![
            text("General").size(type_scale::TITLE),
            text("Ruri stays available from the tray and the command line.").size(type_scale::LEAD),
            text("Global shortcut").size(type_scale::LEAD),
            TextInput::new("Alt+Space", &config.shortcut).on_input(|s| msg(Change::Shortcut(s))),
            text(format!("Input delay · {} ms", config.debounce_ms)).size(type_scale::LEAD),
            Slider::new(0..=500, delay, |v| msg(Change::Delay(v))),
            Toggle::new(config.keep_window)
                .label("Keep window in memory when hidden")
                .on_toggle(|v| msg(Change::Retain(v))),
        ]
        .spacing(gap::SM);
        let mut content = column![
            Card::new(general),
            text("Plugins").size(type_scale::TITLE),
            text("Enable only trusted native programs. Global search shares your queries.")
                .size(type_scale::LEAD),
        ]
        .padding(scrollbar::safe(gap::LG))
        .spacing(gap::MD);
        for (i, p) in self.plugins.iter().enumerate() {
            content = content.push(self.plugin(i, p));
        }
        scrollable(content)
            .direction(scrollbar::vertical())
            .style(scrollbar::style())
            .height(Fill)
            .into()
    }

    fn plugin<'a>(&'a self, i: usize, p: &'a Plugin) -> Element<'a> {
        let m = &p.manifest;
        let heading = row![
            text(&m.name)
                .size(type_scale::TITLE)
                .wrapping(text::Wrapping::WordOrGlyph)
                .width(Fill),
            Badge::new(&m.version),
            Toggle::new(p.enabled)
                .label("Enabled")
                .on_toggle(move |v| msg(Change::Enabled(i, v))),
            Toggle::new(p.global)
                .label("Global search")
                .on_toggle(move |v| msg(Change::Global(i, v))),
        ]
        .spacing(gap::MD)
        .align_y(Center);
        let mut content = column![
            heading,
            text(format!("{} · {:?}", m.id, m.permissions))
                .size(type_scale::LEAD)
                .wrapping(text::Wrapping::WordOrGlyph),
            text(p.executable.display().to_string())
                .size(type_scale::BODY)
                .wrapping(text::Wrapping::WordOrGlyph)
                .style(text::secondary),
        ]
        .spacing(gap::MD);
        for field in &m.settings {
            content = content.push(fields::field(
                field,
                format!("{i}/{}", field.id),
                &p.settings,
                &self.editors,
            ));
        }
        for c in m.commands.iter().filter(|c| c.mode == Mode::Action) {
            content = content.push(
                Button::secondary(&c.title)
                    .on_press_maybe(p.enabled.then(|| msg(Change::Command(i, c.id.clone())))),
            );
        }
        Card::new(content).into()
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
        self.saving_theme || self.preferences.as_ref().is_some_and(|p| p.saving)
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
        if self.saving_theme {
            return Task::none();
        }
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
        Self::persist(
            self.config_path.clone(),
            draft.config.clone(),
            Message::Saved,
        )
    }

    pub(super) fn persist(
        path: PathBuf,
        config: Config,
        done: fn(Result<(), String>) -> Message,
    ) -> Task<Message> {
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || config.save(&path))
                    .await
                    .map_err(|_| "Save interrupted".to_string())?
                    .map_err(|e| e.to_string())
            },
            done,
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
