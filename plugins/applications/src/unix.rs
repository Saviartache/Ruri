use crate::{Options, settings};
use ruri_plugin_sdk::{Outcome, RpcError, tr};
use std::path::PathBuf;
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;
pub(super) use platform::uninstall;

#[cfg(test)]
#[path = "../tests/settings/auto_quit.rs"]
mod tests;

pub(super) fn shortcut(opts: &Options, action: &str) -> Result<Outcome, RpcError> {
    let (_, path) = action
        .strip_prefix("shortcut.")
        .and_then(|s| s.parse::<usize>().ok())
        .and_then(|i| opts.shortcuts.get(i))
        .ok_or_else(|| RpcError::new(tr("Unknown shortcut", "Неизвестное сочетание клавиш")))?;
    let path = settings::executable(&path.to_string_lossy(), &opts.rules)?;
    platform::shortcut(&path, &opts.action)
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Target {
    path: PathBuf,
    pid: u32,
    started: u64,
    #[cfg(target_os = "linux")]
    window: u32,
}

struct Watch {
    path: PathBuf,
    last: Option<(Target, Instant)>,
}

impl Watch {
    fn sample(&mut self, current: &Target, now: Instant, delay: Duration) -> Option<Target> {
        if self.path == current.path {
            self.last = Some((current.clone(), now));
        } else if let Some((_, when)) = &self.last
            && now.duration_since(*when) >= delay
        {
            return self.last.take().map(|(target, _)| target);
        }
        None
    }
}

pub(super) struct Service {
    stop: SyncSender<()>,
    thread: Option<JoinHandle<()>>,
}

impl Service {
    pub fn start(opts: &Options) -> Result<Option<Self>, RpcError> {
        if opts.executables.is_empty() {
            return Ok(None);
        }
        let desktop = platform::Desktop::connect()?;
        let mut watches: Vec<_> = opts
            .executables
            .iter()
            .map(|path| Watch {
                path: path.clone(),
                last: None,
            })
            .collect();
        let delay = Duration::from_secs(opts.minutes * 60);
        let (stop, rx) = sync_channel(1);
        let thread = thread::Builder::new()
            .name("app-auto-quit".into())
            .spawn(move || {
                let interval = Duration::from_secs(2);
                while rx.recv_timeout(interval) == Err(RecvTimeoutError::Timeout) {
                    let Some(active) = desktop.active() else {
                        // Missing focus information never counts as inactivity.
                        for watch in &mut watches {
                            watch.last = None;
                        }
                        continue;
                    };
                    let now = Instant::now();
                    for watch in &mut watches {
                        if let Some(target) = watch.sample(&active, now, delay) {
                            if rx.try_recv().is_ok() {
                                return;
                            }
                            desktop.close(&target);
                        }
                    }
                }
            })
            .map_err(|_| {
                RpcError::new(tr(
                    "Cannot start Auto Quit",
                    "Не удалось включить автозакрытие",
                ))
            })?;
        Ok(Some(Self {
            stop,
            thread: Some(thread),
        }))
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if self.thread.take().is_some_and(|t| t.join().is_err()) {
            eprintln!("{}", tr("Auto Quit interrupted", "Автозакрытие прервано"));
        }
    }
}
