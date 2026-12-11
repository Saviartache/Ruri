use super::*;
use ruri_protocol::{Batch, Lifecycle, Manifest, VERSION};

mod commands;
mod navigation;

fn app(ids: &[&str]) -> App {
    let plugins = ids
        .iter()
        .map(|&id| Plugin {
            bundled: false,
            manifest: Manifest {
                id: id.into(),
                name: id.into(),
                ru: Default::default(),
                en: Default::default(),
                description: String::new(),
                version: "1".into(),
                protocol_version: VERSION,
                entrypoint: BTreeMap::new(),
                architectures: vec![],
                lifecycle: Lifecycle::OnDemand,
                host: Default::default(),
                compatibility: Default::default(),
                global_search: true,
                aliases: vec![],
                permissions: vec![],
                commands: vec![],
                settings: vec![],
            },
            executable: id.into(),
            settings: BTreeMap::new(),
            enabled: true,
            global: true,
        })
        .collect();
    let mut app = App::new(PathBuf::new(), Config::default(), plugins);
    let _ = app.dispatch(app.next_id);
    app
}

fn reply(app: &mut App, plugin: &str, response: Response) -> usize {
    app.receive(Event::Message {
        plugin: plugin.into(),
        response,
    })
    .units()
}

fn batch(id: u64, results: Vec<ruri_protocol::SearchResult>) -> Response {
    Response::Results(Batch {
        request_id: id,
        session_id: 1,
        query_id: id,
        results,
    })
}

#[test]
fn typing_keeps_selection_but_only_dispatches_and_accepts_the_latest_query() {
    let mut app = app(&["one", "two"]);
    let mut commands = app.receiver.take().unwrap();
    app.select(1, 0);
    let _ = app.query("z".into());
    let first = app.next_id;
    let timer = app.refresh.as_ref().unwrap().timer.clone().unwrap();
    let _ = app.query("zz".into());
    assert!(timer.is_aborted());
    let latest = app.next_id;
    let _ = app.update(Message::Dispatch(first));
    let _ = app.update(Message::Pick(0));
    let _ = app.update(Message::Menu);
    let _ = app.execute(0);
    assert!(app.menu.is_none() && app.session.search.scope.is_none());
    assert!(commands.is_empty() && app.search_busy());
    assert!(app.showing_quick_access() && app.search_stale());
    assert_eq!(app.session.search.selected, 1);
    assert_eq!(app.visible_actions().len(), 1);

    assert_eq!(app.update(Message::Dispatch(latest)).units(), 0);
    let _ = app.update(Message::Dispatch(latest));
    for _ in 0..2 {
        let Instruction::Call { request, .. } = commands.try_recv().unwrap() else {
            panic!("expected a search");
        };
        assert_eq!(request.id, latest);
        assert!(matches!(request.method, Method::Search(s) if s.query == "zz"));
    }
    assert!(commands.is_empty());
    assert_eq!(app.session.search.results.len(), 2);
    let mut item = app.session.search.results[0].item.clone();
    item.id = "new".into();
    reply(&mut app, "one", batch(first, vec![item.clone()]));
    assert!(app.search_stale());
    assert_eq!(reply(&mut app, "one", batch(latest, vec![item.clone()])), 1);
    assert!(!app.showing_quick_access() && !app.search_stale());
    assert_eq!(app.session.search.selected, 0);
    assert_eq!(app.session.search.results.len(), 1);
    assert_eq!(app.session.search.results[0].item.id, "new");
    assert_eq!(reply(&mut app, "two", batch(latest, vec![item])), 0);
    assert_eq!(app.session.search.results.len(), 2);
}

#[test]
fn empty_batches_wait_for_the_last_provider_before_clearing() {
    let mut app = app(&["one", "two"]);
    app.config.debounce_ms = 0;
    let _ = app.query("zz".into());
    let id = app.next_id;
    reply(&mut app, "one", batch(id, vec![]));
    reply(
        &mut app,
        "one",
        Response::Success {
            id,
            result: Outcome::None,
        },
    );
    assert!(app.search_busy() && app.search_stale());
    assert_eq!(app.session.search.results.len(), 2);
    let _ = app.receive(Event::Failed {
        plugin: "two".into(),
        id,
        message: "timeout".into(),
    });
    assert!(!app.search_busy() && !app.search_stale());
    assert!(app.session.search.results.is_empty());
}

#[test]
fn local_matches_are_ready_while_providers_are_running() {
    let mut app = app(&["one", "two"]);
    app.select(1, 0);
    let _ = app.query("one".into());
    assert_eq!(app.update(Message::Dispatch(app.next_id)).units(), 1);
    assert!(app.search_busy() && !app.search_stale() && !app.showing_quick_access());
    assert_eq!(app.session.search.results.len(), 1);
    assert_eq!(app.session.search.selected, 0);
    assert_eq!(app.actions().len(), 1);
}

#[test]
fn paused_query_resumes_once_and_clearing_restores_the_catalogue_immediately() {
    let mut app = app(&["one"]);
    let _ = app.query("zz".into());
    let old = app.next_id;
    app.open_preferences();
    let _ = app.update(Message::Dispatch(old));
    assert!(!app.search_busy());
    let _ = app.back();
    assert!(app.search_busy() && app.search_stale());
    let active = app.next_id;
    let _ = app.query(String::new());
    let item = app.session.search.results[0].item.clone();
    reply(&mut app, "one", batch(active, vec![item]));
    assert!(app.showing_quick_access() && !app.search_busy() && !app.search_stale());
    assert_eq!(app.session.search.results.len(), 1);
}

#[test]
fn back_from_scoped_search_restores_an_actionable_catalogue() {
    let mut app = app(&["one"]);
    let _ = app.execute(0);
    assert!(app.search_busy() && app.session.search.scope.is_some());
    let _ = app.query("zz".into());
    let scoped = app.next_id;
    let _ = app.back();
    let _ = app.update(Message::Dispatch(scoped));
    assert!(app.session.search.scope.is_none());
    assert!(app.showing_quick_access() && !app.search_busy());
    assert_eq!(app.actions().len(), 1);
}

#[test]
fn hide_cancels_the_in_flight_query_and_show_rejects_late_replies() {
    let mut app = app(&["one"]);
    app.config.debounce_ms = 0;
    let _ = app.query("zz".into());
    let old = app.next_id;
    let _ = app.control(Control::Hide);
    assert!(!app.search_busy());
    let _ = app.resume_search();
    assert!(app.search_busy());
    let mut item = app.session.search.results[0].item.clone();
    item.id = "late".into();
    reply(&mut app, "one", batch(old, vec![item]));
    assert_eq!(app.session.search.results[0].item.id, "");
    let id = app.next_id;
    reply(
        &mut app,
        "one",
        Response::Success {
            id,
            result: Outcome::None,
        },
    );
    assert!(!app.search_busy() && app.session.search.results.is_empty());
}
