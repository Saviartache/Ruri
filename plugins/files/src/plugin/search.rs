use super::{Files, Output, RpcError, Search, SearchResult, State, index_error, not_ready};
use crate::query::{self, Hit};
use ruri_plugin_sdk::tr;
use std::time::Duration;
use tokio::time::{Instant, timeout_at};

#[derive(Default)]
pub(super) struct Results {
    pub apps: Vec<SearchResult>,
    pub files: Vec<Hit>,
    pub warning: Option<&'static str>,
}

impl Files {
    pub(super) async fn lookup(
        &self,
        search: Search,
        output: &Output,
    ) -> Result<Results, RpcError> {
        if search.limit == 0 || search.query.trim().is_empty() {
            return Ok(Results::default());
        }
        let budget = Duration::from_millis((search.timeout_ms / 2).min(2_000));
        let deadline = Instant::now() + budget;
        let mut request = search;
        loop {
            let cancel = output.clone();
            let (mut results, pending) = self
                .blocking(move |slot| {
                    let state = slot.as_mut().ok_or_else(not_ready)?;
                    let ready = state.worker.updates.borrow_and_update().ready;
                    let hits = state.search(&request, cancel)?;
                    let pending = (!ready && hits.apps.is_empty() && hits.files.is_empty())
                        .then(|| (state.worker.updates.clone(), request));
                    Ok((hits, pending))
                })
                .await?;
            let Some((mut updates, original)) = pending else {
                return Ok(results);
            };
            if output.cancelled() || Instant::now() >= deadline {
                results
                    .warning
                    .get_or_insert(tr("File indexing is in progress", "Идёт индексация файлов"));
                return Ok(results);
            }
            // Never hold the state lock while waiting for the initial catalogue or scan.
            if let Ok(Err(_)) = timeout_at(deadline, updates.changed()).await {
                return Ok(results);
            }
            request = original;
        }
    }
}

impl State {
    fn search(&mut self, search: &Search, cancel: Output) -> Result<Results, RpcError> {
        if cancel.cancelled() {
            return Ok(Results::default());
        }
        let apps = self
            .worker
            .updates
            .borrow()
            .apps
            .search(&search.query, search.limit.min(8));
        let remaining = search.limit - apps.len();
        let mut results = Results {
            apps,
            warning: self.worker.warning(),
            ..Results::default()
        };
        if self.policy.roots.is_empty() || remaining == 0 {
            return Ok(results);
        }
        let db = &mut self.reader.connection;
        db.progress_handler(1_000, Some(move || cancel.cancelled()))
            .map_err(index_error)?;
        let hits = query::search(db, &search.query, remaining);
        db.progress_handler(0, None::<fn() -> bool>)
            .map_err(index_error)?;
        results.files = hits.map_err(index_error)?;
        Ok(results)
    }
}
