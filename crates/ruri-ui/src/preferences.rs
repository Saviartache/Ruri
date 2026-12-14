use super::*;
use keys::Choice;
use ruri_protocol::Kind;
pub(super) use scroll::reveal_focus;

mod application_shortcuts;
mod keys;
mod rescan;
mod scroll;
mod shortcut;
mod view;

#[cfg(test)]
#[path = "../tests/preferences/mod.rs"]
mod tests;

pub(super) struct Draft {
    config: Config,
    plugins: Vec<Plugin>,
    pub editors: Editors,
    saving: bool,
    reload: Option<mpsc::OwnedPermit<Instruction>>,
    selected: Choice,
    navigating: bool,
    recording: Option<shortcut::Binding>,
}

#[derive(Clone, Debug)]
pub(super) enum Change {
    Open(Option<usize>),
    Record(shortcut::Binding, bool),
    Captured(shortcut::Binding, String),
    Theme(AppTheme),
    Retain(bool),
    Enabled(usize, bool),
    Global(usize, bool),
    Delay(u16),
    Step(isize),
    Adjust(isize),
    Save,
    Rescan,
    Command(usize, usize),
    Alias(usize, usize, String),
    ShortcutPath(usize, usize, String),
    RemoveShortcut(usize, usize),
    Available(usize, usize, bool),
    Reset(usize),
}

impl Draft {
    fn changed(&self, config: &Config, plugins: &[Plugin]) -> bool {
        self.config.shortcut != config.shortcut
            || self.config.theme != config.theme
            || self.config.debounce_ms != config.debounce_ms
            || self.config.keep_window != config.keep_window
            || self.plugins.iter().zip(plugins).any(|(a, b)| {
                a.enabled != b.enabled
                    || a.global != b.global
                    || a.settings != b.settings
                    || a.manifest
                        .commands
                        .iter()
                        .zip(&b.manifest.commands)
                        .any(|(x, y)| x.binding != y.binding)
            })
    }

    pub(super) fn theme(&self) -> AppTheme {
        self.config.theme
    }

