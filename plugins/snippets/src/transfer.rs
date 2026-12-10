use crate::library::{Library, MAX_BYTES, Snippet};
use ruri_plugin_sdk::{RpcError, tr};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

pub(super) fn path(value: &str) -> Result<&Path, RpcError> {
    ruri_storage::import_path(value, "json").ok_or_else(|| {
        RpcError::new(tr(
            "Use an absolute .json path on a local drive",
            "Укажите полный путь к файлу .json на локальном диске",
        ))
    })
}

pub(super) fn read(path: &Path) -> Result<Vec<Snippet>, RpcError> {
    let invalid = || {
        RpcError::new(tr(
            "Choose a regular JSON file up to 4 MiB",
            "Выберите обычный файл JSON размером до 4 МиБ",
        ))
    };
    if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| invalid())?;
    if bytes.len() > MAX_BYTES {
        return Err(invalid());
    }
    let items = serde_json::from_slice::<Vec<Snippet>>(&bytes).map_err(|_| {
        RpcError::new(tr(
            "Expected a JSON array with name, keyword and text",
            "Ожидается массив JSON с полями name, keyword и text",
        ))
    })?;
    if items.is_empty() {
        return Err(RpcError::new(tr(
            "No snippets to import",
            "Нет сниппетов для импорта",
        )));
    }
    Ok(items)
}

pub(super) fn write(path: &Path, library: &Library) -> Result<(), RpcError> {
    let entries: Vec<_> = library.items.values().collect();
    let data = serde_json::to_vec(&entries).map_err(|_| {
        RpcError::new(tr(
            "Cannot encode snippets for export",
            "Не удалось подготовить сниппеты к экспорту",
        ))
    })?;
    let mut options = File::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|_| {
            RpcError::new(tr(
                "Choose a new file in a writable folder",
                "Укажите новый файл в доступной для записи папке",
            ))
        })?;
    if file.write_all(&data).and_then(|_| file.sync_all()).is_err() {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(RpcError::new(tr(
            "Failed to finish exporting snippets",
            "Не удалось завершить экспорт сниппетов",
        )));
    }
    Ok(())
}
