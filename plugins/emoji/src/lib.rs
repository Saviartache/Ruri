use emojis::SkinTone;
use ruri_plugin_sdk::*;
use std::sync::RwLock;

mod names;

#[derive(Default)]
struct Picker(RwLock<Settings>);

const SYMBOLS: &[(&str, &str, &str)] = &[
    ("→", "right arrow", "стрелка вправо"),
    ("←", "left arrow", "стрелка влево"),
    ("↑", "up arrow", "стрелка вверх"),
    ("↓", "down arrow", "стрелка вниз"),
    ("↔", "double arrow", "двусторонняя стрелка"),
    ("⇒", "implies", "следует"),
    ("±", "plus minus", "плюс-минус"),
    ("×", "multiply", "умножение"),
    ("÷", "divide", "деление"),
    ("≈", "approximately", "приблизительно равно"),
    ("≠", "not equal", "не равно"),
    ("≤", "less equal", "меньше или равно"),
    ("≥", "greater equal", "больше или равно"),
    ("∞", "infinity", "бесконечность"),
    ("π", "pi", "пи"),
    ("√", "root", "корень"),
    ("°", "degree", "градус"),
    ("₽", "ruble", "рубль"),
    ("€", "euro", "евро"),
    ("£", "pound", "фунт"),
    ("—", "em dash", "длинное тире"),
    ("–", "en dash", "короткое тире"),
    ("…", "ellipsis", "многоточие"),
    ("•", "bullet", "маркер списка"),
    ("«", "left quote", "левая кавычка"),
    ("»", "right quote", "правая кавычка"),
    ("✓", "check mark", "галочка"),
    ("№", "number", "номер"),
];

fn items(search: &Search, settings: &Settings) -> Vec<SearchResult> {
    let tone = match settings.get("tone").map(String::as_str) {
        Some("Light") => SkinTone::Light,
        Some("Medium light") => SkinTone::MediumLight,
        Some("Medium") => SkinTone::Medium,
        Some("Medium dark") => SkinTone::MediumDark,
        Some("Dark") => SkinTone::Dark,
        _ => SkinTone::Default,
    };
    let copy = settings.get("primary").is_some_and(|s| s == "Copy");
    let query = search.query.trim().to_lowercase();
    let (category, offset) = search
        .context
        .as_deref()
        .and_then(|s| s.strip_prefix("grid:"))
        .and_then(|s| s.split_once(':'))
        .and_then(|(g, n)| Some((g.parse::<usize>().ok()?, n.parse::<usize>().ok()?)))
        .unwrap_or_default();
    let matches = |s: &str| s.contains(&query);
    let names = names::catalogue(language());
    let emojis = emojis::iter()
        .zip(names)
        .filter(|(e, _)| category == 0 || category == e.group() as usize + 1)
        .filter(|(e, name)| {
            matches(&name.folded)
                || matches(e.name())
                || matches(e.as_str())
                || e.shortcodes().any(matches)
        })
        .map(|(e, name)| (e.with_skin_tone(tone).unwrap_or(e).as_str(), name.label));
    let symbols = SYMBOLS
        .iter()
        .copied()
        .filter(|(s, en, ru)| {
            (category == 0 || category == 10) && (matches(s) || matches(en) || matches(ru))
        })
        .map(|(s, en, ru)| (s, tr(en, ru)));
    let mut found = emojis.chain(symbols).skip(offset).peekable();
    let mut results = Vec::new();
    for i in 0..search.limit.min(50) {
        let Some((symbol, name)) = found.next() else {
            break;
        };
        let mut actions = vec![
            Action::new("paste", tr("Paste", "Вставить")),
            Action::new("copy", tr("Copy", "Копировать")),
        ];
        if copy {
            actions.reverse();
        }
        results.push(SearchResult {
            id: symbol.into(),
            title: symbol.into(),
            subtitle: name.into(),
            icon: Icon::Command,
            score: 0.9 - i as f32 * 0.001,
            actions,
            metadata: None,
            group: None,
        });
    }
    if found.peek().is_some()
        && let Some(last) = results.last_mut()
    {
        last.metadata = Some(true.into());
    }
    results
}

impl Plugin for Picker {
    async fn initialize(&self, settings: Settings) -> Result<(), RpcError> {
        *self
            .0
            .write()
            .map_err(|_| RpcError::new(tr("Picker unavailable", "Панель эмодзи недоступна")))? =
            settings;
        Ok(())
    }

    async fn search(&self, search: Search, out: Output) -> Result<Outcome, RpcError> {
        let results = {
            let settings = self
                .0
                .read()
                .map_err(|_| RpcError::new(tr("Picker unavailable", "Панель эмодзи недоступна")))?;
            items(&search, &settings)
        };
        out.send(results).await?;
        Ok(Outcome::None)
    }

    async fn invoke(&self, method: Method) -> Result<Outcome, RpcError> {
        let Method::ActionExecute(call) = method else {
            return Err(RpcError::new(tr("Select a symbol", "Выберите символ")));
        };
        let symbol = call.result_id.unwrap_or_default();
        if emojis::get(&symbol).is_none() && !SYMBOLS.iter().any(|(s, ..)| *s == symbol) {
            return Err(RpcError::new(tr("Unknown symbol", "Неизвестный символ")));
        }
        Ok(Outcome::HostOperation(match call.action_id.as_str() {
            "copy" => HostOperation::Copy(symbol),
            "paste" => HostOperation::Paste(symbol),
            _ => return Err(RpcError::new(tr("Unknown action", "Неизвестное действие"))),
        }))
    }

    async fn shutdown(&self) {}
}

pub fn run() -> std::io::Result<()> {
    ruri_plugin_sdk::run(Picker::default())
}

ruri_plugin_sdk::export_plugin!(run, "../manifest.json");

#[cfg(test)]
#[path = "../tests/search/mod.rs"]
mod tests;
