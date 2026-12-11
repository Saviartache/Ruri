use super::shortcut::Binding;
use super::{Change, Draft, Element, Plugin, iced, msg, tr};
use iced::widget::{column, row, text};
use ruri_protocol::Field;
use uikit::layout::gap;
use uikit::tokens::type_scale;
use uikit::widgets::{Button, TextInput};

const MAX_ROWS: usize = 64;

fn key_id(plugin: usize, row: usize) -> String {
    format!("shortcut-key-{plugin}-{row}")
}

fn path_id(plugin: usize, row: usize) -> String {
    format!("shortcut-path-{plugin}-{row}")
}

pub(super) enum Edit {
    Key(String),
    Path(String),
    Remove,
}

fn lines(raw: &str) -> impl Iterator<Item = &str> {
    raw.lines().filter(|line| !line.trim().is_empty())
}

fn pair(line: &str) -> (&str, &str) {
    let (key, path) = line.split_once('=').unwrap_or((line, ""));
    (key.trim(), path.trim_start())
}

impl Draft {
    pub(super) fn shortcut_rows<'a>(
        &'a self,
        plugin: usize,
        field: &'a Field,
        p: &'a Plugin,
    ) -> Element<'a> {
        let value = p.settings.get(&field.id).unwrap_or(&field.default);
        let mut rows = column![text(&field.title).size(type_scale::LEAD)].spacing(gap::XS);
        // The extra empty row lets the user start with either the key or the path.
        for (index, line) in lines(value)
            .map(Some)
            .chain([None])
            .take(MAX_ROWS)
            .enumerate()
        {
            let (key, path) = pair(line.unwrap_or_default());
            let recorder = self
                .shortcut_input(Binding::Application(plugin, index), key)
                .id(key_id(plugin, index));
            let path = TextInput::new(tr("Target", "Цель"), path)
                .id(path_id(plugin, index))
                .on_input(move |s| msg(Change::ShortcutPath(plugin, index, s)));
            let mut rule = row![recorder, path].spacing(gap::XS);
            if line.is_some() {
                rule = rule.push(
                    Button::secondary(tr("Remove", "Удалить"))
                        .hug()
                        .on_press(msg(Change::RemoveShortcut(plugin, index))),
                );
            }
            rows = rows.push(rule);
        }
        rows.into()
    }

    pub(super) fn application_shortcut(&mut self, plugin: usize, row: usize, value: String) {
        // A registered shortcut may retain its legacy spelling (e.g. Ctrl+=).
        // Escape the key separator before placing it in a key = path row.
        let value = if value.contains(['=', '\n', '\r']) {
            value
                .split('+')
                .map(str::trim)
                .map(|part| if part == "=" { "Equal" } else { part })
                .collect::<Vec<_>>()
                .join("+")
        } else {
            value
        };
        self.edit_shortcut_row(plugin, row, Edit::Key(value));
    }

    pub(super) fn edit_shortcut_row(&mut self, plugin: usize, row: usize, edit: Edit) {
        let Some(p) = self.plugins.get_mut(plugin) else {
            return;
        };
        let Some(field) = &p.manifest.host.shortcut_list else {
            return;
        };
        if let Some(value) = p.settings.get_mut(field) {
            edit_row(value, row, edit);
        }
    }
}

fn edit_row(value: &mut String, row: usize, edit: Edit) {
    let mut rows: Vec<_> = lines(value).collect();
    if row >= MAX_ROWS || row > rows.len() {
        return;
    }
    let (old_key, old_path) = pair(rows.get(row).copied().unwrap_or_default());
    let (key, path) = match &edit {
        Edit::Key(key) => (key.as_str(), old_path),
        Edit::Path(path) => (old_key, path.as_str()),
        Edit::Remove => ("", ""),
    };
    if path.contains(['\n', '\r']) {
        return;
    }
    let entry;
    if key.is_empty() && path.is_empty() {
        if row == rows.len() {
            return;
        }
        rows.remove(row);
    } else {
        entry = format!("{key} = {path}");
        if row == rows.len() {
            rows.push(&entry);
        } else {
            rows[row] = &entry;
        }
    }
    *value = rows.join("\n");
}

pub(super) fn invalid(plugin_index: usize, plugin: &Plugin) -> Option<(usize, String, String)> {
    let key = plugin.manifest.host.shortcut_list.as_deref()?;
    let value = plugin.settings.get(key)?;
    let index = plugin.manifest.settings.iter().position(|f| f.id == key)?;
    for (row, line) in lines(value).enumerate() {
        if row == MAX_ROWS {
            let message = tr("Use up to 64 shortcuts", "Можно назначить до 64 сочетаний");
            return Some((index, message.into(), key_id(plugin_index, MAX_ROWS - 1)));
        }
        let (key, path) = pair(line);
        if key.is_empty() || path.trim().is_empty() {
            let message = tr(
                "Set the shortcut and its target in row",
                "Укажите сочетание и его цель в строке",
            );
            let focus = if key.is_empty() {
                key_id(plugin_index, row)
            } else {
                path_id(plugin_index, row)
            };
            return Some((index, format!("{message} {}", row + 1), focus));
        }
    }
    None
}
