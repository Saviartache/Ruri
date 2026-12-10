use super::{Change, Choice, Draft, Element, Message, Plugin, iced, msg, scroll};
use iced::widget::{column, container, row, scrollable, text};
use iced::{Center, Fill};
use uikit::font::{glyph, icon};
use uikit::layout::{Sizable, gap};
use uikit::scrollbar;
use uikit::tokens::type_scale;
use uikit::widgets::{Badge, Card, Selectable, Slider, TextInput, Toggle};

mod plugin;

impl Draft {
    pub(crate) fn view(&self) -> Element<'_> {
        let current = self.selected.plugin();
        let panel = match current {
            Some(i) => self.plugin(i, &self.plugins[i]),
            None => self.general(),
        };
        let panel = container(panel).padding(scrollbar::symmetric([gap::MD, gap::LG]));
        let details = scrollable(panel)
            .id(scroll::PANEL)
            .width(Fill)
            .height(Fill)
            .direction(scrollbar::vertical())
            .style(scrollbar::style());
        row![self.navigation(current), details]
            .padding(iced::padding::left(gap::LG))
            .height(Fill)
            .into()
    }

    fn navigation(&self, current: Option<usize>) -> Element<'_> {
        let mut list = column![tab("General", None, current.is_none())].spacing(gap::XS);
        if !self.plugins.is_empty() {
            list = list.push(container(Badge::new("Plugins")).padding([gap::SM, gap::MD]));
        }
        for (i, p) in self.plugins.iter().enumerate() {
            list = list.push(tab(&p.manifest.name, Some(i), current == Some(i)));
        }
        let sections = scrollable(list.padding(scrollbar::symmetric(gap::XS)))
            .id(scroll::NAV)
            .height(Fill)
            .direction(scrollbar::vertical())
            .style(scrollbar::style());
        container(Card::new(sections).w(172.0).h(Fill).padding(gap::XS))
            .padding([gap::MD, 0.0])
            .into()
    }

    fn general(&self) -> Element<'_> {
        let config = &self.config;
        let theme = Toggle::new(config.dark).on_toggle(|v| msg(Change::Dark(v)));
        let shortcut = column![
            label("Global shortcut"),
            TextInput::new("Alt+Space", &config.shortcut)
                .id("settings-shortcut")
                .on_input(|s| msg(Change::Shortcut(s))),
        ]
        .padding(gap::SM)
        .spacing(gap::SM);
        let window = column![
            heading("Launcher"),
            shortcut,
            self.setting(Choice::Theme, line("Dark theme", theme)),
            self.setting(
                Choice::Keep,
                line(
                    "Keep window in memory when hidden",
                    Toggle::new(config.keep_window).on_toggle(|v| msg(Change::Retain(v))),
                ),
            ),
        ]
        .spacing(gap::XS);
        let delay = config.debounce_ms as u16;
        let input = column![
            line("Input delay", Badge::accent(format!("{delay} ms"))),
            Slider::new(0..=500, delay, |v| msg(Change::Delay(v))),
        ];
        let search =
            column![heading("Search"), self.setting(Choice::Delay, input)].spacing(gap::XS);
        column![card(window), card(search)].spacing(gap::MD).into()
    }

    fn setting<'a>(&self, choice: Choice, content: impl Into<Element<'a>>) -> Element<'a> {
        let item = container(content).width(Fill).padding(gap::SM);
        if self.navigating && self.selected == choice {
            item.id(scroll::CHOICE)
                .style(uikit::container::list_row)
                .into()
        } else {
            item.into()
        }
    }
}

fn tab(name: &str, index: Option<usize>, active: bool) -> Element<'_> {
    let glyph = if index.is_some() {
        glyph::PUZZLE_PIECE
    } else {
        glyph::SLIDERS
    };
    let line = row![
        icon(glyph).size(gap::XL).line_height(1.0),
        label(name).wrapping(text::Wrapping::None),
    ]
    .spacing(gap::SM)
    .align_y(Center);
    let entry = Selectable::new(line)
        .padding([gap::XS, gap::SM])
        .selected(active)
        .on_press(msg(Change::Open(index)));
    let entry = container(entry).width(Fill);
    if active {
        entry.id(scroll::SECTION).into()
    } else {
        entry.into()
    }
}

fn card<'a>(content: impl Into<Element<'a>>) -> Card<'a, Message> {
    Card::new(content).padding(gap::SM)
}

fn label(title: &str) -> iced::widget::Text<'_> {
    text(title)
        .size(type_scale::LEAD)
        .wrapping(text::Wrapping::WordOrGlyph)
}

fn heading(title: &str) -> Element<'_> {
    container(label(title).size(type_scale::TITLE))
        .padding(gap::SM)
        .into()
}

fn line<'a>(title: &'a str, value: impl Into<Element<'a>>) -> Element<'a> {
    row![label(title).width(Fill), value.into()]
        .spacing(gap::MD)
        .align_y(Center)
        .into()
}
