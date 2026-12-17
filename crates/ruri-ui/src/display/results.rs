use super::*;
use ruri_protocol::{HostFeatures, PluginIcon};
use uikit::widgets::{EmptyState, expression};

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

pub(crate) fn item<'a>(
    item: &'a SearchResult,
    i: usize,
    active: bool,
    host: Option<&HostFeatures>,
    source: &'a str,
    theme: AppTheme,
) -> Element<'a> {
    let icon = host
        .filter(|h| h.color_preview)
        .and_then(|_| Glyph::swatch(&item.title).or_else(|| Glyph::swatch(&item.subtitle)))
        .unwrap_or_else(|| match (item.icon, host) {
            (Icon::Plugin, Some(host)) => Glyph::new(plugin_icon(host.icon)),
            _ => Glyph::new(result_icon(item)),
        });
    let choice = Choice::new(icon, &item.title, Message::Pick(i))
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
            .subtitle(expression(
                &item.subtitle,
                theme::kit(theme).rendered().palette(),
            ))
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
        let rows = search.results.iter().enumerate().map(|(i, hit)| {
            let plugin = self.plugin(&hit.plugin);
            item(
                &hit.item,
                i,
                i == search.selected,
                plugin.map(|p| &p.manifest.host),
                plugin.map_or(&hit.plugin, |p| &p.manifest.name),
                self.config.theme,
            )
        });
        ChoiceList::new(rows)
            .title(label)
            .spacing(spacing)
            .id("results")
            .into()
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
        EmptyState::new(message).icon(glyph::SEARCH).into()
    }
}
