use std::fs::File;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::ptr::null_mut;
use widestring::U16CString;
use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        FILE_TYPE_PIPE, GetDriveTypeW, GetFileType,
    },
    System::{
        Console::{GetStdHandle, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
        LibraryLoader::{
            GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW, SetDefaultDllDirectories,
        },
        WindowsProgramming::{DRIVE_CDROM, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE},
    },
};

/// Run one trusted C ABI plugin in a dedicated child before any GUI initialization.
/// The caller must exit the process immediately after this function returns.
/// A pipe check guards against accidental console launches, not hostile local callers.
pub fn run_plugin_host(
    path: &Path,
    authorize: impl FnOnce(&File) -> Result<(), String>,
) -> Result<(), String> {
    if !has_pipes() {
        return Err("Plugin host requires redirected stdin and stdout pipes".into());
    }
    let (file, name) = validate(path)?;
    authorize(&file)?;
    // SAFETY: name is a live NUL-terminated absolute path. Restrict dependency
    // resolution to System32 for both this load and subsequent delay loads.
    let module = unsafe {
        if SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) == 0 {
            return Err("Cannot restrict the plugin DLL search path".into());
        }
        LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32)
    };
    if module.is_null() {
        return Err("Plugin DLL could not be loaded".into());
    }
    // SAFETY: the module remains loaded until process exit, even on failure.
    // Unloading it here could invalidate workers or TLS destructors.
    let symbol = unsafe { GetProcAddress(module, c"ruri_plugin_main_v1".as_ptr().cast()) }
        .ok_or("Missing ruri_plugin_main_v1 export")?;
    // SAFETY: the versioned export's contract is extern "C" fn() -> i32.
    // Only the isolated child executes native code from the approved installation.
    let status = unsafe {
        let entry: unsafe extern "C" fn() -> i32 = std::mem::transmute(symbol);
        entry()
    };
    match status {
        0 => Ok(()),
        _ => Err(format!("Plugin returned status {status}")),
    }
}

fn has_pipes() -> bool {
    // SAFETY: these are borrowed standard handles. No ownership is transferred.
    let input = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
    let output = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    input != output && is_pipe(input) && is_pipe(output)
}

fn is_pipe(handle: HANDLE) -> bool {
    // SAFETY: GetFileType borrows the handle and fails closed on invalid handles.
    !handle.is_null()
        && handle != INVALID_HANDLE_VALUE
        && unsafe { GetFileType(handle) == FILE_TYPE_PIPE }
}

fn disk_path(path: &Path) -> Option<&[u8]> {
    let raw = path.as_os_str().as_encoded_bytes();
    let bytes = raw.strip_prefix(br"\\?\").unwrap_or(raw);
    let [drive, b':', b'\\', tail @ ..] = bytes else {
        return None;
    };
    if !drive.is_ascii_alphabetic()
        || !path.extension()?.eq_ignore_ascii_case("dll")
        || tail.split(|&b| b == b'\\').any(|part| {
            part.is_empty()
                || part.ends_with(b".")
                || part.ends_with(b" ")
                || part.iter().any(|b| matches!(b, b'/' | b':' | 0))
        })
    {
        return None;
    }
    Some(bytes)
}

fn validate(path: &Path) -> Result<(File, U16CString), &'static str> {
    const INVALID: &str = "Expected a local, canonical plugin DLL";
    let bytes = disk_path(path).ok_or(INVALID)?;
    let root = [u16::from(bytes[0]), b':' as u16, b'\\' as u16, 0];
    // SAFETY: root contains a NUL-terminated drive root, for example C:\.
    let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
    if !matches!(
        kind,
        DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_RAMDISK | DRIVE_CDROM
    ) {
        return Err(INVALID);
    }
    // Start at the drive root so a reparse point cannot redirect the next lookup.
    let parents: Vec<_> = path.ancestors().skip(1).collect();
    for ancestor in parents.into_iter().rev() {
        let metadata = ancestor.symlink_metadata().map_err(|_| INVALID)?;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(INVALID);
        }
    }
    // Deny writes and replacement of the selected file across validation and loading.
    let file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| INVALID)?;
    let metadata = file.metadata().map_err(|_| INVALID)?;
    let canonical = path.canonicalize().map_err(|_| INVALID)?;
    let host = std::env::current_exe()
        .and_then(|path| path.canonicalize())
        .map_err(|_| INVALID)?;
    let directory = host.parent().ok_or(INVALID)?.join("plugins");
    if !metadata.is_file()
        || canonical.parent() != Some(&directory)
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || disk_path(&canonical) != Some(bytes)
    {
        return Err(INVALID);
    }
    let name = U16CString::from_os_str(canonical.as_os_str()).map_err(|_| INVALID)?;
    Ok((file, name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::io::AsRawHandle;

    #[test]
    fn requires_pipes_instead_of_files_or_missing_handles() {
        let (reader, writer) = std::io::pipe().unwrap();
        assert!(is_pipe(reader.as_raw_handle()));
        assert!(is_pipe(writer.as_raw_handle()));
        let file = File::open(std::env::current_exe().unwrap()).unwrap();
        assert!(!is_pipe(file.as_raw_handle()));
        assert!(!is_pipe(null_mut()));
        assert!(!is_pipe(INVALID_HANDLE_VALUE));
    }

    #[test]
    fn accepts_canonical_disk_names_and_rejects_ambiguous_names() {
        for path in [
            r"C:\Ruri\plugins\пример.dll",
            r"\\?\C:\My Plugins\Hello.DLL",
        ] {
            assert!(disk_path(Path::new(path)).is_some());
        }
        for path in [
            "plugin.dll",
            r"C:plugin.dll",
            r"C:\a\..\plugin.dll",
            r"C:\a\.\plugin.dll",
            r"C:\a\\plugin.dll",
            r"C:\a/b.dll",
            r"C:\a.dll:s.dll",
            r"C:\a.exe",
            r"\\server\share\a.dll",
            r"\\?\UNC\server\share\a.dll",
            r"\\.\C:\a.dll",
            "C:\\a\0b.dll",
        ] {
            assert!(disk_path(Path::new(path)).is_none(), "{path:?}");
        }
    }
}
