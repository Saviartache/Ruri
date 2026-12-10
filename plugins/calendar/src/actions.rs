use crate::ics::Event;
use crate::schedule::Schedule;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use ruri_plugin_sdk::{
    Action, HostOperation, Icon, Invocation, Outcome, RpcError, Search, SearchResult, Value, View,
    tr,
};

pub(super) fn open(url: &str) -> Result<Outcome, RpcError> {
    open::that(url).map_err(|_| {
        RpcError::new(tr(
            "Cannot open the default browser",
            "Не удалось открыть браузер по умолчанию",
        ))
    })?;
    Ok(Outcome::Notification(
        tr("Opened in browser", "Открыто в браузере").into(),
    ))
}

impl Event {
    fn when(&self, zone: &TimeZone) -> String {
        let start = self.start.to_zoned(zone.clone());
        if self.all_day {
            return format!(
                "{} · {}",
                start.strftime("%d.%m.%Y"),
                tr("All day", "Весь день")
            );
        }
        let end = self.end.to_zoned(zone.clone());
        let mut label = start.strftime("%d.%m.%Y %H:%M").to_string();
        if self.end != self.start {
            let format = if start.date() == end.date() {
                "%H:%M"
            } else {
                "%d.%m.%Y %H:%M"
            };
            label.push_str(&format!(" – {}", end.strftime(format)));
        }
        label
    }

    fn actions(&self) -> Vec<Action> {
        let mut actions = Vec::new();
        if let Some(link) = &self.link {
            actions.push(Action {
                id: "join".into(),
                title: format!(
                    "{} {}",
                    tr("Join via", "Подключиться через"),
                    link.host_str().unwrap_or_default()
                ),
                confirm: true,
            });
            actions.push(Action::new(
                "copy",
                tr("Copy meeting link", "Копировать ссылку на встречу"),
            ));
        }
        actions.push(Action::new(
            "open",
            tr("Open calendar", "Открыть календарь"),
        ));
        actions
    }

    fn details(&self, id: String, zone: &TimeZone) -> Outcome {
        let mut fields = vec![(tr("When", "Когда").into(), Value::Text(self.when(zone)))];
        if !self.location.is_empty() {
            fields.push((
                tr("Location", "Место").into(),
                Value::Text(self.location.clone()),
            ));
        }
        if let Some(host) = self.link.as_ref().and_then(|u| u.host_str()) {
            fields.push((
                tr("Conference", "Конференция").into(),
                Value::Text(host.into()),
            ));
        }
        Outcome::PushView(View::Detail {
            id,
            title: self.name.clone(),
            fields,
            actions: self.actions(),
        })
    }
}

impl Schedule {
    pub fn search(&mut self, search: Search) -> Result<Vec<SearchResult>, RpcError> {
        self.refresh()?;
        let term = search.query.to_lowercase();
        let meetings = search.context.as_deref() == Some("meetings");
        let now = Timestamp::now().as_second();
        Ok(self
            .upcoming(now, meetings)
            .filter(|(_, event)| {
                term.is_empty()
                    || event.name.to_lowercase().contains(&term)
                    || event.location.to_lowercase().contains(&term)
                    || event.when(&self.zone).to_lowercase().contains(&term)
            })
            .take(search.limit.min(50))
            .enumerate()
            .map(|(rank, (index, event))| {
                let mut actions = event.actions();
                actions.insert(
                    0,
                    Action::new("details", tr("View event", "Открыть событие")),
                );
                let mut subtitle = event.when(&self.zone);
                if let Some(host) = event.link.as_ref().and_then(|url| url.host_str()) {
                    subtitle.push_str(&format!(" · {host}"));
                }
                SearchResult {
                    id: self.id(index),
                    title: event.name.clone(),
                    subtitle,
                    icon: Icon::Document,
                    score: 0.99 - rank as f32 * 0.005,
                    actions,
                    metadata: None,
                    group: Some(tr("Calendar", "Календарь").into()),
                }
            })
            .collect())
    }

    pub fn invoke(&mut self, call: Invocation) -> Result<Outcome, RpcError> {
        if call.action_id == "open" {
            return open(self.calendar());
        }
        self.refresh()?;
        if call.action_id == "next" {
            let now = Timestamp::now().as_second();
            let (index, event) = self
                .upcoming(now, true)
                .find(|(_, e)| e.end.as_second() >= now)
                .ok_or_else(|| RpcError::new(tr("No upcoming meetings", "Ближайших встреч нет")))?;
            return Ok(event.details(self.id(index), &self.zone));
        }
        let id = call.result_id.or(call.view_id).unwrap_or_default();
        let event = self.resolve(&id)?;
        if call.action_id == "details" {
            return Ok(event.details(id, &self.zone));
        }
        let link = event
            .link
            .as_ref()
            .ok_or_else(|| RpcError::new(tr("Missing meeting link", "Нет ссылки на встречу")))?;
        match call.action_id.as_str() {
            "join" => open(link.as_str()),
            "copy" => Ok(Outcome::HostOperation(HostOperation::Copy(
                link.to_string(),
            ))),
            _ => Err(RpcError::new(tr(
                "Unknown calendar action",
                "Неизвестное действие календаря",
            ))),
        }
    }
}
