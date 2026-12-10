use super::*;
use ruri_core::session::{LIMIT, Page};
use ruri_protocol::{HostOperation, Outcome, Request, Response, Search, View};
use std::time::Duration;

impl App {
    pub(super) fn cancel(&mut self) {
        if !self.searching.is_empty() {
            self.send(Instruction::Cancel(self.session.search.generation));
            self.searching.clear();
        }
        if let Some((id, ..)) = self.pending.take() {
            self.send(Instruction::Cancel(id));
        }
        self.next_id += 1;
    }

    pub(super) fn send(&mut self, command: Instruction) -> bool {
        if self.engine.try_send(command).is_err() {
            self.notice = "Engine busy. Try again.".into();
            return false;
        }
        true
    }

    pub(super) fn query(&mut self, query: String) -> Task<Message> {
        if query.len() > 8192 {
            self.notice = "Query is too long".into();
            return Task::none();
        }
        self.cancel();
        self.menu = None;
        self.notice.clear();
        self.session.search.query = query;
        let generation = self.next_id;
        let delay = self.config.debounce_ms;
        if delay == 0 || self.session.search.query.is_empty() {
            self.dispatch(generation);
            return Task::none();
        }
        self.session.search.results.clear();
        self.session.search.selected = 0;
        Task::perform(
            async move { tokio::time::sleep(Duration::from_millis(delay)).await },
            move |_| Message::Dispatch(generation),
        )
    }

    pub(super) fn dispatch(&mut self, id: u64) {
        if id != self.next_id {
            return;
        }
        let route = match self.session.search.route(&self.plugins, id) {
            Ok(route) => route,
            Err(error) => {
                self.notice = error;
                return;
            }
        };
        let search = Search {
            session_id: 1,
            query_id: id,
            query: route.query,
            limit: LIMIT,
            timeout_ms: 5000,
            context: self
                .session
                .search
                .scope
                .as_ref()
                .and_then(|s| s.command.clone()),
        };
        for plugin in route.plugins {
            if self.send(Instruction::Call {
                plugin: plugin.clone(),
                request: Request::new(id, Method::Search(search.clone())),
            }) {
                self.searching.insert(plugin);
            }
        }
    }

    pub(super) fn receive(&mut self, event: Event) -> Task<Message> {
        if matches!(event, Event::Stopped) {
            return iced::exit();
        }
        if self.quitting {
            return Task::none();
        }
        let (plugin, response) = match event {
            Event::Message { plugin, response } => (plugin, response),
            Event::Failed {
                plugin,
                id,
                message,
            } => {
                if id == 0 || self.finish(&plugin, id) {
                    self.notice = format!("{plugin} · {message}");
                }
                return Task::none();
            }
            Event::Stopped => unreachable!(),
        };
        match response {
            Response::Results(batch) if self.active(&plugin, batch.request_id) => {
                self.session.search.merge(&plugin, batch);
            }
            Response::Progress {
                request_id,
                message,
            } if self.active(&plugin, request_id) => {
                self.notice = message;
            }
            Response::Failure { id, error } if self.finish(&plugin, id) => {
                self.notice = error.message;
            }
            Response::Success { id, result } if self.active(&plugin, id) => {
                if id == self.session.search.generation {
                    self.searching.remove(&plugin);
                    if let Outcome::Notification(text) = result {
                        self.notice = text;
                    }
                } else if let Some((_, _, call)) = self.pending.take() {
                    return self.outcome(plugin, call, result);
                }
            }
            _ => {}
        }
        Task::none()
    }

    fn active(&self, plugin: &str, id: u64) -> bool {
        (id == self.session.search.generation && self.searching.contains(plugin))
            || self
                .pending
                .as_ref()
                .is_some_and(|(key, p, _)| id == *key && plugin == p)
    }

    fn finish(&mut self, plugin: &str, id: u64) -> bool {
        if !self.active(plugin, id) {
            return false;
        }
        if id == self.session.search.generation {
            self.searching.remove(plugin);
        } else {
            self.pending = None;
        }
        true
    }

    fn outcome(&mut self, plugin: String, mut call: Invocation, result: Outcome) -> Task<Message> {
        let replace = matches!(result, Outcome::ReplaceView(_) | Outcome::UpdateView(_));
        let update = matches!(result, Outcome::UpdateView(_));
        match result {
            Outcome::None | Outcome::Ready { .. } => {}
            Outcome::Notification(text) => self.notice = text,
            Outcome::RequestConfirmation { message, action_id } => {
                call.action_id = action_id;
                self.confirmation = Some((message, plugin, Method::ActionExecute(call)));
            }
            Outcome::HostOperation(op) => return host(op),
            Outcome::ReplaceView(view) | Outcome::UpdateView(view) | Outcome::PushView(view) => {
                if update
                    && self
                        .session
                        .pages
                        .last()
                        .is_none_or(|p| p.view.id() != view.id())
                {
                    self.notice = "Invalid view update".into();
                    return Task::none();
                }
                if update
                    && let Some(page) = self.session.pages.last_mut()
                    && let View::Form { fields: old, .. } = &page.view
                    && let View::Form { fields: new, .. } = &view
                    && old.len() == new.len()
                    && old
                        .iter()
                        .zip(new)
                        .all(|(a, b)| a.id == b.id && a.kind == b.kind)
                {
                    page.view = view;
                    return Task::none();
                }
                if replace {
                    self.session.pages.pop();
                    self.editors.pop();
                }
                if self.session.pages.len() >= 16 {
                    self.notice = "Navigation limit reached".into();
                    return Task::none();
                }
                let page = Page::new(plugin, view);
                self.preferences = None;
                self.editors.push(fields::editors(&page));
                self.session.pages.push(page);
                return self.resize();
            }
        }
        Task::none()
    }
}

fn host(op: HostOperation) -> Task<Message> {
    let reveal = matches!(op, HostOperation::RevealPath(_));
    match op {
        HostOperation::Copy(text) => iced::clipboard::write(text),
        HostOperation::OpenPath(path) | HostOperation::RevealPath(path) => Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    ruri_platform::open_path(&path.into_path(), reveal)
                })
                .await
                .unwrap_or_else(|_| Err("File operation interrupted".into()))
            },
            Message::OpenedPath,
        ),
    }
}
