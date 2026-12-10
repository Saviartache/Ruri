use super::*;
use ruri_protocol::View;
use uikit::control::CONTROL_HEIGHT;
use uikit::window::{resize_grip, style::status_bar_rounded};

impl App {
    fn status(&self) -> Element<'_> {
        let label = if self.pending.is_some() || !self.searching.is_empty() {
            text("Working…")
        } else if !self.notice.is_empty() {
            text(&self.notice)
        } else if let Some(draft) = &self.preferences {
            text(draft.hint())
        } else {
            text("Ruri")
        };
        container(label.size(type_scale::LEAD).style(text::secondary))
            .center_y(CONTROL_HEIGHT)
            .width(Fill)
            .clip(true)
            .into()
    }

    pub(super) fn footer(&self) -> Element<'_> {
        let mut bar = row![self.status()].spacing(gap::SM).align_y(Center);
        if self.confirmation.is_some() {
            bar = bar.push(Badge::new("Esc  Cancel"));
        } else if self.preferences.is_some() {
            bar = bar.push(Button::primary("Save settings").hug().on_press_maybe(
                (!self.saving()).then_some(Message::Preferences(preferences::Change::Save)),
            ));
        } else {
            let view = self.session.pages.last().map(|p| &p.view);
            if matches!(
                view,
                Some(
                    View::List {
                        cursor: Some(_),
                        ..
                    } | View::Table {
                        cursor: Some(_),
                        ..
                    }
                )
            ) {
                bar = bar.push(Button::neutral("Next page").hug().on_press(Message::Page));
            }
            let index = self.menu.unwrap_or(0);
            if let Some(action) = self.actions().get(index) {
                let shortcut = if self.menu.is_none() && matches!(view, Some(View::Form { .. })) {
                    if cfg!(target_os = "macos") {
                        "Cmd+Enter"
                    } else {
                        "Ctrl+Enter"
                    }
                } else {
                    "↵"
                };
                let label = text(format!("{}   {shortcut}", action.title))
                    .size(type_scale::LEAD)
                    .wrapping(text::Wrapping::None);
                bar = bar.push(
                    Button::new(container(label).max_width(190).clip(true))
                        .on_press(Message::Execute(index)),
                );
                let menu = if cfg!(target_os = "macos") {
                    "Actions   ⌘ K"
                } else {
                    "Actions   Ctrl K"
                };
                bar = bar.push(Button::secondary(menu).hug().on_press(Message::Menu));
            }
        }
        let grip = container(resize_grip(Message::Resize)).align_bottom(CONTROL_HEIGHT);
        container(bar.push(grip))
            .padding([gap::XS, gap::SM])
            .style(|theme| status_bar_rounded(theme, frame::RADIUS))
            .into()
    }
}
