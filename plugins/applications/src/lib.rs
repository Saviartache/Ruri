//! Application launcher.
mod settings;
#[cfg(test)]
#[path = "../tests/settings/mod.rs"]
mod tests;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use notify::{Config, RecommendedWatcher, RecursiveMode, Watcher};
use ruri_app_catalog::Applications;
use ruri_plugin_sdk::{
    HostOperation, Language, Method, NativePath, Outcome, Output, Plugin, RpcError, Search,
    SearchResult, Settings, Value, View, language, tr,
};
use settings::Options;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(unix)]
use unix::Service;
#[cfg(windows)]
use windows::Service;

#[cfg(not(target_os = "macos"))]
pub fn run() -> std::io::Result<()> {
    ruri_plugin_sdk::run(Launcher::default())
}

#[cfg(target_os = "macos")]
pub use unix::macos::run;

ruri_plugin_sdk::export_plugin!(run, "../manifest.json");

#[derive(Default)]
struct Launcher(Arc<Mutex<Option<State>>>);

struct State {
    options: Options,
    apps: Applications,
    dirty: Arc<AtomicBool>,
    watcher: Option<RecommendedWatcher>,
    service: Result<Option<Service>, RpcError>,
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
            let mode = if cfg!(target_os = "linux") {
                RecursiveMode::NonRecursive
            } else {
                RecursiveMode::Recursive
            };
            for root in &options.roots {
                watcher.watch(root, mode)?;
            }
            Ok(watcher)
        })
        .ok();
        let apps = Applications::collect(options.roots.iter().cloned(), &options.rules);
        let service = Service::start(&options);
        // The Windows service also owns shortcut registration. On Unix an
        // unavailable Auto Quit backend must not disable search or launch.
        #[cfg(windows)]
        if let Err(error) = &service {
            return Err(error.clone());
        }
        Ok(Self {
            service,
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
                Ok(Outcome::Notification(
                    tr("Applications refreshed", "Список приложений обновлён").into(),
                ))
            }
            Method::CommandExecute(call) if call.action_id == "auto_quit" => {
                if let Err(error) = &self.service {
                    return Err(error.clone());
                }
                Ok(Outcome::PushView(rules(&self.options)))
            }
            #[cfg(unix)]
            Method::CommandExecute(call) if call.action_id == "uninstall" => unix::uninstall(),
            #[cfg(unix)]
            Method::CommandExecute(call) if call.action_id.starts_with("shortcut.") => {
                unix::shortcut(&self.options, &call.action_id)
            }
            #[cfg(windows)]
            Method::CommandExecute(call) if call.action_id == "uninstall" => {
                open::that("ms-settings:appsfeatures").map_err(|_| {
                    RpcError::new(tr(
                        "Cannot open Installed apps",
                        "Не удалось открыть список установленных приложений",
                    ))
                })?;
                Ok(Outcome::None)
            }
            Method::ActionExecute(call) => {
                let path = call
                    .result_id
                    .as_deref()
                    .and_then(|id| self.apps.resolve(id))
                    .ok_or_else(|| {
                        RpcError::new(tr(
                            "This application is no longer available",
                            "Это приложение больше недоступно",
                        ))
                    })?;
                let op = match call.action_id.as_str() {
                    #[cfg(target_os = "linux")]
                    "open" => return ruri_app_catalog::launch(path),
                    #[cfg(not(target_os = "linux"))]
                    "open" => HostOperation::OpenPath(NativePath::from_path(path)),
                    "reveal" => HostOperation::RevealPath(NativePath::from_path(path)),
                    "copy" => HostOperation::Copy(path.display().to_string()),
                    _ => {
                        return Err(RpcError::new(tr(
                            "Unknown application action",
                            "Неизвестное действие с приложением",
                        )));
                    }
                };
                Ok(Outcome::HostOperation(op))
            }
            _ => Err(RpcError::new(tr(
                "Unsupported application command",
                "Команда для приложения не поддерживается",
            ))),
        }
    }
}

fn rules(opts: &Options) -> View {
    let status = match (opts.minutes, language()) {
        (0, _) => tr("Off", "Отключено").into(),
        (minutes, Language::Ru) => format!("Через {minutes} мин"),
        (minutes, _) => format!("After {minutes} minutes"),
    };
    let action = match opts.action.as_str() {
        "Activate" => tr("Activate", "Активировать"),
        "Launch" => tr("Launch", "Запустить"),
        "Toggle visibility" => tr("Toggle visibility", "Показать или скрыть"),
        other => other,
    };
    let paths = opts
        .executables
        .iter()
        .map(|p| p.display().to_string())
        .collect();
    View::Detail {
        id: "rules".into(),
        title: tr("Auto Quit", "Автозакрытие").into(),
        fields: vec![
            (
                tr("Close inactive windows", "Закрывать неактивные окна").into(),
                Value::Text(status),
            ),
            (tr("Applications", "Приложения").into(), Value::List(paths)),
            (
                tr("Edit rules", "Изменить правила").into(),
                Value::Text(
                    tr(
                        "Settings → Plugins → Applications",
                        "Настройки → Плагины → Приложения",
                    )
                    .into(),
                ),
            ),
            (
                tr("Launch shortcuts", "Сочетания клавиш для запуска").into(),
                Value::Text(format!("{} · {action}", opts.shortcuts.len())),
            ),
        ],
        actions: vec![],
    }
}

fn not_ready() -> RpcError {
    RpcError::new(tr("Not ready", "Плагин ещё не готов"))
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
                .map_err(|_| RpcError::new(tr("Launcher unavailable", "Запуск недоступен")))?;
            op(&mut slot)
        })
        .await
        .map_err(|_| {
            RpcError::new(tr(
                "Application worker interrupted",
                "Работа плагина приложений прервана",
            ))
        })?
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
                let state = slot.as_mut().ok_or_else(not_ready)?;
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
                tr(
                    "Use Refresh Applications to update the catalogue",
                    "Для обновления каталога выберите «Обновить список приложений»",
                )
                .into(),
            ));
        }
        Ok(Outcome::None)
    }

    async fn invoke(&self, method: Method) -> Result<Outcome, RpcError> {
        self.blocking(move |slot| slot.as_mut().ok_or_else(not_ready)?.invoke(method))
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
                tr(
                    "Application shutdown failed",
                    "Ошибка завершения работы плагина приложений"
                )
            );
        }
    }
}
