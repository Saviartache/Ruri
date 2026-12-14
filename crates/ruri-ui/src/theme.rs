use super::*;
use std::fmt;
use std::sync::OnceLock;
use uikit::ThemeType;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct ThemeOption(pub AppTheme);

impl ThemeOption {
    fn from_kit(kit: ThemeType) -> Self {
        Self(match kit {
            ThemeType::LightBlue => AppTheme::LightBlue,
            ThemeType::LightGreen => AppTheme::LightGreen,
            ThemeType::LightOrange => AppTheme::LightOrange,
            ThemeType::LightPurple => AppTheme::LightPurple,
            ThemeType::Dark => AppTheme::Dark,
        })
    }

    pub(super) fn all() -> impl Iterator<Item = Self> {
        ThemeType::ALL.iter().copied().map(Self::from_kit)
    }

    fn index(self) -> usize {
        Self::all()
            .position(|option| option == self)
            .expect("every Ruri theme has a UI-kit palette")
    }
}

impl fmt::Display for ThemeOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            AppTheme::LightBlue => tr("Blue", "Голубая"),
            AppTheme::LightGreen => tr("Green", "Зелёная"),
            AppTheme::LightOrange => tr("Orange", "Оранжевая"),
            AppTheme::LightPurple => tr("Purple", "Фиолетовая"),
            AppTheme::Dark => tr("Dark", "Тёмная"),
        })
    }
}

pub(super) fn step(current: AppTheme, delta: isize) -> AppTheme {
    let index = ThemeOption(current).index() as isize;
    let next = (index + delta).rem_euclid(ThemeType::ALL.len() as isize);
    ThemeOption::from_kit(ThemeType::ALL[next as usize]).0
}

pub(super) fn rendered(theme: AppTheme) -> &'static Theme {
    const COUNT: usize = ThemeType::ALL.len();
    static THEMES: [OnceLock<Theme>; COUNT] = [const { OnceLock::new() }; COUNT];
    let index = ThemeOption(theme).index();
    THEMES[index].get_or_init(|| ThemeType::ALL[index].to_iced_theme())
}

pub(super) fn palette(app: &App, _: window::Id) -> Theme {
    let theme = app
        .preferences
        .as_ref()
        .map_or(app.config.theme, preferences::Draft::theme);
    rendered(theme).clone()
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
