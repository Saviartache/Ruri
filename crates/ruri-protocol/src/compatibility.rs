use crate::{Kind, Manifest};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Declarative preference upgrades for packages shipped together by the installer.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Compatibility {
    pub defaults_off_when_set: BTreeMap<String, Vec<String>>,
    pub delegate: Option<Delegate>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delegate {
    pub plugin: String,
    pub toggle: String,
    #[serde(default)]
    pub copy_settings: Vec<String>,
}

impl Compatibility {
    pub(crate) fn valid(&self, manifest: &Manifest) -> bool {
        let kind = |id: &str| {
            manifest
                .settings
                .iter()
                .find(|f| f.id == id)
                .map(|f| &f.kind)
        };
        let toggle = |id: &str| kind(id) == Some(&Kind::Toggle);
        self.defaults_off_when_set.len() <= manifest.settings.len()
            && self.defaults_off_when_set.iter().all(|(key, ids)| {
                matches!(kind(key), Some(Kind::Text | Kind::Multiline))
                    && ids.len() <= manifest.settings.len()
                    && super::manifest::unique(ids.iter().map(String::as_str))
                    && ids.iter().all(|id| toggle(id))
            })
            && self.delegate.as_ref().is_none_or(|d| {
                !manifest.id.eq_ignore_ascii_case(&d.plugin)
                    && super::manifest::identifier(&d.plugin)
                    && toggle(&d.toggle)
                    && d.copy_settings.len() <= manifest.settings.len()
                    && super::manifest::unique(d.copy_settings.iter().map(String::as_str))
                    && d.copy_settings.iter().all(|id| kind(id).is_some())
            })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.defaults_off_when_set.is_empty() && self.delegate.is_none()
    }
}
