//! Search routing and bounded navigation state. No native widget handles.
use crate::Plugin;
use ruri_protocol::{Action, Batch, Icon, Mode, SearchResult, Settings, View, tr};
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
    pub command: Option<String>,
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
            let Some(p) = active().find(|p| p.manifest.id == scope.plugin) else {
                return Err(tr(
                    "The selected plugin is unavailable. Go back to search.",
                    "Выбранный плагин недоступен. Вернитесь к поиску.",
                )
                .into());
            };
            if scope.command.is_none() && command_palette(p) {
                commands(&mut self.results, p, &query.to_lowercase(), usize::MAX);
                return Ok(route);
            }
            route.command.clone_from(&scope.command);
            route.plugins.insert(scope.plugin.clone());
            return Ok(route);
        }
        if let Some(prefix) = query.chars().next().filter(char::is_ascii_punctuation) {
            let mut matches = active().filter(|p| {
                p.manifest.host.inline_prefix.as_ref().is_some_and(|rule| {
                    rule.character == prefix
                        && p.settings.get(&rule.setting).is_some_and(|v| v == "true")
                })
            });
            if let Some(p) = matches.next() {
                if matches.next().is_some() {
                    return Err(tr("Ambiguous search prefix", "Префикс поиска неоднозначен").into());
                }
                route.plugins.insert(p.manifest.id.clone());
                route.query = query.trim_matches(prefix).into();
                return Ok(route);
            }
        }
        let (prefix, rest) = query.split_once(char::is_whitespace).unwrap_or((query, ""));
        let mut aliases = active().filter(|p| {
            p.manifest
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(prefix))
        });
        let alias = aliases.next();
        let mut bound = active().flat_map(|p| {
            p.manifest.commands.iter().filter_map(move |c| {
                (!c.binding.disabled
                    && !prefix.is_empty()
                    && c.binding.alias.eq_ignore_ascii_case(prefix))
                .then_some((p, c))
            })
        });
        if let Some((p, c)) = bound.next() {
            if alias.is_some() || bound.next().is_some() {
                return Err(tr("Ambiguous command alias", "Псевдоним команды неоднозначен").into());
            }
            if c.mode == Mode::Search && !rest.is_empty() {
                route.plugins.insert(p.manifest.id.clone());
                route.query = rest.trim_start().into();
                route.command = Some(c.id.clone());
            } else {
                self.results.push(command_hit(p, c));
            }
        } else if let Some(p) = alias {
            if aliases.next().is_some() {
                return Err(tr(
                    "Ambiguous alias. Select a plugin by name.",
                    "Псевдоним неоднозначен. Выберите плагин по имени.",
                )
                .into());
            }
            route.query = rest.trim_start().into();
            if !command_palette(p) {
                route.plugins.insert(p.manifest.id.clone());
            }
            let term = route.query.to_lowercase();
            plugin_row(&mut self.results, p, &term);
            commands(&mut self.results, p, &term, usize::MAX);
        } else {
            let term = query.to_lowercase();
            let compact = term.is_empty()
                && active()
                    .map(|p| p.manifest.commands.len() + 1)
                    .sum::<usize>()
                    > LIMIT;
            if compact {
                for p in active().take(LIMIT) {
                    plugin_row(&mut self.results, p, "");
                }
            }
            for p in active() {
                if self.results.len() < LIMIT {
                    if !compact {
                        plugin_row(&mut self.results, p, &term);
                    }
                    commands(&mut self.results, p, &term, LIMIT);
                }
                if p.global && !term.is_empty() && !command_palette(p) {
                    route.plugins.insert(p.manifest.id.clone());
                }
            }
        }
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

/// These plugins expose local commands without a provider search endpoint.
pub fn command_palette(p: &Plugin) -> bool {
    p.manifest.host.command_palette
}

fn plugin_row(hits: &mut Vec<Hit>, plugin: &Plugin, term: &str) {
    let m = &plugin.manifest;
    if term.is_empty() || m.name.to_lowercase().contains(term) || m.id.to_lowercase().contains(term)
    {
        hits.push(Hit {
            plugin: m.id.clone(),
            item: SearchResult {
                id: String::new(),
                title: m.name.clone(),
                subtitle: m.description.clone(),
                icon: Icon::Plugin,
                score: 1.0,
                actions: vec![Action::new("", tr("Search", "Поиск"))],
                metadata: None,
                group: None,
            },
            command: Some(Mode::Search),
        });
    }
}

fn commands(hits: &mut Vec<Hit>, plugin: &Plugin, term: &str, limit: usize) {
    for c in &plugin.manifest.commands {
        if hits.len() >= limit {
            break;
        }
        if !c.binding.disabled
            && (term.is_empty()
                || c.title.to_lowercase().contains(term)
                || c.id.to_lowercase().contains(term))
        {
            hits.push(command_hit(plugin, c));
        }
    }
}

fn command_hit(plugin: &Plugin, c: &ruri_protocol::Command) -> Hit {
    let action = if c.mode == Mode::Search {
        tr("Search", "Поиск")
    } else {
        tr("Run", "Выполнить")
    };
    Hit {
        plugin: plugin.manifest.id.clone(),
        item: SearchResult {
            id: c.id.clone(),
            title: c.title.clone(),
            subtitle: c.description.clone(),
            icon: Icon::Command,
            score: 1.0,
            actions: vec![Action::new(&c.id, action)],
            metadata: None,
            group: None,
        },
        command: Some(c.mode),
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
