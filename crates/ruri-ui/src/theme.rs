use super::*;
use uikit::ThemeType;

pub(super) fn kit(theme: AppTheme) -> ThemeType {
    match theme {
        AppTheme::LightBlue => ThemeType::LightBlue,
        AppTheme::LightGreen => ThemeType::LightGreen,
        AppTheme::LightOrange => ThemeType::LightOrange,
        AppTheme::LightPurple => ThemeType::LightPurple,
        AppTheme::Dark => ThemeType::Dark,
    }
}

fn option(mode: ThemeType) -> (AppTheme, &'static str) {
    match mode {
        ThemeType::LightBlue => (AppTheme::LightBlue, tr("Blue", "Голубая")),
        ThemeType::LightGreen => (AppTheme::LightGreen, tr("Green", "Зелёная")),
        ThemeType::LightOrange => (AppTheme::LightOrange, tr("Orange", "Оранжевая")),
        ThemeType::LightPurple => (AppTheme::LightPurple, tr("Purple", "Фиолетовая")),
        ThemeType::Dark => (AppTheme::Dark, tr("Dark", "Тёмная")),
    }
}

pub(super) fn choices() -> impl Iterator<Item = (AppTheme, &'static str)> {
    ThemeType::ALL.iter().copied().map(option)
}

pub(super) fn step(current: AppTheme, delta: isize) -> AppTheme {
    option(kit(current).offset(delta)).0
}

pub(super) fn palette(app: &App, _: window::Id) -> Theme {
    let theme = app
        .preferences
        .as_ref()
        .map_or(app.config.theme, preferences::Draft::theme);
    kit(theme).to_iced_theme()
}

impl App {
    pub(super) fn switch_theme(&mut self) -> Task<Message> {
        if self.saving() {
            return Task::none();
        }
        if let Some(draft) = &self.preferences {
            return self.preferences(preferences::Change::Theme(step(draft.theme(), 1)));
        }
        self.previous_theme = Some(self.config.theme);
        self.config.theme = step(self.config.theme, 1);
        let path = self.config_path.clone();
        let config = self.config.clone();
        Self::persist(move || config.save_theme(&path), Message::ThemeSaved)
    }

    pub(super) fn theme_saved(&mut self, result: Result<(), String>) {
        let Some(previous) = self.previous_theme.take() else {
            return;
        };
        if let Err(error) = result {
            if let Some(draft) = &mut self.preferences {
                draft.restore_theme(self.config.theme, previous);
            }
            self.config.theme = previous;
            self.notice.show(NeonStatus::Error, error);
        }
    }
}
