use crate::index::Index;
use crate::policy::Policy;
use crate::query::{self, Hit};
use crate::worker::Worker;
use ruri_plugin_sdk::{
    Action, HostOperation, Icon, Invocation, Method, NativePath, Outcome, Output, Plugin, RpcError,
    Search, SearchResult, Settings, Value, View,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

struct State {
    reader: Index,
    policy: Arc<Policy>,
    worker: Worker,
}

#[derive(Default)]
pub(crate) struct Files(Arc<Mutex<Option<State>>>);

fn cache_dir() -> Result<PathBuf, RpcError> {
    let path = dirs::cache_dir()
        .ok_or_else(|| RpcError::new("No local cache directory"))?
        .join("ruri/files");
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .recursive(true)
        .create(&path)
        .map_err(|_| RpcError::new("Cannot create the index directory"))?;
    if path.is_symlink() {
        return Err(RpcError::new("Invalid index directory"));
    }
    path.canonicalize()
        .map_err(|_| RpcError::new("Cannot access the index directory"))
}

impl State {
    fn new(settings: Settings) -> Result<Self, RpcError> {
        let cache = cache_dir()?;
        let roots = settings.get("roots").map_or("", String::as_str);
        let rules = settings.get("exclusions").map_or("", String::as_str);
        let policy = Arc::new(Policy::new(roots, rules, &cache).map_err(RpcError::new)?);
        let path = cache.join("index-v1.sqlite");
        if path.is_symlink() {
            return Err(RpcError::new("Invalid index file"));
        }
        let db = Index::open(&path).map_err(index_error)?;
        db.configure(&format!("{}:{roots}{rules}", roots.len()))
            .map_err(index_error)?;
        let reader = Index::reader(&path).map_err(index_error)?;
        let worker = Worker::start(db, policy.clone())
            .map_err(|_| RpcError::new("Could not start the indexer"))?;
        Ok(Self {
            reader,
            policy,
            worker,
        })
    }

    fn action(&self, call: Invocation) -> Result<Outcome, RpcError> {
        let id = call
            .result_id
            .and_then(|id| id.parse().ok())
            .ok_or_else(|| RpcError::new("Missing file ID"))?;
        let path = self.reader.resolve(id).map_err(index_error)?;
        if !self.policy.allows(&path) || !path.exists() {
            return Err(RpcError::new("This file is no longer available"));
        }
        let op = match call.action_id.as_str() {
            "open" => HostOperation::OpenPath(NativePath::from_path(&path)),
            "reveal" => HostOperation::RevealPath(NativePath::from_path(&path)),
            "copy" => HostOperation::Copy(
                path.to_str()
                    .ok_or_else(|| RpcError::new("Path cannot be represented as text"))?
                    .to_owned(),
            ),
            "properties" => return properties(&path),
            _ => return Err(RpcError::new("Unknown file action")),
        };
        Ok(Outcome::HostOperation(op))
    }
}

fn properties(path: &Path) -> Result<Outcome, RpcError> {
    let meta = path
        .symlink_metadata()
        .map_err(|_| RpcError::new("Could not read file properties"))?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(Value::Null, |v| Value::Integer(v.as_secs().to_string()));
    Ok(Outcome::PushView(View::Detail {
        id: "properties".into(),
        title: "Properties".into(),
        fields: vec![
            ("Path".into(), Value::Text(path.display().to_string())),
            ("Bytes".into(), Value::Integer(meta.len().to_string())),
            ("Modified (Unix seconds)".into(), modified),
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
                Action::new("open", "Open"),
                Action::new("reveal", "Show in folder"),
                Action::new("copy", "Copy path"),
                Action::new("properties", "Properties"),
            ],
            metadata: None,
            group: None,
        }
    }
}

fn index_error(_: rusqlite::Error) -> RpcError {
    RpcError::new("File index unavailable. Check storage and folder access.")
}

impl Files {
    async fn blocking<T: Send + 'static>(
        &self,
        op: impl FnOnce(&mut Option<State>) -> Result<T, RpcError> + Send + 'static,
    ) -> Result<T, RpcError> {
        let state = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut slot = state
                .lock()
                .map_err(|_| RpcError::new("File index worker failed"))?;
            op(&mut slot)
        })
        .await
        .map_err(|_| RpcError::new("File index operation interrupted"))?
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
        let cancel = output.clone();
        let (hits, warning) = self
            .blocking(move |slot| {
                let state = slot.as_mut().ok_or_else(|| RpcError::new("Not ready"))?;
                if cancel.cancelled() || state.policy.roots.is_empty() {
                    return Ok((Vec::new(), None));
                }
                let db = &mut state.reader.connection;
                db.progress_handler(1_000, Some(move || cancel.cancelled()))
                    .map_err(index_error)?;
                let hits = query::search(db, &search.query, search.limit);
                db.progress_handler(0, None::<fn() -> bool>)
                    .map_err(index_error)?;
                Ok((hits.map_err(index_error)?, state.worker.warning()))
            })
            .await?;
        let mut results = hits.into_iter().map(SearchResult::from).peekable();
        while results.peek().is_some() && !output.cancelled() {
            output.send(results.by_ref().take(16).collect()).await?;
        }
        Ok(warning.map_or(Outcome::None, |s| Outcome::Notification(s.into())))
    }

    async fn invoke(&self, method: Method) -> Result<Outcome, RpcError> {
        self.blocking(move |slot| {
            let state = slot.as_ref().ok_or_else(|| RpcError::new("Not ready"))?;
            match method {
                Method::ActionExecute(call) => state.action(call),
                Method::CommandExecute(call) if call.action_id == "reindex" => {
                    if state.policy.roots.is_empty() {
                        return Err(RpcError::new("Add folders in Files settings first"));
                    }
                    state.worker.rebuild();
                    Ok(Outcome::Notification("File scan queued".into()))
                }
                Method::CommandExecute(call) if call.action_id == "cancel_scan" => {
                    state.worker.cancel_scan();
                    Ok(Outcome::Notification("Scan cancellation requested".into()))
                }
                _ => Err(RpcError::new("Unsupported file operation")),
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
            eprintln!("Index shutdown failed");
        }
    }
}
