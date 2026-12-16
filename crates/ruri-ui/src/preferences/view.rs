use super::{Change, Choice, Draft, Element, Message, Plugin, msg, scroll, shortcut::Binding, tr};
use crate::theme::ThemeOption;
use uikit::font::glyph;
use uikit::layout::{Sizable, gap};
use uikit::scrollbar;
use uikit::tokens::type_scale;
use uikit::widget::{column, container, row, scrollable, text};
use uikit::widgets::settings::{card, detail, entry, heading, label, line, tab};
use uikit::widgets::{Badge, Card, Select, Slider, TextInput, Toggle};
use uikit::{Center, Fill, Shrink};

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
        let details = scrollable(panel).id(scroll::PANEL).fill();
        row![self.navigation(current), details]
            .padding(uikit::padding::left(gap::SM))
            .height(Fill)
            .into()
    }

    fn navigation(&self, current: Option<usize>) -> Element<'_> {
        let general = tab(
            tr("General", "Общие"),
            glyph::SLIDERS,
            msg(Change::Open(None)),
            current.is_none(),
            scroll::SECTION,
        );
        let mut list = column![general].spacing(gap::XS);
        if !self.plugins.is_empty() {
            let plugins = Badge::new(tr("Plugins", "Плагины"));
            list = list.push(container(plugins).padding([gap::SM, gap::MD]));
        }
        for (i, p) in self.plugins.iter().enumerate() {
            let glyph = crate::display::plugin_icon(p.manifest.host.icon);
            list = list.push(tab(
                &p.manifest.name,
                glyph,
                msg(Change::Open(Some(i))),
                current == Some(i),
                scroll::SECTION,
            ));
        }
        let insets = scrollbar::insets(gap::SM, uikit::container::CARD_RADIUS);
        let sections = scrollable(list.padding(insets.content))
            .id(scroll::NAV)
            .height(Fill);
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
        .w(Shrink);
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
        entry(
            content,
            self.navigating && self.selected == choice,
            scroll::CHOICE,
        )
    }
}
