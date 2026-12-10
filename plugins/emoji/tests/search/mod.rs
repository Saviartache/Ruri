use super::*;

#[test]
fn russian_catalogue_covers_every_emoji() {
    let ru = names::catalogue(Language::Ru);
    assert_eq!(ru.len(), emojis::iter().count());
    let missing: Vec<_> = emojis::iter()
        .zip(ru)
        .filter(|(e, name)| e.name() == name.label)
        .map(|(e, _)| e.as_str())
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
    let flag = emojis::iter().position(|e| e.as_str() == "🇷🇺").unwrap();
    assert_eq!(ru[flag].folded, "флаг · россия");
}

#[test]
fn categories_pagination_and_skin_tone() {
    let mut query = Search {
        session_id: 1,
        query_id: 1,
        query: String::new(),
        limit: 40,
        timeout_ms: 500,
        context: Some("grid:1:0".into()),
    };
    let settings = Settings::from([("tone".into(), "Dark".into())]);
    let first = items(&query, &settings);
    assert_eq!(first[0].title, "😀");
    assert_eq!(first.len(), 40);
    assert_eq!(first[39].metadata, Some(true.into()));
    query.context = Some("grid:1:40".into());
    assert!(!items(&query, &settings).iter().any(|i| i.id == first[0].id));
    query.context = None;
    query.query = "thumbsup".into();
    assert_eq!(items(&query, &settings)[0].title, "👍🏿");
    query.query = "ruble".into();
    assert_eq!(items(&query, &settings)[0].id, "₽");
    query.query = tr("ROCKET", "РАКЕТА").into();
    let results = items(&query, &settings);
    let rocket = results.iter().find(|item| item.id == "🚀").unwrap();
    assert_eq!(rocket.subtitle, tr("rocket", "ракета"));
    assert_eq!(rocket.actions[0].id, "paste");
    assert_eq!(rocket.actions[0].title, tr("Paste", "Вставить"));
}
