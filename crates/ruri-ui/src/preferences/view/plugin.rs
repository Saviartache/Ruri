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
            let mut options = column![heading(tr("Configuration", "Параметры"))].spacing(gap::XS);
            for (j, field) in m.settings.iter().enumerate() {
                let id = format!("{i}/{}", field.id);
                let control = match field.kind {
                    _ if m.host.shortcut_list.as_deref() == Some(&field.id) => {
                        self.shortcut_rows(i, field, p)
                    }
                    Kind::Toggle | Kind::Checkbox => {
                        let input = fields::input(field, id, &p.settings, &self.editors, Some(m));
                        line(&field.title, input)
                    }
                    _ => fields::field(field, id, &p.settings, &self.editors, Some(m)),
                };
                options = options.push(self.setting(Choice::Field(i, j), control));
            }
            let reset = Button::secondary(tr("Reset configuration", "Сбросить параметры"))
                .on_press(msg(Change::Reset(i)));
            sections = sections.push(card(options.push(reset)));
        }
        if !m.commands.is_empty() {
            let mut actions = column![heading(tr("Commands", "Команды"))].spacing(gap::SM);
            if ruri_platform::wayland() {
                actions = actions.push(
                    label(tr(
                        "Hotkeys apply to X11 sessions. Use aliases in Wayland.",
                        "Горячие клавиши работают в X11. В Wayland используйте псевдонимы.",
                    ))
                    .style(text::secondary),
                );
            }
            for (j, command) in m.commands.iter().enumerate() {
                let b = &command.binding;
                let run = (p.enabled && !b.disabled).then(|| msg(Change::Command(i, j)));
                let title = Button::secondary(&command.title)
                    .fill_w()
                    .height(iced::Shrink)
                    .padding([gap::SM, gap::MD])
                    .on_press_maybe(run);
                let alias = TextInput::new(tr("Alias", "Псевдоним"), &b.alias)
                    .on_input(move |s| msg(Change::Alias(i, j, s)));
                let key = self.shortcut_input(Binding::Command(i, j), &b.shortcut);
                let enabled =
                    Toggle::new(!b.disabled).on_toggle(move |v| msg(Change::Available(i, j, v)));
                let bindings = row![
                    container(alias).width(Fill),
                    container(key).width(Fill),
                    enabled
                ]
                .spacing(gap::SM)
                .align_y(Center);
                actions = actions.push(column![title, bindings].spacing(gap::XS));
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
            self.setting(Choice::Enable(i), line(tr("Enabled", "Включён"), enable)),
        ]
        .spacing(gap::XS);
        if ruri_core::session::command_palette(p) {
            return card(access);
        }
        let global = Toggle::new(p.global).on_toggle(move |v| msg(Change::Global(i, v)));
        let note = label(tr(
            "Enable only trusted plugins. Global search shares your queries.",
            "Включайте только проверенные плагины. При глобальном поиске они получают ваши запросы.",
        ))
            .size(type_scale::BODY)
            .style(text::secondary);
        card(
            access
                .push(self.setting(
                    Choice::Global(i),
                    line(tr("Global search", "Глобальный поиск"), global),
                ))
                .push(container(note).padding(gap::SM)),
        )
    }
}

fn details(p: &Plugin) -> Card<'_, Message> {
    let m = &p.manifest;
    let permissions = m.permissions.iter().map(|permission| match permission {
        Permission::OpenPath => tr("Open files", "Открывать файлы"),
        Permission::RevealPath => tr("Show files in their folder", "Показывать файлы в папке"),
        Permission::ClipboardWrite => tr("Write to clipboard", "Записывать в буфер обмена"),
        Permission::Paste => tr("Paste into previous window", "Вставлять в предыдущее окно"),
        Permission::ForegroundWindow => tr(
            "Identify the foreground window",
            "Получать идентификатор активного окна",
        ),
        Permission::ShortcutList => tr(
            "Register user-defined shortcuts",
            "Регистрировать заданные пользователем сочетания клавиш",
        ),
    });
    let permissions = if m.permissions.is_empty() {
        tr("None", "Нет").to_owned()
    } else {
        permissions.collect::<Vec<_>>().join(", ")
    };
    let details = column![
        label(tr("Plugin details", "О плагине")).size(type_scale::TITLE),
        detail(tr("Identifier", "Идентификатор"), &m.id),
        detail(tr("Version", "Версия"), &m.version),
        detail(tr("Permissions", "Разрешения"), permissions),
        detail(
            tr("Executable", "Файл плагина"),
            p.executable.to_string_lossy()
        ),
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
    row![label(name).style(text::secondary).width(112), value]
        .spacing(gap::MD)
        .into()
}
