use crate::geometry::Rect;
use crate::layouts::{Catalog, Entry, decode};
use crate::native::Desktop;
use ruri_plugin_sdk::{Action, Field, Invocation, Kind, Outcome, RpcError, Settings, View, tr};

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

pub(super) fn open(desktop: Option<&Desktop>, call: Invocation) -> Result<Outcome, RpcError> {
    let name = field("name", tr("Name", "Название"), Kind::Text, "");
    let (title, fields) = match call.action_id.as_str() {
        "create" => (
            tr("Create Window Command", "Создать команду для окна"),
            vec![
                name,
                field("x", tr("Left · %", "Отступ слева · %"), Kind::Number, 0),
                field("y", tr("Top · %", "Отступ сверху · %"), Kind::Number, 0),
                field("w", tr("Width · %", "Ширина · %"), Kind::Number, 50),
                field("h", tr("Height · %", "Высота · %"), Kind::Number, 100),
            ],
        ),
        "capture" => (
            tr("Save Current Layout", "Сохранить текущий макет"),
            vec![name],
        ),
        "layout" => {
            let desktop = desktop.ok_or_else(super::unavailable)?;
            let json = serde_json::to_string_pretty(&desktop.capture()?).map_err(|_| {
                RpcError::new(tr(
                    "Cannot encode this layout",
                    "Не удалось преобразовать макет в JSON",
                ))
            })?;
            (
                tr("Create Window Layout", "Создать макет окон"),
                vec![
                    name,
                    field(
                        "json",
                        tr(
                            "Windows · bounds in 0–10000 units, displays from 0",
                            "Окна · границы от 0 до 10 000, нумерация мониторов с 0",
                        ),
                        Kind::Multiline,
                        json,
                    ),
                ],
            )
        }
        "import" => (
            tr(
                "Import Commands & Layouts",
                "Импортировать команды и макеты",
            ),
            vec![field(
                "json",
                tr(
                    "Ruri JSON · existing names are preserved",
                    "JSON из Ruri · существующие названия сохраняются",
                ),
                Kind::Multiline,
                "",
            )],
        ),
        "move" => {
            let r = desktop
                .ok_or_else(super::unavailable)?
                .bounds(call.target_window)?;
            (
                tr("Move Window", "Переместить окно"),
                vec![
                    field(
                        "x",
                        tr("Left · screen pixels", "Левый край · пиксели"),
                        Kind::Number,
                        r.x,
                    ),
                    field(
                        "y",
                        tr("Top · screen pixels", "Верхний край · пиксели"),
                        Kind::Number,
                        r.y,
                    ),
                ],
            )
        }
        "resize" => {
            let r = desktop
                .ok_or_else(super::unavailable)?
                .bounds(call.target_window)?;
            (
                tr("Resize Window", "Изменить размер окна"),
                vec![
                    field(
                        "w",
                        tr("Width · pixels", "Ширина · пиксели"),
                        Kind::Number,
                        r.w,
                    ),
                    field(
                        "h",
                        tr("Height · pixels", "Высота · пиксели"),
                        Kind::Number,
                        r.h,
                    ),
                ],
            )
        }
        _ => {
            return Err(RpcError::new(tr(
                "Unknown window form",
                "Неизвестная форма окна",
            )));
        }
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
        .ok_or_else(|| RpcError::new(tr("Enter whole numbers", "Введите целые числа")))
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
            return Err(RpcError::new(tr(
                "Dimensions must be positive",
                "Размеры должны быть больше нуля",
            )));
        }
    }
    Ok(rect)
}

pub(super) fn read(
    desktop: Option<&Desktop>,
    view: &str,
    values: &Settings,
) -> Result<Catalog, RpcError> {
    let json = values.get("json").map_or("", String::as_str);
    let percent = |id| {
        let n = number(values, id)?;
        if !(0..=100).contains(&n) {
            return Err(RpcError::new(tr(
                "Percentages must be between 0 and 100",
                "Укажите процент от 0 до 100",
            )));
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
        "capture" => Entry::Layout(desktop.ok_or_else(super::unavailable)?.capture()?),
        "layout" => Entry::Layout(serde_json::from_str(json).map_err(|_| {
            RpcError::new(tr(
                "Invalid JSON list of windows",
                "Неверный формат списка окон в JSON",
            ))
        })?),
        _ => {
            return Err(RpcError::new(tr(
                "Unknown layout form",
                "Неизвестная форма макета",
            )));
        }
    };
    let name = values.get("name").map_or("", String::as_str).trim();
    Ok(Catalog::from([(name.to_owned(), entry)]))
}
