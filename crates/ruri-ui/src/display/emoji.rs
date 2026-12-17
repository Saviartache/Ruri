use super::*;
use uikit::widgets::column;
use uikit::widgets::{Select, Stepper, symbol_grid};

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
        let pages = Stepper::pages(
            (
                tr("Previous", "Назад"),
                page.checked_sub(1).map(|p| Message::Emoji(group, p)),
            ),
            (
                tr("Next", "Далее"),
                (next && page < 100).then_some(Message::Emoji(group, page + 1)),
            ),
        )
        .value((page + 1).to_string());
        let caption = Ellipsis::new(caption, type_scale::LEAD, Tone::Normal);
        let bar = row![groups, caption, pages]
            .spacing(gap::SM)
            .align_y(Center);
        let rows = symbol_grid(
            search.results.iter().map(|hit| hit.item.title.as_str()),
            columns,
            search.selected,
            Message::Pick,
            "results",
            SELECTED,
        );
        column![bar, rows]
            .padding([gap::XS, gap::LG])
            .spacing(gap::SM)
            .into()
    }
}
