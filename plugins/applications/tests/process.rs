#![cfg(unix)]

use ruri_plugin_sdk::{
    HostOperation, Invocation, Method, Outcome, Request, Response, Search, Settings, VERSION,
    read_frame, write_frame,
};
use std::fs;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::BufReader;
use tokio::process::Command;

struct Workspace(PathBuf);

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[tokio::test]
async fn native_worker_searches_an_isolated_catalogue_and_closes_without_launching_apps() {
    tokio::time::timeout(Duration::from_secs(8), scenario())
        .await
        .unwrap();
}

async fn scenario() {
    let path = std::env::temp_dir().join(format!("ruri-launcher-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let home = Workspace(path.canonicalize().unwrap());
    #[cfg(target_os = "macos")]
    let app = home.0.join("Notes.app");
    #[cfg(target_os = "macos")]
    fs::create_dir(&app).unwrap();
    #[cfg(target_os = "linux")]
    let app = home.0.join("notes-editor.desktop");
    #[cfg(target_os = "linux")]
    fs::write(&app, "[Desktop Entry]\nType=Application\nName=Notes").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_ruri-applications"))
        .env("HOME", &home.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut buffer = Vec::new();
    let input = child.stdin.as_mut().unwrap();
    let init = Method::Initialize {
        protocol_version: VERSION,
        settings: Settings::from([
            ("start_menu".into(), "false".into()),
            ("roots".into(), home.0.display().to_string()),
            ("aliases".into(), "nn = Notes".into()),
        ]),
    };
    write_frame(input, &Request::new(1, init)).await.unwrap();
    assert!(matches!(
        read_frame(&mut reader, &mut buffer).await.unwrap(),
        Some(Response::Success {
            result: Outcome::Ready { .. },
            ..
        })
    ));
    let search = Method::Search(Search {
        session_id: 1,
        query_id: 2,
        query: "NN".into(),
        context: None,
        limit: 10,
        timeout_ms: 2_000,
    });
    write_frame(input, &Request::new(2, search)).await.unwrap();
    let response = read_frame(&mut reader, &mut buffer).await.unwrap();
    let Some(Response::Results(batch)) = response else {
        panic!("Expected one application result");
    };
    assert_eq!(batch.results.len(), 1);
    assert_eq!(batch.results[0].title, "Notes");
    assert!(matches!(
        read_frame(&mut reader, &mut buffer).await.unwrap(),
        Some(Response::Success { id: 2, .. })
    ));
    let copy = Method::ActionExecute(Invocation {
        action_id: "copy".into(),
        result_id: Some(batch.results[0].id.clone()),
        ..Invocation::default()
    });
    write_frame(input, &Request::new(3, copy)).await.unwrap();
    assert!(matches!(
        read_frame(&mut reader, &mut buffer).await.unwrap(),
        Some(Response::Success {
            result: Outcome::HostOperation(HostOperation::Copy(text)),
            ..
        }) if text == app.display().to_string()
    ));
    write_frame(input, &Request::new(4, Method::Shutdown))
        .await
        .unwrap();
    assert!(child.wait().await.unwrap().success());
}
