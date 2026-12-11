use crate::{Kind, Manifest};
use std::sync::LazyLock;

/// Shared by the launcher and isolated plugin processes, including DLL workers.
pub const LANGUAGE_ENV: &str = "RURI_LANGUAGE";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Language {
    En,
    Ru,
}

impl Language {
    /// Accept BCP 47 and POSIX locale names. English is the fallback.
    pub fn from_locale(locale: &str) -> Self {
        let tag = locale.trim().split(['-', '_', '.', '@']).next();
        if tag.is_some_and(|s| s.eq_ignore_ascii_case("ru")) {
            Self::Ru
        } else {
            Self::En
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ru => "ru",
        }
    }
}

/// Resolve once per process so background threads and all requests agree.
pub fn language() -> Language {
    static CURRENT: LazyLock<Language> = LazyLock::new(|| {
        std::env::var(LANGUAGE_ENV)
            .ok()
            .filter(|s| matches!(s.as_str(), "en" | "ru"))
            .or_else(sys_locale::get_locale)
            .as_deref()
            .map_or(Language::En, Language::from_locale)
    });
    *CURRENT
}

/// Select a borrowed label without formatting or allocating.
pub fn tr<'a>(en: &'a str, ru: &'a str) -> &'a str {
    match language() {
        Language::En => en,
        Language::Ru => ru,
    }
}

impl Manifest {
    /// Resolve display text at discovery. Keep only the selected option labels
    /// when cloning the manifest into workers and settings drafts.
    pub fn localized(mut self, language: Language) -> Self {
        let labels = match language {
            Language::En => {
                self.ru.clear();
                &mut self.en
            }
            Language::Ru => {
                self.en.clear();
                &mut self.ru
            }
        };
        let translate = |text: &mut String, limit| {
            if let Some(label) = labels.get(text)
                && !label.trim().is_empty()
                && label.len() <= limit
            {
                text.clone_from(label);
            }
        };
        translate(&mut self.name, 128);
        translate(&mut self.description, 2048);
        for command in &mut self.commands {
            translate(&mut command.title, 256);
            translate(&mut command.description, 2048);
        }
        for field in &mut self.settings {
            translate(&mut field.title, 256);
        }
        if let Some(grid) = &mut self.host.grid {
            for label in &mut grid.categories {
                translate(label, 256);
            }
        }
        labels.retain(|key, label| {
            label.len() <= 512
                && !label.trim().is_empty()
                && self
                    .settings
                    .iter()
                    .any(|f| matches!(&f.kind, Kind::Select(values) if values.contains(key)))
        });
        self
    }

    /// Display a select value without modifying the persisted or wire value.
    pub fn option_label<'a>(&'a self, value: &'a str) -> &'a str {
        self.ru
            .get(value)
            .or_else(|| self.en.get(value))
            .map_or(value, String::as_str)
    }
}
