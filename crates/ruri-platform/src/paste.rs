use ruri_protocol::tr;
use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    handle: u64,
    pid: u32,
    thread: u32,
}

impl Target {
    pub fn foreground() -> Option<Self> {
        // SAFETY: HWND is a borrowed identifier. Windows checks it on every call.
        unsafe {
            let window = GetForegroundWindow();
            let mut pid = 0;
            let thread = GetWindowThreadProcessId(window, &mut pid);
            (thread != 0 && pid != std::process::id() && IsWindowVisible(window) != 0).then_some(
                Self {
                    handle: window as u64,
                    pid,
                    thread,
                },
            )
        }
    }

    pub fn handle(self) -> Option<u64> {
        let mut pid = 0;
        // SAFETY: pid is a valid out parameter, invalid handles return zero.
        let thread = unsafe { GetWindowThreadProcessId(self.handle as _, &mut pid) };
        (thread == self.thread && pid == self.pid).then_some(self.handle)
    }

    pub fn clipboard_sequence() -> u32 {
        // SAFETY: This reads the OS clipboard revision without opening it.
        unsafe { GetClipboardSequenceNumber() }
    }

    pub async fn wait_for_focus(self, sequence: u32) -> Result<(), String> {
        for _ in 0..40 {
            tokio::time::sleep(std::time::Duration::from_millis(12)).await;
            if sequence == 0 || Self::clipboard_sequence() != sequence {
                return Err(tr(
                    "Clipboard changed. Paste cancelled.",
                    "Буфер обмена изменился. Вставка отменена.",
                )
                .into());
            }
            if let Some(active) = Self::foreground() {
                if active != self {
                    return Err(tr(
                        "Active window changed. Paste cancelled.",
                        "Активное окно изменилось. Вставка отменена.",
                    )
                    .into());
                }
                if keys_released() {
                    return Ok(());
                }
            }
        }
        Err(tr(
            "Could not return to the previous window. Use Ctrl+V to paste.",
            "Не удалось вернуться в предыдущее окно. Для вставки нажмите Ctrl+V.",
        )
        .into())
    }

    pub fn paste(self, sequence: u32) -> Result<(), String> {
        if sequence == 0
            || !keys_released()
            || Self::clipboard_sequence() != sequence
            || Self::foreground() != Some(self)
        {
            return Err(tr(
                "Window or clipboard changed. Paste cancelled.",
                "Окно или буфер обмена изменились. Вставка отменена.",
            )
            .into());
        }
        send_paste()
    }
}

fn keys_released() -> bool {
    [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN, VK_V]
        .iter()
        .all(|&vk| unsafe { GetAsyncKeyState(vk.into()) } >= 0)
}

fn send_paste() -> Result<(), String> {
    let key = |vk, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let keys = [
        key(VK_CONTROL, 0),
        key(VK_V, 0),
        key(VK_V, KEYEVENTF_KEYUP),
        key(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    // SAFETY: All four initialized keyboard records are alive for the call.
    let sent = unsafe { SendInput(4, keys.as_ptr(), size_of::<INPUT>() as i32) };
    if sent == 4 {
        return Ok(());
    }
    if sent > 0 {
        // SAFETY: Release only the keys from this partially delivered chord.
        let held = sent.min(4 - sent);
        let release = &keys[(4 - held) as usize..];
        unsafe { SendInput(held, release.as_ptr(), size_of::<INPUT>() as i32) };
    }
    Err(tr(
        "Windows blocked paste. Use Ctrl+V to paste.",
        "Windows заблокировала вставку. Для вставки нажмите Ctrl+V.",
    )
    .into())
}
