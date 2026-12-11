use super::{RpcError, command, run, tr, unavailable};
use serde_json::Value;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::time::timeout;

pub(super) async fn eject() -> Result<(), RpcError> {
    let mounts = timeout(Duration::from_secs(2), enumerate())
        .await
        .map_err(|_| unavailable())??;
    if mounts.is_empty() {
        return Err(RpcError::new(tr(
            "No mounted removable disks",
            "Нет подключённых съёмных дисков",
        )));
    }
    let mut failed = false;
    for path in mounts {
        if run("/usr/bin/gio", &["mount", "--eject", &path])
            .await
            .is_err()
        {
            failed = true;
        }
    }
    if failed {
        return Err(RpcError::new(tr(
            "Some disks are busy or cannot be ejected",
            "Некоторые диски заняты или недоступны для извлечения",
        )));
    }
    Ok(())
}

async fn enumerate() -> Result<Vec<String>, RpcError> {
    const LIMIT: u64 = 1024 * 1024;
    let mut child = command(
        "/usr/bin/lsblk",
        &["--json", "--tree", "--output", "NAME,TYPE,RM,MOUNTPOINTS"],
    )
    .stdout(Stdio::piped())
    .kill_on_drop(true)
    .spawn()
    .map_err(|_| unavailable())?;
    let mut bytes = Vec::new();
    child
        .stdout
        .take()
        .ok_or_else(unavailable)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| unavailable())?;
    if bytes.len() as u64 > LIMIT || !child.wait().await.map_err(|_| unavailable())?.success() {
        return Err(unavailable());
    }
    let devices = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
    removable(&devices)
}

fn removable(devices: &Value) -> Result<Vec<String>, RpcError> {
    let mut mounts = Vec::new();
    for disk in devices["blockdevices"].as_array().ok_or_else(unavailable)? {
        if disk["rm"] != true || !matches!(disk["type"].as_str(), Some("disk" | "rom")) {
            continue;
        }
        // Eject a drive once, and only if every mounted partition is a user volume.
        let mut paths = Vec::new();
        collect(disk, &mut paths);
        if !paths.is_empty()
            && paths.iter().all(|path| {
                (path.starts_with("/media/") || path.starts_with("/run/media/"))
                    && !path.split('/').any(|p| p == ".." || p == ".")
            })
        {
            mounts.push(paths[0].to_owned());
        }
    }
    Ok(mounts)
}

fn collect<'a>(disk: &'a Value, paths: &mut Vec<&'a str>) {
    if let Some(mounts) = disk["mountpoints"].as_array() {
        paths.extend(mounts.iter().filter_map(Value::as_str));
    }
    if let Some(children) = disk["children"].as_array() {
        for child in children {
            collect(child, paths);
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/disks/mod.rs"]
mod tests;
