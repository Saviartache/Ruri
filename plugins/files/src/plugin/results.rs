use crate::query::Hit;
use ruri_plugin_sdk::{Action, Icon, Outcome, RpcError, SearchResult, Value, View, tr};
use std::path::Path;
use std::time::UNIX_EPOCH;

pub(super) fn properties(path: &Path) -> Result<Outcome, RpcError> {
    let meta = path.symlink_metadata().map_err(|_| {
        RpcError::new(tr(
            "Could not read file properties",
            "Не удалось прочитать свойства файла",
        ))
    })?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(Value::Null, |v| Value::Integer(v.as_secs().to_string()));
    Ok(Outcome::PushView(View::Detail {
        id: "properties".into(),
        title: tr("Properties", "Свойства").into(),
        fields: vec![
            (
                tr("Path", "Путь").into(),
                Value::Text(path.display().to_string()),
            ),
            (
                tr("Bytes", "Байты").into(),
                Value::Integer(meta.len().to_string()),
            ),
            (
                tr("Modified (Unix seconds)", "Изменён (секунды Unix)").into(),
                modified,
            ),
        ],
        actions: vec![],
    }))
}

impl From<Hit> for SearchResult {
    fn from(hit: Hit) -> Self {
        let path = hit.path;
        // Keep 16-item frames bounded even with long UTF-16 paths and JSON escapes.
        let mut subtitle = path.display().to_string();
        if subtitle.len() > 2_048 {
            let start = subtitle.ceil_char_boundary(subtitle.len() - 2_048);
            subtitle.replace_range(..start, "…");
        }
        Self {
            id: hit.id.to_string(),
            title: path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned(),
            subtitle,
            icon: if hit.folder { Icon::Folder } else { Icon::File },
            score: hit.score,
            actions: vec![
                Action::new("open", tr("Open", "Открыть")),
                Action::new("reveal", tr("Show in folder", "Показать в папке")),
                Action::new("copy", tr("Copy path", "Скопировать путь")),
                Action::new("properties", tr("Properties", "Свойства")),
            ],
            metadata: None,
            group: None,
        }
    }
}
