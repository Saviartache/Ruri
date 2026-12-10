use super::*;
use iced::Fill;
use iced::keyboard::{Key, key::Named};
use iced::widget::{checkbox, column, pick_list, text, text_input, toggler};
use ruri_core::session::Page;
use ruri_protocol::{Field, Kind, Settings, View};

pub(super) fn editors(page: &Page) -> Editors {
    let View::Form { fields, .. } = &page.view else {
        return Editors::new();
    };
    fields
        .iter()
        .filter(|f| f.kind == Kind::Multiline)
        .map(|f| (f.id.clone(), text_editor::Content::with_text(&f.default)))
        .collect()
}

pub(super) fn validate(fields: &[Field], values: &Settings) -> Result<(), String> {
    for field in fields {
        let value = values.get(&field.id).map_or("", String::as_str);
        let valid = match &field.kind {
            _ if value.trim().is_empty() => !field.required,
            Kind::Number => value.parse::<f64>().is_ok_and(f64::is_finite),
            Kind::Select(options) => options.iter().any(|o| o == value),
            Kind::Checkbox | Kind::Toggle => matches!(value, "true" | "false"),
            _ => true,
        };
        if !valid || value.len() > 64 * 1024 {
            return Err(format!("Check the value of {}", field.title));
        }
    }
    Ok(())
}

pub(super) fn field<'a>(
    descriptor: &'a Field,
    key: String,
    values: &'a Settings,
    editors: &'a Editors,
) -> Element<'a> {
    let value = values.get(&descriptor.id).unwrap_or(&descriptor.default);
    let change = {
        let key = key.clone();
        move |value| Message::Field(key.clone(), value)
    };
    let control: Element<'a> = match &descriptor.kind {
        Kind::Checkbox => checkbox(value == "true")
            .on_toggle(move |on| change(on.to_string()))
            .into(),
        Kind::Toggle => toggler(value == "true")
            .on_toggle(move |on| change(on.to_string()))
            .into(),
        Kind::Select(options) => pick_list(
            options.as_slice(),
            options.iter().find(|o| *o == value),
            change,
        )
        .into(),
        Kind::Multiline if editors.contains_key(&key) => text_editor(&editors[&key])
            .id(key.clone())
            .key_binding(editor_binding)
            .padding(10)
            .height(122)
            .size(15)
            .on_action(move |a| Message::Edit(key.clone(), a))
            .into(),
        _ => text_input("", value)
            .id(key)
            .secure(descriptor.kind == Kind::Password)
            .padding(9)
            .size(15)
            .on_input(change)
            .into(),
    };
    column![text(&descriptor.title).size(14), control]
        .width(Fill)
        .spacing(6)
        .into()
}

fn editor_binding(press: text_editor::KeyPress) -> Option<text_editor::Binding<Message>> {
    if press.key == Key::Named(Named::Tab)
        || (press.modifiers == keyboard::Modifiers::COMMAND
            && press.key == Key::Named(Named::Enter))
    {
        return None;
    }
    text_editor::Binding::from_key_press(press)
}

impl App {
    pub(super) fn edit(&mut self, id: String, action: text_editor::Action) {
        let editor = if let Some(draft) = self.preferences.as_mut() {
            draft.editors.get_mut(&id)
        } else {
            self.editors.last_mut().and_then(|e| e.get_mut(&id))
        };
        if let Some(editor) = editor {
            let changed = action.is_edit();
            editor.perform(action);
            if changed {
                let text = editor.text();
                self.change(id, text);
            }
        }
    }

    pub(super) fn change(&mut self, id: String, value: String) {
        if let Some(draft) = self.preferences.as_mut() {
            draft.set(id, value);
            return;
        }
        if let Some(p) = self.session.pages.last_mut()
            && let View::Form { fields, .. } = &p.view
            && let Some((index, field)) = fields.iter().enumerate().find(|(_, f)| f.id == id)
        {
            p.selected = index;
            p.values.insert(id.clone(), value);
            if field.on_change && field.kind != Kind::Password {
                let call = Invocation {
                    session_id: 1,
                    action_id: id.clone(),
                    view_id: Some(p.view.id().into()),
                    values: Settings::from([(id.clone(), p.values[&id].clone())]),
                    ..Invocation::default()
                };
                let plugin = p.plugin.clone();
                self.invoke(plugin, Method::ViewEvent(call));
            }
        }
    }
}

pub(super) fn adjust(kind: &Kind, current: &str, delta: isize) -> Option<String> {
    match kind {
        Kind::Select(items) if !items.is_empty() => {
            let at = items.iter().position(|v| v == current);
            let next = at.map_or(0, |i| (i as isize + delta).rem_euclid(items.len() as isize));
            Some(items[next as usize].clone())
        }
        Kind::Toggle | Kind::Checkbox => Some((current != "true").to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keyboard::{Modifiers, key::Code};

    #[test]
    fn editor_keeps_plain_enter_but_yields_the_submit_shortcut() {
        let enter = |modifiers| text_editor::KeyPress {
            key: Key::Named(Named::Enter),
            modified_key: Key::Named(Named::Enter),
            physical_key: keyboard::key::Physical::Code(Code::Enter),
            modifiers,
            text: None,
            status: text_editor::Status::Focused { is_hovered: false },
        };
        assert!(editor_binding(enter(Modifiers::COMMAND)).is_none());
        assert!(matches!(
            editor_binding(enter(Modifiers::NONE)),
            Some(text_editor::Binding::Enter)
        ));
    }
}
