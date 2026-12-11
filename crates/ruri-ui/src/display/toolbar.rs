use super::*;
use iced::widget::{Stack, image};
use ruri_protocol::View;
use std::sync::LazyLock;
use uikit::control::CONTROL_HEIGHT;
use uikit::widgets::{Button, ButtonVariant, Neon, TextInput};
use uikit::window::theme_switch;

impl App {
    pub(super) fn header_extra(&self) -> Element<'_> {
        let mut extra = row![].spacing(gap::MD).align_y(Center);
        if self.pending.is_some() || !self.searching.is_empty() {
            extra = extra.push(
                text(tr("Working…", "Выполняется…"))
                    .size(type_scale::BODY)
                    .style(text::secondary),
            );
        }
        extra.push(theme_switch(Message::SwitchTheme)).into()
    }

    fn section(&self) -> Option<&str> {
        if self.preferences.is_some() {
            Some(tr("Settings", "Настройки"))
        } else if self.menu.is_some() {
            Some(tr("Actions", "Действия"))
        } else {
            self.session
                .pages
                .last()
                .map(|page| pages::title(&page.view))
        }
    }

    pub(super) fn toolbar(&self) -> Element<'_> {
        static LOGO: LazyLock<image::Handle> =
            LazyLock::new(|| image::Handle::from_rgba(64, 64, ruri_platform::APP_ICON.as_slice()));
        let logo = image(LOGO.clone()).width(32).height(32);
        let mut bar = row![Draggable::new(logo).on_pick(Message::Drag)]
            .spacing(gap::SM)
            .align_y(Center)
            .width(Fill);
        let section = self.section();
        let search = &self.session.search;
        if let Some(name) = section {
            let label = text(name)
                .size(type_scale::TITLE)
                .wrapping(text::Wrapping::None);
            let title = container(label)
                .width(Fill)
                .center_y(CONTROL_HEIGHT)
                .clip(true);
            bar = bar.push(self.status_line(title));
        } else {
            let prompt = search.scope.as_ref().map_or_else(
                || {
                    tr(
                        "Search apps, files and commands…",
                        "Поиск приложений, файлов и команд…",
                    )
                },
                |s| s.title.as_str(),
            );
            let input = TextInput::new(prompt, &search.query)
                .id("query")
                .size(type_scale::TITLE)
                .on_input(Message::Query);
            bar = bar.push(self.status_line(input));
        }
        if section.is_some() || search.scope.is_some() {
            bar = bar.push(Button::icon(glyph::ARROW_LEFT).on_press(Message::Back));
        }
        if self.preferences.is_some() {
            bar = bar.push(
                Button::secondary(tr("Rescan plugins", "Обновить плагины"))
                    .hug()
                    .on_press_maybe(
                        (!self.saving())
                            .then_some(Message::Preferences(preferences::Change::Rescan)),
                    ),
            );
            bar = bar.push(
                Button::primary(tr("Save settings", "Сохранить"))
                    .hug()
                    .on_press_maybe(
                        (!self.saving()).then_some(Message::Preferences(preferences::Change::Save)),
                    ),
            );
        } else {
            if self.menu.is_none() {
                bar = self.tools(bar);
            }
            bar = bar
                .push(Button::icon(glyph::SLIDERS).on_press(Message::Control(Control::Settings)));
        }
        container(bar).padding([gap::MD, gap::LG]).into()
    }

    fn status_line<'a>(&'a self, base: impl Into<Element<'a>>) -> Element<'a> {
        // Keep the input mounted so a notice cannot reset its cursor or selection.
        let mut line = Stack::new().push(base).width(Fill).height(CONTROL_HEIGHT);
        if let Some(notice) = &self.notice.current {
            line =
                line.push(Neon::new(&notice.text, notice.status).on_press(Message::DismissNotice));
        }
        line.into()
    }

    fn tools<'a>(
        &'a self,
        mut bar: iced::widget::Row<'a, Message>,
    ) -> iced::widget::Row<'a, Message> {
        let page = self.session.pages.last().map(|p| &p.view);
        if let Some(View::List { cursor, .. } | View::Table { cursor, .. }) = page
            && cursor.is_some()
        {
            bar = bar.push(Button::icon(glyph::ARROW_RIGHT).on_press(Message::Page));
        }
        let Some(action) = self.visible_actions().first() else {
            return bar;
        };
        let enabled = page.is_some() || !self.search_stale();
        let primary = if page.is_some() {
            let title = text(&action.title)
                .size(type_scale::LEAD)
                .wrapping(text::Wrapping::None);
            Button::new(container(title).max_width(130).clip(true))
        } else {
            Button::icon(action_icon(action)).variant(ButtonVariant::Primary)
        };
        bar.push(primary.on_press_maybe(enabled.then_some(Message::Execute(0))))
            .push(Button::icon(glyph::LIST_UL).on_press_maybe(enabled.then_some(Message::Menu)))
    }
}
