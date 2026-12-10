use super::*;
use iced::widget::column;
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

pub(crate) fn item<'a>(
    item: &'a SearchResult,
    i: usize,
    active: bool,
    source: &'a str,
) -> Element<'a> {
    let line = |s: &'a str| text(s).wrapping(text::Wrapping::None);
    let title = line(&item.title).size(type_scale::TITLE).style(text::base);
    let mut label = column![title].spacing(gap::XS);
    if !item.subtitle.is_empty() {
        label = label.push(line(&item.subtitle).size(type_scale::LEAD).style(caption));
    }
    let icon = container(symbol(result_icon(item))).center(32);
    let mut content = row![icon, container(label).width(Fill).clip(true)]
        .spacing(gap::MD)
        .align_y(Center);
    if !source.is_empty() && source != item.title {
        content = content.push(
            container(line(source).size(type_scale::BODY).style(caption))
                .max_width(150)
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
        let label = if self.showing_quick_access() {
            "Quick access"
        } else {
            "Results"
        };
        let heading = container(Badge::new(label)).padding([gap::XS, gap::LG]);
        let mut list = column![].width(Fill);
        for (i, hit) in search.results.iter().enumerate() {
            let source = self
                .plugins
                .iter()
                .find(|p| p.manifest.id == hit.plugin)
                .map_or(hit.plugin.as_str(), |p| &p.manifest.name);
            list = list.push(item(&hit.item, i, i == search.selected, source));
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
            "Searching…"
        } else if search.query.trim().is_empty() {
            if search.scope.is_some() {
                "Start typing to search"
            } else {
                "Enable a plugin in Settings to get started"
            }
        } else {
            "No results"
        };
        let empty = column![symbol(glyph::SEARCH), text(message).size(type_scale::TITLE)]
            .align_x(Center)
            .spacing(gap::SM);
        container(empty).center(Fill).into()
    }
}
