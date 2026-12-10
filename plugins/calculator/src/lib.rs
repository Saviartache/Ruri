mod eval;
mod lookup;

use ruri_plugin_sdk::*;
use ruri_storage::PrivateFile;
use std::sync::{Arc, Mutex};

type History = Vec<(String, String)>;

#[derive(Default)]
struct State {
    settings: Settings,
    base: f64,
    history: Option<History>,
}

impl State {
    fn history(&mut self) -> Result<&mut History, RpcError> {
        if self.history.is_none() {
            let data = PrivateFile::Calculator
                .load()
                .map_err(|_| storage_error())?;
            let entries: History = serde_json::from_slice(data.as_deref().unwrap_or(b"[]"))
                .map_err(|_| storage_error())?;
            if entries.len() > 100 {
                return Err(storage_error());
            }
            self.history = Some(entries);
        }
        self.history.as_mut().ok_or_else(storage_error)
    }

    fn save(&mut self, entries: History) -> Result<(), RpcError> {
        let bytes = serde_json::to_vec(&entries).map_err(|_| storage_error())?;
        PrivateFile::Calculator
            .save(&bytes)
            .map_err(|_| storage_error())?;
        self.history = Some(entries);
        Ok(())
    }

    fn calculate(&self, input: &str) -> Option<String> {
        let colors = self.settings.get("colors").is_some_and(|s| s == "true");
        eval::calculate(input, self.base, colors)
    }

    fn search(&mut self, search: Search) -> Result<Vec<SearchResult>, RpcError> {
        let q = search.query.trim();
        if search.context.as_deref() == Some("history") {
            let query = q.to_lowercase();
            return Ok(self
                .history()?
                .iter()
                .enumerate()
                .filter(|(_, (k, v))| k.to_lowercase().contains(&query) || v.contains(&query))
                .take(search.limit)
                .map(|(i, (k, v))| item(k, v, "recall", 1.0 - i as f32 * 0.001))
                .collect());
        }
        if let Some(value) = self.calculate(q) {
            let mut result = item(q, &value, "copy", 1.0);
            if self.settings.get("highlight").is_some_and(|s| s == "true") {
                result.metadata = Some(serde_json::json!({"expression": true}));
            }
            return Ok(vec![result]);
        }
        if let Some((label, _)) = lookup::destination(q, &self.settings) {
            return Ok(vec![item(q, label, "web", 0.7)]);
        }
        Ok(Vec::new())
    }

    fn action(&mut self, c: Invocation) -> Result<Outcome, RpcError> {
        let q = c.result_id.unwrap_or_default();
        let text = match c.action_id.as_str() {
            "copy" => {
                let value = self.calculate(&q).ok_or_else(invalid)?;
                let mut entries = self.history()?.clone();
                entries.retain(|(k, _)| k != &q);
                entries.insert(0, (q, value.clone()));
                entries.truncate(100);
                self.save(entries)?;
                value
            }
            "recall" => self
                .history()?
                .iter()
                .find(|(k, _)| k == &q)
                .ok_or_else(invalid)?
                .1
                .clone(),
            "web" => {
                let (_, url) = lookup::destination(&q, &self.settings).ok_or_else(invalid)?;
                open::that(url.as_str()).map_err(|_| {
                    RpcError::new(tr("Cannot open the browser", "Не удалось открыть браузер"))
                })?;
                return Ok(Outcome::None);
            }
            "clear" => {
                return Ok(Outcome::RequestConfirmation {
                    message: tr(
                        "Delete all saved calculations?",
                        "Удалить все сохранённые вычисления?",
                    )
                    .into(),
                    action_id: "confirmed_clear".into(),
                });
            }
            "confirmed_clear" => {
                self.save(Vec::new())?;
                return Ok(Outcome::RefreshSearch(
                    tr("Calculator history cleared", "История вычислений очищена").into(),
                ));
            }
            _ => return Err(invalid()),
        };
        Ok(Outcome::HostOperation(HostOperation::Copy(text)))
    }
}

fn invalid() -> RpcError {
    RpcError::new(tr(
        "Unknown calculator action or invalid expression",
        "Неизвестное действие калькулятора или неверное выражение",
    ))
}

fn storage_error() -> RpcError {
    RpcError::new(tr(
        "Cannot read or save calculator history",
        "Не удалось прочитать или сохранить историю вычислений",
    ))
}

fn item(input: &str, title: &str, action: &str, score: f32) -> SearchResult {
    let label = if action == "web" {
        tr("Open in browser", "Открыть в браузере")
    } else {
        tr("Copy result", "Копировать результат")
    };
    SearchResult {
        id: input.into(),
        title: title.into(),
        subtitle: input.into(),
        icon: Icon::Command,
        score,
        actions: vec![Action::new(action, label)],
        metadata: None,
        group: None,
    }
}

#[derive(Default)]
struct Calculator(Arc<Mutex<State>>);

impl Plugin for Calculator {
    async fn initialize(&self, settings: Settings) -> Result<(), RpcError> {
        let base = settings
            .get("base")
            .map_or("16", String::as_str)
            .parse::<f64>()
            .ok()
            .filter(|n| (0.01..=10000.).contains(n))
            .ok_or_else(|| {
                RpcError::new(tr(
                    "Invalid CSS pixel size",
                    "Неверное количество пикселей в единице CSS",
                ))
            })?;
        let mut state = self.0.lock().map_err(|_| storage_error())?;
        state.settings = settings;
        state.base = base;
        Ok(())
    }

    async fn search(&self, q: Search, out: Output) -> Result<Outcome, RpcError> {
        let state = self.0.clone();
        let rows = tokio::task::spawn_blocking(move || {
            state.lock().map_err(|_| storage_error())?.search(q)
        })
        .await
        .map_err(|_| storage_error())??;
        if !rows.is_empty() {
            out.send(rows).await?;
        }
        Ok(Outcome::None)
    }

    async fn invoke(&self, method: Method) -> Result<Outcome, RpcError> {
        let (Method::CommandExecute(c) | Method::ActionExecute(c)) = method else {
            return Err(invalid());
        };
        let state = self.0.clone();
        tokio::task::spawn_blocking(move || state.lock().map_err(|_| storage_error())?.action(c))
            .await
            .map_err(|_| storage_error())?
    }

    async fn shutdown(&self) {}
}

pub fn run() -> std::io::Result<()> {
    ruri_plugin_sdk::run(Calculator::default())
}

ruri_plugin_sdk::export_plugin!(run, "../manifest.json");
