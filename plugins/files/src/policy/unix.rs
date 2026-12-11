use super::Policy;
use std::ffi::CString;
use std::mem::MaybeUninit;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

pub(super) fn allowed_drive(path: &Path, external: bool) -> bool {
    if !path.is_absolute() {
        return false;
    }
    if external {
        return true;
    }
    #[cfg(target_os = "macos")]
    let mounts = ["/Volumes"];
    #[cfg(target_os = "linux")]
    let mounts = ["/media", "/run/media", "/mnt"];
    if mounts.iter().any(|root| path.starts_with(root)) {
        return false;
    }
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    let mut fs = MaybeUninit::uninit();
    // SAFETY: path is NUL terminated. statfs writes the result on success.
    let fs = unsafe {
        if libc::statfs(path.as_ptr(), fs.as_mut_ptr()) != 0 {
            return false;
        }
        fs.assume_init()
    };
    #[cfg(target_os = "macos")]
    {
        fs.f_flags & libc::MNT_LOCAL as u32 != 0
    }
    #[cfg(target_os = "linux")]
    {
        // NFS, SMB, CIFS, SMB2. Custom mount locations need not be under /mnt.
        !matches!(fs.f_type as u32, 0x6969 | 0x517b | 0xff534d42 | 0xfe534d42)
    }
}

pub(super) fn enough_space(path: &Path) -> bool {
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    let mut stat = MaybeUninit::uninit();
    // SAFETY: path is NUL terminated. statvfs writes the result on success.
    let stat = unsafe {
        if libc::statvfs(path.as_ptr(), stat.as_mut_ptr()) != 0 {
            return false;
        }
        stat.assume_init()
    };
    u128::from(stat.f_frsize) * u128::from(stat.f_bavail) >= 512 * 1024 * 1024
}

impl Policy {
    pub fn accept_metadata(&self, meta: &std::fs::Metadata, device: &mut Option<u64>) -> bool {
        #[cfg(target_os = "macos")]
        {
            use std::os::macos::fs::MetadataExt;
            if !self.hidden && meta.st_flags() & libc::UF_HIDDEN != 0 {
                return false;
            }
        }
        self.external || *device.get_or_insert(meta.dev()) == meta.dev()
    }
}
