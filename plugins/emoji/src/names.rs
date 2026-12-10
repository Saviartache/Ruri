use ruri_plugin_sdk::Language;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

pub(super) struct Name {
    pub label: &'static str,
    pub folded: Cow<'static, str>,
}

impl Name {
    fn new(label: &'static str) -> Self {
        let folded = if label.contains(char::is_uppercase) {
            Cow::Owned(label.to_lowercase())
        } else {
            Cow::Borrowed(label)
        };
        Self { label, folded }
    }
}

pub(super) fn catalogue(language: Language) -> &'static [Name] {
    static EN: LazyLock<Vec<Name>> =
        LazyLock::new(|| emojis::iter().map(|e| Name::new(e.name())).collect());
    static RU: LazyLock<Vec<Name>> = LazyLock::new(russian);
    match language {
        Language::En => &EN,
        Language::Ru => &RU,
    }
}

fn russian() -> Vec<Name> {
    // CLDR stores flags and some compound sequences separately from base annotations.
    let extra: HashMap<_, _> = include_str!("../assets/ru.txt")
        .lines()
        .filter_map(|line| line.split_once(' '))
        .collect();
    let entries = emoji_names::LANGUAGES
        .iter()
        .find_map(|&(code, entries)| (code == "ru").then_some(entries))
        .unwrap_or_default();
    let mut key = String::new();
    emojis::iter()
        .map(|e| {
            key.clear();
            key.extend(e.as_str().chars().filter(|&c| c != '\u{fe0f}'));
            let label = match e.name() {
                "flag: England" => "флаг · Англия",
                "flag: Scotland" => "флаг · Шотландия",
                "flag: Wales" => "флаг · Уэльс",
                _ => entries
                    .binary_search_by_key(&key.as_str(), |&(k, _)| k)
                    .map(|i| entries[i].1)
                    .unwrap_or_else(|_| extra.get(e.as_str()).copied().unwrap_or(e.name())),
            };
            Name::new(label)
        })
        .collect()
}
