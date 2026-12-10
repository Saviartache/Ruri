#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use ruri_core::config::{Config, discover, paths};
use ruri_platform::{Control, acquire};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args_os()
        .skip(1)
        .take(2)
        .map(|s| s.into_string().unwrap_or_default());
    let command = Control::parse(args)?;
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
    let bundled = [(
        dir,
        include_bytes!("../../plugins/files/manifest.json").as_slice(),
    )];
    let (plugins, mut warnings) = discover(&config, &bundled, &user);
    warnings.extend(warning);
    ruri_ui::run(instance, command, path, config, plugins, warnings)?;
    Ok(())
}
