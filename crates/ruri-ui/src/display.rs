use super::*;
use iced::widget::{column, container, row, scrollable, stack, text};
use iced::{Center, Fill};
use ruri_protocol::{Action, Icon, SearchResult};
use uikit::font::{ICON_SIZE, glyph, icon};
use uikit::layout::{Sizable, gap};
use uikit::scrollbar;
use uikit::tokens::type_scale;
use uikit::widgets::{Button, Draggable, Modal, Selectable, modal};
use uikit::window::{Frame, frame, header, resize_grip};

mod results;
mod toolbar;

const ROW_HEIGHT: f32 = 54.0;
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

fn symbol(code: char) -> iced::widget::Text<'static> {
    icon(code)
        .size(ICON_SIZE)
        .line_height(text::LineHeight::Relative(1.0))
}

pub(super) use results::item;

impl App {
    pub(super) fn view(&self, id: window::Id) -> Element<'_> {
        let title = header(id, "Ruri")
            .on_close(Message::Control(Control::Hide))
            .on_minimize(Message::Minimize)
            .without_maximize()
            .extra(self.header_extra())
            .rounded(frame::RADIUS);
        let title = Draggable::new(title).on_pick(Message::Drag);
        let body: Element<'_> = if let Some((prompt, _, _)) = &self.confirmation {
            Modal::new(modal::line(prompt).wrapping(text::Wrapping::WordOrGlyph))
                .title("Confirm action")
                .tone(modal::Tone::Caution)
                .rounded(frame::RADIUS)
                .action("Confirm", Message::Confirm)
                .action("Cancel  Esc", Message::Back)
                .into()
        } else {
            let inset = scrollbar::corner_inset(frame::RADIUS);
            column![self.toolbar()]
                .push((!self.notice.is_empty()).then(|| self.notice_bar()))
                .push(self.content())
                .width(Fill)
                .height(Fill)
                .padding(iced::padding::bottom(inset))
                .into()
        };
        let screen = column![title, container(body).height(Fill).width(Fill)];
        let grip = container(resize_grip(Message::Resize))
            .align_right(Fill)
            .align_bottom(Fill);
        Frame::new(stack![screen, grip]).into()
    }

    fn notice_bar(&self) -> Element<'_> {
        let label = text(&self.notice)
            .size(type_scale::LEAD)
            .wrapping(text::Wrapping::WordOrGlyph);
        let notice = scrollable(container(label).padding(scrollbar::safe(gap::SM)))
            .direction(scrollbar::vertical())
            .style(scrollbar::style())
            .width(Fill);
        let close = Button::icon(glyph::CLOSE).on_press(Message::DismissNotice);
        let line = row![container(notice).width(Fill).max_height(64), close]
            .spacing(gap::SM)
            .align_y(Center);
        container(line).padding([gap::XS, gap::LG]).into()
    }

    fn content(&self) -> Element<'_> {
        if let Some(selected) = self.menu {
            let mut list = column![].width(Fill);
            for (i, action) in self.actions().iter().enumerate() {
                let label = text(&action.title)
                    .size(type_scale::TITLE)
                    .wrapping(text::Wrapping::None);
                let mut line = row![
                    symbol(action_icon(action)),
                    container(label).width(Fill).clip(true)
                ]
                .align_y(Center)
                .spacing(gap::MD);
                if i == selected {
                    line = line.push(text("Enter").size(type_scale::BODY));
                }
                let mut content = container(line).center_y(Fill);
                if i == selected {
                    content = content.id(SELECTED);
                }
                list = list.push(
                    Selectable::new(content)
                        .padding([0.0, gap::MD])
                        .selected(i == selected)
                        .on_press(Message::Execute(i)),
                );
            }
            return scrollable(list.padding(scrollbar::symmetric([gap::XS, gap::LG])))
                .direction(scrollbar::vertical())
                .style(scrollbar::style())
                .id("actions")
                .width(Fill)
                .height(Fill)
                .into();
        }
        if let Some(draft) = &self.preferences {
            draft.view()
        } else if let Some(page) = self.session.pages.last() {
            self.page_view(page)
        } else {
            self.results()
        }
    }
}
