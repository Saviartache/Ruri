use crate::geometry::Rect;
use ruri_plugin_sdk::RpcError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(crate) const UNITS: Rect = Rect {
    x: 0,
    y: 0,
    w: 10_000,
    h: 10_000,
};

const LIMIT: usize = 64 * 1024;
pub(crate) type Catalog = BTreeMap<String, Entry>;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Entry {
    Command(Rect),
    Layout(Vec<Slot>),
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Slot {
    pub app: String,
    pub display: usize,
    pub bounds: Rect,
}

fn valid(entry: &Entry) -> bool {
    match entry {
        Entry::Command(rect) => rect.fit(UNITS) == *rect,
        Entry::Layout(slots) => {
            (1..=64).contains(&slots.len())
                && slots.iter().all(|s| {
                    s.display < 32
                        && (1..=260).contains(&s.app.len())
                        && !s.app.contains(['/', '\\', ':'])
                        && !s.app.contains(char::is_control)
                        && s.bounds.fit(UNITS) == s.bounds
                })
        }
    }
}

pub(crate) fn merge(items: &mut Catalog, additional: Catalog) -> Result<(), RpcError> {
    if additional.is_empty() || items.len() + additional.len() > 64 {
        return Err(RpcError::new(
            "Provide 1 to 64 commands and layouts in total",
        ));
    }
    for (name, entry) in &additional {
        if name.trim().is_empty() || name.len() > 96 || name.contains(char::is_control) {
            return Err(RpcError::new("Enter a short, non-empty name"));
        }
        if items.contains_key(name) {
            return Err(RpcError::new("A saved entry already has that name"));
        }
        if !valid(entry) {
            return Err(RpcError::new("Invalid layout or window bounds"));
        }
    }
    items.extend(additional);
    Ok(())
}

pub(crate) fn decode(bytes: &[u8]) -> Result<Catalog, RpcError> {
    if bytes.len() > LIMIT {
        return Err(RpcError::new("Window layouts exceed 64 KiB"));
    }
    let data: Catalog =
        serde_json::from_slice(bytes).map_err(|_| RpcError::new("Invalid Ruri layout JSON"))?;
    let mut items = Catalog::new();
    if !data.is_empty() {
        merge(&mut items, data)?;
    }
    Ok(items)
}

#[cfg(windows)]
pub(crate) mod storage {
    use super::*;
    use ruri_storage::PrivateFile;

    pub fn load() -> Result<Catalog, RpcError> {
        PrivateFile::Windows
            .load()
            .map_err(|_| RpcError::new("Cannot read window layouts"))?
            .map_or_else(|| Ok(Catalog::new()), |bytes| decode(&bytes))
    }

    pub fn save(items: &Catalog) -> Result<(), RpcError> {
        let data = serde_json::to_vec(items).map_err(|_| RpcError::new("Cannot encode layouts"))?;
        if data.len() > LIMIT {
            return Err(RpcError::new("Window layouts exceed 64 KiB"));
        }
        PrivateFile::Windows
            .save(&data)
            .map_err(|_| RpcError::new("Cannot save window layouts"))
    }
}

#[cfg(test)]
#[path = "../tests/layouts/mod.rs"]
mod tests;
