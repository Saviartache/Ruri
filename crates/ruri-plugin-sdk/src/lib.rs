//! Rust bindings for Ruri plugins.
pub use ruri_protocol::*;

mod server;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::mpsc;

/// Register one implementation per worker. Keep blocking work off the reader runtime.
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
            return Err(RpcError::new(tr(
                "cancelled or oversized batch",
                "Запрос отменён или в пакете слишком много результатов",
            )));
        }
        self.sender
            .send(Response::Results(Batch {
                request_id: self.id,
                session_id: self.session,
                query_id: self.query,
                results,
            }))
            .await
            .map_err(|_| disconnected())
    }

    /// Send a human-readable status without completing the request.
    pub async fn progress(&self, message: String) -> Result<(), RpcError> {
        self.sender
            .send(Response::Progress {
                request_id: self.id,
                message,
            })
            .await
            .map_err(|_| disconnected())
    }
}

fn disconnected() -> RpcError {
    RpcError::new(tr("host disconnected", "Соединение с Ruri прервано"))
}

/// Serve a single host over stdin/stdout with a current-thread Tokio executor.
pub fn run(plugin: impl Plugin) -> std::io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(8)
        .build()?;
    let result = runtime.block_on(server::serve(Arc::new(plugin)));
    runtime.shutdown_timeout(std::time::Duration::from_secs(1));
    result
}

/// Publish a single Windows plugin in a `cdylib`.
///
/// Call `ruri_plugin_sdk::export_plugin!(run, "../manifest.json");` once at module
/// scope, where `run` is a function returning `std::io::Result<()>`. The manifest
/// path is relative to that source file. Non-Windows builds use the normal binary.
/// The host reads the PE section before starting the dedicated DLL worker.
#[macro_export]
macro_rules! export_plugin {
    ($run:path, $manifest:literal $(,)?) => {
        /// Raw UTF-8 manifest, without a length header or terminating NUL.
        #[cfg(windows)]
        #[used]
        // SAFETY: Each plugin reserves this symbol and read-only section exactly once.
        #[unsafe(no_mangle)]
        #[unsafe(link_section = ".ruri")]
        pub static RURI_MANIFEST_V1: [u8; include_bytes!($manifest).len()] =
            *include_bytes!($manifest);

        /// Serve one worker connection. Return 0 on success, 1 on error, 2 on panic.
        #[cfg(windows)]
        // SAFETY: This is the unique v1 entry point and uses only the C ABI.
        #[unsafe(no_mangle)]
        pub extern "C" fn ruri_plugin_main_v1() -> i32 {
            match ::std::panic::catch_unwind($run) {
                Ok(Ok(())) => 0,
                Ok(Err(_)) => 1,
                Err(_) => 2,
            }
        }
    };
}
