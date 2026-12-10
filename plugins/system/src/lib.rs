//! Windows shell actions run only in response to an explicit command.
use ruri_plugin_sdk::{Method, Outcome, Output, Plugin, RpcError, Search, Settings, tr};

#[cfg(windows)]
mod native;

struct System;

pub fn run() -> std::io::Result<()> {
    ruri_plugin_sdk::run(System)
}

ruri_plugin_sdk::export_plugin!(run, "../manifest.json");

fn warning(command: &str) -> Option<&'static str> {
    match command {
        "logout" => Some(tr(
            "Sign out of Windows? Save your work first.",
            "Выйти из Windows? Сначала сохраните результаты работы.",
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

fn execute(method: Method) -> Result<Outcome, RpcError> {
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
    return native::dispatch(&call.action_id, call.target_window);
    #[cfg(not(windows))]
    {
        let _ = call;
        Err(RpcError::new(tr(
            "System Actions requires Windows",
            "Для системных действий требуется Windows",
        )))
    }
}

impl Plugin for System {
    async fn initialize(&self, _: Settings) -> Result<(), RpcError> {
        Ok(())
    }

    async fn search(&self, _: Search, _: Output) -> Result<Outcome, RpcError> {
        Ok(Outcome::None)
    }

    async fn invoke(&self, method: Method) -> Result<Outcome, RpcError> {
        tokio::task::spawn_blocking(move || execute(method))
            .await
            .map_err(|_| {
                RpcError::new(tr(
                    "System action interrupted",
                    "Системное действие прервано",
                ))
            })?
    }

    async fn shutdown(&self) {}
}

#[cfg(test)]
#[path = "../tests/actions/mod.rs"]
mod tests;
