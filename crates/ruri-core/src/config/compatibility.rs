use super::Config;
use crate::Plugin;
use ruri_protocol::{Settings, tr};
use std::collections::BTreeMap;

pub(super) fn apply(
    config: &Config,
    plugins: &mut BTreeMap<String, Plugin>,
    warnings: &mut Vec<String>,
) {
    let mut sources = BTreeMap::<String, Vec<String>>::new();
    for (id, plugin) in plugins.iter().filter(|(_, p)| p.bundled) {
        if let Some(rule) = &plugin.manifest.compatibility.delegate {
            sources
                .entry(rule.plugin.to_ascii_lowercase())
                .or_default()
                .push(id.clone());
        }
    }
    for (target_id, ids) in sources {
        let Some(target) = plugins.get(&target_id).filter(|p| p.bundled) else {
            continue;
        };
        if ids.len() != 1 || target.manifest.compatibility.delegate.is_some() {
            warnings.push(format!(
                "{}: {target_id}",
                tr(
                    "Conflicting plugin delegation",
                    "Конфликт передачи настроек плагина"
                )
            ));
            continue;
        }
        let id = &ids[0];
        let source = &plugins[id];
        let rule = source.manifest.compatibility.delegate.as_ref().unwrap();
        if !source.settings.contains_key(&rule.toggle)
            || !rule.copy_settings.iter().all(|key| {
                let from = source.manifest.settings.iter().find(|f| f.id == *key);
                let to = target.manifest.settings.iter().find(|f| f.id == *key);
                matches!((from, to), (Some(a), Some(b)) if a.kind == b.kind)
            })
        {
            warnings.push(format!(
                "{}: {id}",
                tr(
                    "Incompatible delegated settings",
                    "Несовместимые настройки плагинов"
                )
            ));
            continue;
        }
        // Only a first-time bundled delegate inherits its sibling's preferences.
        if !config.plugins.contains_key(&target.manifest.id) {
            let enabled = source.enabled && source.settings[&rule.toggle] == "true";
            let global = source.global;
            let copied: Settings = rule
                .copy_settings
                .iter()
                .map(|key| (key.clone(), source.settings[key].clone()))
                .collect();
            let target = plugins.get_mut(&target_id).unwrap();
            target.enabled = enabled;
            target.global = global;
            target.settings.extend(copied);
        }
        let manifest = &mut plugins.get_mut(id).unwrap().manifest;
        let rule = manifest.compatibility.delegate.as_ref().unwrap();
        manifest.settings.retain(|field| field.id != rule.toggle);
    }
}

impl Plugin {
    /// Keep a delegated source's saved toggle intact if its sibling is later removed.
    pub fn initial_settings(&self) -> Settings {
        let mut settings = self.settings.clone();
        if self.bundled
            && let Some(rule) = &self.manifest.compatibility.delegate
            && !self.manifest.settings.iter().any(|f| f.id == rule.toggle)
            && let Some(value) = settings.get_mut(&rule.toggle)
        {
            "false".clone_into(value);
        }
        settings
    }
}
