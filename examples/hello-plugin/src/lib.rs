//! An SDK consumer with no dependency on the desktop, UI or plugin host.
mod views;

use ruri_plugin_sdk::{Icon, Method, Outcome, Output, Plugin, RpcError, Search, Settings};
use std::sync::Mutex;
use std::time::Duration;

/// One small configuration value shared by concurrently dispatched handlers.
#[derive(Default)]
pub struct Hello {
    greeting: Mutex<String>,
}

impl Hello {
    fn greet(&self, name: &str) -> Result<String, RpcError> {
        let value = self
            .greeting
            .lock()
            .map_err(|_| RpcError::new("Greeting unavailable"))?;
        Ok(format!("{value}, {name}!"))
    }
}

impl Plugin for Hello {
    async fn initialize(&self, mut settings: Settings) -> Result<(), RpcError> {
        let greeting = settings
            .remove("greeting")
            .unwrap_or_else(|| "Hello".into());
        if greeting.trim().is_empty() || greeting.len() > 128 {
            return Err(RpcError::new("Use a greeting of 1–128 UTF-8 bytes"));
        }
        *self
            .greeting
            .lock()
            .map_err(|_| RpcError::new("Greeting unavailable"))? = greeting;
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
        let name = if query.is_empty() { "World" } else { query };
        let name = name.chars().take(80).collect::<String>();
        let mut result = views::item(
            "compose",
            &self.greet(&name)?,
            "Write a message",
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
                    .ok_or_else(|| RpcError::new("Missing cursor"))?;
                return views::page(offset).map(Outcome::UpdateView);
            }
            _ => return Err(RpcError::new("Unsupported operation")),
        };
        let id = call.result_id.as_deref().unwrap_or_default();
        let view = match call.action_id.as_str() {
            "gallery" => views::gallery(),
            "compose" => views::form(id.strip_prefix("to:").unwrap_or("World")),
            "preview" => {
                let name = call.values.get("name").map_or("", String::as_str).trim();
                let body = call.values.get("message").map_or("", String::as_str);
                if name.is_empty()
                    || name.len() > 256
                    || body.trim().is_empty()
                    || body.len() > 8192
                {
                    return Err(RpcError::new("Enter a name and a short message"));
                }
                views::detail(self.greet(name)?, body)
            }
            "phrases" => views::page("0")?,
            "inspect" => views::phrase(id)?,
            _ => return Err(RpcError::new("Unknown action")),
        };
        Ok(Outcome::PushView(view))
    }

    async fn shutdown(&self) {}
}

async fn stream(output: &Output, limit: usize) -> Result<Outcome, RpcError> {
    output.progress("Streaming greetings…".into()).await?;
    for index in 0..limit.min(8) {
        if index != 0 {
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        if output.cancelled() {
            break;
        }
        let mut result = views::item("gallery", "Hello gallery", "Open gallery", Icon::Plugin);
        result.id = format!("sample-{index}");
        result.title = format!("Greeting {}", index + 1);
        output.send(vec![result]).await?;
    }
    Ok(Outcome::None)
}
