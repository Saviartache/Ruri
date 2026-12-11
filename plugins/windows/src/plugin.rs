use crate::geometry::Options;
use crate::layouts::{self, Catalog, Entry, storage};
use crate::native::{Desktop, Manager};
use ruri_plugin_sdk::{
    Action, HostOperation, Icon, Invocation, Language, Method, Outcome, Output, Plugin, RpcError,
    Search, SearchResult, Settings, View, language, tr,
};
use std::sync::{Arc, Mutex};

mod forms;

#[derive(Default)]
pub(super) struct Windows(Arc<Mutex<Manager>>);

fn unavailable() -> RpcError {
    RpcError::new(tr(
        "Window manager unavailable",
        "Управление окнами недоступно",
    ))
}

impl Plugin for Windows {
    async fn initialize(&self, settings: Settings) -> Result<(), RpcError> {
        let mut manager = self.0.lock().map_err(|_| unavailable())?;
        manager.options = Options::from_settings(&settings);
        Ok(())
    }

    async fn search(&self, _: Search, _: Output) -> Result<Outcome, RpcError> {
        Ok(Outcome::None)
    }

    async fn invoke(&self, method: Method) -> Result<Outcome, RpcError> {
        let state = self.0.clone();
        let needs_display = match &method {
            Method::CommandExecute(call) => !matches!(
                call.action_id.as_str(),
                "create" | "capture" | "import" | "saved" | "export"
            ),
            Method::ActionExecute(call) => {
                call.action_id == "apply"
                    || matches!(call.view_id.as_deref(), Some("capture" | "move" | "resize"))
            }
            _ => false,
        };
        #[cfg(target_os = "macos")]
        let screens = needs_display.then(Desktop::screens).transpose()?;
        tokio::task::spawn_blocking(move || {
            let mut manager = state.lock().map_err(|_| unavailable())?;
            #[cfg(target_os = "macos")]
            let desktop = screens.map(|screens| Desktop::new(&manager, screens));
            #[cfg(not(target_os = "macos"))]
            let desktop = needs_display.then(|| Desktop::new(&manager)).transpose()?;
            match method {
                Method::CommandExecute(call) => command(&mut manager, desktop.as_ref(), call),
                Method::ActionExecute(call) => action(&mut manager, desktop.as_ref(), call),
                _ => Err(RpcError::new(tr(
                    "Unsupported window operation",
                    "Операция с окном не поддерживается",
                ))),
            }
        })
        .await
        .map_err(|_| {
            RpcError::new(tr(
                "Window operation interrupted",
                "Операция с окном прервана",
            ))
        })?
    }

    async fn shutdown(&self) {}
}

fn command(
    manager: &mut Manager,
    desktop: Option<&Desktop>,
    call: Invocation,
) -> Result<Outcome, RpcError> {
    match call.action_id.as_str() {
        "create" | "capture" | "layout" | "import" | "move" | "resize" => {
            forms::open(desktop, call)
        }
        "saved" => {
            let items = storage::load()?;
            if items.is_empty() {
                return Ok(Outcome::Notification(
                    tr(
                        "Create a command or save a layout first",
                        "Сначала создайте команду или сохраните макет",
                    )
                    .into(),
                ));
            }
            Ok(Outcome::PushView(list(items)))
        }
        "export" => {
            let text = serde_json::to_string(&storage::load()?).map_err(|_| {
                RpcError::new(tr(
                    "Cannot export window layouts",
                    "Не удалось экспортировать макеты окон",
                ))
            })?;
            Ok(Outcome::HostOperation(HostOperation::Copy(text)))
        }
        id => desktop
            .ok_or_else(unavailable)?
            .run(manager, call.target_window, id),
    }
}

fn action(
    manager: &mut Manager,
    desktop: Option<&Desktop>,
    call: Invocation,
) -> Result<Outcome, RpcError> {
    let view = call.view_id.as_deref().unwrap_or_default();
    if call.action_id == "submit" && matches!(view, "move" | "resize") {
        let desktop = desktop.ok_or_else(unavailable)?;
        let rect = forms::manual(desktop, &call)?;
        return desktop.manual(manager, call.target_window, rect);
    }
    let mut items = storage::load()?;
    let name = call.result_id.as_deref().unwrap_or_default();
    match (view, call.action_id.as_str()) {
        ("saved", "apply") => {
            let entry = items.get(name).ok_or_else(|| {
                RpcError::new(tr("Entry no longer available", "Запись больше недоступна"))
            })?;
            return desktop
                .ok_or_else(unavailable)?
                .apply(manager, call.target_window, entry);
        }
        ("saved", "delete") if items.remove(name).is_some() => {}
        (_, "submit") => layouts::merge(&mut items, forms::read(desktop, view, &call.values)?)?,
        _ => {
            return Err(RpcError::new(tr(
                "Unknown layout action",
                "Неизвестное действие с макетом",
            )));
        }
    }
    storage::save(&items)?;
    Ok(Outcome::ReplaceView(list(items)))
}

fn list(items: Catalog) -> View {
    let mut delete = Action::new(
        "delete",
        tr("Delete saved entry", "Удалить сохранённую запись"),
    );
    delete.confirm = true;
    View::List {
        id: "saved".into(),
        title: tr("Saved Commands & Layouts", "Сохранённые команды и макеты").into(),
        items: items
            .into_iter()
            .map(|(name, entry)| SearchResult {
                id: name.clone(),
                title: name,
                subtitle: match entry {
                    Entry::Command(r) => {
                        format!("{} · {}% × {}%", tr("Window", "Окно"), r.w / 100, r.h / 100)
                    }
                    Entry::Layout(slots) if language() == Language::Ru => {
                        format!("Макет · окон: {}", slots.len())
                    }
                    Entry::Layout(slots) if slots.len() == 1 => "Layout · 1 window".into(),
                    Entry::Layout(slots) => format!("Layout · {} windows", slots.len()),
                },
                icon: Icon::Command,
                score: 1.0,
                actions: vec![
                    Action::new("apply", tr("Apply", "Применить")),
                    delete.clone(),
                ],
                metadata: None,
                group: None,
            })
            .collect(),
        cursor: None,
    }
}
