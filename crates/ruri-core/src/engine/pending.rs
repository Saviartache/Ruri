use super::process::Process;
use super::{CONTROL, Call, Fault, Ticket};
use crate::Plugin;
use ruri_protocol::{Method, Outcome, Request, Response};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::time::Instant;

enum Kind {
    Search {
        session: u64,
        query: u64,
        remaining: usize,
    },
    ExplicitAction,
    Other,
}

struct Active {
    ticket: Ticket,
    kind: Kind,
    deadline: Instant,
    frames: usize,
}

impl Active {
    fn new(method: &Method, ticket: Ticket) -> Self {
        let mut timeout_ms = 15_000;
        let kind = match method {
            Method::Search(search) => {
                timeout_ms = search.timeout_ms.clamp(1, 30_000);
                Kind::Search {
                    session: search.session_id,
                    query: search.query_id,
                    remaining: search.limit.min(100),
                }
            }
            Method::ActionExecute(_) | Method::CommandExecute(_) => Kind::ExplicitAction,
            _ => Kind::Other,
        };
        Self {
            ticket,
            kind,
            deadline: Instant::now() + Duration::from_millis(timeout_ms),
            frames: 0,
        }
    }

    fn check(&mut self, response: &Response, plugin: &Plugin) -> Result<(), Fault> {
        self.frames += 1;
        if self.frames > 256 {
            return Err("Plugin response count exceeded");
        }
        match response {
            Response::Results(batch) => {
                let Kind::Search {
                    session,
                    query,
                    remaining,
                } = &mut self.kind
                else {
                    return Err("Unsolicited search results");
                };
                if batch.session_id != *session || batch.query_id != *query {
                    return Err("Mismatched search context");
                }
                *remaining = remaining
                    .checked_sub(batch.results.len())
                    .ok_or("Plugin search limit exceeded")?;
            }
            Response::Success { result, .. } => match result {
                Outcome::Ready { .. } => return Err("Unexpected initialization response"),
                Outcome::HostOperation(operation)
                    if !matches!(self.kind, Kind::ExplicitAction)
                        || !plugin
                            .manifest
                            .permissions
                            .contains(&operation.permission()) =>
                {
                    return Err("Unauthorized host operation");
                }
                Outcome::None | Outcome::Notification(_) => {}
                _ if matches!(self.kind, Kind::Search { .. }) => {
                    return Err("Invalid search completion");
                }
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Pending {
    calls: HashMap<u64, Active>,
    stale: u8,
}

impl Pending {
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.calls.values().map(|call| call.deadline).min()
    }

    pub(super) fn start(&mut self, process: &Process, call: Call) -> Result<(), Fault> {
        if call.ticket.cancelled.load(Ordering::Acquire) {
            return Ok(());
        }
        let active = Active::new(&call.request.method, call.ticket);
        self.stale = 0;
        self.calls.insert(call.request.id, active);
        process.send(call.request)
    }

    pub(super) fn cancel(&mut self, process: &Process, all: bool) -> Result<(), Fault> {
        let mut result = Ok(());
        self.calls.retain(|&request_id, call| {
            if !all && !call.ticket.cancelled.load(Ordering::Acquire) {
                return true;
            }
            let id = CONTROL | (request_id - 1);
            if let Err(fault) = process.send(Request::new(id, Method::Cancel { request_id })) {
                result = Err(fault);
            }
            false
        });
        result
    }

    pub(super) fn accept(&mut self, response: &Response, plugin: &Plugin) -> Result<bool, Fault> {
        let id = match response {
            Response::Success { id, .. } | Response::Failure { id, .. } => *id,
            Response::Progress { request_id, .. } => *request_id,
            Response::Results(batch) => batch.request_id,
        };
        let Some(call) = self.calls.get_mut(&id) else {
            // Cancellation acknowledgements and late batches are never forwarded.
            self.stale = self.stale.saturating_add(1);
            if self.stale > 128 {
                return Err("Excessive unsolicited responses");
            }
            return Ok(false);
        };
        self.stale = 0;
        if call.ticket.cancelled.load(Ordering::Acquire) {
            return Ok(false);
        }
        call.check(response, plugin)?;
        if matches!(
            response,
            Response::Success { .. } | Response::Failure { .. }
        ) {
            self.calls.remove(&id);
        }
        Ok(true)
    }

    pub(super) fn ids(&self) -> Vec<u64> {
        self.calls.keys().copied().collect()
    }
}
