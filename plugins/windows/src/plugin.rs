use crate::geometry::Options;
use crate::layouts::{self, Catalog, Entry, storage};
use crate::native::{Desktop, Manager};
use ruri_plugin_sdk::{
    Action, HostOperation, Icon, Invocation, Method, Outcome, Output, Plugin, RpcError, Search,
    SearchResult, Settings, View,
};
use std::sync::{Arc, Mutex};

mod forms;

#[derive(Default)]
pub(super) struct Windows(Arc<Mutex<Manager>>);

impl Plugin for Windows {
    async fn initialize(&self, settings: Settings) -> Result<(), RpcError> {
        let mut manager = self
            .0
            .lock()
            .map_err(|_| RpcError::new("Window manager unavailable"))?;
        manager.options = Options::from_settings(&settings);
        Ok(())
    }

    async fn search(&self, _: Search, _: Output) -> Result<Outcome, RpcError> {
        Ok(Outcome::None)
    }

    async fn invoke(&self, method: Method) -> Result<Outcome, RpcError> {
        let state = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut manager = state
                .lock()
                .map_err(|_| RpcError::new("Window manager unavailable"))?;
            let desktop = Desktop::new(&manager)?;
            match method {
                Method::CommandExecute(call) => command(&mut manager, &desktop, call),
                Method::ActionExecute(call) => action(&mut manager, &desktop, call),
                _ => Err(RpcError::new("Unsupported window operation")),
            }
        })
        .await
        .map_err(|_| RpcError::new("Window operation interrupted"))?
    }

    async fn shutdown(&self) {}
}

fn command(
    manager: &mut Manager,
    desktop: &Desktop,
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
                    "Create a command or save a layout first".into(),
                ));
            }
            Ok(Outcome::PushView(list(items)))
        }
        "export" => {
            let text = serde_json::to_string(&storage::load()?)
                .map_err(|_| RpcError::new("Cannot export window layouts"))?;
            Ok(Outcome::HostOperation(HostOperation::Copy(text)))
        }
        id => desktop.run(manager, call.target_window, id),
    }
}

fn action(manager: &mut Manager, desktop: &Desktop, call: Invocation) -> Result<Outcome, RpcError> {
    let view = call.view_id.as_deref().unwrap_or_default();
    if call.action_id == "submit" && matches!(view, "move" | "resize") {
        let rect = forms::manual(desktop, &call)?;
        return desktop.manual(manager, call.target_window, rect);
    }
    let mut items = storage::load()?;
    let name = call.result_id.as_deref().unwrap_or_default();
    match (view, call.action_id.as_str()) {
        ("saved", "apply") => {
            let entry = items
                .get(name)
                .ok_or_else(|| RpcError::new("Entry no longer available"))?;
            return desktop.apply(manager, call.target_window, entry);
        }
        ("saved", "delete") if items.remove(name).is_some() => {}
        (_, "submit") => layouts::merge(&mut items, forms::read(desktop, view, &call.values)?)?,
        _ => return Err(RpcError::new("Unknown layout action")),
    }
    storage::save(&items)?;
    Ok(Outcome::ReplaceView(list(items)))
}

fn list(items: Catalog) -> View {
    let mut delete = Action::new("delete", "Delete saved entry");
    delete.confirm = true;
    View::List {
        id: "saved".into(),
        title: "Saved Commands & Layouts".into(),
        items: items
            .into_iter()
            .map(|(name, entry)| SearchResult {
                id: name.clone(),
                title: name,
                subtitle: match entry {
                    Entry::Command(r) => format!("Window · {}% × {}%", r.w / 100, r.h / 100),
                    Entry::Layout(slots) => format!("Layout · {} windows", slots.len()),
                },
                icon: Icon::Command,
                score: 1.0,
                actions: vec![Action::new("apply", "Apply"), delete.clone()],
                metadata: None,
                group: None,
            })
            .collect(),
        cursor: None,
    }
}
