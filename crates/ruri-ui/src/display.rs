use super::*;
use iced::widget::{
    button, column, container, mouse_area, row, rule, scrollable, space, text, text_input,
};
use iced::{Center, Fill, Font, border, color, theme::Palette};
use ruri_protocol::{Icon, SearchResult, View};
use std::sync::LazyLock;

pub(super) fn theme(app: &App, _: window::Id) -> Theme {
    static DARK: LazyLock<Theme> = LazyLock::new(|| {
        Theme::custom(
            "Ink",
            Palette {
                background: color!(0x181B22),
                text: color!(0xEFF2FA),
                primary: color!(0x739EFF),
                ..Palette::DARK
            },
        )
    });
    static LIGHT: LazyLock<Theme> = LazyLock::new(|| {
        Theme::custom(
            "Paper",
            Palette {
                background: color!(0xFCFCFE),
                text: color!(0x1C2436),
                primary: color!(0x315EDD),
                ..Palette::LIGHT
            },
        )
    });
    if app.config.dark {
        DARK.clone()
    } else {
        LIGHT.clone()
    }
}

pub(super) fn selected(theme: &Theme, _: button::Status) -> button::Style {
    let accent = theme.palette().primary;
    button::Style {
        background: Some(accent.scale_alpha(0.16).into()),
        text_color: theme.palette().text,
        border: border::rounded(8),
        ..Default::default()
    }
}

fn glyph(icon: Icon) -> &'static str {
    match icon {
        Icon::Command => "›_",
        Icon::Document | Icon::File => "▤",
        Icon::Folder => "▰",
        Icon::Person => "◎",
        Icon::Table => "▦",
        Icon::Plugin => "◇",
        Icon::Search => "⌕",
    }
}

pub(super) fn item<'a>(
    item: &'a SearchResult,
    i: usize,
    active: bool,
    source: &'a str,
) -> Element<'a> {
    let icon = container(text(glyph(item.icon)).size(18))
        .center(32)
        .style(|theme: &Theme| {
            container::Style::default()
                .background(theme.palette().primary.scale_alpha(0.12))
                .color(theme.palette().primary)
                .border(border::rounded(8))
        });
    let line = |s: &'a str| text(s).wrapping(text::Wrapping::None);
    let label = column![
        line(&item.title).size(16),
        line(&item.subtitle).size(13).style(text::secondary),
    ]
    .spacing(3);
    let content = row![
        icon,
        container(label).width(Fill).clip(true),
        line(source).size(12).style(text::secondary),
    ]
    .spacing(12)
    .align_y(Center);
    button(content)
        .on_press(Message::Pick(i))
        .padding([7, 12])
        .height(54)
        .width(Fill)
        .clip(true)
        .style(if active { selected } else { button::text })
        .into()
}

