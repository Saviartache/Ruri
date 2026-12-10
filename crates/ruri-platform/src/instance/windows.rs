use interprocess::local_socket::{
    GenericNamespaced, ListenerOptions, Name,
    tokio::{Listener, Stream, prelude::*},
};
use interprocess::os::windows::{
    local_socket::ListenerOptionsExt, security_descriptor::SecurityDescriptor,
};
use std::io::{self, ErrorKind};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::ptr::null_mut;
use widestring::{U16CStr, U16CString};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{
        Authorization::ConvertSidToStringSidW, GetTokenInformation, SECURITY_MAX_SID_SIZE,
        TOKEN_QUERY, TOKEN_USER, TokenSessionId, TokenUser,
    },
    System::Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION},
};

pub(super) struct Endpoint {
    pub lock: PathBuf,
    pipe: String,
    owner: Owner,
}

impl Endpoint {
    pub fn new(name: &str) -> io::Result<Self> {
        let owner = Owner::for_pid(std::process::id())?;
        let pipe = format!("{name}-{}-{}", owner.sid, owner.session);
        let dir = dirs::data_local_dir()
            .ok_or(ErrorKind::NotFound)?
            .join("Ruri");
        std::fs::create_dir_all(&dir)?;
        Ok(Self {
            lock: dir.join(format!("{pipe}.lock")),
            pipe,
            owner,
        })
    }

    pub fn name(&self) -> io::Result<Name<'_>> {
        self.pipe.as_str().to_ns_name::<GenericNamespaced>()
    }

    pub fn check(&self, stream: &Stream) -> io::Result<()> {
        let pid = stream
            .peer_creds()?
            .pid()
            .ok_or(ErrorKind::PermissionDenied)?;
        if Owner::for_pid(pid)? != self.owner {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }

    pub fn listen(&self) -> io::Result<Listener> {
        let acl = U16CString::from_str(format!("D:P(A;;GA;;;{})", self.owner.sid))
            .map_err(|_| ErrorKind::InvalidData)?;
        ListenerOptions::new()
            .name(self.name()?)
            .security_descriptor(SecurityDescriptor::deserialize(&acl)?)
            .create_tokio()
    }
}

#[derive(Eq, PartialEq)]
struct Owner {
    sid: String,
    session: u32,
}

impl Owner {
    fn for_pid(pid: u32) -> io::Result<Self> {
        // SAFETY: OpenProcess and OpenProcessToken return owned handles on success.
        // Neither handle is inherited or escapes the scope of the token query.
        let token = unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return Err(io::Error::last_os_error());
            }
            let process = OwnedHandle::from_raw_handle(process);
            let mut token = null_mut();
            if OpenProcessToken(process.as_raw_handle(), TOKEN_QUERY, &mut token) == 0 {
                return Err(io::Error::last_os_error());
            }
            OwnedHandle::from_raw_handle(token)
        };
        let mut session = 0u32;
        let mut size = 0;
        #[repr(C)]
        struct UserBuffer {
            header: TOKEN_USER,
            storage: [u8; SECURITY_MAX_SID_SIZE as usize],
        }
        let mut user = std::mem::MaybeUninit::<UserBuffer>::uninit();
        // SAFETY: both outputs are correctly aligned and sized. Windows writes
        // the SID within user, which stays in place until the SID has been copied.
        unsafe {
            if GetTokenInformation(
                token.as_raw_handle(),
                TokenSessionId,
                (&raw mut session).cast(),
                size_of::<u32>() as u32,
                &mut size,
            ) == 0
                || GetTokenInformation(
                    token.as_raw_handle(),
                    TokenUser,
                    user.as_mut_ptr().cast(),
                    size_of::<UserBuffer>() as u32,
                    &mut size,
                ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let mut encoded = null_mut();
            if ConvertSidToStringSidW((*user.as_ptr()).header.User.Sid, &mut encoded) == 0 {
                return Err(io::Error::last_os_error());
            }
            // ConvertSidToStringSidW allocates a NUL-terminated UTF-16 string with LocalAlloc.
            let sid = U16CStr::from_ptr_str(encoded).to_string();
            LocalFree(encoded.cast());
            Ok(Self {
                sid: sid.map_err(|_| ErrorKind::InvalidData)?,
                session,
            })
        }
    }
}
