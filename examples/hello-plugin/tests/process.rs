use ruri_plugin_sdk::*;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::time::timeout;

struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Client {
    async fn start(language: Language) -> Self {
        let manifest: Manifest = serde_json::from_str(include_str!("../manifest.json")).unwrap();
        let executable = std::path::Path::new(env!("CARGO_BIN_EXE_hello-plugin"));
        assert!(executable.ends_with(manifest.validate().unwrap()));
        let mut child = Command::new(executable)
            .env(LANGUAGE_ENV, language.code())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut client = Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
        };
        let init = Method::Initialize {
            protocol_version: VERSION,
            settings: manifest
                .settings
                .into_iter()
                .map(|f| (f.id, f.default))
                .collect(),
        };
        assert!(matches!(
            client.call(0, init).await,
            Outcome::Ready {
                protocol_version: VERSION
            }
        ));
        client
    }

    async fn send(&mut self, id: u64, method: Method) {
        write_frame(&mut self.input, &Request::new(id, method))
            .await
            .unwrap();
    }

    async fn next(&mut self) -> Response {
        let response: Response = timeout(
            Duration::from_secs(5),
            read_frame(&mut self.output, &mut Vec::new()),
        )
        .await
        .unwrap()
        .unwrap()
        .unwrap();
        response.validate().unwrap();
        response
    }

    async fn call(&mut self, id: u64, method: Method) -> Outcome {
        self.send(id, method).await;
        match self.next().await {
            Response::Success { id: reply, result } if reply == id => result,
            other => panic!("unexpected response {other:?}"),
        }
    }

    async fn greeting(&mut self, id: u64, query: &str) -> SearchResult {
        self.send(id, search(query, 1)).await;
        let Response::Results(mut batch) = self.next().await else {
            panic!("missing greeting");
        };
        assert_eq!(batch.request_id, id);
        assert!(matches!(self.next().await, Response::Success { id: reply, .. } if reply == id));
        batch.results.pop().unwrap()
    }

    async fn stop(mut self) {
        assert!(matches!(
            self.call(99, Method::Shutdown).await,
            Outcome::None
        ));
        drop(self.input);
        let status = timeout(Duration::from_secs(5), self.child.wait())
            .await
            .unwrap()
            .unwrap();
        assert!(status.success());
    }
}

fn search(query: &str, limit: usize) -> Method {
    Method::Search(Search {
        session_id: 17,
        query_id: 32,
        query: query.into(),
        limit,
        timeout_ms: 10_000,
        context: None,
    })
}

#[tokio::test]
async fn cancellation_update_and_unknown_method_do_not_break_the_stream() {
    let mut client = Client::start(language()).await;
    client.send(1, search("slow", 20)).await;
    assert!(matches!(client.next().await, Response::Progress { .. }));
    assert!(matches!(client.next().await, Response::Results(_)));
    client.send(2, Method::Cancel { request_id: 1 }).await;
    loop {
        match client.next().await {
            Response::Results(batch) => assert_eq!(batch.request_id, 1),
            Response::Success {
                id: 2,
                result: Outcome::None,
            } => break,
            other => panic!("missing cancel acknowledgement {other:?}"),
        }
    }
    let settings = Settings::from([("greeting".into(), "Привет".into())]);
    let result = client.call(3, Method::ConfigUpdate { settings }).await;
    assert!(matches!(result, Outcome::None));
    client.send(4, search("Мир", 1)).await;
    let Response::Results(batch) = client.next().await else {
        panic!("missing greeting")
    };
    assert_eq!(
        (batch.request_id, batch.session_id, batch.query_id),
        (4, 17, 32)
    );
    assert_eq!(batch.results.len(), 1);
    assert_eq!(batch.results[0].title, "Привет, Мир!");
    assert!(matches!(
        client.next().await,
        Response::Success { id: 4, .. }
    ));
    client
        .input
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"unknown\"}\n")
        .await
        .unwrap();
    assert!(matches!(
        client.next().await,
        Response::Failure { id: 5, .. }
    ));
    client.stop().await;
}

