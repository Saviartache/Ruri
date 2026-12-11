use super::{App, Change, Draft, Message, Task, msg, tr};
use uikit::widgets::ShortcutInput;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Binding {
    Launcher,
    Command(usize, usize),
    Application(usize, usize),
}

impl Draft {
    pub(super) fn shortcut_input<'a>(
        &self,
        binding: Binding,
        value: &'a str,
    ) -> ShortcutInput<'a, Message> {
        let clearable = matches!(binding, Binding::Command(..));
        let prompt = if clearable && !value.is_empty() {
            tr("Shortcut · Del to clear", "Сочетание · Del — сброс")
        } else {
            tr("Modifier + key…", "Модификатор + клавиша…")
        };
        let field = ShortcutInput::new(
            tr("Set shortcut", "Назначить сочетание"),
            value,
            prompt,
            self.recording == Some(binding),
        )
        .require_modifier(true)
        .clearable(clearable)
        .on_record(move |active| msg(Change::Record(binding, active)))
        .on_input(move |value| msg(Change::Captured(binding, value)));
        if binding == Binding::Launcher {
            field.id("settings-shortcut")
        } else {
            field
        }
    }
}

impl App {
    pub(crate) fn recording_shortcut(&self) -> bool {
        self.preferences
            .as_ref()
            .is_some_and(|d| d.recording.is_some())
    }

    pub(crate) fn cancel_shortcut_recording(&mut self) {
        if let Some(draft) = self.preferences.as_mut() {
            draft.recording = None;
        }
    }

    pub(crate) fn record_shortcut(&mut self, value: String) -> Task<Message> {
        let Some(draft) = self.preferences.as_mut().filter(|d| !d.saving) else {
            return Task::none();
        };
        match draft.recording.take() {
            Some(Binding::Launcher) if !value.is_empty() => draft.config.shortcut = value,
            Some(Binding::Command(i, j)) => {
                if let Some(command) = draft
                    .plugins
                    .get_mut(i)
                    .and_then(|plugin| plugin.manifest.commands.get_mut(j))
                {
                    command.binding.shortcut = value;
                }
            }
            Some(Binding::Application(i, row)) => draft.application_shortcut(i, row, value),
            _ => {}
        }
        Task::none()
    }
}
