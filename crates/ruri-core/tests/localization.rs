use ruri_core::Plugin;
use ruri_core::session::SearchPage;
use ruri_protocol::{Kind, Language, Manifest};
use std::fs;
use std::path::Path;

#[test]
fn all_shipped_manifests_have_complete_russian_labels() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dirs = fs::read_dir(root.join("plugins"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|dir| dir.is_dir())
        .chain([root.join("examples/hello-plugin")]);
    for dir in dirs {
        let bytes = fs::read(dir.join("manifest.json")).unwrap();
        assert!(bytes.len() <= 64 * 1024);
        let source: Manifest = serde_json::from_slice(&bytes).unwrap();
        let ru = source.clone().localized(Language::Ru);
        let en = source.clone().localized(Language::En);
        let check = |key: &str, label: &str| {
            if !key.is_empty() && key != "Outlook" && key.parse::<u32>().is_err() {
                assert_eq!(
                    source.ru.get(key).map(String::as_str),
                    Some(label),
                    "{} · {key}",
                    source.id
                );
                assert!(
                    label.contains(|c| matches!(c, 'А'..='я' | 'ё' | 'Ё')),
                    "{key}"
                );
            }
        };
        check(&source.name, &ru.name);
        check(&source.description, &ru.description);
        assert_eq!(source.name, en.name);
        assert_eq!(source.id, ru.id);
        for (command, translated) in source.commands.iter().zip(&ru.commands) {
            assert_eq!(command.id, translated.id);
            check(&command.title, &translated.title);
            check(&command.description, &translated.description);
        }
        for (field, translated) in source.settings.iter().zip(&ru.settings) {
            assert_eq!(field.default, translated.default);
            assert_eq!(field.kind, translated.kind);
            check(&field.title, &translated.title);
            if let Kind::Select(values) = &field.kind {
                for value in values {
                    check(value, ru.option_label(value));
                    assert!(en.option_label(value).is_ascii());
                }
            }
        }
    }
}

#[test]
fn localized_commands_are_searchable_without_starting_a_worker() {
    let manifest: Manifest =
        serde_json::from_slice(include_bytes!("../../../plugins/files/manifest.json")).unwrap();
    for (language, query) in [
        (Language::Ru, "ПОИСК ФАЙЛОВ"),
        (Language::En, "Search Files"),
    ] {
        let plugin = Plugin {
            bundled: true,
            manifest: manifest.clone().localized(language),
            executable: Default::default(),
            settings: Default::default(),
            enabled: true,
            global: false,
        };
        let mut page = SearchPage {
            query: query.into(),
            ..Default::default()
        };
        assert!(page.route(&[plugin], 1).unwrap().plugins.is_empty());
        assert_eq!(page.results.len(), 1);
        assert_eq!(page.results[0].item.id, "search");
    }
}
