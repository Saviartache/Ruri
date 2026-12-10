use ruri_plugin_sdk::{Action, HostOperation, Icon, Outcome, RpcError, SearchResult, Settings, tr};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub(super) const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_ITEMS: usize = 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Snippet {
    #[serde(alias = "title")]
    pub name: String,
    #[serde(default)]
    pub keyword: String,
    #[serde(alias = "content", alias = "body")]
    pub text: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Library {
    serial: u64,
    pub items: BTreeMap<u64, Snippet>,
}

pub(super) struct Options {
    pub expand: bool,
    pub within: bool,
    pub copy: bool,
    pub confirm: bool,
}

impl From<&Settings> for Options {
    fn from(s: &Settings) -> Self {
        Self {
            expand: !s.get("expand").is_some_and(|v| v == "false"),
            within: s.get("within").is_some_and(|v| v == "true"),
            copy: s.get("primary").is_some_and(|v| v == "Copy"),
            confirm: !s.get("confirm").is_some_and(|v| v == "false"),
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Self::from(&Settings::new())
    }
}

impl Snippet {
    fn validate(&self) -> Result<(), RpcError> {
        if self.name.trim().is_empty()
            || self.name.len() > 200
            || self.name.contains(char::is_control)
            || self.keyword.len() > 80
            || self
                .keyword
                .contains(|c: char| c.is_control() || c.is_whitespace())
            || self.text.trim().is_empty()
            || self.text.len() > 64 * 1024
            || self.text.contains('\0')
        {
            return Err(RpcError::new(tr(
                "Check the snippet name, keyword and text",
                "Проверьте название, ключевое слово и текст сниппета",
            )));
        }
        Ok(())
    }

    fn prefix<'a>(&self, query: &'a str, options: &Options) -> Option<&'a str> {
        if !options.expand || self.keyword.is_empty() || query.len() > 1024 {
            return None;
        }
        let (start, _) = query
            .char_indices()
            .rev()
            .nth(self.keyword.chars().count() - 1)?;
        let (prefix, suffix) = query.split_at(start);
        if !options.within && prefix.ends_with(|c: char| c == '_' || c.is_alphanumeric()) {
            return None;
        }
        (suffix.to_lowercase() == self.keyword.to_lowercase()).then_some(prefix)
    }
}

impl Library {
    pub fn append(&mut self, entries: Vec<Snippet>) -> Result<(), RpcError> {
        if entries.len() + self.items.len() > MAX_ITEMS
            || self.serial.checked_add(entries.len() as u64).is_none()
        {
            return Err(RpcError::new(tr(
                "Snippet library is full",
                "Библиотека сниппетов заполнена",
            )));
        }
        let mut keywords = HashSet::new();
        for item in self.items.values().chain(&entries) {
            item.validate()?;
            if !item.keyword.is_empty() && !keywords.insert(item.keyword.to_lowercase()) {
                return Err(RpcError::new(tr(
                    "Each keyword must be unique",
                    "Ключевые слова не должны повторяться",
                )));
            }
        }
        for item in entries {
            self.serial += 1;
            self.items.insert(self.serial, item);
        }
        Ok(())
    }

    pub fn search(&self, query: &str, limit: usize, options: &Options) -> Vec<SearchResult> {
        let term = query.to_lowercase();
        let mut matches = Vec::new();
        for (&id, item) in self.items.iter().rev() {
            let prefix = item.prefix(query, options);
            let score = if prefix.is_some() {
                1.0_f32
            } else if term.is_empty() || item.name.to_lowercase().contains(&term) {
                0.85
            } else if item.keyword.to_lowercase().contains(&term) {
                0.75
            } else {
                continue;
            };
            matches.push((score, id, item, prefix.unwrap_or("")));
        }
        matches.sort_by(|a, b| b.0.total_cmp(&a.0));
        matches
            .into_iter()
            .take(limit.min(50))
            .map(|(score, id, item, prefix)| {
                let mut actions = vec![
                    Action::new(
                        "paste",
                        tr(
                            "Paste into previous app",
                            "Вставить в предыдущее приложение",
                        ),
                    ),
                    Action::new("copy", tr("Copy", "Копировать")),
                    Action::new("edit", tr("Edit snippet", "Изменить сниппет")),
                    Action {
                        id: "delete".into(),
                        title: tr("Delete snippet", "Удалить сниппет").into(),
                        confirm: options.confirm,
                    },
                ];
                if options.copy {
                    actions.swap(0, 1);
                }
                SearchResult {
                    id: format!("{id}:{prefix}"),
                    title: item.name.clone(),
                    subtitle: item.keyword.clone(),
                    icon: Icon::Document,
                    score,
                    actions,
                    metadata: None,
                    group: Some(tr("Snippets", "Сниппеты").into()),
                }
            })
            .collect()
    }

    pub fn resolve(&self, key: &str) -> Result<(u64, &Snippet), RpcError> {
        let id = key.split(':').next().and_then(|v| v.parse().ok());
        id.and_then(|id| self.items.get(&id).map(|item| (id, item)))
            .ok_or_else(|| {
                RpcError::new(tr(
                    "Snippet changed. Search again.",
                    "Сниппет изменился. Повторите поиск.",
                ))
            })
    }

    pub fn activate(&self, key: &str, action: &str) -> Result<Outcome, RpcError> {
        let (_, item) = self.resolve(key)?;
        let prefix = key.split_once(':').map_or("", |(_, p)| p);
        let value = format!("{prefix}{}", item.text);
        let op = match action {
            "copy" => HostOperation::Copy(value),
            "paste" => HostOperation::Paste(value),
            _ => {
                return Err(RpcError::new(tr(
                    "Unknown snippet action",
                    "Неизвестное действие со сниппетом",
                )));
            }
        };
        Ok(Outcome::HostOperation(op))
    }
}
