use super::*;

#[test]
fn import_is_bounded_and_never_replaces_existing_entries() {
    let bytes = br#"{"left":{"command":{"x":0,"y":0,"w":5000,"h":10000}}}"#;
    let mut items = decode(bytes).unwrap();
    assert!(merge(&mut items, decode(bytes).unwrap()).is_err());
    assert_eq!(items.len(), 1);
    assert!(decode(&vec![b' '; LIMIT + 1]).is_err());
    assert!(decode(br#"{"bad":{"layout":[]}}"#).is_err());
    assert!(decode(br#"{"bad":{"command":{"x":9999,"y":0,"w":2,"h":1}}}"#).is_err());
    assert!(decode(br#"{"bad":{"command":{"x":0,"y":0,"w":2147483647,"h":1}}}"#).is_err());
}

#[test]
fn layout_round_trip_contains_only_app_names_and_positions() {
    let entry = Entry::Layout(vec![Slot {
        app: "notepad.exe".into(),
        display: 1,
        bounds: UNITS,
    }]);
    let data = serde_json::to_vec(&Catalog::from([("Work".into(), entry)])).unwrap();
    assert!(decode(&data).is_ok());
    let path = String::from_utf8(data)
        .unwrap()
        .replace("notepad.exe", "C:/bad.exe");
    assert!(decode(path.as_bytes()).is_err());
}
