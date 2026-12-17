use super::*;
use ruri_protocol::{HostFeatures, PluginIcon};
use uikit::widget::column;
use uikit::widgets::{Badge, expression};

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

fn preview<'a>(item: &SearchResult, host: Option<&HostFeatures>) -> Element<'a> {
    if host.is_some_and(|h| h.color_preview)
        && let Some(color) = [&item.title, &item.subtitle].into_iter().find_map(|s| {
            if s.is_ascii() && s.starts_with('#') {
                s.parse::<uikit::Color>().ok()
            } else {
                None
            }
        })
    {
        return Glyph::new(glyph::CIRCLE).color(color).into();
    }
    let glyph = if matches!(item.icon, Icon::Plugin) {
        plugin_icon(host.map_or(PluginIcon::Plugin, |h| h.icon))
    } else {
        result_icon(item)
    };
    Glyph::new(glyph).into()
}

pub(crate) fn item<'a>(
    item: &'a SearchResult,
    i: usize,
    active: bool,
    host: Option<&HostFeatures>,
    source: &'a str,
    theme: AppTheme,
) -> Element<'a> {
    let choice = Choice::new(preview(item, host), &item.title, Message::Pick(i))
        .selected(active, SELECTED)
        .source(source)
        .emoji(host.is_some_and(|h| h.grid.is_some()) && item.id == item.title);
    if item.subtitle.len() <= 512
        && item
            .metadata
            .as_ref()
            .is_some_and(|m| m["expression"] == true)
    {
        choice
            .subtitle(expression(&item.subtitle, theme::rendered(theme).palette()))
            .into()
    } else {
        choice.description(&item.subtitle).into()
    }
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
        let empty = column![
            Glyph::new(glyph::SEARCH),
            text(message).size(type_scale::TITLE)
        ]
        .align_x(Center)
        .spacing(gap::SM);
        container(empty).center(Fill).into()
    }
}
