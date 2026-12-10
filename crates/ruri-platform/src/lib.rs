//! Native shortcuts, tray, local instance control and OS file associations.

mod control;
mod instance;
mod integration;
mod path;
#[cfg(windows)]
mod plugin_host;

pub use control::{Control, print_version};
pub use instance::{Instance, acquire};
pub use integration::{Integration, wayland};
pub use path::open_path;
#[cfg(windows)]
pub use plugin_host::run_plugin_host;
