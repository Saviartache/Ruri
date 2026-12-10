use super::*;
use iced::widget::{column, container, image, row, scrollable, text};
use iced::{Center, Fill};
use ruri_protocol::{Icon, SearchResult};
use std::sync::LazyLock;
use uikit::font::{glyph, icon};
use uikit::layout::{Sizable, gap};
use uikit::scrollbar;
use uikit::tokens::type_scale;
use uikit::widgets::{Badge, Button, Draggable, Modal, Selectable, TextInput, modal};
use uikit::window::{Frame, frame, header, theme_switch};

mod footer;

pub(super) const ROW_HEIGHT: f32 = 54.0;

fn glyph(icon: Icon) -> char {
    match icon {
        Icon::Command => glyph::TERMINAL,
        Icon::Document => glyph::FILE_TEXT,
        Icon::File => glyph::FILE,
        Icon::Folder => glyph::FOLDER,
        Icon::Person => glyph::USER,
        Icon::Table => glyph::TABLE,
        Icon::Plugin => glyph::PUZZLE_PIECE,
        Icon::Search => glyph::SEARCH,
    }
}

pub(super) fn item<'a>(
    item: &'a SearchResult,
    i: usize,
    active: bool,
    source: &'a str,
) -> Element<'a> {
    let line = |s: &'a str| text(s).wrapping(text::Wrapping::None);
    let label = column![
        line(&item.title).size(type_scale::TITLE),
        line(&item.subtitle)
            .size(type_scale::LEAD)
            .style(text::secondary),
    ]
    .spacing(gap::XS);
    let symbol = icon(glyph(item.icon)).size(18).style(text::primary);
    let content = row![
        container(symbol)
            .center(32)
            .style(uikit::container::pill_badge),
        container(label).width(Fill).clip(true),
        container(line(source).size(type_scale::BODY).style(text::secondary))
            .max_width(150)
            .clip(true),
    ]
    .spacing(gap::MD)
    .align_y(Center);
    Selectable::new(content)
        .selected(active)
        .on_press(Message::Pick(i))
        .h(ROW_HEIGHT)
        .into()
}

impl App {
    pub(super) fn view(&self, id: window::Id) -> Element<'_> {
        let title = header(id, "Ruri")
            .on_close(Message::Control(Control::Hide))
            .on_minimize(Message::Minimize)
            .without_maximize()
            .extra(theme_switch(Message::SwitchTheme))
            .rounded(frame::RADIUS);
        let title = Draggable::new(title).on_pick(Message::Drag);
        let body: Element<'_> = if let Some((prompt, _, _)) = &self.confirmation {
            Modal::new(modal::line(prompt).wrapping(text::Wrapping::WordOrGlyph))
                .title("Confirm action")
                .tone(modal::Tone::Caution)
                .action("Confirm", Message::Confirm)
                .action("Cancel", Message::Back)
                .into()
        } else {
            column![self.toolbar(), self.content()].into()
        };
        Frame::new(column![
            title,
            container(body).height(Fill).width(Fill),
            self.footer()
        ])
        .into()
    }

    fn content(&self) -> Element<'_> {
        if let Some(selected) = self.menu {
            let mut list = column![].width(Fill);
            for (i, action) in self.actions().iter().enumerate() {
                let label = text(&action.title)
                    .size(type_scale::TITLE)
                    .wrapping(text::Wrapping::None);
                list = list.push(
                    Selectable::new(label)
                        .selected(i == selected)
                        .on_press(Message::Execute(i)),
                );
            }
            return scrollable(list.padding(scrollbar::safe(gap::SM)))
                .direction(scrollbar::vertical())
                .style(scrollbar::style())
                .id("actions")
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

    fn toolbar(&self) -> Element<'_> {
        static LOGO: LazyLock<image::Handle> =
            LazyLock::new(|| image::Handle::from_rgba(64, 64, ruri_platform::APP_ICON.as_slice()));
        let logo = image(LOGO.clone()).width(32).height(32);
        let mut bar = row![Draggable::new(logo).on_pick(Message::Drag)]
            .spacing(gap::MD)
            .align_y(Center);
        let search = &self.session.search;
        let title = if self.menu.is_some() {
            Some("Actions")
        } else if self.preferences.is_some() {
            Some("Settings")
        } else {
            self.session.pages.last().map(|p| pages::title(&p.view))
        };
        if title.is_some() || search.scope.is_some() {
            bar = bar.push(Button::neutral("‹  Back").hug().on_press(Message::Back));
        }
        if let Some(title) = title {
            bar = bar.push(
                container(text(title).wrapping(text::Wrapping::None))
                    .width(Fill)
                    .clip(true),
            );
        } else {
            if let Some(scope) = &search.scope {
                bar = bar.push(
                    container(Badge::accent(&scope.title))
                        .max_width(130)
                        .max_height(32)
                        .clip(true),
                );
            }
            bar = bar.push(
                TextInput::new("Search files, plugins and commands…", &search.query)
                    .id("query")
                    .size(16)
                    .on_input(Message::Query),
            );
        }
        if self.preferences.is_none() {
            bar = bar.push(
                Button::secondary("Settings")
                    .hug()
                    .on_press(Message::Control(Control::Settings)),
            );
        }
        container(bar).padding([gap::SM, gap::MD]).into()
    }

    fn results(&self) -> Element<'_> {
        let search = &self.session.search;
        if search.results.is_empty() {
            let message = if self.searching.is_empty() {
                "No results"
            } else {
                "Searching…"
            };
            return container(text(message).style(text::secondary))
                .center(Fill)
                .into();
        }
        let label = if search.query.is_empty() {
            "Quick access"
        } else {
            "Results"
        };
        let mut list = column![container(Badge::new(label)).padding([gap::XS, gap::MD])];
        for (i, hit) in search.results.iter().enumerate() {
            let source = self
                .plugins
                .iter()
                .find(|p| p.manifest.id == hit.plugin)
                .map_or(hit.plugin.as_str(), |p| &p.manifest.name);
            list = list.push(item(&hit.item, i, i == search.selected, source));
        }
        scrollable(list.padding(scrollbar::safe(gap::SM)))
            .id("results")
            .direction(scrollbar::vertical())
            .style(scrollbar::style())
            .height(Fill)
            .into()
    }
}
