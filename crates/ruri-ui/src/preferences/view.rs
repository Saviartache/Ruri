use super::{
    Change, Choice, Draft, Element, Message, Plugin, iced, msg, scroll, shortcut::Binding, tr,
};
use crate::theme::ThemeOption;
use iced::widget::{column, container, row, scrollable, text};
use iced::{Center, Fill};
use uikit::font::{glyph, icon};
use uikit::layout::{Sizable, gap};
use uikit::scrollbar;
use uikit::tokens::type_scale;
use uikit::widgets::{Badge, Card, Select, Selectable, Slider, TextInput, Toggle};

mod plugin;

const NAVIGATION_WIDTH: f32 = 232.0;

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
            .padding(iced::padding::left(gap::SM))
            .height(Fill)
            .into()
    }

    fn navigation(&self, current: Option<usize>) -> Element<'_> {
        let general = tab(
            tr("General", "Общие"),
            glyph::SLIDERS,
            None,
            current.is_none(),
        );
        let mut list = column![general].spacing(gap::XS);
        if !self.plugins.is_empty() {
            let plugins = Badge::new(tr("Plugins", "Плагины"));
            list = list.push(container(plugins).padding([gap::SM, gap::MD]));
        }
        for (i, p) in self.plugins.iter().enumerate() {
            let glyph = crate::display::plugin_icon(p.manifest.host.icon);
            list = list.push(tab(&p.manifest.name, glyph, Some(i), current == Some(i)));
        }
        let insets = scrollbar::insets(gap::SM, uikit::container::CARD_RADIUS);
        let sections = scrollable(list.padding(insets.content))
            .id(scroll::NAV)
            .height(Fill)
            .direction(scrollbar::vertical())
            .style(scrollbar::style());
        let card = Card::new(sections)
            .w(NAVIGATION_WIDTH)
            .h(Fill)
            .padding(insets.around);
        container(card).padding([gap::MD, 0.0]).into()
    }

    fn general(&self) -> Element<'_> {
        let config = &self.config;
        let theme = Select::new(
            ThemeOption::all(),
            Some(ThemeOption(config.theme)),
            |choice| msg(Change::Theme(choice.0)),
        )
        .w(iced::Shrink);
        let shortcut = column![
            label(if ruri_platform::wayland() {
                tr(
                    "X11 shortcut · In Wayland bind ruri --toggle in your compositor",
                    "Сочетание для X11 · В Wayland назначьте ruri --toggle в композиторе",
                )
            } else {
                tr("Global shortcut", "Глобальное сочетание клавиш")
            }),
            self.shortcut_input(Binding::Launcher, &config.shortcut),
        ]
        .padding(gap::SM)
        .spacing(gap::SM);
        let window = column![
            heading(tr("Launcher", "Окно запуска")),
            shortcut,
            self.setting(Choice::Theme, line(tr("Theme", "Тема"), theme)),
            self.setting(
                Choice::Keep,
                line(
                    tr(
                        "Keep window in memory when hidden",
                        "Оставлять скрытое окно в памяти"
                    ),
                    Toggle::new(config.keep_window).on_toggle(|v| msg(Change::Retain(v))),
                ),
            ),
        ]
        .spacing(gap::XS);
        let delay = config.debounce_ms as u16;
        let input = column![
            line(
                tr("Input delay", "Задержка ввода"),
                Badge::accent(format!("{delay} {}", tr("ms", "мс"))),
            ),
            Slider::new(0..=500, delay, |v| msg(Change::Delay(v))),
        ];
        let search = column![
            heading(tr("Search", "Поиск")),
            self.setting(Choice::Delay, input)
        ]
        .spacing(gap::XS);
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

fn tab(name: &str, glyph: char, index: Option<usize>, active: bool) -> Element<'_> {
    let line = row![
        icon(glyph).size(gap::XL).line_height(1.0),
        text(name)
            .size(type_scale::TITLE)
            .wrapping(text::Wrapping::None)
            .width(Fill)
    ]
    .spacing(gap::SM)
    .align_y(Center);
    let entry = Selectable::new(line)
        .h(iced::Shrink)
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