fn invoke(action: &str) -> Invocation {
    Invocation {
        action_id: action.into(),
        session_id: 17,
        ..Invocation::default()
    }
}

#[tokio::test]
async fn worker_localizes_results_and_sdk_errors_without_changing_user_text() {
    for (locale, title, action, error) in [
        (
            Language::En,
            "Hello, World!",
            "Write a message",
            "search limits exceeded",
        ),
        (
            Language::Ru,
            "Привет, мир!",
            "Написать сообщение",
            "Превышены ограничения поиска",
        ),
    ] {
        let mut client = Client::start(locale).await;
        let item = client.greeting(1, "").await;
        assert_eq!(item.title, title);
        assert_eq!(item.actions[0].title, action);
        assert_eq!(item.actions[0].id, "compose");
        client.send(2, search("", 101)).await;
        let Response::Failure { id: 2, error: sdk } = client.next().await else {
            panic!("missing SDK error");
        };
        assert_eq!(sdk.message, error);
        let settings = Settings::from([("greeting".into(), "Hello".into())]);
        client.call(3, Method::ConfigUpdate { settings }).await;
        assert_eq!(client.greeting(4, "Мир").await.title, "Hello, Мир!");
        client.stop().await;
    }
}

#[tokio::test]
async fn stream_obeys_the_total_limit_and_completes_once() {
    let mut client = Client::start(language()).await;
    client.send(1, search("slow", 2)).await;
    assert!(matches!(
        client.next().await,
        Response::Progress { request_id: 1, .. }
    ));
    for expected in ["sample-0", "sample-1"] {
        let Response::Results(batch) = client.next().await else {
            panic!("missing streamed batch")
        };
        assert_eq!(batch.request_id, 1);
        assert_eq!(batch.results.len(), 1);
        assert_eq!(batch.results[0].id, expected);
    }
    assert!(matches!(
        client.next().await,
        Response::Success {
            id: 1,
            result: Outcome::None
        }
    ));
    client.stop().await;
}

#[tokio::test]
async fn gallery_drives_form_preview_table_and_next_page() {
    let mut client = Client::start(language()).await;
    let gallery = client
        .call(1, Method::CommandExecute(invoke("gallery")))
        .await;
    let Outcome::PushView(View::List { items, .. }) = gallery else {
        panic!("expected gallery")
    };
    let form = client
        .call(2, Method::ActionExecute(invoke(&items[0].actions[0].id)))
        .await;
    let Outcome::PushView(View::Form {
        fields, actions, ..
    }) = form
    else {
        panic!("expected form")
    };
    assert!(fields.iter().any(|f| f.kind == Kind::Multiline));
    let mut event = invoke(&actions[0].id);
    event.values.insert("name".into(), "Ruri".into());
    event.values.insert("message".into(), "One\nTwo".into());
    let preview = client.call(3, Method::ViewEvent(event)).await;
    let Outcome::PushView(View::Detail {
        fields, actions, ..
    }) = preview
    else {
        panic!("expected preview")
    };
    assert!(matches!(&fields[0].1, Value::Text(s) if s == "One\nTwo"));
    let table = client
        .call(4, Method::ActionExecute(invoke(&actions[0].id)))
        .await;
    let Outcome::PushView(View::Table {
        id, rows, cursor, ..
    }) = table
    else {
        panic!("expected table")
    };
    assert!(cursor.is_some());
    let mut page = invoke("page");
    page.view_id = Some(id);
    page.cursor = cursor;
    let next = client.call(5, Method::ViewPage(page)).await;
    let Outcome::UpdateView(View::Table { rows: more, .. }) = next else {
        panic!("expected next page")
    };
    assert_ne!(more[0].id, rows[0].id);
    let mut row = invoke("inspect");
    row.result_id = Some(more[0].id.clone());
    let detail = client.call(6, Method::ActionExecute(row)).await;
    assert!(matches!(detail, Outcome::PushView(View::Detail { .. })));
    client.stop().await;
}
