use super::*;
use ruri_core::session::LIMIT;
use ruri_protocol::{Request, Search};
use std::time::Duration;

#[cfg(test)]
#[path = "../../tests/search/mod.rs"]
mod tests;

/// Until a replacement arrives the previous rows stay visible but inert.
pub(crate) struct Refresh {
    quick_access: bool,
    timer: Option<uikit::task::Handle>,
}

impl App {
    pub(crate) fn search_busy(&self) -> bool {
        !self.searching.is_empty() || self.refresh.as_ref().is_some_and(|r| r.timer.is_some())
    }

    pub(crate) fn search_stale(&self) -> bool {
        self.refresh.is_some() && self.session.pages.is_empty()
    }

    pub(crate) fn showing_quick_access(&self) -> bool {
        self.refresh.as_ref().map_or_else(
            || self.session.search.scope.is_none() && self.session.search.query.is_empty(),
            |r| r.quick_access,
        )
    }

    pub(crate) fn resume_search(&mut self) -> Task<Message> {
        if self.preferences.is_none() && self.search_stale() && !self.search_busy() {
            return self.dispatch(self.next_id);
        }
        Task::none()
    }

    pub(crate) fn discard_search(&mut self) {
        self.refresh = None;
    }

    pub(super) fn clear_stale(&mut self) -> bool {
        if self.refresh.take().is_none() {
            return false;
        }
        self.session.search.results.clear();
        self.session.search.selected = 0;
        true
    }

    pub(crate) fn cancel(&mut self) {
        if let Some(timer) = self.refresh.as_mut().and_then(|r| r.timer.take()) {
            timer.abort();
        }
        if !self.searching.is_empty() {
            self.send(Instruction::Cancel(self.session.search.generation));
            self.searching.clear();
        }
        if let Some((id, ..)) = self.pending.take() {
            self.send(Instruction::Cancel(id));
        }
        self.next_id = ((self.next_id + 1) & (engine::NATIVE_LAUNCH - 1)).max(1);
    }

    pub(crate) fn query(&mut self, query: String) -> Task<Message> {
        if query.len() > 8192 {
            self.notice.show(
                NeonStatus::Warning,
                tr("Query is too long", "Слишком длинный запрос"),
            );
            return Task::none();
        }
        self.cancel();
        self.menu = None;
        self.confirmation = None;
        self.notice.clear();
        let quick_access = self.showing_quick_access();
        self.session.search.query = query;
        if self.emoji_columns().is_some() {
            self.emoji.1 = 0;
        } else {
            self.emoji = (0, 0);
        }
        let refresh = self.refresh.insert(Refresh {
            quick_access,
            timer: None,
        });
        let generation = self.next_id;
        let delay = self.config.debounce_ms;
        if delay == 0 || self.session.search.query.is_empty() {
            return self.dispatch(generation);
        }
        let (task, timer) = Task::perform(
            async move { tokio::time::sleep(Duration::from_millis(delay)).await },
            move |_| Message::Dispatch(generation),
        )
        .abortable();
        refresh.timer = Some(timer);
        task
    }

    pub(crate) fn debounced(&mut self, id: u64) -> Task<Message> {
        if id == self.next_id && self.refresh.as_ref().is_some_and(|r| r.timer.is_some()) {
            return self.dispatch(id);
        }
        Task::none()
    }

    pub(crate) fn dispatch(&mut self, id: u64) -> Task<Message> {
        let previous = self.refresh.take().map(|mut refresh| {
            refresh.timer = None;
            let page = &mut self.session.search;
            (refresh, std::mem::take(&mut page.results), page.selected)
        });
        let route = match self.session.search.route(&self.plugins, id) {
            Ok(route) => route,
            Err(error) => {
                self.notice.show(NeonStatus::Error, error);
                return Task::none();
            }
        };
        let mut search = Search {
            session_id: 1,
            query_id: id,
            query: route.query,
            limit: LIMIT,
            timeout_ms: 5000,
            context: route.command,
        };
        if let Some(columns) = self.emoji_columns() {
            let (group, page) = self.emoji;
            search.limit = columns * 5;
            search.context = Some(format!("grid:{group}:{}", page * search.limit));
        }
        for plugin in route.plugins {
            if self.send(Instruction::Call {
                plugin: plugin.clone(),
                request: Request::new(id, Method::Search(search.clone())),
            }) {
                self.searching.insert(plugin);
            }
        }
        let page = &mut self.session.search;
        if let Some((refresh, results, selected)) = previous {
            if !page.results.is_empty() {
                return first_result();
            }
            if !self.searching.is_empty() {
                page.results = results;
                page.selected = selected;
                self.refresh = Some(refresh);
            }
        }
        Task::none()
    }
}
