use super::{RpcError, command, run, tr, unavailable};

mod disks;

pub(super) async fn perform(id: &str) -> Result<(), RpcError> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let sway = std::env::var_os("SWAYSOCK").is_some();
    let kde = desktop.split(':').any(|part| part == "kde");
    let xfce = desktop.contains("xfce");
    match id {
        "previous_desktop" | "next_desktop" => ruri_windows::desktop_action(id, None).await,
        "play" | "next" | "previous" => media(id).await,
        "volume_down" | "volume_up" | "mute" => volume(id).await,
        "bin" => run("/usr/bin/gio", &["open", "trash:///"]).await,
        "empty" => run("/usr/bin/gio", &["trash", "--empty"]).await,
        "eject" => disks::eject().await,
        "settings" if kde => launch("/usr/bin/systemsettings", &[]),
        "settings" if xfce => launch("/usr/bin/xfce4-settings-manager", &[]),
        "settings" => launch("/usr/bin/gnome-control-center", &[]),
        "notifications" if sway => run("/usr/bin/swaync-client", &["-t"]).await,
        "notifications" if kde => launch("/usr/bin/kcmshell6", &["kcm_notifications"]),
        "notifications" if xfce => launch("/usr/bin/xfce4-notifyd-config", &[]),
        "notifications" => launch("/usr/bin/gnome-control-center", &["notifications"]),
        "lock" if sway => run("/usr/bin/swaylock", &["-f"]).await,
        "lock" => run("/usr/bin/loginctl", &["lock-session"]).await,
        "logout" if sway => run("/usr/bin/swaymsg", &["exit"]).await,
        "logout" if kde => {
            dbus(
                "org.kde.LogoutPrompt",
                "/LogoutPrompt",
                "org.kde.LogoutPrompt.promptLogout",
                &[],
            )
            .await
        }
        "logout" if xfce => launch("/usr/bin/xfce4-session-logout", &["--logout"]),
        "logout" => launch("/usr/bin/gnome-session-quit", &["--logout"]),
        "task_view" if sway => launch("/usr/bin/swayr", &["switch-window"]),
        "task_view" if kde => {
            dbus(
                "org.kde.kglobalaccel",
                "/component/kwin",
                "org.kde.kglobalaccel.Component.invokeShortcut",
                &["Overview"],
            )
            .await
        }
        "task_view" if xfce => launch("/usr/bin/xfce4-popup-windowmenu", &[]),
        "task_view" => {
            dbus(
                "org.gnome.Shell",
                "/org/gnome/Shell",
                "org.freedesktop.DBus.Properties.Set",
                &["org.gnome.Shell", "OverviewActive", "<true>"],
            )
            .await
        }
        _ => Err(unavailable()),
    }
}

async fn dbus(destination: &str, path: &str, method: &str, args: &[&str]) -> Result<(), RpcError> {
    let mut params = vec![
        "call",
        "--session",
        "--dest",
        destination,
        "--object-path",
        path,
        "--method",
        method,
    ];
    params.extend_from_slice(args);
    run("/usr/bin/gdbus", &params).await
}

async fn media(id: &str) -> Result<(), RpcError> {
    let action = if id == "play" { "play-pause" } else { id };
    run("/usr/bin/playerctl", &[action]).await.map_err(|_| {
        RpcError::new(tr(
            "Install playerctl and start a compatible media player",
            "Установите playerctl и запустите совместимый проигрыватель",
        ))
    })
}

async fn volume(id: &str) -> Result<(), RpcError> {
    let sink = "@DEFAULT_AUDIO_SINK@";
    let (pipewire, pulse) = match id {
        "mute" => (&["set-mute", sink, "toggle"][..], "toggle"),
        "volume_down" => (&["set-volume", sink, "5%-"][..], "-5%"),
        _ => (&["set-volume", "-l", "1.0", sink, "5%+"][..], "+5%"),
    };
    if std::path::Path::new("/usr/bin/wpctl").exists() {
        return run("/usr/bin/wpctl", pipewire).await;
    }
    let cmd = if id == "mute" {
        "set-sink-mute"
    } else {
        "set-sink-volume"
    };
    run("/usr/bin/pactl", &[cmd, "@DEFAULT_SINK@", pulse]).await
}

// Settings and desktop dialogs can outlive the worker. They must not inherit its RPC pipes.
fn launch(program: &str, args: &[&str]) -> Result<(), RpcError> {
    let mut child = command(program, args).spawn().map_err(|_| unavailable())?;
    tokio::spawn(async move { child.wait().await });
    Ok(())
}
