#![cfg(unix)]

use ruri_plugin_sdk::{
    HostOperation, Invocation, LANGUAGE_ENV, Language, Method, Outcome, Request, Response, Search,
    SearchResult, Settings, VERSION, View, language, read_frame, write_frame,
};
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::BufReader;
use tokio::process::{Child, ChildStdout, Command};
use tokio::time::{sleep, timeout};

struct Workspace(PathBuf);

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

struct Session {
    child: Child,
    reader: BufReader<ChildStdout>,
    request: u64,
}

impl Session {
    async fn call(&mut self, method: Method) -> (Outcome, Vec<SearchResult>) {
        self.request += 1;
        let request = Request::new(self.request, method);
        write_frame(self.child.stdin.as_mut().unwrap(), &request)
            .await
            .unwrap();
        let mut results = Vec::new();
        let mut buffer = Vec::new();
        loop {
            let frame = read_frame(&mut self.reader, &mut buffer)
                .await
                .unwrap()
                .unwrap();
            match frame {
                Response::Success { id, result } if id == request.id => return (result, results),
                Response::Results(batch) if batch.request_id == request.id => {
                    results.extend(batch.results);
                }
                other => panic!("Unexpected response: {other:?}"),
            }
        }
    }

    async fn search(&mut self, query: &str) -> Vec<SearchResult> {
        self.call(Method::Search(Search {
            session_id: 1,
            query_id: self.request + 1,
            query: query.into(),
            context: None,
            limit: 10,
            timeout_ms: 2_000,
        }))
        .await
        .1
    }

    async fn await_count(&mut self, query: &str, count: usize) -> Vec<SearchResult> {
        loop {
            let results = self.search(query).await;
            if results.len() == count {
                return results;
            }
            sleep(Duration::from_millis(100)).await;
        }
    }
}

#[tokio::test]
async fn files_process_tracks_changes_and_resolves_actions() {
    timeout(Duration::from_secs(20), scenario()).await.unwrap();
}

async fn scenario() {
    let path = std::env::temp_dir().join(format!("ruri-service-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let home = Workspace(path.canonicalize().unwrap());
    let root = home.0.join("Documents");
    fs::create_dir(&root).unwrap();
    let project = root.join("Saviartache's Projects/k7m4q9x2");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&project)
        .unwrap();
    fs::write(project.join("settings.json"), "{}").unwrap();
    fs::write(root.join("seed"), "").unwrap();
    for dir in ["Desktop", "Downloads", "Pictures", "Other"] {
        fs::create_dir(home.0.join(dir)).unwrap();
        fs::write(home.0.join(dir).join("scope-check.txt"), "").unwrap();
    }
    fs::create_dir(root.join("node_modules")).unwrap();
    fs::write(root.join("node_modules/scope-check.txt"), "").unwrap();
    fs::write(home.0.join("scope-check.txt"), "").unwrap();
    #[cfg(target_os = "macos")]
    fs::create_dir_all(home.0.join("Applications/Utilities")).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_ruri-files"))
        .env(LANGUAGE_ENV, language().code())
        .env("HOME", &home.0)
        .env("XDG_CONFIG_HOME", home.0.join("config"))
        .env("XDG_CACHE_HOME", home.0.join("cache"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut session = Session {
        reader: BufReader::new(child.stdout.take().unwrap()),
        child,
        request: 0,
    };
    let (ready, _) = session
        .call(Method::Initialize {
            protocol_version: VERSION,
            settings: Settings::new(),
        })
        .await;
    assert!(matches!(ready, Outcome::Ready { .. }));
    assert!(project.join("files/index-v1.sqlite").is_file());
    assert!(!home.0.join("cache/ruri").exists());
    assert!(!home.0.join("Library/Caches/ruri").exists());
    let first = session.search("seed type:file").await;
    assert!(first.iter().any(|hit| hit.title == "seed"));
    let standard = session.await_count("scope-check", 2).await;
    for dir in ["Desktop", "Downloads"] {
        assert!(standard.iter().any(|hit| hit.subtitle.contains(dir)));
    }
    session.await_count("settings.json", 0).await;
    session.await_count("index-v1.sqlite", 0).await;
    let file = root.join("Отчёт.pdf");
    fs::write(&file, "").unwrap();
    let results = session.await_count("чёт ext:pdf", 1).await;
    let (open, properties, path) = match language() {
        Language::En => ("Open", "Properties", "Path"),
        Language::Ru => ("Открыть", "Свойства", "Путь"),
    };
    assert_eq!(results[0].actions[0].title, open);
    assert_eq!(results[0].title, "Отчёт.pdf");
    let (details, _) = session
        .call(Method::ActionExecute(Invocation {
            action_id: "properties".into(),
            result_id: Some(results[0].id.clone()),
            ..Invocation::default()
        }))
        .await;
    let Outcome::PushView(View::Detail { title, fields, .. }) = details else {
        panic!("Expected file properties");
    };
    assert_eq!(title, properties);
    assert_eq!(fields[0].0, path);
    let (result, _) = session
        .call(Method::ActionExecute(Invocation {
            action_id: "open".into(),
            result_id: Some(results[0].id.clone()),
            ..Invocation::default()
        }))
        .await;
    let Outcome::HostOperation(HostOperation::OpenPath(raw)) = result else {
        panic!("Expected open request");
    };
    assert_eq!(raw.into_path(), file);
    fs::remove_file(file).unwrap();
    session.await_count("чёт ext:pdf", 0).await;
    #[cfg(target_os = "macos")]
    check_applications(&mut session, &home).await;
    session
        .call(Method::CommandExecute(Invocation {
            action_id: "reindex".into(),
            ..Invocation::default()
        }))
        .await;
    session
        .call(Method::ConfigUpdate {
            settings: Settings::from([
                ("desktop".into(), "false".into()),
                ("documents".into(), "false".into()),
                ("downloads".into(), "false".into()),
                ("applications".into(), "false".into()),
                ("media".into(), "true".into()),
                (
                    "roots".into(),
                    home.0.join("Other").to_str().unwrap().into(),
                ),
            ]),
        })
        .await;
    session.await_count("seed", 0).await;
    let selected = session.await_count("scope-check", 2).await;
    for dir in ["Pictures", "Other"] {
        assert!(selected.iter().any(|hit| hit.subtitle.contains(dir)));
    }
    session.call(Method::Shutdown).await;
    assert!(session.child.wait().await.unwrap().success());
}

#[cfg(target_os = "macos")]
async fn check_applications(session: &mut Session, home: &Workspace) {
    let app = home.0.join("Applications/Utilities/Ruri Test Editor.app");
    fs::create_dir(&app).unwrap();
    let hits = session.await_count("Ruri Test Editor", 1).await;
    assert_eq!(hits[0].title, "Ruri Test Editor");
    let (result, _) = session
        .call(Method::ActionExecute(Invocation {
            action_id: "open".into(),
            result_id: Some(hits[0].id.clone()),
            ..Invocation::default()
        }))
        .await;
    let Outcome::HostOperation(HostOperation::OpenPath(raw)) = result else {
        panic!("Expected an application launch request");
    };
    assert_eq!(raw.into_path(), app);
    fs::remove_dir(app).unwrap();
    session.await_count("Ruri Test Editor", 0).await;
}
