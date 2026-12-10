use super::*;
use keys::Choice;
use ruri_protocol::Kind;
pub(super) use scroll::reveal_focus;

mod keys;
mod scroll;
mod view;

#[cfg(test)]
#[path = "../tests/preferences/mod.rs"]
mod tests;

pub(super) struct Draft {
    config: Config,
    plugins: Vec<Plugin>,
    pub editors: Editors,
    saving: bool,
    selected: Choice,
    navigating: bool,
}

#[derive(Clone, Debug)]
pub(super) enum Change {
    Open(Option<usize>),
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
            self.navigating = false;
        }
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
            selected: Choice::Theme,
            navigating: false,
        });
    }

    pub(super) fn saving(&self) -> bool {
        self.saving_theme || self.preferences.as_ref().is_some_and(|p| p.saving)
    }

    pub(super) fn preferences(&mut self, change: Change) -> Task<Message> {
        let Some(draft) = self.preferences.as_mut().filter(|d| !d.saving) else {
            return Task::none();
        };
        draft.navigating = matches!(change, Change::Step(_) | Change::Adjust(_));
        match change {
            Change::Open(plugin) => {
                if plugin.is_some_and(|i| i >= draft.plugins.len()) {
                    return Task::none();
                }
                self.notice.clear();
                draft.selected = plugin.map_or(Choice::Theme, Choice::Enable);
                return scroll::open();
            }
            Change::Step(delta) => {
                self.notice.clear();
                draft.step(delta);
                return scroll::reveal();
            }
            Change::Adjust(delta) => {
                self.notice.clear();
                draft.adjust(delta);
                return scroll::reveal();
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
                    self.notice.show(
                        NeonStatus::Warning,
                        "Save settings before running this command",
                    );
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
        for (i, p) in draft.plugins.iter().enumerate() {
            if let Some((j, e)) = fields::invalid_field(&p.manifest.settings, &p.settings) {
                self.notice.show(NeonStatus::Error, e);
                draft.selected = Choice::Field(i, j);
                draft.navigating = true;
                let id = format!("{i}/{}", p.manifest.settings[j].id);
                return scroll::reveal().chain(operation::focus(id));
            }
        }
        if draft.config.shortcut != self.config.shortcut
            && let Some(integration) = self.integration.as_mut()
            && let Err(e) = integration.set_shortcut(&draft.config.shortcut)
        {
            self.notice.show(NeonStatus::Error, e);
            draft.selected = Choice::Theme;
            return scroll::open().chain(operation::focus("settings-shortcut"));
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
        if let Err(mut error) = result {
            draft.saving = false;
            if draft.config.shortcut != self.config.shortcut
                && let Some(integration) = self.integration.as_mut()
                && let Err(e) = integration.set_shortcut(&self.config.shortcut)
            {
                error.push_str(" · ");
                error.push_str(&e);
            }
            self.notice.show(NeonStatus::Error, error);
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
        self.notice.show(NeonStatus::Success, "Settings saved");
        if reload {
            self.send(Instruction::Reload(self.plugins.clone()));
        }
        self.dispatch(self.next_id).chain(self.resize())
    }
}
