use ruri_plugin_sdk::{
    Action, ColumnType, Field, Icon, Kind, RpcError, SearchResult, TableRow, Value, View, tr,
};

pub(super) fn item(id: &str, title: impl Into<String>, action: &str, icon: Icon) -> SearchResult {
    SearchResult {
        id: id.into(),
        title: title.into(),
        subtitle: action.into(),
        icon,
        score: 0.8,
        actions: vec![Action::new(id, action)],
        metadata: None,
        group: Some(tr("Hello", "Привет").into()),
    }
}

pub(super) fn gallery() -> View {
    View::List {
        id: "gallery".into(),
        title: tr("Hello gallery", "Галерея приветствий").into(),
        items: vec![
            item(
                "compose",
                tr("New greeting", "Новое приветствие"),
                tr("Compose", "Написать"),
                Icon::Document,
            ),
            item(
                "phrases",
                tr("Phrase book", "Разговорник"),
                tr("Browse greetings", "Посмотреть приветствия"),
                Icon::Table,
            ),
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
        title: tr("New greeting", "Новое приветствие").into(),
        fields: vec![
            field("name", tr("Recipient", "Получатель"), Kind::Text, name),
            field(
                "message",
                tr("Message", "Сообщение"),
                Kind::Multiline,
                tr("Welcome to Ruri!", "Добро пожаловать в Ruri!"),
            ),
        ],
        actions: vec![Action::new("preview", tr("Preview", "Предпросмотр"))],
    }
}

pub(super) fn detail(title: String, message: &str) -> View {
    View::Detail {
        id: "preview".into(),
        title,
        fields: vec![(
            tr("Message", "Сообщение").into(),
            Value::Text(message.into()),
        )],
        actions: vec![Action::new(
            "phrases",
            tr("Browse greetings", "Посмотреть приветствия"),
        )],
    }
}

const PHRASES: [(&str, &str, &str); 6] = [
    ("English", "Английский", "Hello"),
    ("Russian", "Русский", "Привет"),
    ("French", "Французский", "Bonjour"),
    ("Japanese", "Японский", "こんにちは"),
    ("Spanish", "Испанский", "Hola"),
    ("German", "Немецкий", "Hallo"),
];

pub(super) fn page(cursor: &str) -> Result<View, RpcError> {
    let offset = match cursor {
        "0" => 0,
        "3" => 3,
        _ => {
            return Err(RpcError::new(tr(
                "Invalid page cursor",
                "Неверная страница",
            )));
        }
    };
    let rows = PHRASES
        .iter()
        .enumerate()
        .skip(offset)
        .take(3)
        .map(|(index, &(en, ru, greeting))| TableRow {
            id: index.to_string(),
            cells: vec![
                Value::Integer((index + 1).to_string()),
                Value::Text(tr(en, ru).into()),
                Value::Text(greeting.into()),
            ],
        })
        .collect();
    Ok(View::Table {
        id: "phrases".into(),
        title: tr("Phrase book", "Разговорник").into(),
        columns: vec![
            (tr("No.", "№").into(), ColumnType::Integer),
            (tr("Language", "Язык").into(), ColumnType::Text),
            (tr("Greeting", "Приветствие").into(), ColumnType::Text),
        ],
        rows,
        actions: vec![Action::new(
            "inspect",
            tr("View greeting", "Открыть приветствие"),
        )],
        cursor: (offset == 0).then(|| "3".into()),
    })
}

pub(super) fn phrase(id: &str) -> Result<View, RpcError> {
    let &(en, ru, message) = id
        .parse::<usize>()
        .ok()
        .and_then(|index| PHRASES.get(index))
        .ok_or_else(|| RpcError::new(tr("Select a greeting", "Выберите приветствие")))?;
    Ok(detail(tr(en, ru).into(), message))
}
