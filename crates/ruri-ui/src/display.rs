use super::*;
use ruri_protocol::{Action, Icon, SearchResult};
use uikit::font::glyph;
use uikit::layout::{Sizable, gap};
use uikit::scrollbar;
use uikit::tokens::type_scale;
use uikit::widgets::{
    Choice, ChoiceList, Draggable, Ellipsis, Icon as Glyph, Modal, badge, column, container,
    ellipsis::Tone, modal, row,
};
use uikit::window::{Bar, frame};
use uikit::{Center, Fill};

mod emoji;
mod results;
mod toolbar;

pub(super) const SELECTED: &str = "selected-row";

fn action_icon(action: &Action) -> char {
    match action.id.as_str() {
        "" | "search" => glyph::SEARCH,
        "open" => glyph::EXTERNAL_LINK,
        "reveal" => glyph::FOLDER_OPEN,
        "copy" => glyph::COPY,
        "properties" => glyph::INFO_CIRCLE,
        "reindex" => glyph::REFRESH,
        "cancel_scan" => glyph::STOP_CIRCLE,
        "save" | "submit" => glyph::CHECK,
        "delete" => glyph::TRASH,
        _ if action.confirm => glyph::WARNING,
        _ => glyph::BOLT,
    }
}

pub(super) use results::{item, plugin_icon};

impl App {
    pub(super) fn view(&self, _: window::Id) -> window::View<'_, Message> {
        let mut bar = Bar::new(
            "Ruri",
            Message::Control(Control::Hide),
            Message::Minimize,
            Message::SwitchTheme,
        )
        .on_drag(Message::Drag);
        if self.pending.is_some() || !self.searching.is_empty() {
            bar = bar.extra(uikit::widgets::Label::note(tr("Working…", "Выполняется…")));
        }
        let body: Element<'_> = if let Some((prompt, _, _)) = &self.confirmation {
            Modal::new(modal::line(prompt))
                .title(tr("Confirm action", "Подтверждение действия"))
                .tone(badge::Tone::Caution)
                .rounded(frame::RADIUS)
                .frame_action(tr("Confirm", "Подтвердить"), Message::Confirm)
                .frame_action(tr("Cancel  Esc", "Отмена  Esc"), Message::Back)
                .into()
        } else if let Some(practice) = &self.practice {
            practice.view(theme::kit(self.config.theme).rendered().palette())
        } else {
            let inset = scrollbar::corner_inset(frame::RADIUS);
            column![self.toolbar(), self.content()]
                .width(Fill)
                .height(Fill)
                .padding(uikit::padding::bottom(inset))
                .into()
        };
        window::View::layered(
            bar,
            container(body).height(Fill).width(Fill),
            false,
            Some(window::grip(Message::Resize, None)),
        )
    }

    fn content(&self) -> Element<'_> {
        if let Some(selected) = self.menu {
            let rows = self.actions().iter().enumerate().map(|(i, action)| {
                let active = i == selected;
                Choice::new(
                    Glyph::new(action_icon(action)),
                    &action.title,
                    Message::Execute(i),
                )
                .compact()
                .selected(active, SELECTED)
                .source(if active { "Enter" } else { "" })
                .into()
            });
            return ChoiceList::new(rows).id("actions").into();
        }
        if let Some(draft) = &self.preferences {
            draft.view()
        } else if let Some(page) = self.session.pages.last() {
            self.page_view(page)
        } else if let Some((columns, labels)) = self.symbol_grid() {
            self.emoji_grid(columns, labels)
        } else {
            self.results()
        }
    }
}
