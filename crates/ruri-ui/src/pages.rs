use super::*;
use ruri_core::session::Page;
use ruri_protocol::{Value, View};
use std::borrow::Cow;
use uikit::Fill;
use uikit::layout::gap;
use uikit::scrollbar;
use uikit::tokens::type_scale;
use uikit::widget::{column, row, scrollable, text};
use uikit::widgets::{Table, TableColumn, TableScroll, copy_field};

#[cfg(test)]
#[path = "../tests/pages/mod.rs"]
mod tests;

pub(super) const COLUMN_CHARS: usize = 22;
pub(super) const TABLE: TableScroll = TableScroll::new("table-columns", "table-rows");

pub(super) fn title(view: &View) -> &str {
    match view {
        View::Detail { title, .. }
        | View::Form { title, .. }
        | View::Table { title, .. }
        | View::List { title, .. } => title,
    }
}

pub(super) fn value(v: &Value) -> Cow<'_, str> {
    match v {
        Value::Text(s)
        | Value::Integer(s)
        | Value::Decimal(s)
        | Value::Date(s)
        | Value::Link(s) => Cow::Borrowed(s),
        Value::Null => "NULL".into(),
        Value::List(items) => Cow::Owned(items.join(", ")),
        Value::Binary(data) => {
            const HEX: &[u8; 16] = b"0123456789abcdef";
            let mut hex = String::with_capacity(data.len() * 2);
            for &byte in data {
                hex.push(HEX[usize::from(byte >> 4)] as char);
                hex.push(HEX[usize::from(byte & 15)] as char);
            }
            Cow::Owned(hex)
        }
    }
}

impl App {
    pub(super) fn form_key(
        &mut self,
        key: keyboard::Key,
        mods: keyboard::Modifiers,
    ) -> Task<Message> {
        use keyboard::{Key, key::Named};
        let Some(p) = self.session.pages.last_mut() else {
            return Task::none();
        };
        let View::Form { fields, .. } = &p.view else {
            return Task::none();
        };
        if fields.is_empty() {
            return Task::none();
        }
        if key == Key::Named(Named::Tab) {
            let delta = if mods.shift() { fields.len() - 1 } else { 1 };
            p.selected = (p.selected + delta) % fields.len();
            let id = fields[p.selected].id.clone();
            let offset = fields[..p.selected]
                .iter()
                .map(|f| fields::height(&f.kind) + gap::LG)
                .sum::<f32>();
            return operation::scroll_to(
                "results",
                operation::AbsoluteOffset {
                    x: None,
                    y: Some((offset - 160.).max(0.)),
                },
            )
            .chain(operation::focus(id));
        }
        if let Some(field) = fields.get(p.selected) {
            let delta = match key {
                Key::Named(Named::ArrowRight | Named::Space) => 1,
                Key::Named(Named::ArrowLeft) => -1,
                _ => return Task::none(),
            };
            let id = field.id.clone();
            if let Some(value) = fields::adjust(&field.kind, &p.values[&id], delta) {
                self.change(id, value);
            }
        }
        Task::none()
    }

    pub(super) fn page_view<'a>(&'a self, page: &'a Page) -> Element<'a> {
        let mut content = column![].padding(scrollbar::symmetric([gap::XS, gap::LG]));
        match &page.view {
            View::List { items, .. } => {
                let mut previous = None;
                let host = self.plugin(&page.plugin).map(|p| &p.manifest.host);
                for (i, item) in items.iter().enumerate() {
                    if previous != item.group.as_ref()
                        && let Some(group) = &item.group
                    {
                        content = content.push(
                            text(group)
                                .size(type_scale::LEAD)
                                .wrapping(text::Wrapping::WordOrGlyph)
                                .style(text::secondary),
                        );
                    }
                    previous = item.group.as_ref();
                    content = content.push(display::item(
                        item,
                        i,
                        page.selected == i,
                        host,
                        "",
                        self.config.theme,
                    ));
                }
            }
            View::Detail { fields, .. } => {
                content = content.spacing(gap::SM);
                for (key, v) in fields {
                    content = content.push(copy_field(
                        key,
                        value(v),
                        tr("Copy", "Копировать"),
                        || Message::Copy(value(v).into_owned()),
                    ));
                }
            }
            View::Form { fields, .. } => {
                content = content.spacing(gap::LG);
                if let Some(editors) = self.editors.last() {
                    for (i, f) in fields.iter().enumerate() {
                        let input = fields::field(f, f.id.clone(), &page.values, editors, None);
                        let mark = if i == page.selected { "›" } else { "" };
                        content =
                            content.push(row![text(mark).width(18).style(text::primary), input]);
                    }
                }
            }
            View::Table { rows, columns, .. } => {
                let columns = columns.iter().enumerate().map(|(index, (name, _))| {
                    TableColumn::new(name, COLUMN_CHARS, move |row| {
                        rows[row]
                            .cells
                            .get(index)
                            .map(|cell| value(cell).into_owned())
                            .unwrap_or_default()
                    })
                });
                return Table::cells(
                    columns,
                    rows.len(),
                    Message::Cell,
                    (page.selected, page.column),
                )
                .scroll(TABLE)
                .into();
            }
        }
        scrollable(content.width(Fill))
            .height(Fill)
            .id("results")
            .into()
    }
}
