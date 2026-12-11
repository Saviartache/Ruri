//! Ruri host services, independent of the window system.
pub mod config;
pub mod engine;
pub mod session;

use ruri_protocol::{Manifest, Settings};
use std::path::PathBuf;

/// Validated installation plus effective local preferences.
#[derive(Clone, Debug)]
pub struct Plugin {
    pub bundled: bool,
    pub manifest: Manifest,
    pub executable: PathBuf,
    pub settings: Settings,
    pub enabled: bool,
    pub global: bool,
}
