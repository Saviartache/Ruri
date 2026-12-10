//! Rust bindings for Ruri plugins.
pub use ruri_protocol::*;

mod server;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::mpsc;

/// Register one implementation per executable. Keep blocking work off the reader runtime.
pub trait Plugin: Send + Sync + 'static {
    /// Also called on configuration changes, after previous jobs have been cancelled.
    fn initialize(&self, settings: Settings) -> impl Future<Output = Result<(), RpcError>> + Send;

    /// Stream partial results before returning a final disposition.
    fn search(
        &self,
        search: Search,
        output: Output,
    ) -> impl Future<Output = Result<Outcome, RpcError>> + Send;

    /// Dispatch declared commands, actions, change events and page requests.
    fn invoke(&self, method: Method) -> impl Future<Output = Result<Outcome, RpcError>> + Send;

    /// Stop watchers and release external resources.
    fn shutdown(&self) -> impl Future<Output = ()> + Send;
}

/// Clones share cancellation with blocking workers, even after the async job is dropped.
#[derive(Clone)]
pub struct Output {
    sender: mpsc::Sender<Response>,
    cancelled: Arc<AtomicBool>,
    id: u64,
    session: u64,
    query: u64,
}

impl Output {
    /// Check at cooperative interruption points in synchronous work.
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire) || self.sender.is_closed()
    }

    /// Wait for queue capacity instead of buffering unbounded output.
    pub async fn send(&self, results: Vec<SearchResult>) -> Result<(), RpcError> {
        if self.cancelled() || results.len() > 100 {
            return Err(RpcError::new("cancelled or oversized batch"));
        }
        self.sender
            .send(Response::Results(Batch {
                request_id: self.id,
                session_id: self.session,
                query_id: self.query,
                results,
            }))
            .await
            .map_err(|_| RpcError::new("host disconnected"))
    }

    /// Send a human-readable status without completing the request.
    pub async fn progress(&self, message: String) -> Result<(), RpcError> {
        self.sender
            .send(Response::Progress {
                request_id: self.id,
                message,
            })
            .await
            .map_err(|_| RpcError::new("host disconnected"))
    }
}

/// Serve a single host over stdin/stdout with a current-thread Tokio executor.
pub fn run(plugin: impl Plugin) -> std::io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .max_blocking_threads(8)
        .build()?;
    let result = runtime.block_on(server::serve(Arc::new(plugin)));
    runtime.shutdown_timeout(std::time::Duration::from_secs(1));
    result
}
