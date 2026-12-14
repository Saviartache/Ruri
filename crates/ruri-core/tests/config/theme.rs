use super::{Config, Fixture, PathBuf, Value, fs};
use ruri_core::config::Theme;

fn paths(home: &Fixture) -> (PathBuf, PathBuf) {
    let projects = home.0.join("Saviartache's Projects");
    (
        projects.join("k7m4q9x2/settings.json"),
        projects.join("Shared/theme.json"),
    )
}

#[test]
fn each_named_theme_round_trips_through_shared_and_standalone_files() {
    let home = Fixture::new("named-themes");
    let (settings, shared) = paths(&home);
    let standalone = home.0.join("settings.json");
    fs::create_dir_all(shared.parent().unwrap()).unwrap();

    for (name, expected) in [
        ("Dark", Theme::Dark),
        ("LightBlue", Theme::LightBlue),
        ("LightGreen", Theme::LightGreen),
        ("LightOrange", Theme::LightOrange),
        ("LightPurple", Theme::LightPurple),
    ] {
        let json = format!(r#""{name}""#);
        fs::write(&shared, &json).unwrap();
        let (config, warning) = Config::load(&settings).unwrap();
        assert!(warning.is_none());
        assert_eq!(config.theme, expected);
        config.save_theme(&settings).unwrap();
        assert_eq!(fs::read_to_string(&shared).unwrap(), json);

        config.save_theme(&standalone).unwrap();
        let data: Value = serde_json::from_slice(&fs::read(&standalone).unwrap()).unwrap();
        assert_eq!(data["theme"], name);
        assert!(data.get("dark").is_none());
        let (restored, warning) = Config::load(&standalone).unwrap();
        assert!(warning.is_none());
        assert_eq!(restored.theme, expected);
    }
    assert!(!home.0.join("Shared").exists());
}

#[test]
fn shared_theme_survives_unrelated_settings_saves() {
    let home = Fixture::new("shared-theme");
    let (settings, theme) = paths(&home);
    fs::create_dir_all(theme.parent().unwrap()).unwrap();
    fs::write(&theme, r#""LightPurple""#).unwrap();
    let (mut config, _) = Config::load(&settings).unwrap();
    config.debounce_ms = 25;
    config.save_preferences(&settings, config.theme).unwrap();
    assert_eq!(fs::read_to_string(&theme).unwrap(), r#""LightPurple""#);
    let bytes = fs::read(&settings).unwrap();
    let data: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(data.get("dark").is_none());
    assert!(data.get("theme").is_none());
    assert_eq!(data["debounce_ms"], 25);

    config.theme = Theme::Dark;
    config.save_theme(&settings).unwrap();
    assert_eq!(fs::read(&settings).unwrap(), bytes);
    assert_eq!(fs::read_to_string(&theme).unwrap(), r#""Dark""#);
    assert_eq!(Config::load(&settings).unwrap().0.theme, Theme::Dark);
    config.theme = Theme::LightBlue;
    config.save_preferences(&settings, Theme::Dark).unwrap();
    assert_eq!(fs::read_to_string(&theme).unwrap(), r#""LightBlue""#);
    config.theme = Theme::LightGreen;
    config
        .save_preferences(&settings, Theme::LightBlue)
        .unwrap();
    assert_eq!(fs::read_to_string(&theme).unwrap(), r#""LightGreen""#);
    fs::write(&theme, r#""LightOrange""#).unwrap();
    config.save_preferences(&settings, config.theme).unwrap();
    assert_eq!(Config::load(&settings).unwrap().0.theme, Theme::LightOrange);
}

#[test]
fn first_launch_and_legacy_settings_yield_to_the_shared_theme() {
    let home = Fixture::new("legacy-theme");
    let (settings, theme) = paths(&home);
    let (config, _) = Config::load(&settings).unwrap();
    assert_eq!(config.theme, Theme::Dark);
    config.save_preferences(&settings, config.theme).unwrap();
    assert!(!theme.exists());
    fs::write(&settings, br#"{"dark":false}"#).unwrap();
    let (mut legacy, _) = Config::load(&settings).unwrap();
    assert_eq!(legacy.theme, Theme::LightBlue);
    legacy.debounce_ms = 212;
    legacy.save_preferences(&settings, legacy.theme).unwrap();
    assert_eq!(fs::read_to_string(&theme).unwrap(), r#""LightBlue""#);
    fs::write(&settings, br#"{"dark":true}"#).unwrap();
    assert_eq!(Config::load(&settings).unwrap().0.theme, Theme::LightBlue);
    config.save_theme(&settings).unwrap();
    assert_eq!(Config::load(&settings).unwrap().0.theme, Theme::Dark);
}

#[test]
fn invalid_shared_theme_is_preserved_and_local_theme_is_used() {
    let home = Fixture::new("invalid-theme");
    let (settings, theme) = paths(&home);
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::create_dir_all(theme.parent().unwrap()).unwrap();
    fs::write(&settings, br#"{"dark":false}"#).unwrap();
    for invalid in ["invalid", "true", r#"{"Dark":null}"#, r#""LightRed""#] {
        fs::write(&theme, invalid).unwrap();
        let (fallback, warning) = Config::load(&settings).unwrap();
        assert_eq!(fallback.theme, Theme::LightBlue);
        assert!(warning.is_some());
        assert_eq!(fs::read_to_string(&theme).unwrap(), invalid);
    }
}

#[cfg(unix)]
#[test]
fn shared_theme_does_not_follow_redirected_directories() {
    let home = Fixture::new("redirected-theme");
    let (settings, theme) = paths(&home);
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&home.0, theme.parent().unwrap()).unwrap();
    fs::write(home.0.join("theme.json"), r#""LightBlue""#).unwrap();
    let (config, warning) = Config::load(&settings).unwrap();
    assert_eq!(config.theme, Theme::Dark);
    assert!(warning.is_some());
    assert!(config.save_theme(&settings).is_err());
    assert!(
        config
            .save_preferences(&settings, Theme::LightBlue)
            .is_err()
    );
    assert!(!settings.exists());
    assert_eq!(
        fs::read_to_string(home.0.join("theme.json")).unwrap(),
        r#""LightBlue""#
    );
}
