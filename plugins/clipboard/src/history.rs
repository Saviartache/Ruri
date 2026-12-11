use ruri_plugin_sdk::{Action, HostOperation, Icon, Outcome, RpcError, SearchResult, Settings, tr};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub(super) struct Options {
    pub record: bool,
    pub copy: bool,
    pub ttl: u64,
    #[cfg(target_os = "linux")]
    pub wayland: bool,
    excluded: Vec<String>,
}

impl From<&Settings> for Options {
    fn from(settings: &Settings) -> Self {
        let value = |key| settings.get(key).map_or("", String::as_str);
        Self {
            record: value("record") == "true",
            copy: value("primary") == "Copy",
            ttl: match value("retention") {
                "1 hour" => 3600,
                "1 day" => 86400,
                "1 month" => 30 * 86400,
                _ => 7 * 86400,
            },
            #[cfg(target_os = "linux")]
            wayland: value("wayland") == "true",
            excluded: value("exclude")
                .lines()
                .map(app_name)
                .filter(|s| !s.is_empty())
                .collect(),
        }
    }
}

fn app_name(value: &str) -> String {
    let mut name = value.trim().to_lowercase();
    if name.ends_with(".exe") || name.ends_with(".app") {
        name.truncate(name.len() - 4);
    }
    name
}

impl Options {
    pub fn allows(&self, name: &str) -> bool {
        let name = app_name(name);
        self.record
            && !name.is_empty()
            && !matches!(name.as_str(), "ruri" | "app.ruri.search")
            && !self.excluded.contains(&name)
    }
}

#[derive(Serialize, Deserialize)]
struct Entry {
    id: u64,
    time: u64,
    text: String,
}

fn expired() -> RpcError {
    RpcError::new(tr(
        "Clipboard item expired or was removed",
        "Срок хранения элемента истёк или элемент удалён",
    ))
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct History {
    serial: u64,
    entries: VecDeque<Entry>,
    #[serde(skip)]
    sequence: usize,
}

impl History {
    pub fn record(&mut self, text: String, time: u64) -> bool {
        if text.len() > 65536 || text.trim().is_empty() || text.contains('\0') {
            return false;
        }
        self.entries.retain(|entry| entry.text != text);
        self.serial = self.serial.wrapping_add(1);
        self.entries.push_front(Entry {
            id: self.serial,
            time,
            text,
        });
        let mut bytes = 0;
        let count = self.entries.iter().take(200).take_while(|entry| {
            bytes += entry.text.len();
            bytes <= 1024 * 1024
        });
        self.entries.truncate(count.count());
        self.reset();
        true
    }

    pub fn expire(&mut self, now: u64, ttl: u64) -> bool {
        let previous = self.entries.len();
        self.entries.retain(|e| e.time <= now && now - e.time < ttl);
        if self.sequence >= self.entries.len() {
            self.reset();
        }
        previous != self.entries.len()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.reset();
    }

    pub fn reset(&mut self) {
        self.sequence = 0;
    }

    pub fn next(&mut self) -> Result<Outcome, RpcError> {
        let Some(first) = self.entries.front() else {
            return Err(RpcError::new(tr(
                "Clipboard history is empty",
                "История буфера обмена пуста",
            )));
        };
        let entry = self.entries.get(self.sequence).unwrap_or(first);
        self.sequence = (self.sequence + 1) % self.entries.len();
        Ok(Outcome::HostOperation(HostOperation::Paste(
            entry.text.clone(),
        )))
    }

    pub fn resolve(&self, id: &str) -> Result<&str, RpcError> {
        id.parse()
            .ok()
            .and_then(|id: u64| self.entries.iter().find(|e| e.id == id))
            .map(|e| e.text.as_str())
            .ok_or_else(expired)
    }

    pub fn delete(&mut self, id: &str) -> Result<(), RpcError> {
        let index = id
            .parse()
            .ok()
            .and_then(|id: u64| self.entries.iter().position(|e| e.id == id))
            .ok_or_else(expired)?;
        self.entries.remove(index);
        self.reset();
        Ok(())
    }

    pub fn search(&self, query: &str, limit: usize, copy: bool) -> Vec<SearchResult> {
        let term = query.to_lowercase();
        self.entries
            .iter()
            .filter(|e| term.is_empty() || e.text.to_lowercase().contains(&term))
            .take(limit.min(50))
            .enumerate()
            .map(|(i, e)| {
                let mut actions = vec![
                    Action::new(
                        "paste",
                        tr(
                            "Paste into previous app",
                            "Вставить в предыдущее приложение",
                        ),
                    ),
                    Action::new("copy", tr("Copy", "Копировать")),
                    Action::new("preview", tr("Preview text", "Просмотреть текст")),
                    Action {
                        id: "delete".into(),
                        title: tr("Delete clipboard item", "Удалить элемент из истории").into(),
                        confirm: true,
                    },
                ];
                if copy {
                    actions.swap(0, 1);
                }
                SearchResult {
                    id: e.id.to_string(),
                    title: e
                        .text
                        .trim()
                        .chars()
                        .take(120)
                        .collect::<String>()
                        .replace(['\n', '\r', '\t'], " "),
                    subtitle: category(e.text.trim()).into(),
                    icon: Icon::Document,
                    score: 0.99 - i as f32 * 0.005,
                    actions,
                    metadata: None,
                    group: Some(tr("Clipboard History", "История буфера обмена").into()),
                }
            })
            .collect()
    }
}

fn category(value: &str) -> &'static str {
    if value.starts_with("https://") || value.starts_with("http://") {
        tr("Link", "Ссылка")
    } else if value.strip_prefix('#').is_some_and(|s| {
        matches!(s.len(), 3 | 4 | 6 | 8) && s.bytes().all(|c| c.is_ascii_hexdigit())
    }) {
        tr("Color", "Цвет")
    } else {
        tr("Text", "Текст")
    }
}
