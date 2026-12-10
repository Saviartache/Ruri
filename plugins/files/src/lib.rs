//! The file index runs in a dedicated plugin worker on every platform.

use ruri_app_catalog as applications;
mod content;
mod index;
mod path;
mod plugin;
mod policy;
mod query;
mod scan;
mod worker;

#[cfg(test)]
#[path = "../tests/index/mod.rs"]
mod tests;

/// Serve one host connection over the worker's standard input and output.
pub fn run() -> std::io::Result<()> {
    ruri_plugin_sdk::run(plugin::Files::default())
}

ruri_plugin_sdk::export_plugin!(run, "../manifest.json");
