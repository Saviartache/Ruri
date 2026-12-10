use super::pending::Pending;
use super::process::Process;
use super::{Call, Event, Fault, failed};
use crate::Plugin;
use ruri_protocol::{Lifecycle, tr};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::sync::{Notify, Semaphore, mpsc};
use tokio::time::{Instant, sleep_until, timeout};

struct Worker {
    plugin: Plugin,
    input: mpsc::Receiver<Call>,
    output: mpsc::Sender<Event>,
    wake: Arc<Notify>,
}

pub(super) async fn serve(
    mut plugin: Plugin,
    input: mpsc::Receiver<Call>,
    output: mpsc::Sender<Event>,
    wake: Arc<Notify>,
    starts: Arc<Semaphore>,
) {
    let background = match plugin.manifest.id.as_str() {
        "ruri.clipboard" => Some("record"),
        "ruri.calendar" => Some("prompt"),
        _ => None,
    };
    if let Some(key) = background
        && !plugin.settings.get(key).is_some_and(|s| s == "true")
    {
        plugin.manifest.lifecycle = Lifecycle::IdleTimeout;
    }
    let mut warm = matches!(plugin.manifest.lifecycle, Lifecycle::Persistent);
    let mut worker = Worker {
        plugin,
        input,
        output,
        wake,
    };
    let mut retry_at = Instant::now();
    while !worker.input.is_closed() {
        let first = if warm {
            warm = false;
            None
        } else {
            let Some(call) = worker.input.recv().await else {
                break;
            };
            if call.ticket.cancelled.load(Ordering::Acquire) {
                continue;
            }
            if Instant::now() < retry_at {
                worker
                    .fail(
                        call.request.id,
                        tr("Plugin restart throttled", "Перезапуск плагина отложен"),
                    )
                    .await;
                continue;
            }
            Some(call)
        };
        if worker.session(first, &starts).await.is_err() {
            retry_at = Instant::now() + Duration::from_secs(2);
        }
    }
}

impl Worker {
    async fn fail(&self, id: u64, message: Fault) {
        if !self.input.is_closed() {
            failed(&self.output, &self.plugin.manifest.id, id, message).await;
        }
    }

    async fn session(&mut self, first: Option<Call>, starts: &Semaphore) -> Result<(), Fault> {
        let Ok(start) = starts.acquire().await else {
            return Ok(());
        };
        if self.input.is_closed()
            || first
                .as_ref()
                .is_some_and(|c| c.ticket.cancelled.load(Ordering::Acquire))
        {
            return Ok(());
        }
        let id = first.as_ref().map_or(0, |c| c.request.id);
        let mut process = match Process::spawn(&self.plugin) {
            Ok(process) => process,
            Err(message) => {
                self.fail(id, message).await;
                return Err(message);
            }
        };
        let handshake = process.initialize(&self.plugin).await;
        drop(start);
        let mut pending = Pending::default();
        let status = match handshake {
            Ok(()) => self.drive(&mut process, &mut pending, first).await,
            Err(message) => Err(message),
        };
        if let Err(message) = status {
            let ids = pending.ids();
            if ids.is_empty() {
                self.fail(if handshake.is_err() { id } else { 0 }, message)
                    .await;
            }
            for id in ids {
                self.fail(id, message).await;
            }
        }
        // A non-reading process will be forcibly reaped by stop().
        let _ = pending.cancel(&process, true);
        process.stop().await;
        status
    }

    async fn drive(
        &mut self,
        process: &mut Process,
        pending: &mut Pending,
        first: Option<Call>,
    ) -> Result<(), Fault> {
        if self.input.is_closed() {
            return Ok(());
        }
        if let Some(first) = first {
            pending.start(process, first)?;
        }
        let idle = matches!(self.plugin.manifest.lifecycle, Lifecycle::IdleTimeout);
        while !self.input.is_closed() {
            pending.cancel(process, false)?;
            let deadline = pending.deadline();
            let at = deadline.unwrap_or_else(|| Instant::now() + Duration::from_secs(60));
            tokio::select! {
                _ = self.wake.notified() => {}
                _ = sleep_until(at), if deadline.is_some() || idle => {
                    if deadline.is_some() {
                        return Err(tr("Plugin request timed out", "Плагин не ответил вовремя"));
                    }
                    return Ok(());
                }
                call = self.input.recv() => {
                    let Some(call) = call else { break };
                    pending.start(process, call)?;
                }
                response = process.receive() => {
                    let response = response?;
                    if pending.accept(&response, &self.plugin)? {
                        let event = Event::Message {
                            plugin: self.plugin.manifest.id.clone(),
                            response,
                        };
                        timeout(Duration::from_secs(1), self.output.send(event))
                            .await
                            .map_err(|_| tr("Host event queue full", "Очередь событий Ruri заполнена"))?
                            .map_err(|_| tr("Host disconnected", "Соединение с Ruri потеряно"))?;
                    }
                }
            }
        }
        Ok(())
    }
}
