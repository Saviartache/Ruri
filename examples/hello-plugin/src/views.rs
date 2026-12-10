use ruri_plugin_sdk::{
    Action, ColumnType, Field, Icon, Kind, RpcError, SearchResult, TableRow, Value, View,
};

pub(super) fn item(id: &str, title: &str, action: &str, icon: Icon) -> SearchResult {
    SearchResult {
        id: id.into(),
        title: title.into(),
        subtitle: action.into(),
        icon,
        score: 0.8,
        actions: vec![Action::new(id, action)],
        metadata: None,
        group: Some("Hello".into()),
    }
}

pub(super) fn gallery() -> View {
    View::List {
        id: "gallery".into(),
        title: "Hello gallery".into(),
        items: vec![
            item("compose", "New greeting", "Compose", Icon::Document),
            item("phrases", "Phrase book", "Browse greetings", Icon::Table),
        ],
        cursor: None,
    }
}

pub(super) fn form(name: &str) -> View {
    let field = |id: &str, title: &str, kind: Kind, default: &str| Field {
        id: id.into(),
        title: title.into(),
        kind,
        default: default.into(),
        required: true,
        on_change: false,
    };
    View::Form {
        id: "compose".into(),
        title: "New greeting".into(),
        fields: vec![
            field("name", "Recipient", Kind::Text, name),
            field("message", "Message", Kind::Multiline, "Welcome to Ruri!"),
        ],
        actions: vec![Action::new("preview", "Preview")],
    }
}

pub(super) fn detail(title: String, message: &str) -> View {
    View::Detail {
        id: "preview".into(),
        title,
        fields: vec![("Message".into(), Value::Text(message.into()))],
        actions: vec![Action::new("phrases", "Browse greetings")],
    }
}

const PHRASES: [(&str, &str); 6] = [
    ("English", "Hello"),
    ("Русский", "Привет"),
    ("Français", "Bonjour"),
    ("日本語", "こんにちは"),
    ("Español", "Hola"),
    ("Deutsch", "Hallo"),
];

pub(super) fn page(cursor: &str) -> Result<View, RpcError> {
    let offset = match cursor {
        "0" => 0,
        "3" => 3,
        _ => return Err(RpcError::new("Invalid page cursor")),
    };
    let rows = PHRASES
        .iter()
        .enumerate()
        .skip(offset)
        .take(3)
        .map(|(index, &(language, greeting))| TableRow {
            id: index.to_string(),
            cells: vec![
                Value::Integer((index + 1).to_string()),
                Value::Text(language.into()),
                Value::Text(greeting.into()),
            ],
        })
        .collect();
    Ok(View::Table {
        id: "phrases".into(),
        title: "Phrase book".into(),
        columns: vec![
            ("No.".into(), ColumnType::Integer),
            ("Language".into(), ColumnType::Text),
            ("Greeting".into(), ColumnType::Text),
        ],
        rows,
        actions: vec![Action::new("inspect", "View greeting")],
        cursor: (offset == 0).then(|| "3".into()),
    })
}

pub(super) fn phrase(id: &str) -> Result<View, RpcError> {
    let &(language, message) = id
        .parse::<usize>()
        .ok()
        .and_then(|index| PHRASES.get(index))
        .ok_or_else(|| RpcError::new("Select a greeting"))?;
    Ok(detail(language.into(), message))
}
