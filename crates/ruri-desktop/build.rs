use std::env;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS")? != "windows" {
        return Ok(());
    }

    let icon = env::var("DEP_RURI_ICONS_ICO")?;
    println!("cargo::rerun-if-changed={icon}");
    for tool in ["WINDRES", "AR", "CROSS_COMPILE", "RC_PATH"] {
        println!("cargo::rerun-if-env-changed={tool}");
    }
    winresource::WindowsResource::new()
        .set_icon(&icon)
        .set("ProductName", "Ruri")
        .set("FileDescription", "Ruri")
        .compile_for("ruri")?;
    Ok(())
}
