use crate::geometry::Rect;
use crate::layouts::{Catalog, Entry, decode};
use crate::native::Desktop;
use ruri_plugin_sdk::{Action, Field, Invocation, Kind, Outcome, RpcError, Settings, View};

fn field(id: &str, title: &str, kind: Kind, default: impl ToString) -> Field {
    Field {
        id: id.into(),
        title: title.into(),
        kind,
        default: default.to_string(),
        required: true,
        on_change: false,
    }
}

pub(super) fn open(desktop: &Desktop, call: Invocation) -> Result<Outcome, RpcError> {
    let name = field("name", "Name", Kind::Text, "");
    let (title, fields) = match call.action_id.as_str() {
        "create" => (
            "Create Window Command",
            vec![
                name,
                field("x", "Left · %", Kind::Number, 0),
                field("y", "Top · %", Kind::Number, 0),
                field("w", "Width · %", Kind::Number, 50),
                field("h", "Height · %", Kind::Number, 100),
            ],
        ),
        "capture" => ("Save Current Layout", vec![name]),
        "layout" => {
            let json = serde_json::to_string_pretty(&desktop.capture()?)
                .map_err(|_| RpcError::new("Cannot encode this layout"))?;
            (
                "Create Window Layout",
                vec![
                    name,
                    field(
                        "json",
                        "Windows · bounds in 0–10000 units, displays from 0",
                        Kind::Multiline,
                        json,
                    ),
                ],
            )
        }
        "import" => (
            "Import Commands & Layouts",
            vec![field(
                "json",
                "Ruri JSON · existing names are preserved",
                Kind::Multiline,
                "",
            )],
        ),
        "move" => {
            let r = desktop.bounds(call.target_window)?;
            (
                "Move Window",
                vec![
                    field("x", "Left · screen pixels", Kind::Number, r.x),
                    field("y", "Top · screen pixels", Kind::Number, r.y),
                ],
            )
        }
        "resize" => {
            let r = desktop.bounds(call.target_window)?;
            (
                "Resize Window",
                vec![
                    field("w", "Width · pixels", Kind::Number, r.w),
                    field("h", "Height · pixels", Kind::Number, r.h),
                ],
            )
        }
        _ => return Err(RpcError::new("Unknown window form")),
    };
    Ok(Outcome::PushView(View::Form {
        id: call.action_id,
        title: title.into(),
        fields,
        actions: vec![Action::new("submit", title)],
    }))
}

fn number(values: &Settings, id: &str) -> Result<i32, RpcError> {
    values
        .get(id)
        .and_then(|v| v.trim().parse().ok())
        .ok_or_else(|| RpcError::new("Enter whole numbers"))
}

pub(super) fn manual(desktop: &Desktop, call: &Invocation) -> Result<Rect, RpcError> {
    let mut rect = desktop.bounds(call.target_window)?;
    if call.view_id.as_deref() == Some("move") {
        rect.x = number(&call.values, "x")?;
        rect.y = number(&call.values, "y")?;
    } else {
        rect.w = number(&call.values, "w")?;
        rect.h = number(&call.values, "h")?;
        if rect.w <= 0 || rect.h <= 0 {
            return Err(RpcError::new("Dimensions must be positive"));
        }
    }
    Ok(rect)
}

pub(super) fn read(desktop: &Desktop, view: &str, values: &Settings) -> Result<Catalog, RpcError> {
    let json = values.get("json").map_or("", String::as_str);
    let percent = |id| {
        let n = number(values, id)?;
        if !(0..=100).contains(&n) {
            return Err(RpcError::new("Percentages must be between 0 and 100"));
        }
        Ok(n * 100)
    };
    let entry = match view {
        "import" => return decode(json.as_bytes()),
        "create" => Entry::Command(Rect {
            x: percent("x")?,
            y: percent("y")?,
            w: percent("w")?,
            h: percent("h")?,
        }),
        "capture" => Entry::Layout(desktop.capture()?),
        "layout" => Entry::Layout(
            serde_json::from_str(json)
                .map_err(|_| RpcError::new("Invalid JSON list of windows"))?,
        ),
        _ => return Err(RpcError::new("Unknown layout form")),
    };
    let name = values.get("name").map_or("", String::as_str).trim();
    Ok(Catalog::from([(name.to_owned(), entry)]))
}
