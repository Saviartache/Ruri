use super::*;
use iced::widget::{column, rich_text, span};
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

pub(crate) fn plugin_icon(name: &str) -> char {
    match name {
        "Applications" => glyph::PLAY,
        "Files" => glyph::FOLDER,
        "Calculator" => glyph::PLUS,
        "Calendar" => glyph::CALENDAR,
        "Clipboard History" => glyph::CLIPBOARD,
        "Emoji & Symbols" => glyph::STAR,
        "Snippets" => glyph::FILE_TEXT,
        "System Actions" => glyph::COG,
        "Typing Practice" => glyph::PENCIL,
        "Window Management" => glyph::TABLE,
        _ => glyph::PUZZLE_PIECE,
    }
}

fn preview<'a>(item: &'a SearchResult, source: &str) -> Element<'a> {
    if matches!(source, "Calculator" | "Clipboard History")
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
        return symbol(plugin_icon(source)).into();
    }
    symbol(result_icon(item)).into()
}

fn expression(value: &str) -> Element<'_> {
    let spans: Vec<_> = value
        .char_indices()
        .map(|(i, c)| {
            let s = span::<(), iced::Font>(&value[i..i + c.len_utf8()]);
            if "+-*/×÷^%()".contains(c) {
                s.color(iced::color!(0x578bdf))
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
    source: &'a str,
) -> Element<'a> {
    let line = |s: &'a str| text(s).wrapping(text::Wrapping::None);
    let mut title = line(&item.title).size(type_scale::TITLE).style(text::base);
    if source == "Emoji & Symbols" && item.id == item.title {
        title = title
            .font(iced::Font::with_name("Segoe UI Emoji"))
            .shaping(text::Shaping::Advanced)
            .size(22);
    }
    let mut label = column![title].spacing(gap::XS);
    if source == "Calculator"
        && item.subtitle.len() <= 512
        && item
            .metadata
            .as_ref()
            .is_some_and(|m| m["expression"] == true)
    {
        label = label.push(expression(&item.subtitle));
    } else if !item.subtitle.is_empty() {
        label = label.push(line(&item.subtitle).size(type_scale::LEAD).style(caption));
    }
    let icon = container(preview(item, source)).center(32);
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
        let (label, spacing) = if self.showing_quick_access() {
            ("Quick access", gap::XS)
        } else {
            ("Results", 0.0)
        };
        let heading = container(Badge::new(label)).padding([gap::XS, gap::LG]);
        let mut list = column![].width(Fill).spacing(spacing);
        for (i, hit) in search.results.iter().enumerate() {
            let source = self.plugin_name(&hit.plugin);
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
