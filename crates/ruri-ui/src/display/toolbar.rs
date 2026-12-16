use super::*;
use ruri_protocol::View;
use std::sync::LazyLock;
use uikit::control::CONTROL_HEIGHT;
use uikit::widget::{Row, image};
use uikit::widgets::{Button, ButtonVariant, Neon, TextInput, status_line};

impl App {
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
        let field: Element<'_> = if let Some(name) = section {
            let label = text(name)
                .size(type_scale::TITLE)
                .wrapping(text::Wrapping::None);
            container(label)
                .width(Fill)
                .center_y(CONTROL_HEIGHT)
                .clip(true)
                .into()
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
            TextInput::new(prompt, &search.query)
                .id("query")
                .size(type_scale::TITLE)
                .on_input(Message::Query)
                .into()
        };
        let notice =
            self.notice.current.as_ref().map(|notice| {
                Neon::new(&notice.text, notice.status).on_press(Message::DismissNotice)
            });
        bar = bar.push(status_line(field, notice));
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

    fn tools<'a>(&'a self, mut bar: Row<'a, Message>) -> Row<'a, Message> {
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
