use crate::interrupted;
use ruri_plugin_sdk::{Outcome, RpcError, tr};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use tokio::time::timeout;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

pub(super) async fn dispatch(id: &str, handle: Option<u64>) -> Result<Outcome, RpcError> {
    if id == "hide_others" {
        ruri_windows::desktop_action(id, handle).await?;
    } else {
        #[cfg(target_os = "macos")]
        macos::perform(id).await?;
        #[cfg(target_os = "linux")]
        linux::perform(id).await?;
    }
    Ok(Outcome::None)
}

fn unavailable() -> RpcError {
    RpcError::new(tr(
        "The desktop does not support this command or access was denied",
        "Среда рабочего стола не поддерживает эту команду или доступ запрещён",
    ))
}

fn command(program: &str, args: &[&str]) -> Command {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

async fn run(program: &str, args: &[&str]) -> Result<(), RpcError> {
    let mut command = command(program, args);
    let status = timeout(Duration::from_secs(10), command.kill_on_drop(true).status())
        .await
        .map_err(|_| interrupted())?
        .map_err(|_| unavailable())?;
    status.success().then_some(()).ok_or_else(unavailable)
}
