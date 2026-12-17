use super::{Change, Choice, Draft, Element, Message, Plugin, msg, scroll, shortcut::Binding, tr};
use crate::theme;
use uikit::Shrink;
use uikit::font::glyph;
use uikit::layout::{Sizable, gap};
use uikit::tokens::type_scale;
use uikit::widgets::settings::{self, card, detail, entry, heading, line, tab};
use uikit::widgets::{
    Badge, Card, Column, Label, Select, Slider, TextInput, Toggle, column, container, form,
};

mod plugin;

const NAVIGATION_WIDTH: f32 = 232.0;

impl Draft {
    pub(crate) fn view(&self) -> Element<'_> {
        let current = self.selected.plugin();
        let panel = match current {
            Some(i) => self.plugin(i, &self.plugins[i]),
            None => self.general(),
        };
        settings::panel(
            self.navigation(current),
            panel,
            NAVIGATION_WIDTH,
            scroll::NAV,
            scroll::PANEL,
        )
    }

    fn navigation(&self, current: Option<usize>) -> Column<'_, Message> {
        let general = tab(
            tr("General", "Общие"),
            glyph::SLIDERS,
            msg(Change::Open(None)),
            current.is_none(),
            scroll::SECTION,
        );
        let mut list = column![general];
        if !self.plugins.is_empty() {
            list = list.push(settings::group(tr("Plugins", "Плагины")));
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
        list
    }

    fn general(&self) -> Element<'_> {
        let config = &self.config;
        let theme = Select::keyed(theme::choices(), Some(config.theme), |theme| {
            msg(Change::Theme(theme))
        })
        .w(Shrink);
        let shortcut = form::stacked(
            if ruri_platform::wayland() {
                tr(
                    "X11 shortcut · In Wayland bind ruri --toggle in your compositor",
                    "Сочетание для X11 · В Wayland назначьте ruri --toggle в композиторе",
                )
            } else {
                tr("Global shortcut", "Глобальное сочетание клавиш")
            },
            self.shortcut_input(Binding::Launcher, &config.shortcut),
        );
        let window = column![
            heading(tr("Launcher", "Окно запуска")),
            container(shortcut).padding(gap::SM),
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
        let input = Slider::new(0..=500, delay, |v| msg(Change::Delay(v))).labeled(
            tr("Input delay", "Задержка ввода"),
            Badge::accent(format!("{delay} {}", tr("ms", "мс"))),
        );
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
