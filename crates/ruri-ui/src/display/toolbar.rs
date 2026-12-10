use super::*;
use iced::widget::{Row, column, image, tooltip};
use ruri_protocol::View;
use std::borrow::Cow;
use std::sync::LazyLock;
use uikit::control::CONTROL_HEIGHT;
use uikit::widgets::{Button, ButtonVariant, TextInput};
use uikit::window::theme_switch;

fn hint<'a>(content: impl Into<Element<'a>>, label: impl Into<Cow<'a, str>>) -> Element<'a> {
    let label = text(label.into())
        .size(type_scale::LEAD)
        .wrapping(text::Wrapping::WordOrGlyph);
    tooltip(
        content,
        container(label).max_width(360),
        tooltip::Position::Bottom,
    )
    .gap(gap::XS)
    .padding(gap::SM)
    .style(uikit::container::card)
    .into()
}

fn tool<'a>(symbol: char, label: impl Into<Cow<'a, str>>, msg: Message) -> Element<'a> {
    let button = Button::new(container(icon(symbol).size(16)).center(CONTROL_HEIGHT))
        .variant(ButtonVariant::Neutral)
        .padding(0)
        .on_press(msg);
    hint(button, label)
}

impl App {
    pub(super) fn header_extra(&self) -> Element<'_> {
        let mut extra = row![].spacing(gap::MD).align_y(Center);
        if !self.notice.is_empty() {
            let label = text(&self.notice)
                .size(type_scale::BODY)
                .wrapping(text::Wrapping::None);
            let notice = container(label).max_width(320).max_height(18).clip(true);
            extra = extra.push(hint(notice, self.notice.as_str()));
        } else if self.pending.is_some() || !self.searching.is_empty() {
            extra = extra.push(
                text("Working…")
                    .size(type_scale::BODY)
                    .style(text::secondary),
            );
        }
        extra.push(theme_switch(Message::SwitchTheme)).into()
    }

    pub(super) fn toolbar(&self) -> Element<'_> {
        static LOGO: LazyLock<image::Handle> =
            LazyLock::new(|| image::Handle::from_rgba(64, 64, ruri_platform::APP_ICON.as_slice()));
        let logo = image(LOGO.clone()).width(32).height(32);
        let mut bar = row![Draggable::new(logo).on_pick(Message::Drag)]
            .spacing(gap::SM)
            .align_y(Center);
        let search = &self.session.search;
        let page = self.session.pages.last().map(|p| &p.view);
        if self.preferences.is_some()
            || self.menu.is_some()
            || page.is_some()
            || search.scope.is_some()
        {
            bar = bar.push(tool(glyph::CHEVRON_LEFT, "Back  Esc", Message::Back));
        }
        if let Some(draft) = &self.preferences {
            let guide = text(draft.hint())
                .size(type_scale::BODY)
                .wrapping(text::Wrapping::None)
                .style(text::secondary);
            let title = column![text("Settings").size(type_scale::TITLE), guide];
            let title = container(title)
                .width(Fill)
                .max_height(CONTROL_HEIGHT)
                .clip(true);
            bar = bar
                .push(title)
                .push(Button::primary("Save settings").hug().on_press_maybe(
                    (!self.saving()).then_some(Message::Preferences(preferences::Change::Save)),
                ));
        } else {
            bar = self.navigation(bar, page);
            bar = bar.push(tool(
                glyph::COG,
                format!("Settings  {CMD}+,"),
                Message::Control(Control::Settings),
            ));
        }
        container(bar).padding([gap::SM, gap::MD]).into()
    }

    fn navigation<'a>(
        &'a self,
        mut bar: Row<'a, Message>,
        page: Option<&'a View>,
    ) -> Row<'a, Message> {
        if self.menu.is_some() {
            return bar.push(text("Actions").size(type_scale::TITLE).width(Fill));
        }
        if let Some(view) = page {
            let title = text(pages::title(view))
                .size(type_scale::TITLE)
                .wrapping(text::Wrapping::None);
            bar = bar.push(container(title).width(Fill).clip(true));
            if matches!(
                view,
                View::List {
                    cursor: Some(_),
                    ..
                } | View::Table {
                    cursor: Some(_),
                    ..
                }
            ) {
                bar = bar.push(tool(glyph::ARROW_RIGHT, "Next page  PgDn", Message::Page));
            }
        } else {
            let search = &self.session.search;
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
                    .size(type_scale::TITLE)
                    .on_input(Message::Query),
            );
        }
        if let Some(action) = self.actions().first() {
            let label = if matches!(page, Some(View::Form { .. })) {
                format!("{}  {CMD}+Enter", action.title)
            } else {
                format!("{}  Enter", action.title)
            };
            let primary = if page.is_some() {
                let title = text(&action.title)
                    .size(type_scale::LEAD)
                    .wrapping(text::Wrapping::None);
                let button = Button::new(container(title).max_width(130).clip(true))
                    .on_press(Message::Execute(0));
                hint(button, label)
            } else {
                tool(glyph::PLAY, label, Message::Execute(0))
            };
            bar = bar.push(primary).push(tool(
                glyph::BARS,
                format!("Actions  {CMD}+K"),
                Message::Menu,
            ));
        }
        bar
    }
}
