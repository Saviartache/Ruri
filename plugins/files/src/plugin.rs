use crate::index::Index;
use crate::policy::Policy;
use crate::worker::Worker;
use ruri_plugin_sdk::{
    HostOperation, Invocation, Method, NativePath, Outcome, Output, Plugin, RpcError, Search,
    SearchResult, Settings, tr,
};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

mod results;
mod search;

struct State {
    reader: Index,
    policy: Arc<Policy>,
    worker: Worker,
}

#[derive(Default)]
pub(crate) struct Files(Arc<Mutex<Option<State>>>);

impl State {
    fn new(settings: Settings) -> Result<Self, RpcError> {
        let project = ruri_storage::root()
            .and_then(fs::canonicalize)
            .map_err(|_| {
                RpcError::new(tr(
                    "Cannot access Ruri storage in Documents",
                    "Нет доступа к хранилищу Ruri в папке «Документы»",
                ))
            })?;
        let policy = Arc::new(Policy::from_settings(&settings, &project).map_err(RpcError::new)?);
        let cache = project.join("files");
        fs::create_dir_all(&cache).map_err(|_| {
            RpcError::new(tr(
                "Cannot create the index directory",
                "Не удалось создать папку индекса",
            ))
        })?;
        if cache.is_symlink() {
            return Err(RpcError::new(tr(
                "Invalid index directory",
                "Недопустимая папка индекса",
            )));
        }
        let path = cache.join("index-v1.sqlite");
        if path.is_symlink() {
            return Err(RpcError::new(tr(
                "Invalid index file",
                "Недопустимый файл индекса",
            )));
        }
        let db = Index::open(&path).map_err(index_error)?;
        db.configure(&policy.cache_key()).map_err(index_error)?;
        let reader = Index::reader(&path).map_err(index_error)?;
        let worker = Worker::start(db, policy.clone()).map_err(|_| {
            RpcError::new(tr(
                "Could not start the indexer",
                "Не удалось запустить индексацию",
            ))
        })?;
        Ok(Self {
            reader,
            policy,
            worker,
        })
    }

    fn action(&self, call: Invocation) -> Result<Outcome, RpcError> {
        let id = call.result_id.ok_or_else(|| {
            RpcError::new(tr("Missing file ID", "Отсутствует идентификатор файла"))
        })?;
        if id.starts_with("app:") {
            let snapshot = self.worker.updates.borrow();
            let path = snapshot.apps.resolve(&id).ok_or_else(|| {
                RpcError::new(tr(
                    "This application is no longer available",
                    "Это приложение больше недоступно",
                ))
            })?;
            #[cfg(target_os = "linux")]
            if call.action_id == "open" {
                return ruri_app_catalog::launch(path);
            }
            if call.action_id == "copy" {
                return Ok(Outcome::HostOperation(HostOperation::Copy(
                    path.display().to_string(),
                )));
            }
            return open(path, &call.action_id);
        }
        let id = id
            .parse()
            .map_err(|_| RpcError::new(tr("Invalid file ID", "Неверный идентификатор файла")))?;
        let path = self.reader.resolve(id).map_err(index_error)?;
        if !self.policy.allows(&path) || !path.exists() {
            return Err(RpcError::new(tr(
                "This file is no longer available",
                "Этот файл больше недоступен",
            )));
        }
        match call.action_id.as_str() {
            "copy" => {
                let text = path.into_os_string().into_string().map_err(|_| {
                    RpcError::new(tr(
                        "Path cannot be represented as text",
                        "Не удалось преобразовать путь в текст",
                    ))
                })?;
                Ok(Outcome::HostOperation(HostOperation::Copy(text)))
            }
            "properties" => results::properties(&path),
            action => open(&path, action),
        }
    }
}

fn open(path: &Path, action: &str) -> Result<Outcome, RpcError> {
    let op = match action {
        "open" => HostOperation::OpenPath(NativePath::from_path(path)),
        "reveal" => HostOperation::RevealPath(NativePath::from_path(path)),
        _ => {
            return Err(RpcError::new(tr(
                "Unknown file action",
                "Неизвестное действие с файлом",
            )));
        }
    };
    Ok(Outcome::HostOperation(op))
}

fn not_ready() -> RpcError {
    RpcError::new(tr("Not ready", "Плагин ещё не готов"))
}

fn index_error(_: rusqlite::Error) -> RpcError {
    RpcError::new(tr(
        "File index unavailable. Check storage and folder access.",
        "Индекс файлов недоступен. Проверьте хранилище и права доступа к папкам.",
    ))
}

impl Files {
    async fn blocking<T: Send + 'static>(
        &self,
        op: impl FnOnce(&mut Option<State>) -> Result<T, RpcError> + Send + 'static,
    ) -> Result<T, RpcError> {
        let state = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut slot = state.lock().map_err(|_| {
                RpcError::new(tr(
                    "File index worker failed",
                    "Сбой процесса индексации файлов",
                ))
            })?;
            op(&mut slot)
        })
        .await
        .map_err(|_| {
            RpcError::new(tr(
                "File index operation interrupted",
                "Операция с индексом файлов прервана",
            ))
        })?
    }
}

impl Plugin for Files {
    async fn initialize(&self, settings: Settings) -> Result<(), RpcError> {
        self.blocking(move |slot| {
            *slot = None;
            *slot = Some(State::new(settings)?);
            Ok(())
        })
        .await
    }

    async fn search(&self, search: Search, output: Output) -> Result<Outcome, RpcError> {
        let hits = self.lookup(search, &output).await?;
        let files = hits.files.into_iter().map(SearchResult::from);
        let mut results = hits.apps.into_iter().chain(files).peekable();
        while results.peek().is_some() && !output.cancelled() {
            output.send(results.by_ref().take(16).collect()).await?;
        }
        Ok(hits
            .warning
            .map_or(Outcome::None, |s| Outcome::Notification(s.into())))
    }

    async fn invoke(&self, method: Method) -> Result<Outcome, RpcError> {
        self.blocking(move |slot| {
            let state = slot.as_ref().ok_or_else(not_ready)?;
            match method {
                Method::ActionExecute(call) => state.action(call),
                Method::CommandExecute(call) if call.action_id == "reindex" => {
                    if state.policy.roots.is_empty() && !state.policy.applications {
                        return Err(RpcError::new(tr(
                            "Enable a search source in Files settings",
                            "Включите источник поиска в настройках плагина «Файлы»",
                        )));
                    }
                    state.worker.rebuild();
                    Ok(Outcome::Notification(
                        tr(
                            "File scan queued",
                            "Сканирование файлов поставлено в очередь",
                        )
                        .into(),
                    ))
                }
                Method::CommandExecute(call) if call.action_id == "cancel_scan" => {
                    state.worker.cancel_scan();
                    Ok(Outcome::Notification(
                        tr(
                            "Scan cancellation requested",
                            "Запрошена отмена сканирования",
                        )
                        .into(),
                    ))
                }
                _ => Err(RpcError::new(tr(
                    "Unsupported file operation",
                    "Операция с файлом не поддерживается",
                ))),
            }
        })
        .await
    }

    async fn shutdown(&self) {
        if self
            .blocking(|slot| {
                *slot = None;
                Ok(())
            })
            .await
            .is_err()
        {
            eprintln!(
                "{}",
                tr("Index shutdown failed", "Ошибка остановки индексации")
            );
        }
    }
}
