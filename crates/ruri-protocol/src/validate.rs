use crate::{Action, Field, Kind, Outcome, Response, SearchResult, View, manifest::unique};

impl Field {
    pub(crate) fn valid_default(&self) -> bool {
        if self.default.is_empty() {
            return true;
        }
        match &self.kind {
            Kind::Select(options) => options.contains(&self.default),
            Kind::Checkbox | Kind::Toggle => matches!(self.default.as_str(), "true" | "false"),
            Kind::Number => self.default.parse::<f64>().is_ok_and(f64::is_finite),
            _ => true,
        }
    }

    pub(crate) fn valid(&self) -> bool {
        (1..=256).contains(&self.title.len())
            && self.default.len() <= 65536
            && match &self.kind {
                Kind::Select(items) => {
                    (1..=256).contains(&items.len())
                        && items.iter().all(|v| (1..=512).contains(&v.len()))
                }
                Kind::Password => self.default.is_empty() && !self.on_change,
                _ => true,
            }
    }
}

fn actions(list: &[Action]) -> bool {
    list.len() <= 16
        && unique(list.iter().map(|a| a.id.as_str()))
        && list.iter().all(|a| (1..=256).contains(&a.title.len()))
}

fn items(list: &[SearchResult]) -> bool {
    list.len() <= 100
        && list.iter().all(|i| {
            (1..=8192).contains(&i.id.len())
                && (1..=8192).contains(&i.title.len())
                && i.score.is_finite()
                && actions(&i.actions)
        })
}

impl View {
    /// Persistent identity shared by page and event calls.
    pub fn id(&self) -> &str {
        match self {
            Self::Form { id, .. }
            | Self::Table { id, .. }
            | Self::List { id, .. }
            | Self::Detail { id, .. } => id,
        }
    }

    fn valid(&self) -> bool {
        if !(1..=256).contains(&self.id().len()) {
            return false;
        }
        match self {
            Self::List { items: list, .. } => items(list),
            Self::Detail {
                actions: a, fields, ..
            } => fields.len() <= 128 && actions(a),
            Self::Form {
                actions: a, fields, ..
            } => {
                fields.len() <= 32
                    && fields.iter().all(Field::valid)
                    && unique(fields.iter().map(|f| f.id.as_str()))
                    && actions(a)
            }
            Self::Table {
                actions: a,
                columns,
                rows,
                ..
            } => {
                (1..=32).contains(&columns.len())
                    && rows.len() <= 100
                    && rows.iter().all(|r| r.cells.len() == columns.len())
                    && actions(a)
            }
        }
    }
}

impl Response {
    /// Bound render work independently of transport size.
    pub fn validate(&self) -> Result<(), String> {
        let valid = match self {
            Self::Success {
                result: Outcome::Practice(lines),
                ..
            } => {
                (1..=64).contains(&lines.len())
                    && lines.iter().all(|line| {
                        (1..=200).contains(&line.chars().count())
                            && !line.contains(char::is_control)
                    })
            }
            Self::Results(batch) => items(&batch.results),
            Self::Success {
                result: Outcome::PushView(v) | Outcome::ReplaceView(v) | Outcome::UpdateView(v),
                ..
            } => v.valid(),
            Self::Progress { message, .. }
            | Self::Success {
                result: Outcome::Notification(message) | Outcome::RefreshSearch(message),
                ..
            } => message.len() <= 2048,
            Self::Failure { error, .. } => error.message.len() <= 2048,
            _ => true,
        };
        valid.then_some(()).ok_or("invalid plugin data".into())
    }
}
