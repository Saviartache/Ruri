//! The same executable runs as a hostile plugin in its own directory. A custom
//! entry point keeps libtest's status lines off the protocol pipe.

use ruri_core::Plugin;
use ruri_core::engine::{Event, Instruction, run};
use ruri_protocol::{Batch, HostOperation, Method, Outcome, Request, Response, Search, VERSION};
use std::io::{BufRead, Read};
use std::time::Duration;
use tokio::sync::mpsc;

fn main() {
    let exe = std::env::current_exe().unwrap();
    if std::env::current_dir().unwrap().canonicalize().unwrap()
        == exe.parent().unwrap().canonicalize().unwrap()
    {
        provider();
        return;
    }
    assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            tokio::time::timeout(Duration::from_secs(30), exercise())
                .await
                .expect("engine deadlock");
        });
}

fn respond(response: Response) {
    println!("{}", serde_json::to_string(&response).unwrap());
}

fn success(id: u64, result: Outcome) {
    respond(Response::Success { id, result });
}

fn provider() {
    let mut input = std::io::stdin().lock();
    let mut cancelled = false;
    let mut after = None;
    let mut hang = false;
    loop {
        let mut frame = String::new();
        let mut reader = input.by_ref().take(ruri_protocol::MAX_FRAME as u64 + 1);
        assert!(reader.read_line(&mut frame).unwrap() > 0);
        let request: Request = serde_json::from_str(&frame).unwrap();
        let id = request.id;
        match request.method {
            Method::Initialize { settings, .. } => {
                let protocol_version = VERSION + u32::from(settings.contains_key("bad-version"));
                success(id, Outcome::Ready { protocol_version });
            }
            Method::Search(query) => match query.query.as_str() {
                "language" => {
                    let code = std::env::var(ruri_protocol::LANGUAGE_ENV).unwrap();
                    assert_eq!(code, ruri_protocol::language().code());
                    success(id, Outcome::Notification(code));
                }
                "crash" => std::process::exit(19),
                "invalid" => println!("{{"),
                "oversize" => println!("{}", "x".repeat(ruri_protocol::MAX_FRAME + 1)),
                "stale" => respond(Response::Results(Batch {
                    request_id: id,
                    session_id: query.session_id,
                    query_id: query.query_id + 1,
                    results: Vec::new(),
                })),
                "slow" => respond(Response::Progress {
                    request_id: id,
                    message: "started".into(),
                }),
                "after" => after = Some(id),
                "timeout" => {}
                "hang" => {
                    hang = true;
                    success(id, Outcome::None);
                }
                _ => success(id, Outcome::None),
            },
            Method::ActionExecute(_) => {
                success(id, Outcome::HostOperation(HostOperation::Copy("x".into())));
            }
            Method::Cancel { request_id } => {
                cancelled = true;
                success(request_id, Outcome::None);
                success(id, Outcome::None);
            }
            Method::Shutdown if hang => std::thread::sleep(Duration::from_secs(60)),
            Method::Shutdown => {
                success(id, Outcome::None);
                break;
            }
            _ => panic!("unexpected request"),
        }
        if cancelled && let Some(id) = after.take() {
            success(id, Outcome::Notification("cancelled".into()));
        }
    }
}

fn plugin(name: &str) -> Plugin {
    let manifest = serde_json::from_value(serde_json::json!({
        "id": name, "name": name, "description": "", "version": "1",
        "protocol_version": VERSION, "entrypoint": {}, "lifecycle": "on_demand"
    }))
    .unwrap();
    Plugin {
        bundled: false,
        manifest,
        executable: std::env::current_exe().unwrap().canonicalize().unwrap(),
        enabled: true,
        global: true,
        settings: Default::default(),
    }
}

fn call(name: &str, id: u64, query: &str) -> Instruction {
    let method = if query == "copy" {
        Method::ActionExecute(Default::default())
    } else {
        Method::Search(Search {
            session_id: 1,
            query_id: id,
            query: query.into(),
            limit: 5,
            timeout_ms: if query == "timeout" { 50 } else { 5_000 },
            context: None,
        })
    };
    Instruction::Call {
        plugin: name.into(),
        request: Request::new(id, method),
    }
}

