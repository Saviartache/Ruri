//! Opt-in Windows clipboard history.
mod history;
#[cfg(windows)]
mod listener;
mod recording;

use history::Options;
use recording::Recording;
use ruri_plugin_sdk::{Method, Outcome, Output, Plugin, RpcError, Search, Settings, tr};
use std::sync::{Arc, Mutex};

struct Session {
    data: Arc<Mutex<Recording>>,
    #[cfg(windows)]
    _listener: Option<listener::Listener>,
}

impl Session {
    fn new(settings: Settings) -> Result<Self, RpcError> {
        let options = Arc::new(Options::from(&settings));
        let data = Arc::new(Mutex::new(Recording::load(options.clone())?));
        #[cfg(windows)]
        let listener = if options.record {
            Some(listener::Listener::start(options, data.clone())?)
        } else {
            None
        };
        Ok(Self {
            data,
            #[cfg(windows)]
            _listener: listener,
        })
    }
}

#[derive(Default)]
struct Clipboard(Arc<Mutex<Option<Session>>>);

fn unavailable() -> RpcError {
    RpcError::new(tr(
        "Clipboard history is unavailable",
        "История буфера обмена недоступна",
    ))
}

impl Clipboard {
    async fn with_data<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Recording) -> Result<T, RpcError> + Send + 'static,
    ) -> Result<T, RpcError> {
        let session = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let guard = session.lock().map_err(|_| unavailable())?;
            let session = guard.as_ref().ok_or_else(unavailable)?;
            let mut recording = session.data.lock().map_err(|_| unavailable())?;
            recording.expire()?;
            f(&mut recording)
        })
        .await
        .map_err(|_| unavailable())?
    }
}

impl Plugin for Clipboard {
    async fn initialize(&self, settings: Settings) -> Result<(), RpcError> {
        let state = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut session = state.lock().map_err(|_| unavailable())?;
            *session = None;
            *session = Some(Session::new(settings)?);
            Ok(())
        })
        .await
        .map_err(|_| unavailable())?
    }

    async fn search(&self, search: Search, output: Output) -> Result<Outcome, RpcError> {
        let hits = self.with_data(move |data| data.search(search)).await?;
        if hits.is_empty() {
            return Ok(Outcome::Notification(
                tr(
                    "No matching clipboard items",
                    "В истории буфера обмена ничего не найдено",
                )
                .into(),
            ));
        }
        output.send(hits).await?;
        Ok(Outcome::None)
    }

    async fn invoke(&self, method: Method) -> Result<Outcome, RpcError> {
        self.with_data(move |data| data.invoke(method)).await
    }

    async fn shutdown(&self) {
        if let Ok(mut state) = self.0.lock() {
            *state = None;
        }
    }
}

/// Serve a single isolated Windows DLL worker.
pub fn run() -> std::io::Result<()> {
    ruri_plugin_sdk::run(Clipboard::default())
}

ruri_plugin_sdk::export_plugin!(run, "../manifest.json");

#[cfg(test)]
#[path = "../tests/history/mod.rs"]
mod tests;
