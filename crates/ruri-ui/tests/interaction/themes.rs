use super::*;
use preferences::Change;
use uikit::ThemeType;

#[test]
fn theme_names_match_the_localized_palette_choices() {
    let choices = [
        (AppTheme::LightBlue, tr("Blue", "Голубая")),
        (AppTheme::LightGreen, tr("Green", "Зелёная")),
        (AppTheme::LightOrange, tr("Orange", "Оранжевая")),
        (AppTheme::LightPurple, tr("Purple", "Фиолетовая")),
        (AppTheme::Dark, tr("Dark", "Тёмная")),
    ];
    let mut options = theme::ThemeOption::all();
    for (theme, name) in choices {
        let option = options.next().unwrap();
        assert_eq!(option.0, theme);
        assert_eq!(option.to_string(), name);
    }
    assert!(options.next().is_none());
}

#[test]
fn title_bar_previews_every_kit_palette_in_order() {
    let mut app = app();
    let id = window::Id::unique();
    app.open_preferences();
    for theme in ThemeType::ALL {
        let _ = app.update(Message::SwitchTheme);
        assert_eq!(
            theme::palette(&app, id).palette(),
            theme.to_iced_theme().palette()
        );
        assert_eq!(app.config.theme, AppTheme::Dark);
        assert!(!app.saving());
    }
}

#[test]
fn theme_preview_follows_the_draft_and_back_discards_it() {
    let mut app = app();
    app.config.theme = AppTheme::LightGreen;
    let id = window::Id::unique();
    let initial = theme::palette(&app, id);
    app.open_preferences();
    let _ = app.preferences(Change::Theme(AppTheme::LightPurple));
    assert_eq!(
        theme::palette(&app, id),
        ThemeType::LightPurple.to_iced_theme()
    );
    assert_eq!(app.config.theme, AppTheme::LightGreen);
    let _ = app.back();
    assert_eq!(theme::palette(&app, id), initial);
}

#[test]
fn keyboard_wraps_in_both_directions_and_saves_the_preview() {
    let mut app = app();
    app.open_preferences();
    let id = window::Id::unique();
    for (key, expected) in [
        (Named::ArrowRight, ThemeType::LightBlue),
        (Named::ArrowLeft, ThemeType::Dark),
        (Named::ArrowLeft, ThemeType::LightPurple),
        (Named::ArrowLeft, ThemeType::LightOrange),
    ] {
        let _ = app.key(Key::Named(key), Modifiers::COMMAND);
        assert_eq!(theme::palette(&app, id), expected.to_iced_theme());
    }
    let _ = app.preferences(Change::Save);
    assert!(app.saving());
    let _ = app.update(Message::Saved(Ok(())));
    assert_eq!(app.config.theme, AppTheme::LightOrange);
    assert!(app.preferences.is_none());
}

#[test]
fn theme_write_is_serialized_and_failure_restores_the_saved_theme() {
    let mut app = app();
    app.config.theme = AppTheme::LightOrange;
    let _ = app.update(Message::SwitchTheme);
    assert_eq!(app.config.theme, AppTheme::LightPurple);
    let _ = app.update(Message::SwitchTheme);
    assert_eq!(app.config.theme, AppTheme::LightPurple);
    app.open_preferences();
    let _ = app.update(Message::ThemeSaved(Err("write failed".into())));
    assert_eq!(app.config.theme, AppTheme::LightOrange);
    let draft = app.preferences.as_ref().unwrap();
    assert_eq!(draft.theme(), AppTheme::LightOrange);
    let notice = app.notice.current.as_ref().unwrap();
    assert_eq!(notice.text, "write failed");
    assert_eq!(notice.status, NeonStatus::Error);
    assert!(!app.saving());
}

#[test]
fn failed_write_preserves_a_newer_selection_in_settings() {
    let mut app = app();
    let _ = app.update(Message::SwitchTheme);
    let _ = app.update(Message::ThemeSaved(Ok(())));
    assert_eq!(app.config.theme, AppTheme::LightBlue);
    let _ = app.update(Message::SwitchTheme);
    app.open_preferences();
    let _ = app.preferences(Change::Theme(AppTheme::LightPurple));
    let _ = app.update(Message::ThemeSaved(Err("write failed".into())));
    assert_eq!(app.config.theme, AppTheme::LightBlue);
    let draft = app.preferences.as_ref().unwrap();
    assert_eq!(draft.theme(), AppTheme::LightPurple);
    let _ = app.back();
    assert_eq!(app.config.theme, AppTheme::LightBlue);
}
