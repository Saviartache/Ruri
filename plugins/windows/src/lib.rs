//! Windows window management plugin.

#[cfg(any(windows, test))]
mod geometry;
#[cfg(any(windows, test))]
mod layouts;
#[cfg(windows)]
mod native;
#[cfg(windows)]
mod plugin;

#[cfg(windows)]
fn run() -> std::io::Result<()> {
    ruri_plugin_sdk::run(plugin::Windows::default())
}

ruri_plugin_sdk::export_plugin!(run, "../manifest.json");