impl App {
    pub(super) fn view(&self, _: window::Id) -> Element<'_> {
        let body = if let Some((prompt, _, _)) = &self.confirmation {
            container(
                column![
                    text("Confirm action").size(21),
                    text(prompt),
                    row![
                        button("Cancel")
                            .on_press(Message::Back)
                            .style(button::secondary),
                        button("Confirm").on_press(Message::Confirm),
                    ]
                    .spacing(8)
                ]
                .spacing(18),
            )
            .center(Fill)
            .into()
        } else if let Some(menu) = self.menu {
            let mut list = column![text("Actions").size(14).style(text::secondary)].spacing(4);
            for (i, action) in self.actions().iter().enumerate() {
                list = list.push(
                    button(text(&action.title))
                        .width(Fill)
                        .padding(10)
                        .style(if i == menu { selected } else { button::text })
                        .on_press(Message::Execute(i)),
                );
            }
            scrollable(list.padding(14)).height(Fill).into()
        } else if let Some(draft) = &self.preferences {
            draft.view()
        } else if let Some(page) = self.session.pages.last() {
            self.page_view(page)
        } else {
            self.results()
        };
        column![
            self.header(),
            rule::horizontal(1).style(rule::weak),
            container(body).height(Fill).width(Fill),
            rule::horizontal(1).style(rule::weak),
            self.footer(),
        ]
        .into()
    }

    fn header(&self) -> Element<'_> {
        let search = &self.session.search;
        let badge = container(
            text("R")
                .font(Font {
                    weight: iced::font::Weight::Bold,
                    ..Font::DEFAULT
                })
                .size(19),
        )
        .center(32)
        .style(|_: &Theme| {
            container::Style::default()
                .background(color!(0x3769E8))
                .color(iced::Color::WHITE)
                .border(border::rounded(9))
        });
        let mut bar = row![mouse_area(badge).on_press(Message::Drag)]
            .spacing(12)
            .align_y(Center);
        let title = if self.preferences.is_some() {
            Some("Settings")
        } else {
            self.session.pages.last().map(|p| pages::title(&p.view))
        };
        if title.is_some()
            || search.scope.is_some()
            || self.menu.is_some()
            || self.confirmation.is_some()
        {
            bar = bar.push(
                button("‹  Back")
                    .style(button::text)
                    .on_press(Message::Back),
            );
        }
        if let Some(title) = title {
            bar = bar.push(text(title).size(19).width(Fill));
        } else if self.menu.is_none() && self.confirmation.is_none() {
            if let Some(scope) = &search.scope {
                bar = bar.push(text(&scope.title).size(14).style(text::primary));
            }
            bar = bar.push(
                text_input("Search files, plugins and commands…", &search.query)
                    .id("query")
                    .size(20)
                    .padding([8, 2])
                    .on_input(Message::Query)
                    .style(|theme: &Theme, status| text_input::Style {
                        border: Default::default(),
                        background: theme.palette().background.into(),
                        ..text_input::default(theme, status)
                    }),
            );
        } else {
            bar = bar.push(space().width(Fill));
        }
        if self.preferences.is_none() && self.confirmation.is_none() {
            bar = bar.push(
                button(text("Settings").size(13))
                    .style(button::text)
                    .on_press(Message::Control(Control::Settings)),
            );
        }
        container(bar).padding([10, 16]).into()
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
        let mut list =
            column![container(text(label).size(12).style(text::secondary)).padding([5, 12])];
        for (i, hit) in search.results.iter().enumerate() {
            let source = self
                .plugins
                .iter()
                .find(|p| p.manifest.id == hit.plugin)
                .map_or(hit.plugin.as_str(), |p| &p.manifest.name);
            list = list.push(item(&hit.item, i, i == search.selected, source));
        }
        scrollable(list.padding(8))
            .id("results")
            .height(Fill)
            .into()
    }

    fn footer(&self) -> Element<'_> {
        let status = if self.pending.is_some() || !self.searching.is_empty() {
            text("Working…")
        } else if !self.notice.is_empty() {
            text(&self.notice)
        } else if let Some(draft) = &self.preferences {
            text(draft.hint())
        } else {
            text("Ruri")
        };
        let mut bar = row![
            container(status.size(13).style(text::secondary))
                .height(32)
                .center_y(32)
                .width(Fill)
                .clip(true)
        ]
        .spacing(8)
        .align_y(Center);
        if self.confirmation.is_some() {
            bar = bar.push(text("Esc  Cancel").size(13));
        } else if self.preferences.is_some() {
            bar = bar.push(button("Save settings").on_press_maybe(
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
                bar = bar.push(
                    button("Next page")
                        .style(button::text)
                        .on_press(Message::Page),
                );
            }
            if let Some(action) = self.actions().first() {
                let shortcut = if self.menu.is_none() && matches!(view, Some(View::Form { .. })) {
                    if cfg!(target_os = "macos") {
                        "Cmd+Enter"
                    } else {
                        "Ctrl+Enter"
                    }
                } else {
                    "↵"
                };
                bar = bar.push(
                    button(text(format!("{}   {shortcut}", action.title)).size(14))
                        .style(button::text)
                        .on_press(Message::Execute(0)),
                );
                bar = bar.push(
                    button(
                        text(if cfg!(target_os = "macos") {
                            "Actions   ⌘ K"
                        } else {
                            "Actions   Ctrl K"
                        })
                        .size(13),
                    )
                    .style(button::secondary)
                    .on_press(Message::Menu),
                );
            }
        }
        container(bar).padding([6, 14]).into()
    }
}
