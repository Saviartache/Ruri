#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use ruri_core::config::{self, Config, paths};
use ruri_platform::{Control, acquire};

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
            let install = config::installation_dir()?;
            ruri_platform::run_plugin_host(path, |canonical, file| {
                config.authorize_library(canonical, file, &install)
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
    let (plugins, mut warnings) = config::discover(&config, &config::installation_dir()?, &user);
    warnings.extend(warning);
    ruri_ui::run(instance, command, path, config, plugins, warnings)?;
    Ok(())
}
