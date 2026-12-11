//! Window management with a shared grid and native platform backends.

mod geometry;
mod layouts;
mod native;
mod plugin;

pub fn run() -> std::io::Result<()> {
    ruri_plugin_sdk::run(plugin::Windows::default())
}

/// Share the same desktop snapshot and window filters with System Actions.
#[cfg(unix)]
pub async fn desktop_action(
    id: &str,
    handle: Option<u64>,
) -> Result<(), ruri_plugin_sdk::RpcError> {
    use ruri_plugin_sdk::{RpcError, tr};

    #[cfg(target_os = "macos")]
    let screens = native::Desktop::screens()?;
    let id = id.to_owned();
    tokio::task::spawn_blocking(move || {
        let manager = native::Manager::default();
        #[cfg(target_os = "linux")]
        let desktop = native::Desktop::new(&manager)?;
        #[cfg(target_os = "macos")]
        let desktop = native::Desktop::new(&manager, screens);
        match id.as_str() {
            "hide_others" => desktop.minimize_others(handle),
            #[cfg(target_os = "linux")]
            "previous_desktop" | "next_desktop" => desktop.switch_workspace(id == "next_desktop"),
            _ => Err(RpcError::new(tr(
                "Invalid desktop command",
                "Неверная команда рабочего стола",
            ))),
        }
    })
    .await
    .map_err(|_| RpcError::new(tr("Desktop unavailable", "Рабочий стол недоступен")))?
}

ruri_plugin_sdk::export_plugin!(run, "../manifest.json");

#[cfg(test)]
#[path = "../tests/commands/mod.rs"]
mod tests;
