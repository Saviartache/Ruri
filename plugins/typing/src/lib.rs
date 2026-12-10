use ruri_plugin_sdk::*;
use std::sync::RwLock;

const EN: &[&str] = &[
    "The first train crossed the river just as the sun reached the rooftops. From my seat I could see a row of tiny boats rocking in its wake.",
    "Small changes are easiest to see in a familiar place. This morning a bright red door appeared at the end of our street.",
    "When the power went out, we lit two candles and tried to remember the rules of an old card game.",
    "At the edge of the forest the path divides. Turn left for the lake, or follow the white markers up the hill.",
];
const RU: &[&str] = &[
    "Утром я открыл окно и услышал, как по крыше стучат первые капли дождя. Через минуту весь двор блестел на солнце.",
    "В глубине книжной лавки стоял старый стол. На нём лежали карты городов, куда мы собирались поехать летом.",
    "Последний трамвай свернул за угол, и на площади стало тихо. Только часы на башне отмеряли секунды.",
    "До вершины осталось совсем немного. За поворотом тропы уже видны река, железная дорога и крыши домов.",
];

#[derive(Default)]
struct Typing(RwLock<Vec<String>>);

fn exercises(settings: &Settings) -> Result<Vec<String>, RpcError> {
    let lang = settings.get("language").map(String::as_str);
    let mut samples = Vec::new();
    for line in settings.get("custom").into_iter().flat_map(|s| s.lines()) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line.chars().count() > 200 || line.contains(char::is_control) || samples.len() >= 48 {
            return Err(RpcError::new(tr(
                "Use up to 48 lines of 200 printable characters",
                "Допускается до 48 строк по 200 печатных символов",
            )));
        }
        samples.push(line.into());
    }
    for (&en, &ru) in EN.iter().zip(RU) {
        if lang != Some("Русский") {
            samples.push(en.into());
        }
        if lang != Some("English") {
            samples.push(ru.into());
        }
    }
    Ok(samples)
}

impl Plugin for Typing {
    async fn initialize(&self, settings: Settings) -> Result<(), RpcError> {
        *self
            .0
            .write()
            .map_err(|_| RpcError::new(tr("Practice unavailable", "Тренировка недоступна")))? =
            exercises(&settings)?;
        Ok(())
    }

    async fn search(&self, _: Search, _: Output) -> Result<Outcome, RpcError> {
        Ok(Outcome::None)
    }

    async fn invoke(&self, method: Method) -> Result<Outcome, RpcError> {
        if !matches!(method, Method::CommandExecute(c) if c.action_id == "start") {
            return Err(RpcError::new(tr(
                "Unknown practice command",
                "Неизвестная команда тренировки",
            )));
        }
        let samples = self
            .0
            .read()
            .map_err(|_| RpcError::new(tr("Practice unavailable", "Тренировка недоступна")))?;
        Ok(Outcome::Practice(samples.clone()))
    }

    async fn shutdown(&self) {}
}

pub fn run() -> std::io::Result<()> {
    ruri_plugin_sdk::run(Typing::default())
}

ruri_plugin_sdk::export_plugin!(run, "../manifest.json");

#[cfg(test)]
#[path = "../tests/exercises/mod.rs"]
mod tests;
