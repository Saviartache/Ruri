//! Calendar events and conference links.
mod actions;
mod conference;
mod ics;
mod reminders;
mod schedule;

use ruri_plugin_sdk::{Method, Outcome, Output, Plugin, RpcError, Search, Settings, tr};
use schedule::Schedule;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Calendar {
    schedule: Mutex<Option<Arc<Mutex<Schedule>>>>,
    prompts: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

fn unavailable() -> RpcError {
    RpcError::new(tr("Calendar unavailable", "Календарь недоступен"))
}

impl Calendar {
    async fn operation<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Schedule) -> Result<T, RpcError> + Send + 'static,
    ) -> Result<T, RpcError> {
        let schedule = self
            .schedule
            .lock()
            .map_err(|_| unavailable())?
            .clone()
            .ok_or_else(unavailable)?;
        tokio::task::spawn_blocking(move || {
            let mut data = schedule.lock().map_err(|_| unavailable())?;
            f(&mut data)
        })
        .await
        .map_err(|_| unavailable())?
    }
}

impl Plugin for Calendar {
    async fn initialize(&self, settings: Settings) -> Result<(), RpcError> {
        self.shutdown().await;
        let prompt = settings.get("prompt").is_some_and(|v| v == "true")
            && settings
                .get("sources")
                .is_some_and(|v| !v.trim().is_empty());
        let schedule = Arc::new(Mutex::new(Schedule::new(settings)));
        if prompt {
            let task = tokio::spawn(reminders::run(schedule.clone()));
            *self.prompts.lock().map_err(|_| unavailable())? = Some(task);
        }
        *self.schedule.lock().map_err(|_| unavailable())? = Some(schedule);
        Ok(())
    }

    async fn search(&self, search: Search, output: Output) -> Result<Outcome, RpcError> {
        let items = self.operation(move |data| data.search(search)).await?;
        let empty = items.is_empty();
        if !empty {
            output.send(items).await?;
        }
        #[cfg(target_os = "linux")]
        if self.prompts.lock().map_err(|_| unavailable())?.is_some() && !reminders::available() {
            return Ok(Outcome::Notification(
                tr(
                    "Meeting prompts require Zenity or KDialog and timeout",
                    "Для напоминаний нужны Zenity или KDialog с утилитой timeout",
                )
                .into(),
            ));
        }
        if empty {
            return Ok(Outcome::Notification(
                tr("No upcoming events found", "Ближайших событий не найдено").into(),
            ));
        }
        Ok(Outcome::None)
    }

    async fn invoke(&self, method: Method) -> Result<Outcome, RpcError> {
        let (Method::CommandExecute(call) | Method::ActionExecute(call)) = method else {
            return Err(RpcError::new(tr(
                "Unsupported calendar operation",
                "Календарь не поддерживает эту операцию",
            )));
        };
        self.operation(move |data| data.invoke(call)).await
    }

    async fn shutdown(&self) {
        if let Ok(mut slot) = self.prompts.lock()
            && let Some(task) = slot.take()
        {
            task.abort();
        }
    }
}

/// Serve a single isolated calendar worker.
pub fn run() -> std::io::Result<()> {
    ruri_plugin_sdk::run(Calendar::default())
}

ruri_plugin_sdk::export_plugin!(run, "../manifest.json");

#[cfg(test)]
#[path = "../tests/calendar/mod.rs"]
mod tests;
