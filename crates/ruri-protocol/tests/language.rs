use ruri_protocol::{Kind, Language, Manifest};

#[test]
fn locale_tags_use_the_primary_language_only() {
    for locale in ["ru", "Ru-RU", "RU_ua.UTF-8", "ru@custom", "ru-Cyrl-KZ"] {
        assert_eq!(Language::from_locale(locale), Language::Ru);
    }
    for locale in ["", "C", "POSIX", "en-RU", "rus", "de_DE", "ruish"] {
        assert_eq!(Language::from_locale(locale), Language::En);
    }
}

#[test]
fn labels_change_without_changing_the_contract() {
    let m: Manifest = serde_json::from_value(serde_json::json!({
        "id":"test", "name":"Name", "description":"Untranslated", "version":"1",
        "protocol_version":1, "entrypoint":{}, "lifecycle":"on_demand",
        "commands":[{"id":"test","title":"Run","description":"Execute","mode":"action"}],
        "settings":[{"id":"mode","title":"Mode","kind":{"select":["Copy"]},"default":"Copy"}],
        "ru":{"Name":"Имя","Run":"Запустить","Execute":"Выполнить","Mode":"Режим",
              "Copy":"Копировать","test":"тест"}
    }))
    .unwrap();
    let en = m.clone().localized(Language::En);
    assert_eq!(en.name, "Name");
    assert_eq!(en.option_label("Copy"), "Copy");
    let ru = m.localized(Language::Ru);
    assert_eq!(ru.name, "Имя");
    assert_eq!(ru.description, "Untranslated");
    assert_eq!(ru.commands[0].title, "Запустить");
    assert_eq!(ru.commands[0].description, "Выполнить");
    assert_eq!(ru.commands[0].id, "test");
    assert_eq!(ru.settings[0].title, "Режим");
    assert_eq!(ru.settings[0].default, "Copy");
    assert_eq!(ru.settings[0].kind, Kind::Select(vec!["Copy".into()]));
    assert_eq!(ru.option_label("Copy"), "Копировать");
}
