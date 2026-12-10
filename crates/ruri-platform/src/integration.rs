use crate::Control;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use std::sync::Arc;
use tokio::sync::mpsc::{Sender, WeakSender};
#[cfg(not(windows))]
use tray_icon::{Icon, TrayIcon as Tray};
use tray_icon::{
    MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem},
};

#[cfg(windows)]
mod taskbar;
#[cfg(windows)]
use taskbar::Tray;

const TRAY_PIXELS: &[u8; 64 * 64 * 4] = include_bytes!(concat!(env!("OUT_DIR"), "/tray.rgba"));

/// Main-thread resources. Construct once, after the native event loop starts.
pub struct Integration {
    manager: Option<GlobalHotKeyManager>,
    active: Option<HotKey>,
    _tray: Option<Tray>,
    _sender: Sender<Control>,
}

impl Integration {
    /// Registers independent activation paths. A missing tray or shortcut is recoverable.
    pub fn new(sender: Sender<Control>, shortcut: &str) -> (Self, Vec<String>) {
        callbacks(&sender);
        let mut warnings = Vec::new();
        let mut integration = Self {
            manager: None,
            active: None,
            _tray: match tray(&mut warnings) {
                Ok(tray) => Some(tray),
                Err(error) => {
                    warnings.push(format!("Tray unavailable: {error}"));
                    None
                }
            },
            _sender: sender,
        };
        if let Err(error) = integration.set_shortcut(shortcut) {
            warnings.push(error);
        }
        (integration, warnings)
    }

    /// Registers the replacement before releasing the old shortcut.
    pub fn set_shortcut(&mut self, shortcut: &str) -> Result<(), String> {
        if wayland() {
            return Err("Wayland: bind ruri --toggle in your compositor".into());
        }
        let next = parse_shortcut(shortcut)?;
        if self.active == Some(next) {
            return Ok(());
        }
        if self.manager.is_none() {
            self.manager = Some(GlobalHotKeyManager::new().map_err(|e| e.to_string())?);
        }
        let manager = self
            .manager
            .as_ref()
            .ok_or("Shortcut service unavailable")?;
        manager
            .register(next)
            .map_err(|e| format!("Shortcut unavailable: {e}"))?;
        if let Some(old) = self.active
            && let Err(error) = manager.unregister(old)
        {
            manager.unregister(next).map_err(|e| {
                format!("Failed to release the previous shortcut ({error}) and replacement ({e})")
            })?;
            return Err(format!("Failed to release the previous shortcut: {error}"));
        }
        self.active = Some(next);
        Ok(())
    }
}

impl Drop for Integration {
    fn drop(&mut self) {
        if let (Some(manager), Some(key)) = (&self.manager, self.active)
            && manager.unregister(key).is_err()
        {
            eprintln!("Could not unregister the global shortcut");
        }
        MenuEvent::set_event_handler(None);
    }
}

/// Native Wayland compositors control window visibility, focus and shortcuts.
pub fn wayland() -> bool {
    cfg!(target_os = "linux")
        && (std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var_os("WAYLAND_SOCKET").is_some()
            || std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s.eq_ignore_ascii_case("wayland")))
}

fn parse_shortcut(value: &str) -> Result<HotKey, String> {
    let key = value.parse::<HotKey>().map_err(|_| "Invalid shortcut")?;
    if key.mods.is_empty() {
        return Err("Choose a shortcut with at least one modifier".into());
    }
    Ok(key)
}

fn dispatch(sender: &WeakSender<Control>, command: Control) {
    if let Some(sender) = sender.upgrade() {
        // Native callbacks cannot block the UI. Drop excess input on overload.
        let _ = sender.try_send(command);
    }
}

fn callbacks(sender: &Sender<Control>) {
    let keys = sender.downgrade();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            dispatch(&keys, Control::Toggle);
        }
    }));
    let clicks = sender.downgrade();
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            dispatch(&clicks, Control::Toggle);
        }
    }));
    let menu = sender.downgrade();
    MenuEvent::set_event_handler(Some(Arc::new(move |event| {
        let command = match event.id.0.as_str() {
            "show" => Control::Show,
            "settings" => Control::Settings,
            "quit" => Control::Quit,
            _ => return,
        };
        dispatch(&menu, command);
    })));
}

fn tray(_warnings: &mut Vec<String>) -> Result<Tray, Box<dyn std::error::Error>> {
    let menu = Menu::with_items(&[
        &MenuItem::with_id("show", "Show Ruri", true, None),
        &MenuItem::with_id("settings", "Settings…", true, None),
        &MenuItem::with_id("quit", "Quit Ruri", true, None),
    ])?;
    let builder = TrayIconBuilder::new()
        .with_tooltip("Ruri")
        .with_menu_on_left_click(false)
        .with_menu(Box::new(menu));
    #[cfg(windows)]
    {
        taskbar::build(builder, _warnings)
    }
    #[cfg(not(windows))]
    {
        // macOS draws the template at 18 points. Other platforms choose their own size.
        let icon = Icon::from_rgba_with_scale(TRAY_PIXELS.to_vec(), 64, 64, 64. / 18.)?;
        #[cfg(target_os = "macos")]
        let builder = builder.with_icon_templated(icon);
        #[cfg(not(target_os = "macos"))]
        let builder = builder.with_icon(icon);
        Ok(builder.build()?)
    }
}

#[cfg(any(windows, test))]
fn taskbar_pixels(mask: &[u8], light: bool) -> Vec<u8> {
    let mut pixels = mask.to_vec();
    if !light {
        for pixel in pixels.as_chunks_mut::<4>().0 {
            if pixel[3] != 0 {
                pixel[..3].fill(255);
            }
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_tray_tracks_the_taskbar_without_changing_the_silhouette() {
        let png = include_bytes!(concat!(env!("OUT_DIR"), "/tray.png"));
        let mask = tiny_skia::Pixmap::decode_png(png)
            .unwrap()
            .take_demultiplied();
        for (light, ink) in [(false, 255), (true, 0)] {
            let pixels = taskbar_pixels(&mask, light);
            assert_eq!(pixels.len(), mask.len());
            let actual = pixels.as_chunks::<4>().0;
            for (p, src) in actual.iter().zip(mask.as_chunks::<4>().0) {
                assert_eq!(p[3], src[3]);
                if src[3] != 0 {
                    assert_eq!(p[..3], [ink; 3]);
                }
            }
        }
    }

    #[test]
    fn shortcut_does_not_repeat_or_steal_plain_keys() {
        assert!(!parse_shortcut("Alt + Space").unwrap().repeat);
        assert!(parse_shortcut("Ctrl+Shift+K").is_ok());
        assert!(parse_shortcut("Alt+").is_err());
        assert!(parse_shortcut("KeyA").is_err());
    }
}
