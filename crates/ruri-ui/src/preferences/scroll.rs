use super::{Message, Task, operation};
use uikit::scrollbar;

pub(super) const PANEL: &str = "settings-panel";
pub(super) const NAV: &str = "settings-navigation";
pub(super) const SECTION: &str = "settings-section";
pub(super) const CHOICE: &str = "settings-choice";

pub(super) fn open() -> Task<Message> {
    Task::batch([
        operation::focus(CHOICE),
        operation::snap_to(PANEL, operation::RelativeOffset::START),
        scrollbar::reveal(NAV, SECTION),
    ])
}

pub(super) fn reveal() -> Task<Message> {
    Task::batch([
        operation::focus(CHOICE),
        scrollbar::reveal(NAV, SECTION),
        scrollbar::reveal(PANEL, CHOICE),
    ])
}

pub(crate) fn reveal_focus() -> Task<Message> {
    scrollbar::reveal_focus(PANEL)
}
