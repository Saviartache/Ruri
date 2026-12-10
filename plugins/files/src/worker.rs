use crate::applications::{self, Applications};
use crate::index::Index;
use crate::policy::Policy;
use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
use ruri_plugin_sdk::tr;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tokio::sync::watch;

type Wake = Option<PathBuf>;

#[cfg(test)]
#[path = "../tests/worker/mod.rs"]
mod tests;

#[derive(Default)]
struct Signals {
    stop: AtomicBool,
    cancel_scan: AtomicBool,
    rescan: AtomicBool,
    recovery: AtomicBool,
    failed: AtomicBool,
    watching_failed: AtomicBool,
    skipped: AtomicBool,
}

impl Signals {
    fn lost_events(&self, sender: &SyncSender<Wake>) {
        self.recovery.store(true, Ordering::Release);
        // A full queue is already guaranteed to wake the consumer.
        let _ = sender.try_send(None);
    }

    fn cancel(&self) {
        self.rescan.store(false, Ordering::Release);
        self.cancel_scan.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub(crate) struct Snapshot {
    pub apps: Applications,
    pub ready: bool,
}

pub(crate) struct Worker {
    pub updates: watch::Receiver<Snapshot>,
    tx: SyncSender<Wake>,
    signals: Arc<Signals>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn start(db: Index, policy: Arc<Policy>) -> std::io::Result<Self> {
        let (tx, rx) = sync_channel(1024);
        let (publish, updates) = watch::channel(Snapshot::default());
        let signals = Arc::<Signals>::default();
        let flags = signals.clone();
        let sender = tx.clone();
        let thread = thread::Builder::new()
            .name("files-index".into())
            .spawn(move || {
                let apps = if policy.applications {
                    applications::roots()
                } else {
                    Vec::new()
                };
                let watcher = watch(policy.clone(), sender, flags.clone(), &apps);
                if watcher.is_err() {
                    flags.watching_failed.store(true, Ordering::Relaxed);
                }
                run(db, &policy, rx, &flags, &apps, publish);
            })?;
        Ok(Self {
            updates,
            tx,
            signals,
            thread: Some(thread),
        })
    }

    pub fn rebuild(&self) {
        self.signals.cancel_scan.store(true, Ordering::Release);
        self.signals.rescan.store(true, Ordering::Release);
        // A full queue is already guaranteed to wake the consumer.
        let _ = self.tx.try_send(None);
    }

    pub fn cancel_scan(&self) {
        self.signals.cancel();
    }

    pub fn warning(&self) -> Option<&'static str> {
        if self.signals.failed.load(Ordering::Relaxed)
            || self.thread.as_ref().is_some_and(JoinHandle::is_finished)
        {
            Some(tr(
                "File index update failed. Check disk space and rebuild the index.",
                "Не удалось обновить индекс файлов. Проверьте свободное место и перестройте индекс.",
            ))
        } else if self.signals.watching_failed.load(Ordering::Relaxed) {
            Some(tr(
                "Some folders cannot be watched. Use Rebuild File Index to refresh.",
                "Не все папки отслеживаются. Выберите «Перестроить индекс файлов».",
            ))
        } else if self.signals.recovery.load(Ordering::Acquire) {
            Some(tr(
                "File changes were missed. Index reconciliation is pending.",
                "Часть изменений пропущена. Запланирована сверка индекса.",
            ))
        } else if self.signals.skipped.load(Ordering::Relaxed) {
            Some(tr(
                "Some files could not be indexed. Check folder permissions.",
                "Не удалось проиндексировать некоторые файлы. Проверьте права доступа к папкам.",
            ))
        } else {
            None
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.signals.stop.store(true, Ordering::Release);
        self.signals.cancel_scan.store(true, Ordering::Release);
        let _ = self.tx.try_send(None);
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            eprintln!(
                "{}",
                tr(
                    "Index worker terminated unexpectedly",
                    "Процесс индексации неожиданно завершился"
                )
            );
        }
    }
}

fn watch(
    policy: Arc<Policy>,
    sender: SyncSender<Wake>,
    flags: Arc<Signals>,
    apps: &[PathBuf],
) -> notify::Result<RecommendedWatcher> {
    let rules = policy.clone();
    let status = flags.clone();
    let callback = move |event: notify::Result<Event>| {
        match event {
            Ok(event) if event.kind.is_access() => return,
            Ok(event) if !event.need_rescan() && !event.paths.is_empty() => {
                for path in event.paths {
                    #[cfg(target_os = "macos")]
                    if rules.applications
                        && !rules.roots.iter().any(|r| path.starts_with(r))
                        && path.ancestors().skip(1).any(|p| {
                            p.extension()
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
                        })
                    {
                        continue;
                    }
                    let path = if rules.ignore_files && crate::policy::ignore_file(&path) {
                        path.parent().map_or_else(|| path.clone(), PathBuf::from)
                    } else {
                        path
                    };
                    if rules.included(&path) && sender.try_send(Some(path)).is_err() {
                        flags.lost_events(&sender);
                        break;
                    }
                }
                return;
            }
            _ => {}
        }
        flags.lost_events(&sender);
    };
    let config = Config::default().with_follow_symlinks(false);
    let mut watcher = RecommendedWatcher::new(callback, config)?;
    for root in apps {
        if policy.roots.iter().any(|r| root.starts_with(r)) {
            continue;
        }
        let mode = if cfg!(target_os = "linux") {
            RecursiveMode::NonRecursive
        } else {
            RecursiveMode::Recursive
        };
        if watcher.watch(root, mode).is_err() {
            status.watching_failed.store(true, Ordering::Relaxed);
        }
    }
    for root in &policy.roots {
        if status.stop.load(Ordering::Acquire) {
            break;
        }
        if watcher.watch(root, RecursiveMode::Recursive).is_err() {
            status.watching_failed.store(true, Ordering::Relaxed);
        }
    }
    Ok(watcher)
}

fn run(
    mut db: Index,
    policy: &Policy,
    rx: Receiver<Wake>,
    flags: &Signals,
    apps: &[PathBuf],
    publish: watch::Sender<Snapshot>,
) {
    let update_apps = || {
        let catalogue = Applications::discover(&policy.rules);
        publish.send_modify(|s| s.apps = catalogue);
    };
    if policy.applications {
        update_apps();
    }
    report(flags, db.reconcile(policy, &flags.cancel_scan), true);
    publish.send_modify(|s| s.ready = true);
    while !flags.stop.load(Ordering::Acquire) {
        let Ok(first) = rx.recv() else { break };
        if flags.stop.load(Ordering::Acquire) {
            break;
        }
        let mut paths = BTreeSet::new();
        paths.extend(first);
        let until = Instant::now() + Duration::from_millis(60);
        for _ in 1..128 {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(Some(path)) => {
                    paths.insert(path);
                }
                _ => break,
            }
        }
        if policy.applications
            && (flags.rescan.load(Ordering::Acquire)
                || flags.recovery.load(Ordering::Acquire)
                || paths.iter().any(|p| apps.iter().any(|r| p.starts_with(r))))
        {
            update_apps();
            paths.retain(|p| policy.roots.iter().any(|r| p.starts_with(r)));
        }
        apply(&mut db, policy, flags, paths);
    }
}

