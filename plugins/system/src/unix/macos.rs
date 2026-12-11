use super::{RpcError, run, tr, unavailable};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
use objc2_core_graphics::{CGEvent, CGEventFlags, CGEventTapLocation, CGPreflightPostEventAccess};

pub(super) async fn perform(id: &str) -> Result<(), RpcError> {
    let script = match id {
        "settings" => return run("/usr/bin/open", &["-b", "com.apple.systempreferences"]).await,
        "notifications" => {
            return run(
                "/usr/bin/open",
                &["x-apple.systempreferences:com.apple.Notifications-Settings.extension"],
            )
            .await;
        }
        "eject" => {
            r#"tell application "Finder" to eject (every disk whose ejectable is true and local volume is true)"#
        }
        "empty" => r#"tell application "Finder" to empty trash"#,
        "bin" => "tell application \"Finder\"\nactivate\nopen trash\nend tell",
        "logout" => r#"tell application "System Events" to log out"#,
        "lock" => return shortcut(12, CGEventFlags::MaskCommand | CGEventFlags::MaskControl),
        "task_view" => return shortcut(126, CGEventFlags::MaskControl),
        "previous_desktop" => return shortcut(123, CGEventFlags::MaskControl),
        "next_desktop" => return shortcut(124, CGEventFlags::MaskControl),
        "volume_up" => return media(0),
        "volume_down" => return media(1),
        "mute" => return media(7),
        "play" => return media(16),
        "next" => return media(17),
        "previous" => return media(18),
        _ => return Err(unavailable()),
    };
    run("/usr/bin/osascript", &["-e", script]).await
}

fn allowed() -> Result<(), RpcError> {
    CGPreflightPostEventAccess().then_some(()).ok_or_else(|| {
        RpcError::new(tr(
            "Allow Ruri under Privacy & Security → Accessibility",
            "Разрешите Ruri доступ в разделе «Конфиденциальность и безопасность → Универсальный доступ»",
        ))
    })
}

fn shortcut(code: u16, flags: CGEventFlags) -> Result<(), RpcError> {
    allowed()?;
    let down = CGEvent::new_keyboard_event(None, code, true).ok_or_else(unavailable)?;
    let up = CGEvent::new_keyboard_event(None, code, false).ok_or_else(unavailable)?;
    for event in [&down, &up] {
        CGEvent::set_flags(Some(event), flags);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(event));
    }
    Ok(())
}

fn media(key: isize) -> Result<(), RpcError> {
    allowed()?;
    // IOKit NX_SUBTYPE_AUX_CONTROL_BUTTONS encodes the key and key state in data1.
    let event = |state: isize| {
        NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
            NSEventType::SystemDefined,
            Default::default(),
            NSEventModifierFlags::from_bits_retain(state as usize),
            0.0,
            0,
            None,
            8,
            (key << 16) | state,
            -1,
        )
        .and_then(|event| event.CGEvent())
        .ok_or_else(unavailable)
    };
    for event in [event(0x0a00)?, event(0x0b00)?] {
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    }
    Ok(())
}