async fn exercise() {
    idle_catalogue().await;
    conditional_background_start().await;
    let (tx, input) = mpsc::channel(8);
    let (output, mut rx) = mpsc::channel(8);
    let engine = tokio::spawn(run(vec![plugin("good")], input, output));
    tx.send(call("good", 6, "language")).await.unwrap();
    assert!(matches!(
        rx.recv().await,
        Some(Event::Message {
            response: Response::Success {
                id: 6,
                result: Outcome::Notification(code)
            },
            ..
        }) if code == ruri_protocol::language().code()
    ));
    tx.send(call("good", 1, "slow")).await.unwrap();
    assert!(matches!(
        rx.recv().await,
        Some(Event::Message {
            response: Response::Progress { request_id: 1, .. },
            ..
        })
    ));
    tx.send(Instruction::Cancel(1)).await.unwrap();
    tx.send(call("good", 2, "after")).await.unwrap();
    assert!(matches!(
        rx.recv().await,
        Some(Event::Message {
            response: Response::Success {
                id: 2,
                result: Outcome::Notification(_)
            },
            ..
        })
    ));
    for query in [
        "bad-version",
        "invalid",
        "oversize",
        "stale",
        "copy",
        "timeout",
        "crash",
    ] {
        let mut bad = plugin("bad");
        bad.settings.insert(query.into(), String::new());
        tx.send(Instruction::Reload(vec![bad, plugin("good")]))
            .await
            .unwrap();
        tx.send(call("bad", 3, query)).await.unwrap();
        let event = rx.recv().await.unwrap();
        assert!(
            matches!(&event, Event::Failed { plugin, id: 3, .. } if plugin == "bad"),
            "{query}: {event:?}"
        );
        tx.send(call("good", 4, "ok")).await.unwrap();
        assert!(matches!(
            rx.recv().await,
            Some(Event::Message { plugin, response: Response::Success { id: 4, .. } }) if plugin == "good"
        ));
    }
    tx.send(call("good", 5, "hang")).await.unwrap();
    assert!(matches!(rx.recv().await, Some(Event::Message { .. })));
    tx.send(Instruction::Shutdown).await.unwrap();
    assert!(matches!(rx.recv().await, Some(Event::Stopped)));
    engine.await.unwrap();
}

async fn idle_catalogue() {
    let runtime = tokio::runtime::Handle::current();
    let before = runtime.metrics().num_alive_tasks();
    let plugins = (0..64).map(|i| plugin(&format!("lazy-{i}"))).collect();
    let (tx, input) = mpsc::channel(1);
    let (output, mut rx) = mpsc::channel(1);
    let engine = tokio::spawn(run(plugins, input, output));
    tx.send(call("missing", 1, "ok")).await.unwrap();
    assert!(matches!(rx.recv().await, Some(Event::Failed { id: 1, .. })));
    let idle_workers = runtime.metrics().num_alive_tasks() - before - 1;
    assert_eq!(idle_workers, 0, "idle workers for 64 on-demand plugins");
    tx.send(call("lazy-63", 2, "ok")).await.unwrap();
    assert!(matches!(rx.recv().await, Some(Event::Message { .. })));
    drop(tx);
    engine.await.unwrap();
}

async fn conditional_background_start() {
    let mut warm = plugin("warm");
    warm.manifest.lifecycle = ruri_protocol::Lifecycle::Persistent;
    warm.manifest.host.persistent_when = Some("background".into());
    warm.settings.insert("background".into(), "true".into());
    warm.settings.insert("bad-version".into(), "true".into());
    let mut lazy = warm.clone();
    lazy.manifest.id = "lazy".into();
    lazy.settings.insert("background".into(), "false".into());
    let (tx, input) = mpsc::channel(1);
    let (output, mut rx) = mpsc::channel(2);
    let engine = tokio::spawn(run(vec![lazy, warm], input, output));
    assert!(
        matches!(rx.recv().await, Some(Event::Failed { plugin, id: 0, .. }) if plugin == "warm")
    );
    tx.send(call("lazy", 1, "ok")).await.unwrap();
    assert!(
        matches!(rx.recv().await, Some(Event::Failed { plugin, id: 1, .. }) if plugin == "lazy")
    );
    drop(tx);
    engine.await.unwrap();
}
