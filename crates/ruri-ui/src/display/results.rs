use super::*;
use iced::widget::{column, rich_text, span};
use ruri_protocol::{HostFeatures, PluginIcon};
use uikit::tokens::ink;
use uikit::widgets::Badge;

fn caption(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(ink::level(&theme.palette(), ink::SECONDARY)),
    }
}

fn result_icon(item: &SearchResult) -> char {
    match item.icon {
        Icon::Command => item.actions.first().map_or(glyph::BOLT, action_icon),
        Icon::Document => glyph::FILE_TEXT,
        Icon::File => glyph::FILE,
        Icon::Folder => glyph::FOLDER,
        Icon::Person => glyph::USER,
        Icon::Table => glyph::TABLE,
        Icon::Plugin => glyph::PUZZLE_PIECE,
        Icon::Search => glyph::SEARCH,
    }
}

pub(crate) fn plugin_icon(icon: PluginIcon) -> char {
    match icon {
        PluginIcon::Play => glyph::PLAY,
        PluginIcon::Folder => glyph::FOLDER,
        PluginIcon::Plus => glyph::PLUS,
        PluginIcon::Calendar => glyph::CALENDAR,
        PluginIcon::Clipboard => glyph::CLIPBOARD,
        PluginIcon::Star => glyph::STAR,
        PluginIcon::Document => glyph::FILE_TEXT,
        PluginIcon::Settings => glyph::COG,
        PluginIcon::Pencil => glyph::PENCIL,
        PluginIcon::Table => glyph::TABLE,
        PluginIcon::Plugin => glyph::PUZZLE_PIECE,
    }
}

fn preview(item: &SearchResult, host: Option<&HostFeatures>) -> Element<'static> {
    if host.is_some_and(|h| h.color_preview)
        && let Some(color) = [&item.title, &item.subtitle].into_iter().find_map(|s| {
            if s.is_ascii() && s.starts_with('#') {
                s.parse::<iced::Color>().ok()
            } else {
                None
            }
        })
    {
        return symbol(glyph::CIRCLE).color(color).into();
    }
    if matches!(item.icon, Icon::Plugin) {
        return symbol(plugin_icon(host.map_or(PluginIcon::Plugin, |h| h.icon))).into();
    }
    symbol(result_icon(item)).into()
}

fn expression(value: &str, theme: AppTheme) -> Element<'_> {
    let palette = theme::rendered(theme).palette();
    let accent = uikit::color::mix(palette.primary, palette.text, 0.25);
    let spans: Vec<_> = value
        .char_indices()
        .map(|(i, c)| {
            let s = span::<(), iced::Font>(&value[i..i + c.len_utf8()]);
            if "+-*/×÷^%()".contains(c) {
                s.color(accent)
            } else {
                s
            }
        })
        .collect();
    rich_text(spans)
        .size(type_scale::LEAD)
        .wrapping(text::Wrapping::None)
        .into()
}

pub(crate) fn item<'a>(
    item: &'a SearchResult,
    i: usize,
    active: bool,
    host: Option<&HostFeatures>,
    source: &'a str,
    theme: AppTheme,
) -> Element<'a> {
    let line = |s: &'a str| text(s).wrapping(text::Wrapping::None);
    let mut title = line(&item.title).size(type_scale::TITLE).style(text::base);
    if host.is_some_and(|h| h.grid.is_some()) && item.id == item.title {
        title = title
            .font(iced::Font::with_name(emoji::FONT))
            .shaping(text::Shaping::Advanced)
            .size(22);
    }
    let mut label = column![title].spacing(gap::XS);
    if item.subtitle.len() <= 512
        && item
            .metadata
            .as_ref()
            .is_some_and(|m| m["expression"] == true)
    {
        label = label.push(expression(&item.subtitle, theme));
    } else if !item.subtitle.is_empty() {
        label = label.push(line(&item.subtitle).size(type_scale::LEAD).style(caption));
    }
    let icon = container(preview(item, host)).center(32);
    let mut content = row![icon, container(label).width(Fill).clip(true)]
        .spacing(gap::MD)
        .align_y(Center);
    if !source.is_empty() && source != item.title {
        content = content.push(
            container(line(source).size(type_scale::BODY).style(caption))
                .max_width(190)
                .clip(true),
        );
    }
    let mut content = container(content).center_y(Fill);
    if active {
        content = content.id(SELECTED);
    }
    Selectable::new(content)
        .selected(active)
        .on_press(Message::Pick(i))
        .padding([0.0, gap::MD])
        .h(ROW_HEIGHT)
        .into()
}

impl App {
    pub(super) fn results(&self) -> Element<'_> {
        let search = &self.session.search;
        if search.results.is_empty() {
            return self.empty_search();
        }
        let (label, spacing) = if self.showing_quick_access() {
            (tr("Quick access", "Быстрый доступ"), gap::XS)
        } else {
            (tr("Results", "Результаты"), 0.0)
        };
        let heading = container(Badge::new(label)).padding([gap::XS, gap::LG]);
        let mut list = column![].width(Fill).spacing(spacing);
        for (i, hit) in search.results.iter().enumerate() {
            let plugin = self.plugin(&hit.plugin);
            list = list.push(item(
                &hit.item,
                i,
                i == search.selected,
                plugin.map(|p| &p.manifest.host),
                plugin.map_or(&hit.plugin, |p| &p.manifest.name),
                self.config.theme,
            ));
        }
        let rows = scrollable(list.padding(scrollbar::symmetric([gap::XS, gap::LG])))
            .id("results")
            .direction(scrollbar::vertical())
            .style(scrollbar::style())
            .width(Fill)
            .height(Fill);
        column![heading, rows].width(Fill).height(Fill).into()
    }

    fn empty_search(&self) -> Element<'_> {
        let search = &self.session.search;
        let message = if self.search_busy() {
            tr("Searching…", "Идёт поиск…")
        } else if search.query.trim().is_empty() {
            if search.scope.is_some() {
                tr("Start typing to search", "Начните вводить запрос")
            } else {
                tr(
                    "Enable a plugin in Settings to get started",
                    "Включите плагин в настройках",
                )
            }
        } else {
            tr("No results", "Ничего не найдено")
        };
        let empty = column![symbol(glyph::SEARCH), text(message).size(type_scale::TITLE)]
            .align_x(Center)
            .spacing(gap::SM);
        container(empty).center(Fill).into()
    }
}
