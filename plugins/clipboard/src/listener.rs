use crate::history::Options;
use crate::recording::Recording;
use ruri_plugin_sdk::{RpcError, tr};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows_sys::Win32::System::DataExchange::{
    AddClipboardFormatListener, RemoveClipboardFormatListener,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::w;

mod read;

pub(super) struct Listener {
    thread_id: u32,
    worker: Option<JoinHandle<()>>,
}

impl Listener {
    pub fn start(options: Arc<Options>, data: Arc<Mutex<Recording>>) -> Result<Self, RpcError> {
        let (ready, rx) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("clipboard-events".into())
            .spawn(move || listen(ready, &options, &data))
            .map_err(|_| {
                RpcError::new(tr(
                    "Cannot start clipboard listener",
                    "Не удалось запустить отслеживание буфера обмена",
                ))
            })?;
        let thread_id = rx.recv_timeout(Duration::from_secs(2)).map_err(|_| {
            RpcError::new(tr(
                "Cannot register clipboard listener",
                "Не удалось подписаться на изменения буфера обмена",
            ))
        })?;
        Ok(Self {
            thread_id,
            worker: Some(worker),
        })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: Initialization publishes the thread ID after its message queue exists.
        if unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) } != 0
            && let Some(worker) = self.worker.take()
            && worker.join().is_err()
        {
            eprintln!("Clipboard listener stopped unexpectedly");
        }
    }
}

fn listen(ready: mpsc::SyncSender<u32>, options: &Options, data: &Mutex<Recording>) {
    // SAFETY: The message-only system window belongs exclusively to this thread.
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            w!("STATIC"),
            null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            null_mut(),
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        if AddClipboardFormatListener(hwnd) != 0 {
            let timer = SetTimer(hwnd, 1, 60_000, None);
            if timer != 0 && ready.send(GetCurrentThreadId()).is_ok() {
                pump(options, data);
            }
            KillTimer(hwnd, 1);
            RemoveClipboardFormatListener(hwnd);
        }
        DestroyWindow(hwnd);
    }
}

fn pump(options: &Options, data: &Mutex<Recording>) {
    let mut msg = MSG::default();
    let mut sequence = 0;
    // SAFETY: The window and MSG are live for the duration of this loop.
    while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
        let result = match msg.message {
            WM_CLIPBOARDUPDATE => {
                let Some(text) = read::text(options, &mut sequence) else {
                    continue;
                };
                let Ok(mut state) = data.lock() else { break };
                state.capture(text)
            }
            WM_TIMER => {
                let Ok(mut state) = data.lock() else { break };
                state.expire()
            }
            _ => {
                // SAFETY: Dispatch only messages from this thread's queue.
                unsafe { DispatchMessageW(&msg) };
                continue;
            }
        };
        if result.is_err() {
            eprintln!("Clipboard history write failed");
        }
    }
}
