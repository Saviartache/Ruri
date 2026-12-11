use super::*;
use ruri_core::config::{discover, installation_dir, paths};

pub(super) fn reserve_reload(
    engine: &mpsc::Sender<Instruction>,
) -> Result<mpsc::OwnedPermit<Instruction>, &'static str> {
    engine.clone().try_reserve_owned().map_err(|_| {
        tr(
            "Engine busy. Try again.",
            "Система занята. Повторите попытку.",
        )
    })
}

impl App {
    pub(super) fn rescan(&mut self) -> Task<Message> {
        let Some(draft) = self.preferences.as_mut() else {
            return Task::none();
        };
        if draft.saving || self.saving_theme {
            return Task::none();
        }
        if draft.changed(&self.config, &self.plugins) {
            self.notice.show(
                NeonStatus::Warning,
                tr(
                    "Save or discard your changes before rescanning plugins",
                    "Перед обновлением плагинов сохраните или отмените изменения",
                ),
            );
            return Task::none();
        }
        draft.saving = true;
        let config = self.config.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let (_, user) = paths()?;
                    Ok::<_, std::io::Error>(discover(&config, &installation_dir()?, &user))
                })
                .await
                .map_err(|_| tr("Plugin scan interrupted", "Проверка плагинов прервана"))?
                .map_err(|e| e.to_string())
            },
            Message::Rescanned,
        )
    }

    pub(crate) fn rescanned(
        &mut self,
        result: Result<(Vec<Plugin>, Vec<String>), String>,
    ) -> Task<Message> {
        let Some(draft) = self.preferences.as_mut().filter(|d| d.saving) else {
            return Task::none();
        };
        draft.saving = false;
        let (plugins, warnings) = match result {
            Ok(found) => found,
            Err(error) => {
                self.notice.show(NeonStatus::Error, error);
                return Task::none();
            }
        };
        // Reserve dispatch before changing shortcut indices or the visible catalogue.
        let reload = match reserve_reload(&self.engine) {
            Ok(permit) => permit,
            Err(error) => {
                self.notice.show(NeonStatus::Error, error);
                return Task::none();
            }
        };
        if (commands::has_shortcuts(&plugins) || commands::has_shortcuts(&self.plugins))
            && let Some(integration) = self.integration.as_mut()
            && let Err(error) = commands::register(integration, &self.config, &plugins)
        {
            self.notice.show(NeonStatus::Error, error);
            return Task::none();
        }
        reload.send(Instruction::Reload(plugins.clone()));
        self.plugins = plugins;
        self.preferences = None;
        self.session = Session::default();
        self.editors.clear();
        self.discard_search();
        self.open_preferences();
        let search = self.dispatch(self.next_id);
        if warnings.is_empty() {
            self.notice.show(
                NeonStatus::Success,
                tr("Plugin list updated", "Список плагинов обновлён"),
            );
        } else {
            self.notice.startup_warnings(warnings);
        }
        search
    }
}
