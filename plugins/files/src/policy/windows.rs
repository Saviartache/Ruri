use super::Policy;
use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Path, Prefix};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT, GetDiskFreeSpaceExW, GetDriveTypeW,
};
use windows_sys::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOTE, DRIVE_REMOVABLE};

pub(super) fn allowed_drive(path: &Path, external: bool) -> bool {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return false;
    };
    let drive = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: drive contains a null-terminated absolute drive root.
    let kind = unsafe { GetDriveTypeW(drive.as_ptr()) };
    kind == DRIVE_FIXED || (external && matches!(kind, DRIVE_REMOTE | DRIVE_REMOVABLE))
}

pub(super) fn enough_space(path: &Path) -> bool {
    let mut available = 0;
    let dir: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the string is terminated and the only requested output is writable.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            dir.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    ok != 0 && available >= 512 * 1024 * 1024
}

impl Policy {
    pub fn attributes_allowed(&self, attributes: u32) -> bool {
        attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0
            && (self.hidden || attributes & FILE_ATTRIBUTE_HIDDEN == 0)
    }
}
