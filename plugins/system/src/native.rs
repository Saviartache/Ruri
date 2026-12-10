use ruri_plugin_sdk::{Outcome, RpcError, tr};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::System::Shutdown::{EWX_LOGOFF, ExitWindowsEx, LockWorkStation};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::{
    SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHEmptyRecycleBinW, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::w;

mod disks;

fn missing_window() -> RpcError {
    RpcError::new(tr(
        "Select a window before opening Ruri",
        "Выберите окно перед открытием Ruri",
    ))
}

pub(super) fn dispatch(id: &str, target: Option<u64>) -> Result<Outcome, RpcError> {
    let ok = match id {
        "lock" => unsafe { LockWorkStation() != 0 },
        "logout" => unsafe { ExitWindowsEx(EWX_LOGOFF, 0) != 0 },
        "empty" => unsafe {
            SHEmptyRecycleBinW(
                null_mut(),
                null(),
                SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI,
            ) >= 0
        },
        "eject" => return disks::eject(),
        "hide_others" => minimize_others(target.unwrap_or_default() as HWND)?,
        "bin" => open(w!("shell:RecycleBinFolder")),
        "settings" => open(w!("ms-settings:")),
        "play" => keys(&[VK_MEDIA_PLAY_PAUSE]),
        "next" => keys(&[VK_MEDIA_NEXT_TRACK]),
        "previous" => keys(&[VK_MEDIA_PREV_TRACK]),
        "mute" => keys(&[VK_VOLUME_MUTE]),
        "volume_down" => keys(&[VK_VOLUME_DOWN]),
        "volume_up" => keys(&[VK_VOLUME_UP]),
        "notifications" => keys(&[VK_LWIN, VK_N]),
        "clipboard" | "snap_layouts" => {
            let hwnd = target.ok_or_else(missing_window)?;
            let key = if id == "clipboard" { VK_V } else { VK_Z };
            send_keys(&[VK_LWIN, key], hwnd as HWND)
        }
        "task_view" => keys(&[VK_LWIN, VK_TAB]),
        "next_desktop" => keys(&[VK_LWIN, VK_CONTROL, VK_RIGHT]),
        "previous_desktop" => keys(&[VK_LWIN, VK_CONTROL, VK_LEFT]),
        _ => {
            return Err(RpcError::new(tr(
                "Unknown system action",
                "Неизвестное системное действие",
            )));
        }
    };
    ok.then_some(Outcome::None).ok_or_else(|| {
        RpcError::new(tr(
            "Windows could not complete the system action",
            "Windows не удалось выполнить системное действие",
        ))
    })
}

fn open(uri: *const u16) -> bool {
    // Both shell identifiers are fixed UTF-16 literals.
    unsafe {
        ShellExecuteW(null_mut(), w!("open"), uri, null(), null(), SW_SHOWNORMAL) as usize > 32
    }
}

fn keys(chord: &[VIRTUAL_KEY]) -> bool {
    send_keys(chord, null_mut())
}

fn send_keys(chord: &[VIRTUAL_KEY], target: HWND) -> bool {
    let modifiers = [VK_MENU, VK_SHIFT, VK_CONTROL, VK_LWIN, VK_RWIN];
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(600);
    let held = || {
        modifiers
            .iter()
            .chain(chord)
            .any(|&key| unsafe { GetAsyncKeyState(key.into()) < 0 })
    };
    while held() || (!target.is_null() && unsafe { GetForegroundWindow() != target }) {
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    let mut inputs = [INPUT::default(); 6];
    for (i, &key) in chord.iter().chain(chord.iter().rev()).enumerate() {
        let extended = !matches!(key, VK_CONTROL | VK_TAB | VK_N | VK_V | VK_Z);
        inputs[i] = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    dwFlags: (u32::from(extended) * KEYEVENTF_EXTENDEDKEY)
                        | (u32::from(i >= chord.len()) * KEYEVENTF_KEYUP),
                    ..Default::default()
                },
            },
        };
    }
    let count = (2 * chord.len()) as u32;
    let size = size_of::<INPUT>() as i32;
    if !target.is_null() && unsafe { GetForegroundWindow() != target } {
        return false;
    }
    let sent = unsafe { SendInput(count, inputs.as_ptr(), size) };
    if sent == count {
        return true;
    }
    if sent > 0 {
        // The chord releases keys in reverse order. Release only keys still held.
        let held = sent.min(count - sent);
        let release = &inputs[(count - held) as usize..count as usize];
        unsafe { SendInput(held, release.as_ptr(), size) };
    }
    false
}

fn minimize_others(keep: HWND) -> Result<bool, RpcError> {
    if keep.is_null() || unsafe { IsWindowVisible(keep) == 0 || keep == GetShellWindow() } {
        return Err(missing_window());
    }
    let root = unsafe { GetAncestor(keep, GA_ROOTOWNER) };
    if root.is_null() || root == unsafe { GetShellWindow() } {
        return Err(RpcError::new(tr(
            "Select an application window first",
            "Сначала выберите окно приложения",
        )));
    }
    Ok(unsafe { EnumWindows(Some(minimize), root as isize) != 0 })
}

unsafe extern "system" fn minimize(hwnd: HWND, keep: isize) -> i32 {
    let mut cloaked = 0u32;
    // EnumWindows calls us synchronously. Exclude shell surfaces and owned popups.
    unsafe {
        if hwnd != keep as HWND
            && IsWindowVisible(hwnd) != 0
            && IsIconic(hwnd) == 0
            && GetWindow(hwnd, GW_OWNER).is_null()
            && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0
            && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_MINIMIZEBOX != 0
            && DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&mut cloaked as *mut u32).cast(),
                size_of::<u32>() as u32,
            ) >= 0
            && cloaked == 0
        {
            ShowWindowAsync(hwnd, SW_MINIMIZE);
        }
    }
    1
}
