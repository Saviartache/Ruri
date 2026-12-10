//! Search routing and bounded navigation state. No native widget handles.
use crate::Plugin;
use ruri_protocol::{Action, Batch, Icon, Mode, SearchResult, Settings, View};
use std::collections::BTreeSet;

/// Visible result cap across providers and host catalogue entries.
pub const LIMIT: usize = 50;

/// A selection made by the user, independent of the current text.
#[derive(Clone, Debug)]
pub struct Scope {
    pub plugin: String,
    pub title: String,
    pub command: Option<String>,
}

/// The host, never a provider, assigns catalogue behavior and source identity.
#[derive(Clone, Debug)]
pub struct Hit {
    pub plugin: String,
    pub item: SearchResult,
    pub command: Option<Mode>,
}

/// The current request's effective query and providers.
#[derive(Debug, Default)]
pub struct Route {
    pub query: String,
    pub plugins: BTreeSet<String>,
}

/// One search, optionally inside a plugin-specific context.
#[derive(Default, Debug)]
pub struct SearchPage {
    pub query: String,
    pub scope: Option<Scope>,
    pub results: Vec<Hit>,
    pub selected: usize,
    pub generation: u64,
}

impl SearchPage {
    /// Resolve explicit prefixes first. Ambiguity never broadcasts the trailing text.
    pub fn route(&mut self, plugins: &[Plugin], id: u64) -> Result<Route, String> {
        self.generation = id;
        self.results.clear();
        self.selected = 0;
        let query = self.query.trim();
        let mut route = Route {
            query: query.into(),
            ..Route::default()
        };
        let active = || plugins.iter().filter(|p| p.enabled);
        if let Some(scope) = &self.scope {
            if !active().any(|p| p.manifest.id == scope.plugin) {
                return Err("The selected plugin is unavailable. Go back to search.".into());
            }
            route.plugins.insert(scope.plugin.clone());
            return Ok(route);
        }
        let (prefix, rest) = query.split_once(char::is_whitespace).unwrap_or((query, ""));
        let mut aliases = active().filter(|p| {
            p.manifest
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(prefix))
        });
        if let Some(p) = aliases.next() {
            if aliases.next().is_some() {
                return Err("Ambiguous alias. Select a plugin by name.".into());
            }
            route.plugins.insert(p.manifest.id.clone());
            route.query = rest.trim_start().into();
            if route.query.is_empty() {
                catalogue(&mut self.results, p, "");
            } else {
                catalogue(&mut self.results, p, &query.to_lowercase());
            }
        } else {
            let term = query.to_lowercase();
            for p in active() {
                catalogue(&mut self.results, p, &term);
                if p.global && !term.is_empty() {
                    route.plugins.insert(p.manifest.id.clone());
                }
            }
        }
        self.results.truncate(LIMIT);
        Ok(route)
    }

    /// Merge a single provider batch, preserving identity rather than row number.
    pub fn merge(&mut self, source: &str, batch: Batch) {
        if self.generation != batch.query_id {
            return;
        }
        let key = self
            .results
            .get(self.selected)
            .map(|r| (r.plugin.clone(), r.item.id.clone(), r.command));
        for mut item in batch.results.into_iter().take(LIMIT) {
            item.score = if item.score.is_finite() {
                item.score.clamp(0.0, 1.0)
            } else {
                0.0
            };
            if let Some(old) = self
                .results
                .iter_mut()
                .find(|r| r.command.is_none() && r.plugin == source && r.item.id == item.id)
            {
                old.item = item;
            } else {
                self.results.push(Hit {
                    plugin: source.into(),
                    item,
                    command: None,
                });
            }
        }
        self.results.sort_unstable_by(|a, b| {
            b.item
                .score
                .total_cmp(&a.item.score)
                .then_with(|| a.plugin.cmp(&b.plugin))
                .then_with(|| a.item.id.cmp(&b.item.id))
        });
        self.results.truncate(LIMIT);
        self.selected = key
            .and_then(|(p, id, command)| {
                self.results
                    .iter()
                    .position(|r| p == r.plugin && id == r.item.id && command == r.command)
            })
            .unwrap_or_default();
    }
}

fn catalogue(hits: &mut Vec<Hit>, plugin: &Plugin, term: &str) {
    let m = &plugin.manifest;
    let mut add = |id: &str, title: &str, subtitle: &str, mode: Mode, icon: Icon| {
        if hits.len() == LIMIT {
            return;
        }
        hits.push(Hit {
            plugin: m.id.clone(),
            item: SearchResult {
                id: id.into(),
                title: title.into(),
                subtitle: subtitle.into(),
                icon,
                score: 1.0,
                actions: vec![Action::new(
                    id,
                    if mode == Mode::Search {
                        "Search"
                    } else {
                        "Run"
                    },
                )],
                metadata: None,
                group: None,
            },
            command: Some(mode),
        });
    };
    if m.name.to_lowercase().contains(term) || m.id.to_lowercase().contains(term) {
        add("", &m.name, &m.description, Mode::Search, Icon::Plugin);
    }
    for c in &m.commands {
        if c.title.to_lowercase().contains(term) || c.id.to_lowercase().contains(term) {
            add(&c.id, &c.title, &c.description, c.mode, Icon::Command);
        }
    }
}

/// Bounded, page-local values survive forward navigation and are dropped on Back.
#[derive(Debug)]
pub struct Page {
    pub plugin: String,
    pub view: View,
    pub values: Settings,
    pub selected: usize,
    pub column: usize,
}

impl Page {
    /// Initialize values from the provider's declarative defaults.
    pub fn new(plugin: String, view: View) -> Self {
        let mut values = Settings::new();
        if let View::Form { fields, .. } = &view {
            for f in fields {
                values.insert(f.id.clone(), f.default.clone());
            }
        }
        Self {
            plugin,
            view,
            values,
            selected: 0,
            column: 0,
        }
    }
}

/// A single search session with one optional scope and a bounded view stack.
#[derive(Default)]
pub struct Session {
    pub search: SearchPage,
    previous: Option<SearchPage>,
    pub pages: Vec<Page>,
}

impl Session {
    /// Enter a named search command without requiring subsequent prefixes.
    pub fn enter(&mut self, scope: Scope) {
        self.previous = Some(std::mem::take(&mut self.search));
        self.search.scope = Some(scope);
    }

    /// Return false at the global root so the shell can hide the window.
    pub fn back(&mut self) -> bool {
        if self.pages.pop().is_some() {
            return true;
        }
        if let Some(previous) = self.previous.take() {
            self.search = previous;
            return true;
        }
        false
    }
}
