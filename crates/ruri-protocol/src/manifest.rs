use crate::{Field, Kind, VERSION, tr};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

/// Lifetime requested by the author, enforced by the host.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Lifecycle {
    Persistent,
    IdleTimeout,
    OnDemand,
}

/// Host capabilities, separate from OS permissions of a native executable.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Permission {
    #[serde(rename = "host.open_path")]
    OpenPath,
    #[serde(rename = "host.reveal_path")]
    RevealPath,
    #[serde(rename = "host.clipboard.write")]
    ClipboardWrite,
    #[serde(rename = "host.paste")]
    Paste,
}

/// Search commands enter a scoped session. Actions execute immediately on selection.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Search,
    Action,
}

/// A launcher entry available without spawning the plugin.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Command {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub mode: Mode,
    /// Assigned only by the host. A manifest cannot register global shortcuts.
    #[serde(skip)]
    pub binding: Binding,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Binding {
    pub disabled: bool,
    pub alias: String,
    pub shortcut: String,
}

/// Installation metadata. Entrypoints use Rust OS names as keys.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub protocol_version: u32,
    pub entrypoint: BTreeMap<String, String>,
    #[serde(default)]
    pub architectures: Vec<String>,
    pub lifecycle: Lifecycle,
    #[serde(default)]
    pub global_search: bool,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<Permission>,
    #[serde(default)]
    pub commands: Vec<Command>,
    #[serde(default)]
    pub settings: Vec<Field>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ru: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub en: BTreeMap<String, String>,
}

fn identifier(s: &str) -> bool {
    (1..=96).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

pub(crate) fn unique<'a>(ids: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = HashSet::new();
    ids.into_iter()
        .all(|id| identifier(id) && seen.insert(id.to_ascii_lowercase()))
}

impl Manifest {
    /// Validate compatibility and return the single local executable filename.
    pub fn validate(&self) -> Result<&str, String> {
        use std::env::consts::{ARCH, OS};
        if self.protocol_version != VERSION
            || !(self.architectures.is_empty() || self.architectures.iter().any(|a| a == ARCH))
        {
            return Err(tr(
                "unsupported protocol or architecture",
                "протокол или архитектура не поддерживается",
            )
            .into());
        }
        if !identifier(&self.id)
            || self.name.trim().is_empty()
            || self.name.len() > 128
            || self.version.trim().is_empty()
            || self.commands.len() > 96
            || self.settings.len() > 32
            || self.aliases.len() > 16
            || !unique(self.aliases.iter().map(String::as_str))
            || !unique(self.commands.iter().map(|c| c.id.as_str()))
            || !unique(self.settings.iter().map(|f| f.id.as_str()))
            || self.commands.iter().any(|c| c.title.trim().is_empty())
            || self
                .settings
                .iter()
                .any(|f| f.kind == Kind::Password || !f.valid())
            || !self.entrypoint.values().all(|v| identifier(v))
        {
            return Err(tr("invalid plugin manifest", "некорректный манифест плагина").into());
        }
        self.entrypoint
            .get(OS)
            .map(String::as_str)
            .ok_or_else(|| tr("unsupported operating system", "ОС не поддерживается").into())
    }
}
