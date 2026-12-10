//! Windows text snippets.
mod forms;
mod library;
mod transfer;

use library::{Library, MAX_BYTES, Options};
use ruri_plugin_sdk::{Method, Outcome, Output, Plugin, RpcError, Search, Settings, tr};
use ruri_storage::PrivateFile;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Snippets(Arc<Mutex<(Library, Options)>>);

fn storage_error() -> RpcError {
    RpcError::new(tr(
        "Cannot open the snippet library",
        "Не удалось открыть библиотеку сниппетов",
    ))
}

impl Library {
    fn load() -> Result<Self, RpcError> {
        let Some(data) = PrivateFile::Snippets.load().map_err(|_| storage_error())? else {
            return Ok(Self::default());
        };
        let mut library: Self = serde_json::from_slice(&data).map_err(|_| storage_error())?;
        library.append(vec![])?;
        Ok(library)
    }

    fn commit(&mut self, updated: Self) -> Result<(), RpcError> {
        let bytes = serde_json::to_vec(&updated).map_err(|_| storage_error())?;
        if bytes.len() > MAX_BYTES {
            return Err(RpcError::new(tr(
                "Snippet library exceeds 4 MiB",
                "Размер библиотеки сниппетов превышает 4 МиБ",
            )));
        }
        PrivateFile::Snippets
            .save(&bytes)
            .map_err(|_| storage_error())?;
        *self = updated;
        Ok(())
    }

    fn invoke(&mut self, method: Method) -> Result<Outcome, RpcError> {
        let (Method::CommandExecute(call) | Method::ActionExecute(call)) = method else {
            return Err(RpcError::new(tr(
                "Unsupported operation",
                "Операция не поддерживается",
            )));
        };
        let key = call.result_id.as_deref().unwrap_or_default();
        let path = || transfer::path(call.values.get("path").map_or("", String::as_str));
        match call.action_id.as_str() {
            "create" => Ok(forms::editor(None)),
            "edit" => Ok(forms::editor(Some(self.resolve(key)?))),
            "save" => {
                let mut next = self.clone();
                match call.view_id.as_deref() {
                    Some("create") => {}
                    Some(id) if id.starts_with("edit:") => {
                        next.items.remove(&self.resolve(&id[5..])?.0);
                    }
                    _ => {
                        return Err(RpcError::new(tr(
                            "Missing snippet form",
                            "Форма сниппета не найдена",
                        )));
                    }
                }
                next.append(vec![forms::snippet(call.values)])?;
                self.commit(next)?;
                Ok(Outcome::RefreshSearch(
                    tr("Snippet saved", "Сниппет сохранён").into(),
                ))
            }
            "delete" => {
                let mut next = self.clone();
                next.items.remove(&self.resolve(key)?.0);
                self.commit(next)?;
                Ok(Outcome::RefreshSearch(
                    tr("Snippet deleted", "Сниппет удалён").into(),
                ))
            }
            "copy" | "paste" => self.activate(key, &call.action_id),
            "import" | "export" => Ok(forms::transfer(call.action_id == "export")),
            "read" => {
                let items = transfer::read(path()?)?;
                let count = items.len();
                let mut next = self.clone();
                next.append(items)?;
                self.commit(next)?;
                Ok(Outcome::RefreshSearch(format!(
                    "{} {count}",
                    tr("Snippets imported:", "Импортировано сниппетов:")
                )))
            }
            "write" => {
                transfer::write(path()?, self)?;
                Ok(Outcome::RefreshSearch(
                    tr("Snippets exported", "Сниппеты экспортированы").into(),
                ))
            }
            _ => Err(RpcError::new(tr(
                "Unknown snippet command",
                "Неизвестная команда для сниппетов",
            ))),
        }
    }
}

impl Plugin for Snippets {
    async fn initialize(&self, settings: Settings) -> Result<(), RpcError> {
        let library = tokio::task::spawn_blocking(Library::load)
            .await
            .map_err(|_| storage_error())??;
        *self.0.lock().map_err(|_| storage_error())? = (library, Options::from(&settings));
        Ok(())
    }

    async fn search(&self, search: Search, output: Output) -> Result<Outcome, RpcError> {
        let state = self.0.clone();
        let items = tokio::task::spawn_blocking(move || {
            let state = state.lock().map_err(|_| storage_error())?;
            Ok::<_, RpcError>(state.0.search(&search.query, search.limit, &state.1))
        })
        .await
        .map_err(|_| storage_error())??;
        if !items.is_empty() {
            output.send(items).await?;
        }
        Ok(Outcome::None)
    }

    async fn invoke(&self, method: Method) -> Result<Outcome, RpcError> {
        let state = self.0.clone();
        tokio::task::spawn_blocking(move || {
            state.lock().map_err(|_| storage_error())?.0.invoke(method)
        })
        .await
        .map_err(|_| storage_error())?
    }

    async fn shutdown(&self) {}
}

/// Serve a single isolated Windows DLL worker.
pub fn run() -> std::io::Result<()> {
    ruri_plugin_sdk::run(Snippets::default())
}

ruri_plugin_sdk::export_plugin!(run, "../manifest.json");

#[cfg(test)]
#[path = "../tests/library/mod.rs"]
mod tests;
