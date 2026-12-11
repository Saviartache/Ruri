use ruri_plugin_sdk::{Outcome, RpcError, tr};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HWND};
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Accessibility::HWINEVENTHOOK;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CHANGED: u32 = WM_APP + 1;

pub(super) unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    // SAFETY: out-of-context notifications run on the registering message thread.
    unsafe { PostThreadMessageW(GetCurrentThreadId(), CHANGED, 0, 0) };
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Owner {
    pid: u32,
    created: u64,
}

fn process(hwnd: HWND) -> Option<(Owner, PathBuf)> {
    let mut pid = 0;
    // SAFETY: Win32 validates the HWND. The writable buffer length is in UTF-16 units.
    unsafe {
        if GetWindowThreadProcessId(hwnd, &mut pid) == 0 || pid == GetCurrentProcessId() {
            return None;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut path = [0; 2048];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut len);
        let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
        let times = GetProcessTimes(handle, &mut start, &mut end, &mut kernel, &mut user);
        CloseHandle(handle);
        let owner = Owner {
            pid,
            created: u64::from(start.dwHighDateTime) << 32 | u64::from(start.dwLowDateTime),
        };
        (ok != 0 && times != 0).then(|| {
            let path = OsString::from_wide(&path[..len as usize]).into();
            (owner, path)
        })
    }
}

fn same(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

fn top(hwnd: HWND) -> bool {
    // SAFETY: these accessors only inspect the given window handle.
    unsafe { IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, GW_OWNER).is_null() }
}

struct Lookup<'a> {
    path: &'a Path,
    found: HWND,
}

unsafe extern "system" fn inspect(hwnd: HWND, data: isize) -> i32 {
    // SAFETY: EnumWindows runs synchronously with a unique pointer to the stack lookup.
    let lookup = unsafe { &mut *(data as *mut Lookup<'_>) };
    if top(hwnd) && process(hwnd).is_some_and(|(_, p)| same(&p, lookup.path)) {
        lookup.found = hwnd;
        return 0;
    }
    1
}

pub(crate) fn shortcut(path: &Path, mode: &str) -> Result<Outcome, RpcError> {
    let mut lookup = Lookup {
        path,
        found: null_mut(),
    };
    if mode != "Launch" {
        // SAFETY: lookup outlives the synchronous enumeration and all its callbacks.
        unsafe { EnumWindows(Some(inspect), (&mut lookup as *mut Lookup<'_>) as isize) };
    }
    let hwnd = lookup.found;
    if hwnd.is_null() {
        // Recheck the file after the window enumeration, immediately before shell execution.
        if !ruri_app_catalog::valid_path(path, false) || open::that(path).is_err() {
            return Err(RpcError::new(tr(
                "Could not launch the configured application",
                "Не удалось запустить указанное приложение",
            )));
        }
        return Ok(Outcome::None);
    }
    // SAFETY: Win32 rejects invalid handles if the target has exited.
    unsafe {
        if mode == "Toggle visibility" && hwnd == GetForegroundWindow() {
            ShowWindowAsync(hwnd, SW_MINIMIZE);
        } else {
            if IsIconic(hwnd) != 0 {
                ShowWindowAsync(hwnd, SW_RESTORE);
            }
            if SetForegroundWindow(hwnd) == 0 {
                return Err(RpcError::new(tr(
                    "Could not activate the application window",
                    "Не удалось активировать окно приложения",
                )));
            }
        }
    }
    Ok(Outcome::None)
}

struct Rule {
    path: PathBuf,
    pending: Option<(HWND, Owner, Option<Instant>)>,
}

pub(super) struct Rules {
    entries: Vec<Rule>,
    delay: Duration,
}

impl Rules {
    pub fn new(paths: &[PathBuf], delay: Duration) -> Self {
        let entries = paths
            .iter()
            .map(|path| Rule {
                path: path.clone(),
                pending: None,
            })
            .collect();
        Self { entries, delay }
    }

    pub fn run(&mut self) {
        let mut msg = MSG::default();
        self.observe();
        // SAFETY: msg is a valid out parameter and there is no HWND filter.
        while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
            if matches!(msg.message, CHANGED | WM_TIMER) {
                self.observe();
            }
        }
    }

    fn observe(&mut self) {
        if self.entries.is_empty() {
            return;
        }
        // SAFETY: this getter requires no caller-owned resources.
        let active = unsafe { GetForegroundWindow() };
        let Some((identity, path)) = process(active) else {
            return;
        };
        let now = Instant::now();
        for rule in &mut self.entries {
            if same(&path, &rule.path) {
                rule.pending = top(active).then_some((active, identity, None));
                continue;
            }
            if let Some((hwnd, owner, started)) = &mut rule.pending {
                if now.duration_since(*started.get_or_insert(now)) < self.delay {
                    continue;
                }
                let (hwnd, owner) = (*hwnd, *owner);
                rule.pending = None;
                if top(hwnd)
                    && process(hwnd).is_some_and(|(id, exe)| owner == id && same(&exe, &rule.path))
                {
                    // SAFETY: target identity was rechecked. Never force-terminate or retry.
                    unsafe {
                        if active == GetForegroundWindow()
                            && PostMessageW(hwnd, WM_CLOSE, 0, 0) == 0
                        {
                            eprintln!(
                                "{}",
                                tr(
                                    "Auto Quit could not request a window close",
                                    "Не удалось отправить запрос на автозакрытие окна"
                                )
                            );
                        }
                    }
                }
            }
        }
    }
}
