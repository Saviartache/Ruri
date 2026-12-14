use super::*;
use std::sync::LazyLock;
use uikit::ThemeType;

pub(super) fn palette(app: &App, _: window::Id) -> Theme {
    static DARK: LazyLock<Theme> = LazyLock::new(|| ThemeType::Dark.to_iced_theme());
    static LIGHT: LazyLock<Theme> = LazyLock::new(|| ThemeType::LightBlue.to_iced_theme());
    let dark = app
        .preferences
        .as_ref()
        .map_or(app.config.dark, preferences::Draft::dark);
    if dark { DARK.clone() } else { LIGHT.clone() }
}

pub(super) fn root(_: &App, theme: &Theme) -> iced::theme::Style {
    iced::theme::Style {
        background_color: iced::Color::TRANSPARENT,
        text_color: theme.palette().text,
    }
}

impl App {
    pub(super) fn switch_theme(&mut self) -> Task<Message> {
        if self.saving() {
            return Task::none();
        }
        if let Some(draft) = &self.preferences {
            return self.preferences(preferences::Change::Dark(!draft.dark()));
        }
        self.config.dark = !self.config.dark;
        self.saving_theme = true;
        let path = self.config_path.clone();
        let config = self.config.clone();
        Self::persist(move || config.save_theme(&path), Message::ThemeSaved)
    }

    pub(super) fn theme_saved(&mut self, result: Result<(), String>) {
        self.saving_theme = false;
        if let Err(error) = result {
            self.config.dark = !self.config.dark;
            self.notice.show(NeonStatus::Error, error);
        }
    }
}
