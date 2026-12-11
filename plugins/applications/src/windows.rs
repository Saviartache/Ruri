use crate::Options;
use ruri_plugin_sdk::{RpcError, tr};
use std::ptr::null_mut;
use std::sync::mpsc::sync_channel;
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

mod targets;
pub(super) use targets::shortcut;

pub(super) struct Service {
    thread: Option<JoinHandle<()>>,
    id: u32,
}

impl Service {
    pub fn start(opts: &Options) -> Result<Option<Self>, RpcError> {
        if opts.executables.is_empty() {
            return Ok(None);
        }
        let apps = opts.executables.clone();
        let delay = Duration::from_secs(opts.minutes * 60);
        let (tx, rx) = sync_channel(1);
        let thread = thread::Builder::new()
            .name("app-auto-quit".into())
            .spawn(move || {
                let resources = match Resources::install() {
                    Ok(resources) => resources,
                    Err(error) => {
                        let _ = tx.send(Err(error));
                        return;
                    }
                };
                // SAFETY: this thread owns the message queue created by install.
                if tx.send(Ok(unsafe { GetCurrentThreadId() })).is_ok() {
                    targets::Rules::new(&apps, delay).run();
                }
                drop(resources);
            })
            .map_err(|_| {
                RpcError::new(tr(
                    "Cannot start Auto Quit",
                    "Не удалось включить автозакрытие",
                ))
            })?;
        let id = rx.recv().map_err(|_| {
            RpcError::new(tr(
                "Auto Quit worker failed",
                "Ошибка обработчика автозакрытия",
            ))
        })??;
        Ok(Some(Self {
            thread: Some(thread),
            id,
        }))
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        // SAFETY: only the dedicated local worker receives WM_QUIT.
        if unsafe { PostThreadMessageW(self.id, WM_QUIT, 0, 0) } == 0 {
            eprintln!(
                "{}",
                tr(
                    "Cannot signal application worker",
                    "Не удалось отправить сигнал обработчику приложений"
                )
            );
            return;
        }
        if self
            .thread
            .take()
            .is_some_and(|thread| thread.join().is_err())
        {
            eprintln!(
                "{}",
                tr("Application worker failed", "Ошибка обработчика приложений")
            );
        }
    }
}

#[derive(Default)]
struct Resources {
    hook: HWINEVENTHOOK,
    timer: usize,
}

impl Resources {
    fn install() -> Result<Self, RpcError> {
        let mut resources = Self::default();
        // SAFETY: these registrations belong to this thread and are released on it.
        unsafe {
            PeekMessageW(&mut MSG::default(), null_mut(), 0, 0, PM_NOREMOVE);
            resources.hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                null_mut(),
                Some(targets::changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            resources.timer = SetTimer(null_mut(), 0, 15_000, None);
            if resources.hook.is_null() || resources.timer == 0 {
                return Err(RpcError::new(tr(
                    "Auto Quit could not track active windows",
                    "Не удалось отследить активные окна для автозакрытия",
                )));
            }
        }
        Ok(resources)
    }
}

impl Drop for Resources {
    fn drop(&mut self) {
        // SAFETY: all handles and IDs came from this worker's own registrations.
        unsafe {
            if self.timer != 0 {
                KillTimer(null_mut(), self.timer);
            }
            if !self.hook.is_null() {
                UnhookWinEvent(self.hook);
            }
        }
    }
}
