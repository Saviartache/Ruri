use crate::library::{Library, Options, Snippet};
use ruri_plugin_sdk::{HostOperation, Outcome};

fn snippet(keyword: &str, text: &str) -> Snippet {
    Snippet {
        name: "Офис".into(),
        keyword: keyword.into(),
        text: text.into(),
    }
}

#[test]
fn editor_localizes_labels_without_translating_the_snippet() {
    use ruri_plugin_sdk::{Language, View, language};
    let item = snippet("copy", "Copy");
    let Outcome::PushView(View::Form {
        id,
        title,
        fields,
        actions,
    }) = crate::forms::editor(Some((7, &item)))
    else {
        panic!("missing editor");
    };
    let (heading, label, save) = match language() {
        Language::En => ("Edit Snippet", "Text", "Save snippet"),
        Language::Ru => ("Изменить сниппет", "Текст", "Сохранить сниппет"),
    };
    assert_eq!(id, "edit:7");
    assert_eq!(title, heading);
    assert_eq!(fields[2].id, "text");
    assert_eq!(fields[2].title, label);
    assert_eq!(fields[2].default, "Copy");
    assert_eq!(actions[0].id, "save");
    assert_eq!(actions[0].title, save);
}

#[test]
fn import_is_atomic_and_rejects_case_insensitive_collisions() {
    let mut library = Library::default();
    library.append(vec![snippet("оф", "А")]).unwrap();
    let batch = vec![snippet("work", "Б"), snippet("ОФ", "В")];
    assert!(library.append(batch).is_err());
    assert_eq!(library.items.len(), 1);
    assert!(library.append(vec![snippet("", "bad\0text")]).is_err());
}

#[test]
fn keyword_expansion_preserves_the_original_prefix_and_word_boundaries() {
    let mut library = Library::default();
    library.append(vec![snippet("оф", "офису")]).unwrap();
    let mut options = Options::default();
    assert!(library.search("ДомОФ", 1, &options).is_empty());
    let item = library.search("Иду к ОФ", 1, &options).pop().unwrap();
    assert!(matches!(library.activate(&item.id, "paste").unwrap(),
        Outcome::HostOperation(HostOperation::Paste(text)) if text == "Иду к офису"));
    options.within = true;
    assert_eq!(library.search("ДомОФ", 1, &options).len(), 1);
    options.expand = false;
    assert!(library.search("ДомОФ", 1, &options).is_empty());
}

#[test]
fn stale_actions_never_target_a_different_snippet() {
    let mut library = Library::default();
    library.append(vec![snippet("kw", "one")]).unwrap();
    let item = library.search("kw", 1, &Options::default()).pop().unwrap();
    library.items.clear();
    library.append(vec![snippet("kw", "two")]).unwrap();
    assert!(library.activate(&item.id, "copy").is_err());
}

#[test]
fn json_round_trip_preserves_unicode_and_never_overwrites() {
    use crate::transfer;
    let mut library = Library::default();
    library.append(vec![snippet("оф", "Привет\n🙂")]).unwrap();
    let path = std::env::temp_dir().join(format!("ruri-snippets-{}.json", std::process::id()));
    assert!(transfer::path("../folder/data.json").is_err());
    assert!(transfer::path("export.json").is_err());
    transfer::write(&path, &library).unwrap();
    assert!(transfer::write(&path, &library).is_err());
    let entries = transfer::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(entries[0].text, "Привет\n🙂");
}
