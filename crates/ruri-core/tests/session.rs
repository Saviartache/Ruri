use ruri_core::Plugin;
use ruri_core::session::{LIMIT, Page, Scope, SearchPage, Session};
use ruri_protocol::{Batch, Icon, Mode, SearchResult};
use serde_json::json;
use std::collections::BTreeSet;

fn plugin(id: &str, alias: &str, global: bool) -> Plugin {
    let manifest = serde_json::from_value(json!({
        "id":id, "name":id, "description":"test", "version":"1",
        "protocol_version":1, "lifecycle":"on_demand", "aliases":[alias],
        "entrypoint":{(std::env::consts::OS):"plugin.exe"},
        "commands":[{"id":"refresh","title":"Обновить","mode":"action"}]
    }))
    .unwrap();
    Plugin {
        bundled: false,
        manifest,
        enabled: true,
        global,
        settings: Default::default(),
        executable: "plugin.exe".into(),
    }
}

fn batch(query_id: u64, pairs: impl IntoIterator<Item = (usize, f32)>) -> Batch {
    let results = pairs
        .into_iter()
        .map(|(id, score)| SearchResult {
            id: id.to_string(),
            title: format!("Item {id}"),
            subtitle: String::new(),
            icon: Icon::Document,
            score,
            actions: vec![],
            metadata: None,
            group: None,
        })
        .collect();
    Batch {
        session_id: 1,
        query_id,
        request_id: query_id,
        results,
    }
}

#[test]
fn global_search_is_opt_in_and_explicit_aliases_are_unambiguous() {
    let mut plugins = [
        plugin("local", "l", true),
        plugin("remote", "r", false),
        plugin("disabled", "R", true),
    ];
    plugins[2].enabled = false;
    let mut page = SearchPage::default();
    assert!(page.route(&plugins, 1).unwrap().plugins.is_empty());
    assert_eq!(page.results.len(), 4);
    page.query = "ОбНОВИТЬ".into();
    let route = page.route(&plugins, 2).unwrap();
    assert_eq!(route.plugins, BTreeSet::from(["local".into()]));
    assert_eq!(page.results.len(), 2);
    assert!(page.results.iter().all(|h| h.command == Some(Mode::Action)));
    page.query = " R   ext:pdf отчёт ".into();
    let route = page.route(&plugins, 3).unwrap();
    assert_eq!(route.plugins, BTreeSet::from(["remote".into()]));
    assert_eq!(route.query, "ext:pdf отчёт");
    plugins[2].enabled = true;
    assert!(page.route(&plugins, 4).is_err());
    assert!(page.results.is_empty());
}

#[test]
fn quick_access_keeps_plugins_visible_and_scoped_commands_searchable() {
    let mut palette = plugin("example.commands", "win", true);
    palette.manifest.host.command_palette = true;
    let mut command = palette.manifest.commands[0].clone();
    for i in 0..70 {
        command.id = format!("cmd{i}");
        palette.manifest.commands.push(command.clone());
    }
    let plugins = [palette, plugin("other", "o", false)];
    let mut page = SearchPage::default();
    page.route(&plugins, 1).unwrap();
    assert_eq!(page.results.len(), LIMIT);
    assert_eq!(page.results[1].plugin, "other");
    page.query = "win cmd69".into();
    assert!(page.route(&plugins, 2).unwrap().plugins.is_empty());
    assert_eq!(page.results[0].item.id, "cmd69");
}

#[test]
fn inline_search_is_private_configurable_and_rejects_conflicting_prefixes() {
    let mut plugins = [
        plugin("symbols", "symbols", false),
        plugin("all", "a", true),
    ];
    let mut page = SearchPage {
        query: "!smile!".into(),
        ..Default::default()
    };
    plugins[0].manifest.host.inline_prefix = Some(ruri_protocol::InlinePrefix {
        character: '!',
        setting: "inline".into(),
    });
    plugins[0].settings.insert("inline".into(), "true".into());
    let route = page.route(&plugins, 1).unwrap();
    assert_eq!(route.query, "smile");
    assert_eq!(route.plugins, BTreeSet::from(["symbols".into()]));
    plugins[1].manifest.host.inline_prefix = plugins[0].manifest.host.inline_prefix.clone();
    plugins[1].settings.insert("inline".into(), "true".into());
    assert!(page.route(&plugins, 2).is_err());
    plugins[1].settings.clear();
    plugins[0].settings.clear();
    let route = page.route(&plugins, 2).unwrap();
    assert_eq!(route.query, "!smile!");
    assert_eq!(route.plugins, BTreeSet::from(["all".into()]));
}

#[test]
fn custom_alias_limits_routing_and_disabled_commands_disappear() {
    let mut plugins = [plugin("one", "o", true), plugin("two", "t", true)];
    let cmd = &mut plugins[0].manifest.commands[0];
    cmd.binding.alias = "find".into();
    cmd.mode = Mode::Search;
    let mut page = SearchPage {
        query: "FIND private".into(),
        ..Default::default()
    };
    let route = page.route(&plugins, 1).unwrap();
    assert_eq!(route.query, "private");
    assert_eq!(route.command.as_deref(), Some("refresh"));
    assert_eq!(route.plugins, BTreeSet::from(["one".into()]));
    plugins[0].manifest.commands[0].binding.disabled = true;
    page.query = "refresh".into();
    page.route(&plugins, 2).unwrap();
    assert_eq!(page.results.len(), 1);
    assert_eq!(page.results[0].plugin, "two");
}

