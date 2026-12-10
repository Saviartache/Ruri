//! Ruri wire types.
#[cfg(feature = "io")]
mod frame;
mod language;
mod manifest;
mod rpc;
mod validate;
mod view;

#[cfg(feature = "io")]
pub use frame::*;
pub use language::*;
pub use manifest::*;
pub use rpc::*;
pub use view::*;

/// Negotiated independently of plugin and host release numbers.
pub const VERSION: u32 = 1;
/// Values are strings, including decimal and numeric inputs.
pub type Settings = std::collections::BTreeMap<String, String>;
