//! Opt-in, local clipboard history.
mod history;
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(target_os = "linux", path = "linux/mod.rs")]
mod listener;
mod recording;
#[cfg(any(test, target_os = "linux"))]
#[path = "linux/identity.rs"]
mod x11_identity;

use history::Options;
use recording::Recording;
use ruri_plugin_sdk::{Method, Outcome, Output, Plugin, RpcError, Search, Settings, tr};
use std::sync::{Arc, Mutex};

struct Session {
    data: Arc<Mutex<Recording>>,
    listener: Result<Option<listener::Listener>, RpcError>,
}

impl Session {
    fn new(settings: Settings) -> Result<Self, RpcError> {
        let options = Arc::new(Options::from(&settings));
        let data = Arc::new(Mutex::new(Recording::load(options.clone())?));
        let listener = if options.record {
            listener::Listener::start(options, data.clone()).map(Some)
        } else {
            Ok(None)
        };
        Ok(Self { data, listener })
    }

    fn warning(&self) -> Option<String> {
        #[cfg(target_os = "linux")]
        if matches!(&self.listener, Ok(Some(l)) if l.stopped()) {
            return Some(
                tr(
                    "Recording stopped. Check XFixes or wl-paste --watch support.",
                    "Запись остановлена. Проверьте поддержку XFixes или wl-paste --watch.",
                )
                .into(),
            );
        }
        self.listener.as_ref().err().map(|e| e.message.clone())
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
        f: impl FnOnce(&mut Recording, &Session) -> Result<T, RpcError> + Send + 'static,
    ) -> Result<T, RpcError> {
        let session = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let guard = session.lock().map_err(|_| unavailable())?;
            let session = guard.as_ref().ok_or_else(unavailable)?;
            let mut recording = session.data.lock().map_err(|_| unavailable())?;
            recording.expire()?;
            f(&mut recording, session)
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
        let (hits, warning) = self
            .with_data(move |data, session| Ok((data.search(search)?, session.warning())))
            .await?;
        if !hits.is_empty() {
            output.send(hits).await?;
        } else if warning.is_none() {
            return Ok(Outcome::Notification(
                tr(
                    "No matching clipboard items",
                    "В истории буфера обмена ничего не найдено",
                )
                .into(),
            ));
        }
        Ok(warning.map_or(Outcome::None, Outcome::Notification))
    }

    async fn invoke(&self, method: Method) -> Result<Outcome, RpcError> {
        self.with_data(move |data, _| data.invoke(method)).await
    }

    async fn shutdown(&self) {
        if let Ok(mut state) = self.0.lock() {
            *state = None;
        }
    }
}

/// Serve a single isolated clipboard worker.
pub fn run() -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == "clipboard-relay")
    {
        return listener::relay();
    }
    ruri_plugin_sdk::run(Clipboard::default())
}

ruri_plugin_sdk::export_plugin!(run, "../manifest.json");

#[cfg(test)]
#[path = "../tests/history/mod.rs"]
mod tests;
