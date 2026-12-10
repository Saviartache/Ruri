#![cfg(windows)]

use std::io;
use std::sync::atomic::{AtomicU8, Ordering};

static CALLS: AtomicU8 = AtomicU8::new(0);

fn probe() -> io::Result<()> {
    match CALLS.fetch_add(1, Ordering::Relaxed) {
        0 => Ok(()),
        1 => Err(io::Error::other("test failure")),
        _ => panic!("test panic"),
    }
}

ruri_plugin_sdk::export_plugin!(probe, "../manifest.json");

#[test]
fn exports_exact_manifest_and_contains_failures_at_abi_boundary() {
    assert_eq!(&RURI_MANIFEST_V1, include_bytes!("../manifest.json"));
    let entry: extern "C" fn() -> i32 = ruri_plugin_main_v1;
    assert_eq!(entry(), 0);
    assert_eq!(entry(), 1);
    assert_eq!(entry(), 2);
}
