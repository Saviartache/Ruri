use crate::{Kind, Lifecycle, Manifest, Permission, manifest::unique};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Host-rendered plugin symbols. No plugin-supplied fonts or image paths.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginIcon {
    #[default]
    Plugin,
    Play,
    Folder,
    Plus,
    Calendar,
    Clipboard,
    Star,
    Document,
    Settings,
    Pencil,
    Table,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InlinePrefix {
    pub character: char,
    pub setting: String,
}

/// Scoped symbol grid. Requests carry the category index and result offset.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SymbolGrid {
    pub columns: String,
    pub categories: Vec<String>,
}

type Platforms = BTreeMap<String, Vec<String>>;

/// Optional integrations. An omitted feature never changes the default list UI.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HostFeatures {
    pub icon: PluginIcon,
    pub command_palette: bool,
    pub inline_prefix: Option<InlinePrefix>,
    pub persistent_when: Option<String>,
    pub grid: Option<SymbolGrid>,
    pub color_preview: bool,
    pub background_commands: bool,
    pub dismiss_actions: Vec<String>,
    pub shortcut_list: Option<String>,
    pub command_platforms: Platforms,
    pub setting_platforms: Platforms,
    pub previous_focus: Platforms,
}

fn supports(platforms: &Platforms, id: &str) -> bool {
    platforms
        .get(id)
        .is_none_or(|list| list.iter().any(|os| os == std::env::consts::OS))
}

fn platform_rules(rules: &Platforms, known: impl Fn(&str) -> bool) -> bool {
    rules.iter().all(|(id, platforms)| {
        known(id)
            && !platforms.is_empty()
            && unique(platforms.iter().map(String::as_str))
            && platforms
                .iter()
                .all(|os| matches!(os.as_str(), "linux" | "macos" | "windows"))
    })
}

impl Manifest {
    /// Apply validated restrictions before constructing preferences and commands.
    pub fn apply_platform(&mut self) {
        self.commands
            .retain(|c| supports(&self.host.command_platforms, &c.id));
        self.settings
            .retain(|f| supports(&self.host.setting_platforms, &f.id));
    }

    pub fn needs_previous_focus(&self, command: &str) -> bool {
        self.host
            .previous_focus
            .get(command)
            .is_some_and(|list| list.iter().any(|os| os == std::env::consts::OS))
    }

    pub(crate) fn valid_features(&self) -> bool {
        let host = &self.host;
        let field = |key: &str| self.settings.iter().find(|f| f.id == key);
        let toggle =
            |key: &str| field(key).is_some_and(|f| matches!(f.kind, Kind::Toggle | Kind::Checkbox));
        let command = |key: &str| self.commands.iter().any(|c| c.id == key);
        let lifecycle = host
            .persistent_when
            .as_deref()
            .is_none_or(|key| self.lifecycle == Lifecycle::Persistent && toggle(key));
        let prefix = host.inline_prefix.as_ref().is_none_or(|p| {
            p.character.is_ascii_punctuation() && toggle(&p.setting) && !host.command_palette
        });
        let grid = host.grid.as_ref().is_none_or(|grid| {
            let Some(Kind::Select(widths)) = field(&grid.columns).map(|f| &f.kind) else {
                return false;
            };
            widths
                .iter()
                .all(|s| s.parse::<usize>().is_ok_and(|n| (6..=10).contains(&n)))
                && (1..=64).contains(&grid.categories.len())
                && grid
                    .categories
                    .iter()
                    .all(|s| !s.trim().is_empty() && s.len() <= 256)
                && !host.command_palette
        });
        let shortcuts = host.shortcut_list.as_deref().is_none_or(|key| {
            self.permissions.contains(&Permission::ShortcutList)
                && field(key).is_some_and(|f| f.kind == Kind::Multiline && f.default.is_empty())
        });
        lifecycle
            && prefix
            && grid
            && shortcuts
            && (!host.background_commands
                || self.permissions.contains(&Permission::ForegroundWindow))
            && (host.previous_focus.is_empty() || host.background_commands)
            && host.dismiss_actions.len() <= 96
            && unique(host.dismiss_actions.iter().map(String::as_str))
            && platform_rules(&host.command_platforms, command)
            && platform_rules(&host.previous_focus, command)
            && platform_rules(&host.setting_platforms, |key| field(key).is_some())
    }
}
