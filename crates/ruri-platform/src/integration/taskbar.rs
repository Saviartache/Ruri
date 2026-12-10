use super::{TRAY_PIXELS, taskbar_pixels};
use ruri_protocol::tr;
use std::cell::RefCell;
use std::ptr::null_mut;
use std::rc::{Rc, Weak};
use tray_icon::{BadIcon, Icon, TrayIcon, TrayIconBuilder};
use windows_sys::Win32::{
    Foundation::{ERROR_SUCCESS, HWND, LPARAM, LRESULT, WPARAM},
    System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{WM_NCDESTROY, WM_SETTINGCHANGE, WM_THEMECHANGED},
    },
};
use windows_sys::w;

pub(super) type Tray = Rc<RefCell<Taskbar>>;

pub(super) struct Taskbar {
    icon: TrayIcon,
    light: bool,
}

impl Taskbar {
    fn sync_theme(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let light = light_taskbar();
        if self.light != light {
            self.icon.set_icon(Some(icon(light)?))?;
            self.light = light;
        }
        Ok(())
    }
}

fn light_taskbar() -> bool {
    let mut light = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: Both strings are terminated and the output buffer holds one DWORD.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut light).cast(),
            &mut size,
        )
    };
    // Older versions without this setting use a dark taskbar.
    status == ERROR_SUCCESS && light != 0
}

fn icon(light: bool) -> Result<Icon, BadIcon> {
    Icon::from_rgba(taskbar_pixels(TRAY_PIXELS, light), 64, 64)
}

pub(super) fn build(
    builder: TrayIconBuilder,
    warnings: &mut Vec<String>,
) -> Result<Tray, Box<dyn std::error::Error>> {
    let light = light_taskbar();
    let icon = builder.with_icon(icon(light)?).build()?;
    let hwnd = icon.window_handle();
    let tray = Rc::new(RefCell::new(Taskbar { icon, light }));
    // The hidden tray window outlives individual search windows, even in background mode.
    let listener = Box::into_raw(Box::new(Rc::downgrade(&tray)));
    // SAFETY: Installed on the creating thread; the window owns only a weak reference.
    if unsafe { SetWindowSubclass(hwnd, Some(on_message), 1, listener as usize) } == 0 {
        // SAFETY: Registration failed, so no callback can access the allocation.
        unsafe { drop(Box::from_raw(listener)) };
        warnings.push(
            tr(
                "Could not monitor the Windows taskbar theme",
                "Не удалось отслеживать тему панели задач Windows",
            )
            .into(),
        );
    } else {
        refresh(&tray);
    }
    Ok(tray)
}

fn refresh(tray: &Tray) {
    // set_icon sends synchronous window messages and may reenter this callback.
    if let Ok(mut state) = tray.try_borrow_mut()
        && let Err(error) = state.sync_theme()
    {
        let message = tr(
            "Could not update the Windows tray icon",
            "Не удалось обновить значок в области уведомлений Windows",
        );
        eprintln!("{message}: {error}");
    }
}

unsafe extern "system" fn on_message(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    let listener = data as *mut Weak<RefCell<Taskbar>>;
    match message {
        WM_SETTINGCHANGE | WM_THEMECHANGED => {
            // SAFETY: Upgrade before calling Win32 again, while the subclass is installed.
            if let Some(tray) = unsafe { (*listener).upgrade() } {
                refresh(&tray);
            }
        }
        WM_NCDESTROY => {
            // SAFETY: Release the allocation once, after detaching the callback.
            if unsafe { RemoveWindowSubclass(hwnd, Some(on_message), id) } != 0 {
                unsafe { drop(Box::from_raw(listener)) };
            }
        }
        _ => {}
    }
    // SAFETY: Forward all messages and their original arguments to the tray window.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}
