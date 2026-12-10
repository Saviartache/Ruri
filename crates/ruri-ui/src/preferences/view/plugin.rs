use super::*;
use crate::fields;
use iced::widget::column;
use ruri_protocol::{Kind, Permission};
use uikit::widgets::Button;

impl Draft {
    pub(super) fn plugin<'a>(&'a self, i: usize, p: &'a Plugin) -> Element<'a> {
        let m = &p.manifest;
        let mut sections = column![self.access(i, p)].spacing(gap::MD);
        if !m.settings.is_empty() {
            let mut options = column![heading("Configuration")].spacing(gap::XS);
            for (j, field) in m.settings.iter().enumerate() {
                let id = format!("{i}/{}", field.id);
                let control = match field.kind {
                    Kind::Toggle | Kind::Checkbox => {
                        let input = fields::input(field, id, &p.settings, &self.editors);
                        line(&field.title, input)
                    }
                    _ => fields::field(field, id, &p.settings, &self.editors),
                };
                options = options.push(self.setting(Choice::Field(i, j), control));
            }
            let reset = Button::secondary("Reset configuration").on_press(msg(Change::Reset(i)));
            sections = sections.push(card(options.push(reset)));
        }
        if !m.commands.is_empty() {
            let mut actions = column![heading("Commands")].spacing(gap::SM);
            for (j, command) in m.commands.iter().enumerate() {
                let b = &command.binding;
                let run = (p.enabled && !b.disabled).then(|| msg(Change::Command(i, j)));
                let title = Button::secondary(&command.title)
                    .fill_w()
                    .on_press_maybe(run);
                let alias = TextInput::new("Alias", &b.alias)
                    .on_input(move |s| msg(Change::Alias(i, j, s)));
                let key = TextInput::new("Hotkey", &b.shortcut)
                    .on_input(move |s| msg(Change::Hotkey(i, j, s)));
                let enabled =
                    Toggle::new(!b.disabled).on_toggle(move |v| msg(Change::Available(i, j, v)));
                let line = row![
                    title,
                    container(alias).width(84),
                    container(key).width(148),
                    enabled
                ]
                .spacing(gap::SM)
                .align_y(Center);
                actions = actions.push(line);
            }
            sections = sections.push(card(actions));
        }
        sections.push(details(p)).into()
    }

    fn access<'a>(&self, i: usize, p: &'a Plugin) -> Card<'a, Message> {
        let m = &p.manifest;
        let mut title = column![label(&m.name).size(type_scale::TITLE)].spacing(gap::XS);
        if !m.description.is_empty() {
            title = title.push(label(&m.description).style(text::secondary));
        }
        let enable = Toggle::new(p.enabled).on_toggle(move |v| msg(Change::Enabled(i, v)));
        let access = column![
            container(title).padding(gap::SM),
            self.setting(Choice::Enable(i), line("Enabled", enable)),
        ]
        .spacing(gap::XS);
        if ruri_core::session::command_palette(p) {
            return card(access);
        }
        let global = Toggle::new(p.global).on_toggle(move |v| msg(Change::Global(i, v)));
        let note = label("Enable only trusted plugins. Global search shares your queries.")
            .size(type_scale::BODY)
            .style(text::secondary);
        card(
            access
                .push(self.setting(Choice::Global(i), line("Global search", global)))
                .push(container(note).padding(gap::SM)),
        )
    }
}

fn details(p: &Plugin) -> Card<'_, Message> {
    let m = &p.manifest;
    let permissions = m.permissions.iter().map(|permission| match permission {
        Permission::OpenPath => "Open files",
        Permission::RevealPath => "Show files in their folder",
        Permission::ClipboardWrite => "Write to clipboard",
        Permission::Paste => "Paste into previous window",
    });
    let permissions = if m.permissions.is_empty() {
        "None".to_owned()
    } else {
        permissions.collect::<Vec<_>>().join(", ")
    };
    let details = column![
        label("Plugin details").size(type_scale::TITLE),
        detail("Identifier", &m.id),
        detail("Version", &m.version),
        detail("Permissions", permissions),
        detail("Executable", p.executable.to_string_lossy()),
    ]
    .spacing(gap::SM)
    .padding(gap::SM);
    card(details)
}

fn detail<'a>(name: &'static str, value: impl Into<std::borrow::Cow<'a, str>>) -> Element<'a> {
    let value = text(value.into())
        .size(type_scale::LEAD)
        .width(Fill)
        .wrapping(text::Wrapping::WordOrGlyph);
    row![label(name).style(text::secondary).width(92), value]
        .spacing(gap::MD)
        .into()
}
