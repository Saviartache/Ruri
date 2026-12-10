use ruri_protocol::*;
use serde_json::{Value as Json, json};

fn manifest() -> Json {
    json!({
        "id": "test.lookup", "name": "Lookup", "description": "Test", "version": "1.0",
        "protocol_version": VERSION, "lifecycle": "idle_timeout",
        "entrypoint": {(std::env::consts::OS): "lookup.exe"},
        "permissions": ["host.clipboard.write"],
        "aliases": ["lookup", "lookup2"]
    })
}

#[test]
fn manifest_checks_platform_identity_permissions_and_nonsecret_settings() {
    let m: Manifest = serde_json::from_value(manifest()).unwrap();
    assert_eq!(m.validate().unwrap(), "lookup.exe");
    for (field, invalid) in [
        ("id", json!("")),
        ("protocol_version", json!(VERSION + 1)),
        ("architectures", json!(["unsupported-target"])),
        ("entrypoint", json!({})),
        ("entrypoint", json!({(std::env::consts::OS):"../lookup"})),
        (
            "entrypoint",
            json!({(std::env::consts::OS):"C:\\lookup.exe"}),
        ),
        ("aliases", json!(["Foo", "foo"])),
        ("permissions", json!(["host.shell"])),
        (
            "settings",
            json!([{"id":"pw","title":"PW","kind":"password"}]),
        ),
        (
            "settings",
            json!([{"id":"choice","title":"Pick","kind":{"select":[]}}]),
        ),
    ] {
        let mut bad = manifest();
        bad[field] = invalid;
        if let Ok(value) = serde_json::from_value::<Manifest>(bad) {
            assert!(value.validate().is_err(), "{field}");
        }
    }
}

#[test]
fn practice_limits_and_paste_capability_are_enforced() {
    let valid = |lines| {
        Response::Success {
            id: 1,
            result: Outcome::Practice(lines),
        }
        .validate()
        .is_ok()
    };
    assert!(valid(vec!["я".repeat(200); 64]));
    assert!(!valid(vec![]));
    assert!(!valid(vec!["".into()]));
    assert!(!valid(vec!["line\nline".into()]));
    assert!(!valid(vec!["a".repeat(201)]));
    assert!(!valid(vec!["x".into(); 65]));
    assert_eq!(
        HostOperation::Paste("x".into()).permission(),
        Permission::Paste
    );
}

#[test]
fn request_and_notification_follow_documented_wire_names() {
    let search = json!({
        "jsonrpc": "2.0", "id": 42, "method": "search",
        "params": {"session_id":1,"query_id":17,"query":"отчёт","limit":50,"timeout_ms":800,"context":null}
    });
    let request: Request = serde_json::from_value(search.clone()).unwrap();
    assert_eq!(serde_json::to_value(request).unwrap(), search);
    let invocation = Invocation::default();
    for (method, name) in [
        (
            Method::CommandExecute(invocation.clone()),
            "command/execute",
        ),
        (Method::ActionExecute(invocation.clone()), "action/execute"),
        (Method::ViewEvent(invocation.clone()), "view/event"),
        (Method::ViewPage(invocation), "view/page"),
        (
            Method::ConfigUpdate {
                settings: Settings::new(),
            },
            "config/update",
        ),
        (Method::Cancel { request_id: 42 }, "cancel"),
        (Method::Shutdown, "shutdown"),
    ] {
        let frame = serde_json::to_value(Request::new(1, method)).unwrap();
        assert_eq!(frame["method"], name);
        assert_eq!(serde_json::from_value::<Request>(frame).unwrap().id, 1);
    }
    for frame in [
        json!({"jsonrpc":"2.0","id":0,"result":{"ready":{"protocol_version":1}}}),
        json!({"jsonrpc":"2.0","method":"search/results","params":{"request_id":42,"session_id":1,"query_id":17,"results":[]}}),
        json!({"jsonrpc":"2.0","method":"notification/progress","params":{"request_id":42,"message":"working"}}),
        json!({"jsonrpc":"2.0","id":42,"error":{"code":-32000,"message":"failed"}}),
        json!({"jsonrpc":"2.0","id":42,"result":"none"}),
    ] {
        let response: Response = serde_json::from_value(frame.clone()).unwrap();
        assert_eq!(serde_json::to_value(response).unwrap(), frame);
    }
}

#[test]
fn rejects_unknown_or_ambiguous_envelopes() {
    for bad in [
        json!({"jsonrpc":"2.0","id":1,"method":"unknown"}),
        json!({"jsonrpc":"1.0","id":1,"method":"shutdown"}),
        json!({"jsonrpc":"2.0","id":1,"method":"cancel","params":{}}),
    ] {
        assert!(serde_json::from_value::<Request>(bad).is_err());
    }
    for bad in [
        json!({"jsonrpc":"1.0","id":42,"result":"none"}),
        json!({"jsonrpc":"2.0","id":42,"result":"none","error":{"code":-1,"message":"bad"}}),
        json!({"jsonrpc":"2.0","id":42,"result":"none","plugin":"some-other-plugin"}),
        json!({"jsonrpc":"2.0","method":"unknown","params":{}}),
        json!({"jsonrpc":"2.0","id":42}),
    ] {
        assert!(serde_json::from_value::<Response>(bad).is_err());
    }
}

#[test]
fn table_values_retain_precision_and_rows_must_match_schema() {
    let values = json!([
        "null", {"integer":"18446744073709551616123"},
        {"decimal":"999999999999999999.1000000012300"}, {"binary":[0,128,255]}
    ]);
    let cells: Vec<Value> = serde_json::from_value(values.clone()).unwrap();
    assert_eq!(serde_json::to_value(&cells).unwrap(), values);
    let malformed = View::Table {
        id: "data".into(),
        title: "Test".into(),
        columns: vec![("column".into(), ColumnType::Text)],
        rows: vec![TableRow {
            id: "row".into(),
            cells,
        }],
        actions: Vec::new(),
        cursor: None,
    };
    let response = Response::Success {
        id: 8,
        result: Outcome::PushView(malformed),
    };
    assert!(response.validate().is_err());
}

#[test]
fn native_path_preserves_non_unicode_code_units() {
    #[cfg(unix)]
    let raw = {
        use std::os::unix::ffi::OsStringExt;
        std::ffi::OsString::from_vec(vec![b'/', 0x80, 0xff])
    };
    #[cfg(windows)]
    let raw = {
        use std::os::windows::ffi::OsStringExt;
        std::ffi::OsString::from_wide(&[67, 58, 92, 0xd800])
    };
    let original = std::path::PathBuf::from(raw);
    let bytes = serde_json::to_vec(&NativePath::from_path(&original)).unwrap();
    let decoded: NativePath = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(decoded.into_path(), original);
}
