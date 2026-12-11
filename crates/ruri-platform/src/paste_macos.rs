use objc2_app_kit::{NSApplicationActivationOptions, NSPasteboard, NSRunningApplication};
use objc2_core_graphics::{CGEvent, CGEventFlags, CGPreflightPostEventAccess};

pub(super) fn sequence() -> u32 {
    NSPasteboard::generalPasteboard().changeCount() as u32
}

pub(super) fn return_focus(pid: u64) {
    if NSRunningApplication::currentApplication().isActive()
        && let Some(previous) =
            NSRunningApplication::runningApplicationWithProcessIdentifier(pid as i32)
    {
        previous.activateWithOptions(NSApplicationActivationOptions::empty());
    }
}

pub(super) fn send(pid: u64, revision: u32) -> Option<()> {
    if !CGPreflightPostEventAccess() {
        return None;
    }
    const ANSI_V: u16 = 0x09;
    let down = CGEvent::new_keyboard_event(None, ANSI_V, true)?;
    let up = CGEvent::new_keyboard_event(None, ANSI_V, false)?;
    if sequence() != revision || crate::unix_target::foreground_window() != Some(pid) {
        return None;
    }
    for event in [&down, &up] {
        CGEvent::set_flags(Some(event), CGEventFlags::MaskCommand);
        CGEvent::post_to_pid(pid as i32, Some(event));
    }
    Some(())
}
