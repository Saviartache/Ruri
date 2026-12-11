use ruri_core::Plugin;
use ruri_core::config::{Config, discover};
use ruri_core::engine::{self, Event, Instruction};
use ruri_core::session::{Page, SearchPage};
use ruri_plugin_sdk::{Invocation, Kind, Method, Outcome, Request, Response, Search, View};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::mpsc;

const ID: &str = "example.hello";

struct Installation(PathBuf);

impl Installation {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("ruri-hello-host-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let installation = Self(path);
        let dir = installation.0.join("plugins").join(ID);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("manifest.json"),
            include_bytes!("../manifest.json"),
        )
        .unwrap();
        let binary = Path::new(env!("CARGO_BIN_EXE_hello-plugin"));
        fs::copy(binary, dir.join(binary.file_name().unwrap())).unwrap();
        installation
    }

    fn scan(&self) -> Vec<Plugin> {
        let (config, warning) = Config::load(&self.0.join("settings.json")).unwrap();
        assert!(warning.is_none());
        let (plugins, warnings) = discover(&config, &self.0, &self.0.join("plugins"));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].manifest.id, ID);
        plugins
    }

    fn enable(&self) {
        let mut plugins = self.scan();
        plugins[0].enabled = true;
        plugins[0].global = true;
        plugins[0]
            .settings
            .insert("greeting".into(), "Привет".into());
        let mut config = Config::default();
        config.remember(&plugins);
        config.save(&self.0.join("settings.json")).unwrap();
    }
}

impl Drop for Installation {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0)
            && !std::thread::panicking()
        {
            panic!("test installation still in use: {error}");
        }
    }
}

fn call(id: u64, method: Method) -> Instruction {
    Instruction::Call {
        plugin: ID.into(),
        request: Request::new(id, method),
    }
}

fn search(page: &mut SearchPage, plugins: &[Plugin], id: u64, text: &str) -> Instruction {
    page.query = text.into();
    let route = page.route(plugins, id).unwrap();
    assert_eq!(route.plugins.into_iter().collect::<Vec<_>>(), [ID]);
    call(
        id,
        Method::Search(Search {
            session_id: 7,
            query_id: page.generation,
            query: route.query,
            context: None,
            limit: 8,
            timeout_ms: 5_000,
        }),
    )
}

async fn next(events: &mut mpsc::Receiver<Event>) -> Response {
    match events.recv().await {
        Some(Event::Message { plugin, response }) if plugin == ID => response,
        event => panic!("unexpected host event {event:?}"),
    }
}

async fn search_and_cancel(
    plugins: &[Plugin],
    input: &mpsc::Sender<Instruction>,
    events: &mut mpsc::Receiver<Event>,
) -> Invocation {
    let mut page = SearchPage::default();
    input
        .send(search(&mut page, plugins, 2, "hello slow"))
        .await
        .unwrap();
    assert!(matches!(
        next(events).await,
        Response::Progress { request_id: 2, .. }
    ));
    let Response::Results(first) = next(events).await else {
        panic!("missing streamed results");
    };
    assert_eq!(first.results[0].id, "sample-0");
    input.send(Instruction::Cancel(2)).await.unwrap();
    input
        .send(search(&mut page, plugins, 3, "Мир"))
        .await
        .unwrap();
    // A previous batch already in the UI queue must not overwrite the new search.
    page.merge(ID, first);
    assert!(page.results.is_empty());
    loop {
        match next(events).await {
            Response::Results(batch) => page.merge(ID, batch),
            Response::Success {
                id: 3,
                result: Outcome::None,
            } => break,
            other => panic!("unexpected response {other:?}"),
        }
    }
    assert_eq!(page.results.len(), 1);
    let hit = &page.results[page.selected];
    assert_eq!(hit.plugin, ID);
    assert_eq!(hit.item.title, "Привет, Мир!");
    assert_eq!(
        hit.item.actions[0].title,
        ruri_plugin_sdk::tr("Write a message", "Написать сообщение")
    );
    Invocation {
        session_id: 7,
        result_id: Some(hit.item.id.clone()),
        action_id: hit.item.actions[0].id.clone(),
        ..Invocation::default()
    }
}

#[tokio::test]
async fn external_plugin_requires_consent_and_handles_the_host_lifecycle() {
    let installation = Installation::new();
    let plugins = installation.scan();
    assert!(!plugins[0].enabled && !plugins[0].global);
    let (input, calls) = mpsc::channel(8);
    let (output, mut events) = mpsc::channel(8);
    let engine = tokio::spawn(engine::run(plugins, calls, output));
    tokio::time::timeout(Duration::from_secs(20), async {
        input
            .send(call(1, Method::ActionExecute(Invocation::default())))
            .await
            .unwrap();
        assert!(matches!(
            events.recv().await,
            Some(Event::Failed { plugin, id: 1, .. }) if plugin == ID
        ));
        installation.enable();
        let plugins = installation.scan();
        assert!(plugins[0].enabled && plugins[0].global);
        input
            .send(Instruction::Reload(plugins.clone()))
            .await
            .unwrap();
        let action = search_and_cancel(&plugins, &input, &mut events).await;
        input
            .send(call(4, Method::ActionExecute(action)))
            .await
            .unwrap();
        let Response::Success {
            id: 4,
            result: Outcome::PushView(view),
        } = next(&mut events).await
        else {
            panic!("missing form");
        };
        let page = Page::new(ID.into(), view);
        assert_eq!(page.values["name"], "Мир");
        let View::Form { fields, .. } = page.view else {
            panic!("expected a form");
        };
        assert!(fields.iter().any(|f| f.kind == Kind::Multiline));
        input.send(Instruction::Shutdown).await.unwrap();
        assert!(matches!(events.recv().await, Some(Event::Stopped)));
        engine.await.unwrap();
        assert!(events.recv().await.is_none());
    })
    .await
    .expect("plugin host did not finish");
}
