use crate::library::Snippet;
use ruri_plugin_sdk::{Action, Field, Kind, Outcome, Settings, View, tr};

fn field(id: &str, title: &str, kind: Kind, default: &str) -> Field {
    Field {
        id: id.into(),
        title: title.into(),
        kind,
        default: default.into(),
        required: id != "keyword",
        on_change: false,
    }
}

pub(super) fn editor(existing: Option<(u64, &Snippet)>) -> Outcome {
    let (id, name, key, text) = match existing {
        Some((id, item)) => (
            format!("edit:{id}"),
            item.name.as_str(),
            item.keyword.as_str(),
            item.text.as_str(),
        ),
        None => ("create".into(), "", "", ""),
    };
    Outcome::PushView(View::Form {
        id,
        title: if existing.is_some() {
            tr("Edit Snippet", "Изменить сниппет")
        } else {
            tr("Create Snippet", "Создать сниппет")
        }
        .into(),
        fields: vec![
            field("name", tr("Name", "Название"), Kind::Text, name),
            field(
                "keyword",
                tr("Keyword · optional", "Ключевое слово · необязательно"),
                Kind::Text,
                key,
            ),
            field("text", tr("Text", "Текст"), Kind::Multiline, text),
        ],
        actions: vec![Action::new("save", tr("Save snippet", "Сохранить сниппет"))],
    })
}

pub(super) fn snippet(mut values: Settings) -> Snippet {
    Snippet {
        name: values.remove("name").unwrap_or_default().trim().into(),
        keyword: values.remove("keyword").unwrap_or_default().trim().into(),
        text: values.remove("text").unwrap_or_default(),
    }
}

pub(super) fn transfer(export: bool) -> Outcome {
    let (title, action, label) = if export {
        (
            tr("Export Snippets", "Экспортировать сниппеты"),
            "write",
            tr(
                "Export unencrypted JSON",
                "Экспортировать JSON без шифрования",
            ),
        )
    } else {
        (
            tr("Import Snippets", "Импортировать сниппеты"),
            "read",
            tr("Import snippets", "Импортировать сниппеты"),
        )
    };
    Outcome::PushView(View::Form {
        id: action.into(),
        title: title.into(),
        fields: vec![field(
            "path",
            tr(
                "Absolute path to a local .json file",
                "Полный путь к локальному файлу .json",
            ),
            Kind::Text,
            "",
        )],
        actions: vec![Action {
            id: action.into(),
            title: label.into(),
            confirm: export,
        }],
    })
}