fn apply(db: &mut Index, policy: &Policy, flags: &Signals, paths: BTreeSet<PathBuf>) {
    flags.cancel_scan.store(false, Ordering::Release);
    let recover = flags.recovery.swap(false, Ordering::AcqRel);
    let rebuild = flags.rescan.swap(false, Ordering::AcqRel);
    if flags.stop.load(Ordering::Acquire) {
        return;
    }
    if recover || rebuild {
        let result = db.reconcile(policy, &flags.cancel_scan);
        if !flags.cancel_scan.load(Ordering::Acquire) && result.is_ok() {
            report(flags, result, true);
            return;
        }
        if recover {
            // Wait for a new event or explicit rebuild, never retry in a tight loop.
            flags.recovery.store(true, Ordering::Release);
        }
        if result.is_err() {
            report(flags, result, true);
        }
    }
    if !paths.is_empty() {
        let paths: Vec<_> = paths.into_iter().collect();
        report(flags, db.refresh(policy, &paths, &flags.stop), false);
    }
}

fn report(flags: &Signals, result: rusqlite::Result<usize>, full: bool) {
    if full || result.is_err() {
        flags.failed.store(result.is_err(), Ordering::Relaxed);
    }
    if let Ok(skipped) = result
        && (full || skipped != 0)
    {
        flags.skipped.store(skipped != 0, Ordering::Relaxed);
    }
}
