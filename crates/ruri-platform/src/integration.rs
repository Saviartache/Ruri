use crate::Control;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use ruri_protocol::tr;
use std::collections::BTreeMap;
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

#[derive(Debug, PartialEq, Eq)]
struct Binding {
    key: HotKey,
    command: Option<(usize, usize)>,
    label: String,
}

type Shortcuts = BTreeMap<u32, Binding>;

/// Main-thread resources. Construct once, after the native event loop starts.
pub struct Integration {
    manager: Option<GlobalHotKeyManager>,
    active: Shortcuts,
    _tray: Option<Tray>,
    _sender: Sender<Control>,
}

impl Integration {
    /// Registers independent activation paths. A missing tray or shortcut is recoverable.
    pub fn new(sender: Sender<Control>, keys: Sender<u32>, shortcut: &str) -> (Self, Vec<String>) {
        callbacks(&sender, keys);
        let mut warnings = Vec::new();
        let mut integration = Self {
            manager: None,
            active: Shortcuts::new(),
            _tray: match tray(&mut warnings) {
                Ok(tray) => Some(tray),
                Err(error) => {
                    let message = tr(
                        "Tray unavailable",
                        "Значок в области уведомлений недоступен",
                    );
                    warnings.push(format!("{message}: {error}"));
                    None
                }
            },
            _sender: sender,
        };
        if wayland() {
            warnings.push(
                tr(
                    "Wayland: bind ruri --toggle in your compositor",
                    "Wayland: назначьте сочетание клавиш для ruri --toggle в настройках композитора",
                )
                .into(),
            );
        } else if let Err(error) = integration.set_shortcuts(shortcut, []) {
            warnings.push(error);
        }
        (integration, warnings)
    }

    pub fn shortcut(&self, id: u32) -> Option<Option<(usize, usize)>> {
        self.active.get(&id).map(|binding| binding.command)
    }

    /// The original configured spelling, including platform aliases, for the recorder.
    pub fn shortcut_label(&self, id: u32) -> Option<&str> {
        self.active.get(&id).map(|binding| binding.label.as_str())
    }

    /// Keep the previous set active until every new key is available.
    pub fn set_shortcuts<'a>(
        &mut self,
        shortcut: &str,
        commands: impl IntoIterator<Item = (usize, usize, &'a str)>,
    ) -> Result<(), String> {
        let next = shortcuts(shortcut, commands)?;
        if wayland() {
            // Validate and retain X11 bindings when editing the same profile in Wayland.
            return Ok(());
        }
        if self.active == next {
            return Ok(());
        }
        if self.manager.is_none() {
            self.manager = Some(GlobalHotKeyManager::new().map_err(|e| {
                let message = shortcut_service_error();
                format!("{message}: {e}")
            })?);
        }
        let manager = self.manager.as_ref().ok_or_else(shortcut_service_error)?;
        let mut added = Vec::new();
        let mut removed = Vec::new();
        for key in next.values().map(|binding| binding.key) {
            if self.active.contains_key(&key.id) {
                continue;
            }
            if let Err(e) = manager.register(key) {
                manager.unregister_all(&added).map_err(rollback_error)?;
                let message = tr("Shortcut unavailable", "Сочетание клавиш недоступно");
                return Err(format!("{message}: {key} ({e})"));
            }
            added.push(key);
        }
        for key in self.active.values().map(|binding| binding.key) {
            if next.contains_key(&key.id) {
                continue;
            }
            if let Err(e) = manager.unregister(key) {
                manager.register_all(&removed).map_err(rollback_error)?;
                manager.unregister_all(&added).map_err(rollback_error)?;
                let message = tr(
                    "Cannot release shortcut",
                    "Не удалось освободить сочетание клавиш",
                );
                return Err(format!("{message}: {key} ({e})"));
            }
            removed.push(key);
        }
        self.active = next;
        Ok(())
    }
}

impl Drop for Integration {
    fn drop(&mut self) {
        if let Some(manager) = &self.manager {
            for binding in self.active.values() {
                if manager.unregister(binding.key).is_err() {
                    let message = tr(
                        "Could not unregister a global shortcut",
                        "Не удалось отменить глобальное сочетание клавиш",
                    );
                    eprintln!("{message}");
                }
            }
        }
        MenuEvent::set_event_handler(None);
    }
}

fn shortcut_service_error() -> &'static str {
    tr(
        "Shortcut service unavailable",
        "Служба сочетаний клавиш недоступна",
    )
}