#[test]
fn command_title_beginning_with_an_alias_stays_selectable() {
    let mut p = plugin("example.hello", "hello", false);
    p.manifest.commands[0].title = "Hello gallery".into();
    let mut page = SearchPage {
        query: "hello gallery".into(),
        ..Default::default()
    };
    let route = page.route(&[p], 9).unwrap();
    assert_eq!(route.query, "gallery");
    assert_eq!(page.results.len(), 1);
    assert_eq!(page.results[0].command, Some(Mode::Action));
}

#[test]
fn disabled_or_uninstalled_scope_never_falls_back_to_global_search() {
    let mut plugins = [plugin("local", "l", true), plugin("remote", "r", false)];
    let mut page = SearchPage {
        query: "private identifier".into(),
        scope: Some(Scope {
            plugin: "remote".into(),
            title: "Remote".into(),
            command: None,
        }),
        ..Default::default()
    };
    plugins[1].enabled = false;
    assert!(page.route(&plugins, 12).is_err());
    assert!(page.route(&plugins[..1], 13).is_err());
    assert!(page.results.is_empty());
}

#[test]
fn scoped_search_keeps_prefixes_literal_and_back_restores_previous_page() {
    let plugins = [plugin("local", "l", true), plugin("remote", "r", false)];
    let mut session = Session::default();
    session.search.query = "r".into();
    session.search.route(&plugins, 10).unwrap();
    session.search.selected = 1;
    session.enter(Scope {
        plugin: "remote".into(),
        title: "Remote".into(),
        command: Some("find".into()),
    });
    session.search.query = "l project".into();
    let route = session.search.route(&plugins, 11).unwrap();
    assert_eq!(route.query, "l project");
    assert_eq!(route.plugins, BTreeSet::from(["remote".into()]));
    assert!(session.back());
    assert!(session.search.scope.is_none());
    assert_eq!(session.search.query, "r");
    assert_eq!(session.search.selected, 1);
    assert_eq!(session.search.results[1].item.id, "refresh");
    assert!(!session.back());
}

#[test]
fn back_restores_unsaved_multiline_values_and_selection() {
    let mut session = Session::default();
    let form = serde_json::from_value(json!({
        "type":"form", "id":"form", "title":"Editor", "actions":[],
        "fields":[{"id":"query","title":"Query","kind":"multiline","default":"initial"}]
    }))
    .unwrap();
    let mut page = Page::new("remote".into(), form);
    assert_eq!(page.values["query"], "initial");
    page.values.insert("query".into(), "один\nдва".into());
    page.selected = 1;
    session.pages.push(page);
    let detail = serde_json::from_value(json!({
        "type":"detail","id":"details","title":"Item","actions":[],"fields":[]
    }))
    .unwrap();
    session.pages.push(Page::new("remote".into(), detail));
    assert!(session.back());
    let restored = session.pages.last().unwrap();
    assert_eq!(restored.view.id(), "form");
    assert_eq!(restored.values["query"], "один\nдва");
    assert_eq!(restored.selected, 1);
    assert!(session.back());
    assert!(!session.back());
}

#[test]
fn merging_updates_by_source_and_id_without_losing_selection() {
    let mut page = SearchPage {
        generation: 7,
        ..Default::default()
    };
    page.merge("a", batch(7, [(1, 0.8), (2, 0.5)]));
    page.selected = 1;
    page.merge("b", batch(7, [(2, 3.0)]));
    assert_eq!(page.results.len(), 3);
    assert_eq!(page.results[0].item.score, 1.0);
    assert_eq!(page.selected, 2);
    page.merge("a", batch(7, [(2, 0.9), (3, f32::NAN), (4, -1.0)]));
    assert_eq!(page.results.len(), 5);
    assert_eq!(page.selected, 1);
    assert_eq!(page.results[1].plugin, "a");
    assert_eq!(page.results[1].item.id, "2");
    assert_eq!(page.results[1].item.score, 0.9);
    assert_eq!(page.results[3].item.score, 0.0);
    assert_eq!(page.results[4].item.score, 0.0);
    page.merge("a", batch(6, [(2, 0.1)]));
    assert_eq!(page.results[1].item.score, 0.9);
}

#[test]
fn cross_provider_limit_keeps_the_highest_ranked_hits() {
    let mut page = SearchPage::default();
    page.merge("a", batch(0, (0..LIMIT).map(|id| (id, 0.5))));
    page.merge("b", batch(0, (0..LIMIT).map(|id| (id, 0.9))));
    assert_eq!(page.results.len(), LIMIT);
    assert!(page.results.iter().all(|hit| hit.plugin == "b"));
    assert_eq!(page.selected, 0);
}
