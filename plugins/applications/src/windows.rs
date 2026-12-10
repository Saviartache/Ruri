use crate::Options;
use ruri_plugin_sdk::{RpcError, tr};
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::mpsc::sync_channel;
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

mod targets;

pub(super) struct Service {
    thread: Option<JoinHandle<()>>,
    id: u32,
}

impl Service {
    pub fn start(opts: &Options) -> Result<Option<Self>, RpcError> {
        if opts.shortcuts.is_empty() && opts.executables.is_empty() {
            return Ok(None);
        }
        let shortcuts = opts.shortcuts.clone();
        let action = opts.action.clone();
        let apps = opts.executables.clone();
        let delay = Duration::from_secs(opts.minutes * 60);
        let auto = opts.minutes != 0;
        let (tx, rx) = sync_channel(1);
        let thread = thread::Builder::new()
            .name("app-shortcuts".into())
            .spawn(move || {
                let resources = match Resources::install(&shortcuts, auto) {
                    Ok(resources) => resources,
                    Err(error) => {
                        let _ = tx.send(Err(error));
                        return;
                    }
                };
                // SAFETY: this thread owns the message queue created by install.
                if tx.send(Ok(unsafe { GetCurrentThreadId() })).is_ok() {
                    targets::Rules::new(&apps, delay).run(&shortcuts, &action);
                }
                drop(resources);
            })
            .map_err(|_| {
                RpcError::new(tr(
                    "Cannot start application shortcuts",
                    "Не удалось включить сочетания клавиш для запуска приложений",
                ))
            })?;
        let id = rx.recv().map_err(|_| {
            RpcError::new(tr(
                "Shortcut worker failed",
                "Ошибка обработчика сочетаний клавиш",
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
    registered: i32,
    hook: HWINEVENTHOOK,
    timer: usize,
}

impl Resources {
    fn install(keys: &[(String, PathBuf)], auto: bool) -> Result<Self, RpcError> {
        let mut resources = Self::default();
        // SAFETY: these registrations belong to this thread and are released on it.
        unsafe {
            PeekMessageW(&mut MSG::default(), null_mut(), 0, 0, PM_NOREMOVE);
            for (key, _) in keys {
                let (mods, vk) = parse(key).ok_or_else(|| {
                    RpcError::new(tr(
                        "Use Ctrl, Shift, Alt or Win with one letter or digit",
                        "Используйте Ctrl, Shift, Alt или Win с одной латинской буквой или цифрой",
                    ))
                })?;
                if RegisterHotKey(
                    null_mut(),
                    resources.registered + 1,
                    mods | MOD_NOREPEAT,
                    vk,
                ) == 0
                {
                    return Err(RpcError::new(tr(
                        "Application shortcut is already in use",
                        "Сочетание клавиш для запуска приложения уже занято",
                    )));
                }
                resources.registered += 1;
            }
            if auto {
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
        }
        Ok(resources)
    }
}

impl Drop for Resources {
    fn drop(&mut self) {
        // SAFETY: all handles and IDs came from this worker's own registrations.
        unsafe {
            for id in 1..=self.registered {
                UnregisterHotKey(null_mut(), id);
            }
            if self.timer != 0 {
                KillTimer(null_mut(), self.timer);
            }
            if !self.hook.is_null() {
                UnhookWinEvent(self.hook);
            }
        }
    }
}

fn parse(key: &str) -> Option<(u32, u32)> {
    let (mods, letter) = key.rsplit_once('+')?;
    let [letter] = letter.trim().as_bytes() else {
        return None;
    };
    if !letter.is_ascii_alphanumeric() {
        return None;
    }
    let mut flags = 0;
    for modifier in mods.split('+') {
        let bit = match modifier.trim().to_ascii_lowercase().as_str() {
            "ctrl" => MOD_CONTROL,
            "shift" => MOD_SHIFT,
            "alt" => MOD_ALT,
            "win" => MOD_WIN,
            _ => return None,
        };
        if flags & bit != 0 {
            return None;
        }
        flags |= bit;
    }
    Some((flags, u32::from(letter.to_ascii_uppercase())))
}
