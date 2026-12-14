use super::{Config, Fixture, Value, fs};

#[test]
fn shared_theme_survives_unrelated_settings_saves() {
    let home = Fixture::new("shared-theme");
    let projects = home.0.join("Saviartache's Projects");
    let settings = projects.join("k7m4q9x2/settings.json");
    let theme = projects.join("Shared/theme.json");
    fs::create_dir_all(theme.parent().unwrap()).unwrap();
    for light in ["LightBlue", "LightGreen", "LightOrange", "LightPurple"] {
        fs::write(&theme, format!(r#""{light}""#)).unwrap();
        let (config, warning) = Config::load(&settings).unwrap();
        assert!(warning.is_none());
        assert!(!config.dark);
    }

    let (mut config, _) = Config::load(&settings).unwrap();
    config.debounce_ms = 25;
    config.save_preferences(&settings, false).unwrap();
    assert_eq!(fs::read_to_string(&theme).unwrap(), r#""LightPurple""#);
    let bytes = fs::read(&settings).unwrap();
    let data: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(data.get("dark").is_none());
    assert_eq!(data["debounce_ms"], 25);

    config.dark = true;
    config.save_theme(&settings).unwrap();
    assert_eq!(fs::read(&settings).unwrap(), bytes);
    assert_eq!(fs::read_to_string(&theme).unwrap(), r#""Dark""#);
    assert!(Config::load(&settings).unwrap().0.dark);
    config.dark = false;
    config.save_preferences(&settings, true).unwrap();
    assert_eq!(fs::read_to_string(&theme).unwrap(), r#""LightBlue""#);
    fs::write(&theme, r#""Dark""#).unwrap();
    config.save_preferences(&settings, false).unwrap();
    assert!(Config::load(&settings).unwrap().0.dark);
}

#[test]
fn first_launch_and_legacy_settings_yield_to_the_shared_theme() {
    let home = Fixture::new("legacy-theme");
    let projects = home.0.join("Saviartache's Projects");
    let settings = projects.join("k7m4q9x2/settings.json");
    let theme = projects.join("Shared/theme.json");
    let (mut config, _) = Config::load(&settings).unwrap();
    assert!(config.dark);
    config.save_preferences(&settings, true).unwrap();
    assert!(!theme.exists());
    fs::write(&settings, br#"{"dark":false}"#).unwrap();
    let (mut legacy, _) = Config::load(&settings).unwrap();
    assert!(!legacy.dark);
    legacy.debounce_ms = 212;
    legacy.save_preferences(&settings, false).unwrap();
    assert_eq!(fs::read_to_string(&theme).unwrap(), r#""LightBlue""#);
    assert!(!Config::load(&settings).unwrap().0.dark);
    config.save_theme(&settings).unwrap();
    assert!(Config::load(&settings).unwrap().0.dark);
    fs::write(&theme, "invalid").unwrap();
    let (fallback, warning) = Config::load(&settings).unwrap();
    assert!(fallback.dark);
    assert!(warning.is_some());
    assert_eq!(fs::read(&theme).unwrap(), b"invalid");

    let custom = home.0.join("settings.json");
    config.dark = false;
    config.save_theme(&custom).unwrap();
    assert!(!Config::load(&custom).unwrap().0.dark);
    assert!(!home.0.join("Shared").exists());
}

#[cfg(unix)]
#[test]
fn shared_theme_does_not_follow_redirected_directories() {
    let home = Fixture::new("redirected-theme");
    let projects = home.0.join("Saviartache's Projects");
    let settings = projects.join("k7m4q9x2/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&home.0, projects.join("Shared")).unwrap();
    fs::write(home.0.join("theme.json"), r#""LightBlue""#).unwrap();
    let (config, warning) = Config::load(&settings).unwrap();
    assert!(config.dark);
    assert!(warning.is_some());
    assert!(config.save_theme(&settings).is_err());
    assert!(config.save_preferences(&settings, false).is_err());
    assert!(!settings.exists());
    assert_eq!(
        fs::read_to_string(home.0.join("theme.json")).unwrap(),
        r#""LightBlue""#
    );
}
