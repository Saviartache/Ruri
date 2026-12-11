//! Native shortcuts, tray, local instance control and OS file associations.

mod control;
mod instance;
mod integration;
#[cfg(windows)]
mod paste;
#[cfg(unix)]
#[path = "paste_unix.rs"]
mod paste;
mod path;
#[cfg(unix)]
mod unix_target;
pub use paste::Target;
#[cfg(windows)]
mod plugin_host;

pub use control::{Control, print_version};
pub use instance::{Instance, acquire};
pub use integration::{Integration, wayland};
pub use path::open_path;
#[cfg(windows)]
pub use plugin_host::run_plugin_host;

/// Straight-alpha sRGB pixels shared by the window and the search bar.
pub const APP_ICON: &[u8; 64 * 64 * 4] = include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba"));