    pub(super) fn restore_theme(&mut self, failed: AppTheme, previous: AppTheme) {
        if self.config.theme == failed {
            self.config.theme = previous;
        }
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
        self.practice = None;
        self.notice.clear();
        self.menu = None;
        self.confirmation = None;
        let mut editors = Editors::new();
        for (i, plugin) in self.plugins.iter().enumerate() {
            for f in &plugin.manifest.settings {
                if f.kind == Kind::Multiline
                    && plugin.manifest.host.shortcut_list.as_deref() != Some(&f.id)
                {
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
            reload: None,
            selected: Choice::Theme,
            navigating: false,
            recording: None,
        });
    }

    pub(super) fn saving(&self) -> bool {
        self.previous_theme.is_some() || self.preferences.as_ref().is_some_and(|p| p.saving)
    }

    pub(super) fn preferences(&mut self, change: Change) -> Task<Message> {
        let Some(draft) = self.preferences.as_mut().filter(|d| !d.saving) else {
            return Task::none();
        };
        draft.navigating = matches!(change, Change::Step(_) | Change::Adjust(_));
        if !matches!(change, Change::Record(..) | Change::Captured(..)) {
            draft.recording = None;
        }
        match change {
            Change::Record(binding, true) => {
                // Invalidate shell shortcuts queued in the same event batch as the click.
                self.keyboard_generation = self.keyboard_generation.wrapping_add(1);
                draft.recording = Some(binding);
            }
            Change::Record(binding, false) if draft.recording == Some(binding) => {
                draft.recording = None;
            }
            Change::Captured(binding, value) if draft.recording == Some(binding) => {
                return self.record_shortcut(value);
            }
            Change::Record(..) | Change::Captured(..) => {}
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
            Change::Theme(theme) => draft.config.theme = theme,
            Change::Retain(v) => draft.config.keep_window = v,
            Change::Enabled(i, v) => draft.plugins[i].enabled = v,
            Change::Global(i, v) => draft.plugins[i].global = v,
            Change::Delay(v) => draft.config.debounce_ms = u64::from(v),
            Change::Alias(i, j, s) => draft.plugins[i].manifest.commands[j].binding.alias = s,
            Change::ShortcutPath(i, row, path) => {
                draft.edit_shortcut_row(i, row, application_shortcuts::Edit::Path(path));
            }
            Change::RemoveShortcut(i, row) => {
                draft.edit_shortcut_row(i, row, application_shortcuts::Edit::Remove);
            }
            Change::Available(i, j, v) => {
                draft.plugins[i].manifest.commands[j].binding.disabled = !v
            }
            Change::Reset(i) => {
                let plugin = &mut draft.plugins[i];
                for f in &plugin.manifest.settings {
                    plugin.settings.insert(f.id.clone(), f.default.clone());
                    if f.kind == Kind::Multiline
                        && plugin.manifest.host.shortcut_list.as_deref() != Some(&f.id)
                    {
                        draft.editors.insert(
                            format!("{i}/{}", f.id),
                            text_editor::Content::with_text(&f.default),
                        );
                    }
                }
            }
            Change::Command(i, j) => {
                let plugin = &self.plugins[i];
                if !plugin.enabled
                    || plugin.manifest.commands[j].binding.disabled
                    || draft.changed(&self.config, &self.plugins)
                {
                    self.notice.show(
                        NeonStatus::Warning,
                        tr(
                            "Save settings before running this command",
                            "Сохраните настройки перед запуском команды",
                        ),
                    );
                } else {
                    return self.run_command(i, j);
                }
            }
            Change::Save => return self.save(),
            Change::Rescan => return self.rescan(),
        }
        Task::none()
    }

    fn save(&mut self) -> Task<Message> {
        if self.saving() {
            return Task::none();
        }
        let Some(draft) = self.preferences.as_mut() else {
            return Task::none();
        };
        for (i, p) in draft.plugins.iter().enumerate() {
            if let Some((j, e, id)) = fields::invalid_field(&p.manifest.settings, &p.settings)
                .map(|(j, e)| (j, e, format!("{i}/{}", p.manifest.settings[j].id)))
                .or_else(|| application_shortcuts::invalid(i, p))
            {
                self.notice.show(NeonStatus::Error, e);
                draft.selected = Choice::Field(i, j);
                draft.navigating = true;
                return scroll::reveal().chain(operation::focus(id));
            }
        }
        if let Err(e) = commands::validate_aliases(&draft.plugins) {
            self.notice.show(NeonStatus::Error, e);
            return Task::none();
        }
        let changed = self
            .plugins
            .iter()
            .zip(&draft.plugins)
            .any(|(a, b)| a.enabled != b.enabled || a.settings != b.settings);
        let reload = if changed {
            match rescan::reserve_reload(&self.engine) {
                Ok(permit) => Some(permit),
                Err(error) => {
                    self.notice.show(NeonStatus::Error, error);
                    return Task::none();
                }
            }
        } else {
            None
        };
        if (draft.config.shortcut != self.config.shortcut
            || commands::has_shortcuts(&draft.plugins)
            || commands::has_shortcuts(&self.plugins))
            && let Some(integration) = self.integration.as_mut()
            && let Err(e) = commands::register(integration, &draft.config, &draft.plugins)
        {
            self.notice.show(NeonStatus::Error, e);
            draft.selected = Choice::Theme;
            return scroll::open().chain(operation::focus("settings-shortcut"));
        }
        draft.reload = reload;
        draft.saving = true;
        draft.config.remember(&draft.plugins);
        let path = self.config_path.clone();
        let config = draft.config.clone();
        let previous_theme = self.config.theme;
        Self::persist(
            move || config.save_preferences(&path, previous_theme),
            Message::Saved,
        )
    }

    pub(super) fn persist(
        save: impl FnOnce() -> std::io::Result<()> + Send + 'static,
        done: fn(Result<(), String>) -> Message,
    ) -> Task<Message> {
        Task::perform(
            async move {
                tokio::task::spawn_blocking(save)
                    .await
                    .map_err(|_| tr("Save interrupted", "Сохранение прервано").to_string())?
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
            draft.reload = None;
            draft.saving = false;
            if (draft.config.shortcut != self.config.shortcut
                || commands::has_shortcuts(&draft.plugins)
                || commands::has_shortcuts(&self.plugins))
                && let Some(integration) = self.integration.as_mut()
                && let Err(e) = commands::register(integration, &self.config, &self.plugins)
            {
                error.push_str(" · ");
                error.push_str(&e);
            }
            self.notice.show(NeonStatus::Error, error);
            self.preferences = Some(draft);
            return Task::none();
        }
        self.config = draft.config;
        self.plugins = draft.plugins;
        self.cancel();
        self.editors.clear();
        self.session = Session::default();
        self.notice.show(
            NeonStatus::Success,
            tr("Settings saved", "Настройки сохранены"),
        );
        if let Some(permit) = draft.reload {
            permit.send(Instruction::Reload(self.plugins.clone()));
        }
        self.dispatch(self.next_id).chain(self.resize())
    }
}
