use crate::Control;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use std::sync::Arc;
use tokio::sync::mpsc::{Sender, WeakSender};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem},
};

/// Main-thread resources. Construct once, after the native event loop starts.
pub struct Integration {
    manager: Option<GlobalHotKeyManager>,
    active: Option<HotKey>,
    _tray: Option<TrayIcon>,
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
            _tray: match tray() {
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

fn tray() -> Result<TrayIcon, Box<dyn std::error::Error>> {
    let menu = Menu::with_items(&[
        &MenuItem::with_id("show", "Show Ruri", true, None),
        &MenuItem::with_id("settings", "Settings…", true, None),
        &MenuItem::with_id("quit", "Quit Ruri", true, None),
    ])?;
    Ok(TrayIconBuilder::new()
        .with_tooltip("Ruri")
        .with_icon(Icon::from_rgba(icon(), 32, 32)?)
        .with_menu_on_left_click(false)
        .with_menu(Box::new(menu))
        .build()?)
}

fn icon() -> Vec<u8> {
    let mut pixels = Vec::with_capacity(32 * 32 * 4);
    for y in 0i32..32 {
        for x in 0i32..32 {
            let corner = (x - x.clamp(7, 24)).pow(2) + (y - y.clamp(7, 24)).pow(2);
            let lens = (x - 14).pow(2) + (y - 13).pow(2);
            let color = if corner > 49 {
                [0; 4]
            } else if (25..=64).contains(&lens)
                || ((18..=25).contains(&y) && (x - y - 1).abs() <= 2)
                || ((6..=9).contains(&x) && (13..=25).contains(&y))
            {
                [255; 4]
            } else {
                [45, 99, 222, 255]
            };
            pixels.extend_from_slice(&color);
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_does_not_repeat_or_steal_plain_keys() {
        assert!(!parse_shortcut("Alt + Space").unwrap().repeat);
        assert!(parse_shortcut("Ctrl+Shift+K").is_ok());
        assert!(parse_shortcut("Alt+").is_err());
        assert!(parse_shortcut("KeyA").is_err());
    }
}
