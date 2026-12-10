//! An SDK consumer with no dependency on the desktop, UI or plugin host.
mod views;

use ruri_plugin_sdk::{Icon, Method, Outcome, Output, Plugin, RpcError, Search, Settings, tr};
use std::sync::Mutex;
use std::time::Duration;

/// One small configuration value shared by concurrently dispatched handlers.
#[derive(Default)]
pub struct Hello {
    greeting: Mutex<String>,
}

fn unavailable() -> RpcError {
    RpcError::new(tr("Greeting unavailable", "Приветствие недоступно"))
}

impl Hello {
    fn greet(&self, name: &str) -> Result<String, RpcError> {
        let value = self.greeting.lock().map_err(|_| unavailable())?;
        Ok(format!("{value}, {name}!"))
    }
}

impl Plugin for Hello {
    async fn initialize(&self, mut settings: Settings) -> Result<(), RpcError> {
        let greeting = settings
            .remove("greeting")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| tr("Hello", "Привет").into());
        if greeting.trim().is_empty() || greeting.len() > 128 {
            return Err(RpcError::new(tr(
                "Use a greeting of 1–128 UTF-8 bytes",
                "Введите приветствие длиной от 1 до 128 байт в UTF-8",
            )));
        }
        *self.greeting.lock().map_err(|_| unavailable())? = greeting;
        Ok(())
    }

    async fn search(&self, search: Search, output: Output) -> Result<Outcome, RpcError> {
        if search.limit == 0 {
            return Ok(Outcome::None);
        }
        let query = search.query.trim();
        if query == "slow" {
            return stream(&output, search.limit).await;
        }
        let name = if query.is_empty() {
            tr("World", "мир")
        } else {
            query
        };
        let name = name.chars().take(80).collect::<String>();
        let mut result = views::item(
            "compose",
            self.greet(&name)?,
            tr("Write a message", "Написать сообщение"),
            Icon::Person,
        );
        result.id = format!("to:{name}");
        result.score = 0.4;
        output.send(vec![result]).await?;
        Ok(Outcome::None)
    }

    async fn invoke(&self, method: Method) -> Result<Outcome, RpcError> {
        let call = match method {
            Method::CommandExecute(call)
            | Method::ActionExecute(call)
            | Method::ViewEvent(call) => call,
            Method::ViewPage(call) if call.view_id.as_deref() == Some("phrases") => {
                let offset = call
                    .cursor
                    .as_deref()
                    .ok_or_else(|| RpcError::new(tr("Missing cursor", "Не указана страница")))?;
                return views::page(offset).map(Outcome::UpdateView);
            }
            _ => {
                return Err(RpcError::new(tr(
                    "Unsupported operation",
                    "Операция не поддерживается",
                )));
            }
        };
        let id = call.result_id.as_deref().unwrap_or_default();
        let view = match call.action_id.as_str() {
            "gallery" => views::gallery(),
            "compose" => views::form(id.strip_prefix("to:").unwrap_or_else(|| tr("World", "мир"))),
            "preview" => {
                let name = call.values.get("name").map_or("", String::as_str).trim();
                let body = call.values.get("message").map_or("", String::as_str);
                if name.is_empty()
                    || name.len() > 256
                    || body.trim().is_empty()
                    || body.len() > 8192
                {
                    return Err(RpcError::new(tr(
                        "Enter a name and a short message",
                        "Введите имя и короткое сообщение",
                    )));
                }
                views::detail(self.greet(name)?, body)
            }
            "phrases" => views::page("0")?,
            "inspect" => views::phrase(id)?,
            _ => return Err(RpcError::new(tr("Unknown action", "Неизвестное действие"))),
        };
        Ok(Outcome::PushView(view))
    }

    async fn shutdown(&self) {}
}

async fn stream(output: &Output, limit: usize) -> Result<Outcome, RpcError> {
    output
        .progress(tr("Streaming greetings…", "Загрузка приветствий…").into())
        .await?;
    for index in 0..limit.min(8) {
        if index != 0 {
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        if output.cancelled() {
            break;
        }
        let title = format!("{} {}", tr("Greeting", "Приветствие"), index + 1);
        let mut result = views::item(
            "gallery",
            title,
            tr("Open gallery", "Открыть галерею"),
            Icon::Plugin,
        );
        result.id = format!("sample-{index}");
        output.send(vec![result]).await?;
    }
    Ok(Outcome::None)
}
