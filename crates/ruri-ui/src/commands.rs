use super::*;
#[cfg(any(windows, test))]
use ruri_core::engine::NATIVE_LAUNCH;
use ruri_core::session::Scope;
use ruri_protocol::Mode;

pub(super) fn search_prompt(name: &str) -> String {
    match language() {
        Language::En => format!("{name} Search…"),
        Language::Ru => format!("Поиск в «{name}»…"),
    }
}

fn configured_shortcuts(plugin: &Plugin) -> impl Iterator<Item = &str> {
    plugin
        .manifest
        .host
        .shortcut_list
        .as_ref()
        .filter(|_| {
            plugin
                .manifest
                .permissions
                .contains(&ruri_protocol::Permission::ShortcutList)
        })
        .and_then(|key| plugin.settings.get(key))
        .into_iter()
        .flat_map(|text| text.lines())
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(64)
        .map(|line| line.split_once('=').map_or("", |(key, _)| key.trim()))
}

pub(super) fn has_shortcuts(plugins: &[Plugin]) -> bool {
    plugins.iter().any(|p| {
        p.enabled
            && (configured_shortcuts(p).next().is_some()
                || p.manifest
                    .commands
                    .iter()
                    .any(|c| !c.binding.disabled && !c.binding.shortcut.is_empty()))
    })
}

fn launch_call(plugin: &Plugin, command: usize) -> Option<Method> {
    let index = command.checked_sub(plugin.manifest.commands.len())?;
    configured_shortcuts(plugin).nth(index)?;
    Some(Method::CommandExecute(Invocation {
        action_id: format!("shortcut.{index}"),
        session_id: 1,
        ..Invocation::default()
    }))
}

pub(super) fn register(
    integration: &mut Integration,
    config: &Config,
    plugins: &[Plugin],
) -> Result<(), String> {
    let active = plugins.iter().enumerate().filter(|(_, p)| p.enabled);
    let keys = active.flat_map(|(i, plugin)| {
        plugin
            .manifest
            .commands
            .iter()
            .enumerate()
            .filter_map(move |(j, c)| {
                let b = &c.binding;
                (!b.disabled && !b.shortcut.is_empty()).then_some((i, j, b.shortcut.as_str()))
            })
            .chain(
                configured_shortcuts(plugin)
                    .enumerate()
                    .map(move |(j, key)| (i, plugin.manifest.commands.len() + j, key)),
            )
    });
    integration.set_shortcuts(&config.shortcut, keys)
}

pub(super) fn validate_aliases(plugins: &[Plugin]) -> Result<(), String> {
    let active = || plugins.iter().filter(|p| p.enabled);
    let mut aliases: BTreeSet<_> = active()
        .flat_map(|p| &p.manifest.aliases)
        .map(|s| s.to_ascii_lowercase())
        .collect();
    for c in active().flat_map(|p| &p.manifest.commands) {
        let binding = &c.binding;
        if binding.disabled || binding.alias.is_empty() {
            continue;
        }
        let alias = &binding.alias;
        if alias.len() > 64
            || alias.contains(char::is_whitespace)
            || active().any(|p| {
                p.manifest
                    .host
                    .inline_prefix
                    .as_ref()
                    .is_some_and(|prefix| alias.starts_with(prefix.character))
            })
        {
            let message = tr("Invalid alias for", "Недопустимый псевдоним команды");
            return Err(format!("{message} {}", c.title));
        }
        if !aliases.insert(alias.to_ascii_lowercase()) {
            let message = tr("Duplicate alias", "Псевдоним уже занят");
            return Err(format!("{message}: {alias}"));
        }
    }
    Ok(())
}

impl App {
    pub(super) fn shortcut(&mut self, id: u32) -> Task<Message> {
        if self.recording_shortcut() {
            let label = self.integration.as_ref().and_then(|i| i.shortcut_label(id));
            return match label {
                Some(label) => self.record_shortcut(label.to_owned()),
                None => Task::none(),
            };
        }
        match self.integration.as_ref().and_then(|i| i.shortcut(id)) {
            Some(None) => self.control(Control::Toggle),
            #[cfg(windows)]
            Some(Some((i, j))) if self.native_launch(i, j) => Task::none(),
            Some(Some((i, j))) if self.in_search() && self.confirmation.is_none() => {
                self.run_command(i, j)
            }
            _ => Task::none(),
        }
    }

    #[cfg(any(windows, test))]
    pub(super) fn native_launch(&mut self, plugin: usize, command: usize) -> bool {
        let Some(p) = self.plugins.get(plugin).filter(|p| p.bundled && p.enabled) else {
            return false;
        };
        if !p
            .manifest
            .permissions
            .contains(&ruri_protocol::Permission::ForegroundWindow)
        {
            return false;
        }
        let Some(call) = launch_call(p, command) else {
            return false;
        };
        if !self.saving() {
            let id = NATIVE_LAUNCH | self.native_launch_sequence;
            self.native_launch_sequence = (self.native_launch_sequence + 1) & (NATIVE_LAUNCH - 1);
            self.send(Instruction::Call {
                plugin: p.manifest.id.clone(),
                request: ruri_protocol::Request::new(id, call),
            });
        }
        true
    }

    pub(super) fn run_command(&mut self, i: usize, j: usize) -> Task<Message> {
        let Some(p) = self.plugins.get(i).filter(|p| p.enabled) else {
            return Task::none();
        };
        if let Some(call) = launch_call(p, j) {
            self.invoke(p.manifest.id.clone(), call);
            return Task::none();
        }
        let Some(c) = p.manifest.commands.get(j).filter(|c| !c.binding.disabled) else {
            return Task::none();
        };
        let plugin = p.manifest.id.clone();
        let title = search_prompt(&p.manifest.name);
        let action_id = c.id.clone();
        let mode = c.mode;
        self.cancel();
        self.menu = None;
        self.practice = None;
        self.preferences = None;
        self.editors.clear();
        self.session = Session::default();
        self.discard_search();
        let _ = self.dispatch(self.next_id);
        if mode == Mode::Search {
            let show = self.control(Control::Show);
            self.session.enter(Scope {
                plugin,
                title,
                command: Some(action_id),
            });
            return show.chain(self.query(String::new())).chain(self.focus());
        }
        let show = self.prepare_action(&plugin, &action_id);
        self.invoke(
            plugin,
            Method::CommandExecute(Invocation {
                action_id,
                session_id: 1,
                ..Invocation::default()
            }),
        );
        if self.pending.is_none() && !self.window.visible {
            return self.show_response();
        }
        show
    }

    fn prepare_action(&mut self, plugin: &str, action: &str) -> Task<Message> {
        if let Some(p) = self.plugin(plugin)
            && p.manifest.host.background_commands
        {
            let previous_focus = p.manifest.needs_previous_focus(action);
            if !self.window.focused {
                self.target = ruri_platform::Target::foreground();
            }
            if !self.window.visible {
                return Task::none();
            }
            if previous_focus {
                return self.control(Control::Hide);
            }
        }
        self.control(Control::Show)
    }

    pub(super) fn show_response(&mut self) -> Task<Message> {
        if self.window.visible {
            return Task::none();
        }
        // A hotkey may have been pressed in another window before the reply arrived.
        let target = self.target;
        let show = self.control(Control::Show);
        self.target = target;
        show
    }
}
