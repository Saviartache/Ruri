#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use ruri_core::config::{self, Config, paths};
use ruri_platform::{Control, acquire};

const FILES: &[u8] = include_bytes!("../../plugins/files/manifest.json");

#[cfg(any(windows, test))]
const WINDOWS_PLUGINS: &[&[u8]] = &[
    FILES,
    include_bytes!("../../plugins/applications/manifest.json"),
    include_bytes!("../../plugins/calculator/manifest.json"),
    include_bytes!("../../plugins/calendar/manifest.json"),
    include_bytes!("../../plugins/clipboard/manifest.json"),
    include_bytes!("../../plugins/emoji/manifest.json"),
    include_bytes!("../../plugins/snippets/manifest.json"),
    include_bytes!("../../plugins/system/manifest.json"),
    include_bytes!("../../plugins/typing/manifest.json"),
    include_bytes!("../../plugins/windows/manifest.json"),
];

#[cfg(test)]
#[path = "tests/bundle/mod.rs"]
mod tests;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args_os().skip(1);
    #[cfg(windows)]
    let args = {
        let mut args = args.peekable();
        if args.peek().is_some_and(|arg| arg == "--plugin-host") {
            let path = args.nth(1).ok_or("missing plugin path")?;
            if args.next().is_some() {
                return Err("unexpected plugin host argument".into());
            }
            let path = std::path::Path::new(&path);
            let (settings, _) = paths()?;
            let (config, _) = Config::load(&settings)?;
            ruri_platform::run_plugin_host(path, |file| {
                config.authorize_library(path, file, WINDOWS_PLUGINS)
            })?;
            return Ok(());
        }
        args
    };
    let command = Control::parse(args.take(2).map(|s| s.into_string().unwrap_or_default()))?;
    if command == Control::Version {
        ruri_platform::print_version(env!("CARGO_PKG_VERSION"))?;
        return Ok(());
    }
    let Some(instance) = acquire(command)? else {
        return Ok(());
    };
    let (path, user) = paths()?;
    let (mut config, warning) = Config::load(&path)?;
    if std::env::var("RURI_PROFILE").as_deref() == Ok("close") {
        config.keep_window = false;
    }
    let exe = std::env::current_exe()?.canonicalize()?;
    let dir = exe.parent().ok_or("missing installation directory")?;
    #[cfg(windows)]
    let (plugins, mut warnings) =
        config::discover_windows(&config, &dir.join("plugins"), WINDOWS_PLUGINS, &user);
    #[cfg(not(windows))]
    let (plugins, mut warnings) = config::discover(&config, &[(dir, FILES)], &user);
    warnings.extend(warning);
    ruri_ui::run(instance, command, path, config, plugins, warnings)?;
    Ok(())
}
