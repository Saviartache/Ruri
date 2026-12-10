//! Bounded, isolated plugin actors. Only the host assigns the source of an event.

mod pending;
mod process;
mod worker;

use crate::Plugin;
use ruri_protocol::{Method, Request, Response, tr};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, mpsc};
use tokio::task::JoinSet;
use tokio::time::timeout;

const CONTROL: u64 = 1 << 63;
const MAX_ACTIVE: usize = 4;
const MAX_TOTAL: usize = 16;
type Fault = &'static str;

/// Ordered messages from the desktop to the engine.
#[derive(Debug)]
pub enum Instruction {
    /// Application IDs must be unique, nonzero, and below 2^63.
    Call { plugin: String, request: Request },
    /// Cancel this request on every participating provider.
    Cancel(u64),
    /// Stop the previous generation before starting any replacement processes.
    Reload(Vec<Plugin>),
    /// Stop accepting work, reap all children and emit [`Event::Stopped`].
    Shutdown,
}

/// Validated host events. A failure with ID zero is a lifecycle diagnostic.
#[derive(Clone, Debug)]
pub enum Event {
    /// A response from a known process for one of its active requests.
    Message { plugin: String, response: Response },
    /// A request could not be dispatched or its provider failed.
    Failed {
        plugin: String,
        id: u64,
        message: String,
    },
    /// No more events will follow.
    Stopped,
}

struct Ticket {
    cancelled: Arc<AtomicBool>,
    _permit: OwnedSemaphorePermit,
}

struct Call {
    request: Request,
    ticket: Ticket,
}

struct Mailbox {
    input: mpsc::Sender<Call>,
    active: HashMap<u64, Weak<AtomicBool>>,
    wake: Arc<Notify>,
}

impl Mailbox {
    fn submit(&mut self, request: Request, slots: &Arc<Semaphore>) -> Result<(), Fault> {
        self.active.retain(|_, flag| flag.strong_count() > 0);
        let id = request.id;
        if id == 0 || id >= CONTROL || self.active.contains_key(&id) {
            return Err(tr(
                "Invalid or duplicate request ID",
                "Неверный или повторный идентификатор запроса",
            ));
        }
        if matches!(
            request.method,
            Method::Initialize { .. } | Method::Cancel { .. } | Method::Shutdown
        ) {
            return Err(tr(
                "Reserved lifecycle method",
                "Служебный метод недоступен",
            ));
        }
        if self.active.len() >= MAX_ACTIVE {
            return Err(tr("Plugin is busy", "Плагин занят"));
        }
        let ticket = Ticket {
            _permit: slots
                .clone()
                .try_acquire_owned()
                .map_err(|_| tr("Engine busy", "Обработчик запросов занят"))?,
            cancelled: Arc::new(AtomicBool::new(false)),
        };
        let flag = Arc::downgrade(&ticket.cancelled);
        self.input
            .try_send(Call { request, ticket })
            .map_err(|_| tr("Plugin unavailable", "Плагин недоступен"))?;
        self.active.insert(id, flag);
        Ok(())
    }

    fn cancel(&mut self, id: u64) {
        if let Some(flag) = self.active.remove(&id).and_then(|weak| weak.upgrade()) {
            // A cancellation cannot be dropped even if the request queue is full.
            flag.store(true, Ordering::Release);
            self.wake.notify_one();
        }
    }
}

struct Group {
    actors: HashMap<String, Mailbox>,
    jobs: JoinSet<()>,
    slots: Arc<Semaphore>,
    starts: Arc<Semaphore>,
}

impl Group {
    fn start(plugins: Vec<Plugin>, output: &mpsc::Sender<Event>) -> Self {
        let mut jobs = JoinSet::new();
        let mut actors = HashMap::new();
        let starts = Arc::new(Semaphore::new(2));
        for plugin in plugins.into_iter().filter(|p| p.enabled) {
            let (input, calls) = mpsc::channel(MAX_ACTIVE);
            let wake = Arc::new(Notify::new());
            actors.insert(
                plugin.manifest.id.clone(),
                Mailbox {
                    input,
                    active: HashMap::new(),
                    wake: wake.clone(),
                },
            );
            jobs.spawn(worker::serve(
                plugin,
                calls,
                output.clone(),
                wake,
                starts.clone(),
            ));
        }
        Self {
            actors,
            jobs,
            slots: Arc::new(Semaphore::new(MAX_TOTAL)),
            starts,
        }
    }

    async fn stop(mut self) {
        self.starts.close();
        self.actors.clear();
        while let Some(result) = self.jobs.join_next().await {
            if result.is_err() {
                eprintln!("Plugin supervisor terminated unexpectedly");
            }
        }
    }
}

async fn failed(output: &mpsc::Sender<Event>, plugin: &str, id: u64, message: Fault) {
    let event = Event::Failed {
        plugin: plugin.into(),
        id,
        message: message.into(),
    };
    // A disconnected or stalled UI must never prevent child reaping.
    let _ = timeout(Duration::from_millis(250), output.send(event)).await;
}

/// Run on the existing Tokio runtime. Dropping the input also initiates shutdown.
pub async fn run(
    plugins: Vec<Plugin>,
    mut input: mpsc::Receiver<Instruction>,
    output: mpsc::Sender<Event>,
) {
    let mut group = Group::start(plugins, &output);
    loop {
        let command = tokio::select! {
            command = input.recv() => command,
            _ = output.closed() => break,
        };
        match command {
            Some(Instruction::Call { plugin, request }) => {
                let id = request.id;
                let result = group
                    .actors
                    .get_mut(&plugin)
                    .ok_or(tr(
                        "Plugin is unavailable or disabled",
                        "Плагин недоступен или отключён",
                    ))
                    .and_then(|actor| actor.submit(request, &group.slots));
                if let Err(message) = result {
                    failed(&output, &plugin, id, message).await;
                }
            }
            Some(Instruction::Cancel(id)) => {
                for actor in group.actors.values_mut() {
                    actor.cancel(id);
                }
            }
            Some(Instruction::Reload(plugins)) => {
                group.stop().await;
                group = Group::start(plugins, &output);
            }
            Some(Instruction::Shutdown) | None => break,
        }
    }
    input.close();
    group.stop().await;
    let _ = timeout(Duration::from_secs(1), output.send(Event::Stopped)).await;
}
