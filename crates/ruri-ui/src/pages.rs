use super::*;
use iced::Fill;
use iced::widget::{button, column, container, row, scrollable, text};
use ruri_core::session::Page;
use ruri_protocol::{Value, View};

pub(super) fn title(view: &View) -> &str {
    match view {
        View::Detail { title, .. }
        | View::Form { title, .. }
        | View::Table { title, .. }
        | View::List { title, .. } => title,
    }
}

pub(super) fn value(v: &Value) -> String {
    match v {
        Value::Text(s)
        | Value::Integer(s)
        | Value::Decimal(s)
        | Value::Date(s)
        | Value::Link(s) => s.clone(),
        Value::Null => "NULL".into(),
        Value::List(items) => items.join(", "),
        Value::Binary(data) => {
            const HEX: &[u8; 16] = b"0123456789abcdef";
            let mut hex = String::with_capacity(data.len() * 2);
            for &byte in data {
                hex.push(HEX[usize::from(byte >> 4)] as char);
                hex.push(HEX[usize::from(byte & 15)] as char);
            }
            hex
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
                .map(|f| match f.kind {
                    ruri_protocol::Kind::Multiline => 162.,
                    _ => 80.,
                })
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
        let mut content = column![].padding(12);
        match &page.view {
            View::List { items, .. } => {
                let mut previous = None;
                for (i, item) in items.iter().enumerate() {
                    if previous != item.group.as_ref()
                        && let Some(group) = &item.group
                    {
                        content = content.push(text(group).size(13).style(text::secondary));
                    }
                    previous = item.group.as_ref();
                    content = content.push(display::item(item, i, page.selected == i, ""));
                }
            }
            View::Detail { fields, .. } => {
                content = content.spacing(14);
                for (key, v) in fields {
                    let value = value(v);
                    content = content.push(
                        column![
                            text(key).size(13).style(text::secondary),
                            row![
                                text(value.clone()).width(Fill).size(16),
                                button("Copy")
                                    .style(button::text)
                                    .on_press(Message::Copy(value)),
                            ]
                            .spacing(10)
                        ]
                        .spacing(5),
                    );
                }
            }
            View::Form { fields, .. } => {
                content = content.spacing(16);
                if let Some(editors) = self.editors.last() {
                    for (i, f) in fields.iter().enumerate() {
                        let input = fields::field(f, f.id.clone(), &page.values, editors);
                        let mark = if i == page.selected { "›" } else { "" };
                        content =
                            content.push(row![text(mark).width(18).style(text::primary), input]);
                    }
                }
            }
            View::Table { rows, columns, .. } => {
                let mut headings = row![];
                for (name, _) in columns {
                    headings = headings.push(
                        container(text(name).size(14).style(text::secondary))
                            .width(180)
                            .padding(8),
                    );
                }
                content = content.push(headings);
                for (i, record) in rows.iter().enumerate() {
                    let mut line = row![];
                    for (j, v) in record.cells.iter().enumerate() {
                        let active = i == page.selected && j == page.column;
                        let cell = text(value(v)).size(14).wrapping(text::Wrapping::None);
                        line = line.push(
                            button(cell)
                                .height(36)
                                .width(180)
                                .padding(8)
                                .clip(true)
                                .style(if active {
                                    display::selected
                                } else {
                                    button::text
                                })
                                .on_press(Message::Cell(i, j)),
                        );
                    }
                    content = content.push(line);
                }
                return scrollable(content)
                    .direction(scrollable::Direction::Both {
                        horizontal: Default::default(),
                        vertical: Default::default(),
                    })
                    .width(Fill)
                    .height(Fill)
                    .id("results")
                    .into();
            }
        }
        scrollable(content.width(Fill))
            .height(Fill)
            .id("results")
            .into()
    }
}
