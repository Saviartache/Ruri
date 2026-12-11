use super::*;
use ruri_core::session::Scope;
use ruri_protocol::{Action, Mode, Request, View};

fn shift(index: usize, delta: isize, len: usize) -> usize {
    index
        .saturating_add_signed(delta)
        .min(len.saturating_sub(1))
}

impl App {
    pub(super) fn plugin(&self, id: &str) -> Option<&Plugin> {
        self.plugins.iter().find(|p| p.manifest.id == id)
    }

    pub(super) fn plugin_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.plugin(id).map_or(id, |p| &p.manifest.name)
    }

    pub(super) fn uses_foreground_window(&self, id: &str) -> bool {
        self.plugin(id).is_some_and(|p| {
            p.manifest
                .permissions
                .contains(&ruri_protocol::Permission::ForegroundWindow)
        })
    }

    pub(super) fn actions(&self) -> &[Action] {
        if self.search_stale() {
            return &[];
        }
        self.visible_actions()
    }

    pub(super) fn visible_actions(&self) -> &[Action] {
        let search = &self.session.search;
        if let Some(page) = self.session.pages.last() {
            return match &page.view {
                View::List { items, .. } => items
                    .get(page.selected)
                    .map_or(&[], |r| r.actions.as_slice()),
                View::Detail { actions, .. }
                | View::Form { actions, .. }
                | View::Table { actions, .. } => actions,
            };
        }
        search
            .results
            .get(search.selected)
            .map_or(&[], |r| r.item.actions.as_slice())
    }

    pub(super) fn select(&mut self, row: usize, col: usize) {
        if let Some(page) = self.session.pages.last_mut() {
            page.selected = row;
            page.column = col;
        } else {
            self.session.search.selected = row;
        }
    }

    pub(super) fn step(&mut self, dy: isize, dx: isize) -> Task<Message> {
        if self.search_stale() {
            return Task::none();
        }
        if let Some(i) = self.menu {
            let next = shift(i, dy, self.actions().len());
            self.menu = Some(next);
            return uikit::scrollbar::reveal("actions", display::SELECTED);
        }
        if let Some(page) = self.session.pages.last_mut() {
            match &page.view {
                View::List { items, .. } => page.selected = shift(page.selected, dy, items.len()),
                View::Table { columns, rows, .. } => {
                    page.selected = shift(page.selected, dy, rows.len());
                    page.column = shift(page.column, dx, columns.len());
                    let offset = operation::AbsoluteOffset {
                        x: Some(page.column.saturating_sub(2) as f32 * pages::CELL_WIDTH),
                        y: Some(
                            page.selected.saturating_sub(3) as f32 * uikit::control::CONTROL_HEIGHT,
                        ),
                    };
                    return operation::scroll_to("results", offset);
                }
                _ => return Task::none(),
            }
        } else {
            let delta = if let Some(cols) = self.emoji_columns() {
                dy * cols as isize + dx
            } else if dx != 0 {
                return Task::none();
            } else {
                dy
            };
            let s = &mut self.session.search;
            s.selected = shift(s.selected, delta, s.results.len());
        }
        uikit::scrollbar::reveal("results", display::SELECTED)
    }

    pub(super) fn execute(&mut self, index: usize) -> Task<Message> {
        let from_menu = self.menu.take().is_some();
        let Some(action) = self.actions().get(index).cloned() else {
            return Task::none();
        };
        let mut call = Invocation {
            session_id: 1,
            action_id: action.id,
            ..Invocation::default()
        };
        let (plugin, method) = if let Some(page) = self.session.pages.last() {
            call.view_id = Some(page.view.id().into());
            match &page.view {
                View::List { items, .. } => {
                    call.result_id = items.get(page.selected).map(|i| i.id.clone());
                }
                View::Table { rows, .. } => {
                    call.result_id = rows.get(page.selected).map(|r| r.id.clone());
                }
                View::Form { fields, .. } => {
                    if let Err(e) = fields::validate(fields, &page.values) {
                        self.notice.show(NeonStatus::Error, e);
                        return Task::none();
                    }
                    call.values = page.values.clone();
                }
                View::Detail { .. } => {}
            }
            (page.plugin.clone(), Method::ActionExecute(call))
        } else {
            let search = &self.session.search;
            let Some(hit) = search.results.get(search.selected) else {
                return Task::none();
            };
            let plugin = hit.plugin.clone();
            match hit.command {
                Some(Mode::Search) => {
                    let scope = Scope {
                        title: commands::search_prompt(self.plugin_name(&plugin)),
                        plugin,
                        command: (!call.action_id.is_empty()).then_some(call.action_id),
                    };
                    self.cancel();
                    self.session.enter(scope);
                    return self.query(String::new()).chain(self.focus());
                }
                Some(Mode::Action) => (plugin, Method::CommandExecute(call)),
                None => {
                    call.result_id = Some(hit.item.id.clone());
                    (plugin, Method::ActionExecute(call))
                }
            }
        };
        if action.confirm {
            self.confirmation = Some((action.title, plugin, method));
        } else {
            if let Method::CommandExecute(c) = &method
                && self
                    .plugin(&plugin)
                    .is_some_and(|p| p.manifest.needs_previous_focus(&c.action_id))
            {
                let hide = self.control(Control::Hide);
                self.invoke(plugin, method);
                if self.pending.is_none() {
                    return self.show_response();
                }
                return hide;
            }
            self.invoke(plugin, method);
            if from_menu {
                return self.focus();
            }
        }
        Task::none()
    }

    pub(super) fn invoke(&mut self, plugin: String, mut method: Method) {
        let call = match &mut method {
            Method::ActionExecute(v)
            | Method::CommandExecute(v)
            | Method::ViewEvent(v)
            | Method::ViewPage(v) => v,
            _ => return,
        };
        if self.uses_foreground_window(&plugin) {
            call.target_window = self.target.and_then(ruri_platform::Target::handle);
        }
        let call = call.clone();
        self.cancel();
        self.notice.clear();
        let id = self.next_id;
        if self.send(Instruction::Call {
            plugin: plugin.clone(),
            request: Request::new(id, method),
        }) {
            self.pending = Some((id, plugin, call));
        }
    }

    pub(super) fn page(&mut self) {
        if let Some(page) = self.session.pages.last()
            && let View::Table {
                cursor: Some(c), ..
            }
            | View::List {
                cursor: Some(c), ..
            } = &page.view
        {
            self.invoke(
                page.plugin.clone(),
                Method::ViewPage(Invocation {
                    session_id: 1,
                    view_id: Some(page.view.id().into()),
                    cursor: Some(c.clone()),
                    ..Invocation::default()
                }),
            );
        }
    }

    pub(super) fn copy_cell(&self) -> Task<Message> {
        if let Some(page) = self.session.pages.last()
            && let View::Table { rows, .. } = &page.view
            && let Some(cell) = rows
                .get(page.selected)
                .and_then(|r| r.cells.get(page.column))
        {
            return iced::clipboard::write(pages::value(cell).into_owned());
        }
        Task::none()
    }
}
