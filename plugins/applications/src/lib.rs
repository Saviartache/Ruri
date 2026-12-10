//! Windows application launcher.
mod settings;
#[cfg(test)]
#[path = "../tests/settings/mod.rs"]
mod tests;
#[cfg(windows)]
mod windows;

use notify::{Config, RecommendedWatcher, RecursiveMode, Watcher};
use ruri_app_catalog::Applications;
use ruri_plugin_sdk::{
    HostOperation, Method, NativePath, Outcome, Output, Plugin, RpcError, Search, SearchResult,
    Settings, Value, View,
};
use settings::Options;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub fn run() -> std::io::Result<()> {
    ruri_plugin_sdk::run(Launcher::default())
}

ruri_plugin_sdk::export_plugin!(run, "../manifest.json");

#[derive(Default)]
struct Launcher(Arc<Mutex<Option<State>>>);

struct State {
    options: Options,
    apps: Applications,
    dirty: Arc<AtomicBool>,
    watcher: Option<RecommendedWatcher>,
    #[cfg(windows)]
    _service: Option<windows::Service>,
}

impl State {
    fn new(options: Options) -> Result<Self, RpcError> {
        let dirty = Arc::new(AtomicBool::new(false));
        let flag = dirty.clone();
        let watcher = RecommendedWatcher::new(
            move |event: notify::Result<notify::Event>| {
                if !event.is_ok_and(|e| e.kind.is_access()) {
                    flag.store(true, Ordering::Release);
                }
            },
            Config::default().with_follow_symlinks(false),
        )
        .and_then(|mut watcher| {
            for root in &options.roots {
                watcher.watch(root, RecursiveMode::Recursive)?;
            }
            Ok(watcher)
        })
        .ok();
        let apps = Applications::collect(options.roots.iter().cloned(), &options.rules);
        Ok(Self {
            #[cfg(windows)]
            _service: windows::Service::start(&options)?,
            options,
            apps,
            dirty,
            watcher,
        })
    }

    fn rebuild(&mut self) {
        self.dirty.store(false, Ordering::Release);
        self.apps = Applications::collect(self.options.roots.iter().cloned(), &self.options.rules);
    }

    fn search(&mut self, query: &str, limit: usize) -> Vec<SearchResult> {
        if self.dirty.load(Ordering::Acquire) {
            self.rebuild();
        }
        if query.trim().is_empty() {
            return self.apps.first(limit);
        }
        let key = query.trim().to_lowercase();
        match self.options.aliases.get(&key) {
            Some(name) => self.apps.exact(name, limit),
            None => self.apps.search(query, limit),
        }
    }

    fn invoke(&mut self, method: Method) -> Result<Outcome, RpcError> {
        match method {
            Method::CommandExecute(call) if call.action_id == "refresh" => {
                self.rebuild();
                Ok(Outcome::Notification("Applications refreshed".into()))
            }
            Method::CommandExecute(call) if call.action_id == "auto_quit" => {
                let opts = &self.options;
                let status = if opts.minutes == 0 {
                    "Off".into()
                } else {
                    format!("After {} minutes", opts.minutes)
                };
                let paths = opts
                    .executables
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect();
                Ok(Outcome::PushView(View::Detail {
                    id: "rules".into(),
                    title: "Auto Quit".into(),
                    fields: vec![
                        ("Close inactive windows".into(), Value::Text(status)),
                        ("Applications".into(), Value::List(paths)),
                        (
                            "Edit rules".into(),
                            Value::Text("Settings → Plugins → Applications".into()),
                        ),
                        (
                            "Launch shortcuts".into(),
                            Value::Text(format!("{} · {}", opts.shortcuts.len(), opts.action)),
                        ),
                    ],
                    actions: vec![],
                }))
            }
            #[cfg(windows)]
            Method::CommandExecute(call) if call.action_id == "uninstall" => {
                open::that("ms-settings:appsfeatures")
                    .map_err(|_| RpcError::new("Cannot open Installed apps"))?;
                Ok(Outcome::None)
            }
            Method::ActionExecute(call) => {
                let path = call
                    .result_id
                    .as_deref()
                    .and_then(|id| self.apps.resolve(id))
                    .ok_or_else(|| RpcError::new("This application is no longer available"))?;
                let op = match call.action_id.as_str() {
                    "open" => HostOperation::OpenPath(NativePath::from_path(path)),
                    "reveal" => HostOperation::RevealPath(NativePath::from_path(path)),
                    "copy" => HostOperation::Copy(path.display().to_string()),
                    _ => return Err(RpcError::new("Unknown application action")),
                };
                Ok(Outcome::HostOperation(op))
            }
            _ => Err(RpcError::new("Unsupported application command")),
        }
    }
}

impl Launcher {
    async fn blocking<T: Send + 'static>(
        &self,
        op: impl FnOnce(&mut Option<State>) -> Result<T, RpcError> + Send + 'static,
    ) -> Result<T, RpcError> {
        let state = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut slot = state
                .lock()
                .map_err(|_| RpcError::new("Launcher unavailable"))?;
            op(&mut slot)
        })
        .await
        .map_err(|_| RpcError::new("Application worker interrupted"))?
    }
}

impl Plugin for Launcher {
    async fn initialize(&self, settings: Settings) -> Result<(), RpcError> {
        self.blocking(move |slot| {
            *slot = None;
            *slot = Some(State::new(Options::parse(&settings)?)?);
            Ok(())
        })
        .await
    }

    async fn search(&self, search: Search, output: Output) -> Result<Outcome, RpcError> {
        let (items, watching) = self
            .blocking(move |slot| {
                let state = slot.as_mut().ok_or_else(|| RpcError::new("Not ready"))?;
                Ok((
                    state.search(&search.query, search.limit),
                    state.watcher.is_some(),
                ))
            })
            .await?;
        let mut iter = items.into_iter();
        while !output.cancelled() && iter.len() != 0 {
            output.send(iter.by_ref().take(16).collect()).await?;
        }
        if !watching {
            return Ok(Outcome::Notification(
                "Use Refresh Applications to update the catalogue".into(),
            ));
        }
        Ok(Outcome::None)
    }

    async fn invoke(&self, method: Method) -> Result<Outcome, RpcError> {
        self.blocking(move |slot| {
            slot.as_mut()
                .ok_or_else(|| RpcError::new("Not ready"))?
                .invoke(method)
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
            eprintln!("Application shutdown failed");
        }
    }
}
