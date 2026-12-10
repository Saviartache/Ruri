use ruri_plugin_sdk::{Language, Outcome, RpcError, language, tr};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDriveTypeW, GetLogicalDrives, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{FSCTL_LOCK_VOLUME, IOCTL_STORAGE_EJECT_MEDIA};
use windows_sys::Win32::System::WindowsProgramming::DRIVE_REMOVABLE;

pub(super) fn eject() -> Result<Outcome, RpcError> {
    let mask = unsafe { GetLogicalDrives() };
    if mask == 0 {
        return Err(RpcError::new(tr(
            "Cannot list Windows drives",
            "Не удалось получить список дисков Windows",
        )));
    }
    let (mut ejected, mut skipped) = (0, 0);
    for (index, letter) in (b'A'..=b'Z').enumerate() {
        let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
        if mask & (1 << index) == 0 || unsafe { GetDriveTypeW(root.as_ptr()) != DRIVE_REMOVABLE } {
            continue;
        }
        if eject_volume(letter as char) {
            ejected += 1;
        } else {
            skipped += 1;
        }
    }
    Ok(Outcome::Notification(if language() == Language::Ru {
        format!("Съёмные диски · извлечено {ejected} · занято или недоступно {skipped}")
    } else {
        format!("Removable disks · {ejected} ejected · {skipped} busy or unavailable")
    }))
}

fn eject_volume(letter: char) -> bool {
    let name: Vec<_> = format!("\\\\.\\{letter}:\0").encode_utf16().collect();
    let handle = unsafe {
        CreateFileW(
            name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return false;
    }
    // Locking flushes cached writes and fails if any files are open. Never force a dismount.
    let result = control(handle, FSCTL_LOCK_VOLUME) && control(handle, IOCTL_STORAGE_EJECT_MEDIA);
    unsafe { CloseHandle(handle) };
    result
}

fn control(handle: HANDLE, code: u32) -> bool {
    let mut bytes = 0;
    unsafe {
        DeviceIoControl(
            handle,
            code,
            null(),
            0,
            null_mut(),
            0,
            &mut bytes,
            null_mut(),
        ) != 0
    }
}
