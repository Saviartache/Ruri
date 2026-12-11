use super::{Desktop, Display, Native, Rect, RpcError, Window, unavailable};
use serde_json::Value;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

struct Client {
    name: String,
    pid: u64,
    id: u64,
    bounds: Rect,
}

pub(in crate::native::unix) struct Tree {
    clients: Vec<Client>,
    active: Option<u64>,
}

impl Tree {
    pub(super) fn read(taskbar: bool) -> Result<(Self, Vec<Display>), RpcError> {
        let root = ipc(4, "")?;
        Self::parse(&root, taskbar)
    }

    fn parse(root: &Value, taskbar: bool) -> Result<(Self, Vec<Display>), RpcError> {
        let mut displays = Vec::new();
        let mut clients = Vec::new();
        let mut active = None;
        for output in ordered_children(root).into_iter().take(32) {
            if output["name"] == "__i3" || output["type"] != "output" {
                continue;
            }
            let Some(full) = rect(&output["rect"]) else {
                continue;
            };
            let workspace = ordered_children(output).into_iter().find(|node| {
                node["type"] == "workspace"
                    && (output["current_workspace"].is_null()
                        || node["name"] == output["current_workspace"])
            });
            let area = workspace
                .filter(|_| taskbar)
                .and_then(|v| rect(&v["rect"]))
                .unwrap_or(full);
            displays.push(Display { full, area });
            if let Some(workspace) = workspace {
                collect(workspace, &mut clients);
                if displays.len() == 1 {
                    active = clients.first().map(|client| client.id);
                }
            }
        }
        if displays.is_empty() {
            return Err(unavailable());
        }
        displays.sort_by_key(|s| (s.full.x, s.full.y));
        Ok((Self { clients, active }, displays))
    }

    pub(super) fn target(&self, desktop: &Desktop) -> Result<Window, RpcError> {
        self.clients
            .first()
            .filter(|client| Some(client.id) == self.active)
            .ok_or_else(unavailable)?
            .window(desktop)
    }

    pub(super) fn windows(&self, desktop: &Desktop) -> Result<Vec<(String, Window)>, RpcError> {
        self.clients
            .iter()
            .map(|client| Ok((client.name.clone(), client.window(desktop)?)))
            .collect()
    }
}

impl Client {
    fn window(&self, desktop: &Desktop) -> Result<Window, RpcError> {
        desktop.window((self.pid, self.id), Native::Sway(self.id), self.bounds)
    }
}

fn rect(v: &Value) -> Option<Rect> {
    let coord = |key: &str| {
        i32::try_from(v[key].as_i64()?)
            .ok()
            .filter(|n| n.unsigned_abs() <= 1_000_000)
    };
    let (x, y) = (coord("x")?, coord("y")?);
    let (w, h) = (coord("width")?, coord("height")?);
    (w > 0 && h > 0).then_some(Rect { x, y, w, h })
}

fn ordered_children(node: &Value) -> Vec<&Value> {
    let mut children: Vec<_> = ["nodes", "floating_nodes"]
        .into_iter()
        .filter_map(|key| node[key].as_array())
        .flatten()
        .take(256)
        .collect();
    if let Some(order) = node["focus"].as_array() {
        children.sort_by_cached_key(|child| {
            order
                .iter()
                .take(256)
                .position(|id| id == &child["id"])
                .unwrap_or(usize::MAX)
        });
    }
    children
}

fn collect(node: &Value, out: &mut Vec<Client>) {
    if out.len() >= 256 || node["visible"] == false {
        return;
    }
    let app = node["app_id"]
        .as_str()
        .or_else(|| node["window_properties"]["class"].as_str());
    if let (Some(name), Some(id), Some(bounds)) = (app, node["id"].as_u64(), rect(&node["rect"])) {
        let pid = node["pid"].as_u64().unwrap_or_default();
        if !super::super::launcher(pid)
            && !name.eq_ignore_ascii_case("ruri")
            && name != "app.ruri.search"
            && id != 0
        {
            out.push(Client {
                name: name.into(),
                id,
                pid,
                bounds,
            });
        }
        return;
    }
    for child in ordered_children(node) {
        collect(child, out);
    }
}

pub(super) fn command(command: &str) -> Result<(), RpcError> {
    let reply = ipc(0, command)?;
    let results = reply.as_array().ok_or_else(unavailable)?;
    if results.is_empty() || results.iter().any(|r| r["success"] != true) {
        return Err(unavailable());
    }
    Ok(())
}

fn ipc(kind: u32, text: &str) -> Result<Value, RpcError> {
    let socket = std::env::var_os("SWAYSOCK").ok_or_else(unavailable)?;
    let mut stream = UnixStream::connect(socket).map_err(|_| unavailable())?;
    let deadline = Some(Duration::from_millis(750));
    let mut header = [0u8; 14];
    header[..6].copy_from_slice(b"i3-ipc");
    header[6..10].copy_from_slice(&(text.len() as u32).to_ne_bytes());
    header[10..].copy_from_slice(&kind.to_ne_bytes());
    stream
        .set_read_timeout(deadline)
        .and_then(|()| stream.set_write_timeout(deadline))
        .and_then(|()| stream.write_all(&header))
        .and_then(|()| stream.write_all(text.as_bytes()))
        .and_then(|()| stream.read_exact(&mut header))
        .map_err(|_| unavailable())?;
    let size = u32::from_ne_bytes(header[6..10].try_into().unwrap()) as usize;
    if &header[..6] != b"i3-ipc" || header[10..] != kind.to_ne_bytes() || size > 4 * 1024 * 1024 {
        return Err(unavailable());
    }
    let mut bytes = vec![0; size];
    stream.read_exact(&mut bytes).map_err(|_| unavailable())?;
    serde_json::from_slice(&bytes).map_err(|_| unavailable())
}

#[cfg(test)]
#[path = "../../../../tests/sway/mod.rs"]
mod tests;
