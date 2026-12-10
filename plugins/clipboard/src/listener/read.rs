use crate::history::Options;
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::time::Duration;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
use windows_sys::core::w;

struct Open;

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: Constructed only after a successful OpenClipboard on this thread.
        unsafe { CloseClipboard() };
    }
}

fn acquire() -> Option<Open> {
    for delay in [0, 5, 15] {
        if delay != 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
        // SAFETY: No data is published, so no owner HWND is needed.
        if unsafe { OpenClipboard(null_mut()) } != 0 {
            return Some(Open);
        }
    }
    None
}

fn allowed_owner(options: &Options) -> bool {
    let mut pid = 0;
    let mut image = [0_u16; 1024];
    let mut size = image.len() as u32;
    // SAFETY: Query only the owning image, with a bounded caller-owned buffer.
    unsafe {
        let owner = GetClipboardOwner();
        if owner.is_null() || GetWindowThreadProcessId(owner, &mut pid) == 0 || pid == 0 {
            return false;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return false;
        }
        let ok = QueryFullProcessImageNameW(process, 0, image.as_mut_ptr(), &mut size);
        CloseHandle(process);
        if ok == 0 {
            return false;
        }
    }
    String::from_utf16(&image[..size as usize])
        .ok()
        .and_then(|path| path.rsplit('\\').next().map(|name| options.allows(name)))
        .unwrap_or(false)
}

fn private_format() -> bool {
    static FORMATS: OnceLock<[u32; 3]> = OnceLock::new();
    // SAFETY: All strings are static, terminated UTF-16. Fail closed on registration errors.
    let formats = FORMATS.get_or_init(|| unsafe {
        [
            RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
            RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
            RegisterClipboardFormatW(w!("Clipboard Viewer Ignore")),
        ]
    });
    formats
        .iter()
        .any(|&id| id == 0 || unsafe { IsClipboardFormatAvailable(id) } != 0)
}

pub(super) fn text(options: &Options, previous: &mut u32) -> Option<String> {
    let _guard = acquire()?;
    // SAFETY: The clipboard remains open until the locked HGLOBAL is released.
    unsafe {
        let sequence = GetClipboardSequenceNumber();
        if sequence == *previous {
            return None;
        }
        *previous = sequence;
        let format = CF_UNICODETEXT as u32;
        if IsClipboardFormatAvailable(format) == 0 || private_format() || !allowed_owner(options) {
            return None;
        }
        let handle = GetClipboardData(format);
        if handle.is_null() {
            return None;
        }
        let size = GlobalSize(handle);
        if !(2..=131_104).contains(&size) {
            return None;
        }
        let ptr = GlobalLock(handle).cast::<u16>();
        if ptr.is_null() {
            return None;
        }
        let units = std::slice::from_raw_parts(ptr, size / 2);
        let text = units
            .iter()
            .position(|&n| n == 0)
            .and_then(|end| String::from_utf16(&units[..end]).ok());
        GlobalUnlock(handle);
        text
    }
}
