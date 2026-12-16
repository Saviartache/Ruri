use super::*;
use ruri_core::session::Page;
use ruri_protocol::{HostOperation, Outcome, Response, View};

mod paste;
pub(super) use paste::Paste;
mod refresh;
pub(super) use refresh::Refresh;

fn first_result() -> Task<Message> {
    operation::snap_to("results", operation::RelativeOffset::START)
}

impl App {
    pub(super) fn send(&mut self, command: Instruction) -> bool {
        if self.engine.try_send(command).is_err() {
            self.notice.show(
                NeonStatus::Error,
                tr(
                    "Engine busy. Try again.",
                    "Система занята. Повторите попытку.",
                ),
            );
            return false;
        }
        true
    }

    fn finish_search(&mut self, plugin: &str) {
        self.searching.remove(plugin);
        if self.searching.is_empty() {
            self.clear_stale();
        }
    }

    pub(super) fn receive(&mut self, event: Event) -> Task<Message> {
        if matches!(event, Event::Stopped) {
            return uikit::exit();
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
                if id == 0 || id >= engine::NATIVE_LAUNCH || self.finish(&plugin, id) {
                    let name = self.plugin_name(&plugin);
                    self.notice
                        .show(NeonStatus::Error, format!("{name} · {message}"));
                    if id != 0 && id != self.session.search.generation {
                        return self.show_response();
                    }
                }
                return Task::none();
            }
            Event::Stopped => unreachable!(),
        };
        match response {
            Response::Results(batch)
                if batch.session_id == 1
                    && batch.request_id == batch.query_id
                    && batch.query_id == self.session.search.generation
                    && self.searching.contains(&plugin)
                    && !batch.results.is_empty() =>
            {
                let replaced = self.clear_stale();
                self.session.search.merge(&plugin, batch);
                if replaced {
                    return first_result();
                }
            }
            Response::Progress {
                request_id,
                message,
            } if self.active(&plugin, request_id) => {
                self.notice.show(NeonStatus::Info, message);
            }
            Response::Failure { id, error }
                if id >= engine::NATIVE_LAUNCH || self.finish(&plugin, id) =>
            {
                self.notice.show(NeonStatus::Error, error.message);
                if id != self.session.search.generation {
                    return self.show_response();
                }
            }
            Response::Success { id, result } if id >= engine::NATIVE_LAUNCH => match result {
                Outcome::None => {}
                Outcome::Notification(text) => self.notice.show(NeonStatus::Info, text),
                _ => self.notice.show(
                    NeonStatus::Error,
                    tr(
                        "Unexpected reply to an application shortcut",
                        "Неожиданный ответ на сочетание для запуска приложения",
                    ),
                ),
            },
            Response::Success { id, result } if self.active(&plugin, id) => {
                if id == self.session.search.generation {
                    self.finish_search(&plugin);
                    if let Outcome::Notification(text) = result {
                        self.notice.show(NeonStatus::Info, text);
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
            self.finish_search(plugin);
        } else {
            self.pending = None;
        }
        true
    }

    fn outcome(&mut self, plugin: String, mut call: Invocation, result: Outcome) -> Task<Message> {
        let replace = matches!(result, Outcome::ReplaceView(_) | Outcome::UpdateView(_));
        let update = matches!(result, Outcome::UpdateView(_));
        let dismiss = self.plugin(&plugin).is_some_and(|p| {
            let host = &p.manifest.host;
            host.background_commands
                || host.dismiss_actions.contains(&call.action_id)
                || (host.shortcut_list.is_some() && call.action_id.starts_with("shortcut."))
        });
        match result {
            Outcome::RefreshSearch(text) => {
                self.editors.clear();
                self.session.pages.clear();
                self.cancel();
                self.notice.show(NeonStatus::Success, text);
                return self.dispatch(self.next_id).chain(self.resize());
            }
            Outcome::Practice(lines) => {
                self.practice = Some(practice::Practice::new(lines));
                return self.resize();
            }
            Outcome::None if dismiss => {
                self.session.pages.clear();
                self.editors.clear();
                return self.control(Control::Hide);
            }
            Outcome::None | Outcome::Ready { .. } => {}
            Outcome::Notification(text) => {
                self.notice.show(NeonStatus::Info, text);
                return self.show_response();
            }
            Outcome::RequestConfirmation { message, action_id } => {
                call.action_id = action_id;
                self.confirmation = Some((message, plugin, Method::ActionExecute(call)));
                return self.show_response();
            }
            Outcome::HostOperation(op) => return self.host(op),
            Outcome::ReplaceView(view) | Outcome::UpdateView(view) | Outcome::PushView(view) => {
                if update
                    && self
                        .session
                        .pages
                        .last()
                        .is_none_or(|p| p.view.id() != view.id())
                {
                    self.notice.show(
                        NeonStatus::Error,
                        tr("Invalid view update", "Ошибка обновления страницы"),
                    );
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
                    self.notice.show(
                        NeonStatus::Warning,
                        tr(
                            "Navigation limit reached",
                            "Достигнут предел вложенности страниц",
                        ),
                    );
                    return Task::none();
                }
                let page = Page::new(plugin, view);
                self.preferences = None;
                self.editors.push(fields::editors(&page));
                self.session.pages.push(page);
                if !self.window.visible {
                    return self.show_response();
                }
                return self.resize();
            }
        }
        Task::none()
    }

    fn host(&mut self, op: HostOperation) -> Task<Message> {
        let reveal = matches!(op, HostOperation::RevealPath(_));
        match op {
            HostOperation::Copy(text) => uikit::clipboard::write(text),
            HostOperation::Paste(text) => {
                if let Some(target) = self.target.filter(|t| t.handle().is_some()) {
                    return Paste::start(target, self.next_id, text);
                }
                self.notice.show(
                    NeonStatus::Info,
                    tr(
                        "Copied · No previous window available",
                        "Скопировано · Предыдущее окно недоступно",
                    ),
                );
                uikit::clipboard::write(text)
            }
            HostOperation::OpenPath(path) | HostOperation::RevealPath(path) => Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        ruri_platform::open_path(&path.into_path(), reveal)
                    })
                    .await
                    .unwrap_or_else(|_| {
                        Err(tr("File operation interrupted", "Операция с файлом прервана").into())
                    })
                },
                Message::OpenedPath,
            ),
        }
    }
}
