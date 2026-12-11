//! Shell actions run only in response to an explicit command.
use ruri_plugin_sdk::{Method, Outcome, Output, Plugin, RpcError, Search, Settings, tr};

#[cfg(windows)]
mod native;
#[cfg(unix)]
mod unix;

struct System;

pub fn run() -> std::io::Result<()> {
    ruri_plugin_sdk::run(System)
}

ruri_plugin_sdk::export_plugin!(run, "../manifest.json");

fn warning(command: &str) -> Option<&'static str> {
    match command {
        "logout" => Some(tr(
            "Sign out? Save your work first.",
            "Выйти из системы? Сначала сохраните результаты работы.",
        )),
        "empty" => Some(tr(
            "Permanently delete all items in the Recycle Bin?",
            "Безвозвратно удалить всё содержимое корзины?",
        )),
        "eject" => Some(tr(
            "Eject all available removable disks?",
            "Извлечь все доступные съёмные диски?",
        )),
        _ => None,
    }
}

async fn execute(method: Method) -> Result<Outcome, RpcError> {
    let call = match method {
        Method::CommandExecute(call) => {
            if let Some(message) = warning(&call.action_id) {
                return Ok(Outcome::RequestConfirmation {
                    message: message.into(),
                    action_id: call.action_id,
                });
            }
            call
        }
        Method::ActionExecute(call) if warning(&call.action_id).is_some() => call,
        _ => {
            return Err(RpcError::new(tr(
                "Unsupported system action",
                "Системное действие не поддерживается",
            )));
        }
    };
    #[cfg(windows)]
    return tokio::task::spawn_blocking(move || {
        native::dispatch(&call.action_id, call.target_window)
    })
    .await
    .map_err(|_| interrupted())?;
    #[cfg(unix)]
    return unix::dispatch(&call.action_id, call.target_window).await;
}

fn interrupted() -> RpcError {
    RpcError::new(tr(
        "System action interrupted",
        "Системное действие прервано",
    ))
}

impl Plugin for System {
    async fn initialize(&self, _: Settings) -> Result<(), RpcError> {
        Ok(())
    }

    async fn search(&self, _: Search, _: Output) -> Result<Outcome, RpcError> {
        Ok(Outcome::None)
    }

    async fn invoke(&self, method: Method) -> Result<Outcome, RpcError> {
        execute(method).await
    }

    async fn shutdown(&self) {}
}

#[cfg(test)]
#[path = "../tests/actions/mod.rs"]
mod tests;
