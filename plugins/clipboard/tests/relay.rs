#![cfg(target_os = "linux")]

use std::io::Write;
use std::process::{Command, Stdio};

fn relay(state: &str, payload: &[u8]) -> Vec<u8> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ruri-clipboard"))
        .arg("clipboard-relay")
        .env("CLIPBOARD_STATE", state)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let written = child.stdin.take().unwrap().write_all(payload);
    if state == "data" {
        written.unwrap();
    }
    let response = child.wait_with_output().unwrap();
    assert!(response.status.success());
    response.stdout
}

#[test]
fn only_non_sensitive_bounded_offers_are_relayed() {
    assert_eq!(relay("data", b"abc"), b"\x03\0\0\0abc");
    for state in ["sensitive", "clear", "nil", "unknown"] {
        assert_eq!(relay(state, b"private"), [0; 4]);
    }
    assert_eq!(relay("data", &[b'a'; 65537]), [0; 4]);
}
