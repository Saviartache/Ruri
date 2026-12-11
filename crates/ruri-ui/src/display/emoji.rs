use super::*;
use iced::widget::column;
use uikit::widgets::{Button, Select};

#[cfg(target_os = "macos")]
pub(super) const FONT: &str = "Apple Color Emoji";
#[cfg(target_os = "linux")]
pub(super) const FONT: &str = "Noto Color Emoji";
#[cfg(windows)]
pub(super) const FONT: &str = "Segoe UI Emoji";

impl App {
    pub(super) fn symbol_grid(&self) -> Option<(usize, &[String])> {
        if !self.in_search() {
            return None;
        }
        let p = self.plugin(&self.session.search.scope.as_ref()?.plugin)?;
        let grid = p.manifest.host.grid.as_ref()?;
        let columns = p.settings.get(&grid.columns)?.parse::<usize>().ok()?;
        Some((columns.clamp(6, 10), &grid.categories))
    }

    pub(crate) fn emoji_columns(&self) -> Option<usize> {
        self.symbol_grid().map(|(columns, _)| columns)
    }

    pub(crate) fn emoji_page(&mut self, group: usize, page: usize) -> Task<Message> {
        if page > 100
            || self
                .symbol_grid()
                .is_none_or(|(_, labels)| group >= labels.len())
        {
            return Task::none();
        }
        self.emoji = (group, page);
        self.cancel();
        self.session.search.results.clear();
        self.session.search.selected = 0;
        self.dispatch(self.next_id).chain(self.focus())
    }

    pub(crate) fn more_emoji(&self) -> bool {
        self.session
            .search
            .results
            .last()
            .and_then(|h| h.item.metadata.as_ref())
            .is_some_and(|m| m == true)
    }

    pub(super) fn emoji_grid<'a>(&'a self, columns: usize, labels: &'a [String]) -> Element<'a> {
        let search = &self.session.search;
        let (group, page) = self.emoji;
        let next = self.more_emoji();
        let groups = Select::new(labels, labels.get(group), move |value| {
            Message::Emoji(labels.iter().position(|g| g == value).unwrap_or(0), 0)
        })
        .w(180.);
        let caption = search.results.get(search.selected).map_or(
            tr("No matching symbols", "Символы не найдены"),
            |h| h.item.subtitle.as_str(),
        );
        let bar = row![
            groups,
            container(text(caption).size(type_scale::LEAD))
                .width(Fill)
                .clip(true),
            Button::icon(glyph::ARROW_LEFT)
                .on_press_maybe(page.checked_sub(1).map(|p| Message::Emoji(group, p))),
            text((page + 1).to_string()),
            Button::icon(glyph::ARROW_RIGHT)
                .on_press_maybe(next.then_some(Message::Emoji(group, page + 1)))
        ]
        .spacing(gap::SM)
        .align_y(Center);
        let mut grid = column![].spacing(gap::XS);
        for (r, chunk) in search.results.chunks(columns).enumerate() {
            let mut cells = row![].spacing(gap::XS);
            for (c, hit) in chunk.iter().enumerate() {
                let i = r * columns + c;
                let emoji = text(&hit.item.title)
                    .font(iced::Font::with_name(FONT))
                    .shaping(text::Shaping::Advanced)
                    .size(30);
                let mut cell = container(emoji).center(Fill);
                if i == search.selected {
                    cell = cell.id(SELECTED);
                }
                cells = cells.push(
                    Selectable::new(cell)
                        .padding(0)
                        .h(54.)
                        .selected(i == search.selected)
                        .on_press(Message::Pick(i)),
                );
            }
            for _ in chunk.len()..columns {
                cells = cells.push(iced::widget::Space::new().width(Fill));
            }
            grid = grid.push(cells);
        }
        let rows = scrollable(grid)
            .id("results")
            .height(Fill)
            .width(Fill)
            .direction(scrollbar::vertical())
            .style(scrollbar::style());
        column![bar, rows]
            .padding([gap::XS, gap::LG])
            .spacing(gap::SM)
            .into()
    }
}