fn rollback_error(error: impl std::fmt::Display) -> String {
    let message = tr(
        "Cannot restore shortcuts",
        "Не удалось восстановить сочетания клавиш",
    );
    format!("{message}: {error}")
}

/// Native Wayland compositors control window visibility, focus and shortcuts.
pub fn wayland() -> bool {
    cfg!(target_os = "linux")
        && (std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var_os("WAYLAND_SOCKET").is_some()
            || std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s.eq_ignore_ascii_case("wayland")))
}

fn shortcuts<'a>(
    launcher: &str,
    commands: impl IntoIterator<Item = (usize, usize, &'a str)>,
) -> Result<Shortcuts, String> {
    let main = parse_shortcut(launcher)?;
    let mut keys = BTreeMap::from([(
        main.id,
        Binding {
            key: main,
            command: None,
            label: launcher.into(),
        },
    )]);
    for (i, j, shortcut) in commands {
        let key = parse_shortcut(shortcut).map_err(|e| format!("{e}: {shortcut}"))?;
        let binding = Binding {
            key,
            command: Some((i, j)),
            label: shortcut.into(),
        };
        if keys.insert(key.id, binding).is_some() {
            let message = tr("Duplicate shortcut", "Сочетание клавиш уже назначено");
            return Err(format!("{message}: {shortcut}"));
        }
    }
    Ok(keys)
}

fn parse_shortcut(value: &str) -> Result<HotKey, String> {
    // Older Windows application rules used "Win" for the Super modifier.
    let parsed = value.parse::<HotKey>().or_else(|error| {
        if !value
            .split('+')
            .any(|s| s.trim().eq_ignore_ascii_case("win"))
        {
            return Err(error);
        }
        value
            .split('+')
            .map(|s| {
                if s.trim().eq_ignore_ascii_case("win") {
                    "Super"
                } else {
                    s
                }
            })
            .collect::<Vec<_>>()
            .join("+")
            .parse()
    });
    let key = parsed.map_err(|_| tr("Invalid shortcut", "Недопустимое сочетание клавиш"))?;
    if key.mods.is_empty() {
        return Err(tr(
            "Choose a shortcut with at least one modifier",
            "Добавьте хотя бы одну клавишу-модификатор",
        )
        .into());
    }
    Ok(key)
}

fn dispatch(sender: &WeakSender<Control>, command: Control) {
    if let Some(sender) = sender.upgrade() {
        // Native callbacks cannot block the UI. Drop excess input on overload.
        let _ = sender.try_send(command);
    }
}

fn callbacks(sender: &Sender<Control>, keys: Sender<u32>) {
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            let _ = keys.try_send(event.id);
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
        &MenuItem::with_id("show", tr("Show Ruri", "Показать Ruri"), true, None),
        &MenuItem::with_id("settings", tr("Settings…", "Настройки…"), true, None),
        &MenuItem::with_id("quit", tr("Quit Ruri", "Выйти из Ruri"), true, None),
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
    fn shortcut_conflicts_use_key_identity() {
        assert_eq!(
            shortcuts("Alt+Space", [(0, 0, "alt + space")]).unwrap_err(),
            tr(
                "Duplicate shortcut: alt + space",
                "Сочетание клавиш уже назначено: alt + space"
            )
        );
        let keys = shortcuts("Alt+Space", [(1, 2, "Ctrl+Shift+K")]).unwrap();
        assert_eq!(
            keys[&parse_shortcut("Shift+Ctrl+K").unwrap().id].command,
            Some((1, 2))
        );
    }

    #[test]
    fn native_capture_returns_the_saved_spelling_for_every_binding() {
        let keys = shortcuts("Alt+Space", [(2, 1, "Ctrl + wIN + N")]).unwrap();
        let launcher = &keys[&parse_shortcut("ALT+SPACE").unwrap().id];
        let application = &keys[&parse_shortcut("Super+Control+KeyN").unwrap().id];
        assert_eq!(launcher.label, "Alt+Space");
        assert_eq!(application.label, "Ctrl + wIN + N");
        assert_eq!(application.command, Some((2, 1)));
        assert!(shortcuts("Win+N", [(2, 1, "Super+N")]).is_err());
    }

    #[test]
    fn shortcut_does_not_repeat_or_steal_plain_keys() {
        assert!(!parse_shortcut("Alt + Space").unwrap().repeat);
        assert!(parse_shortcut("Ctrl+Shift+K").is_ok());
        assert!(parse_shortcut("Alt+").is_err());
        assert!(parse_shortcut("KeyA").is_err());
    }
}
