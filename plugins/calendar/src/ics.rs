use crate::conference;
use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use ruri_plugin_sdk::{RpcError, tr};
use url::Url;

pub(super) const MAX_EVENTS: usize = 4096;

#[derive(Clone, Debug)]
pub(super) struct Event {
    pub start: Timestamp,
    pub end: Timestamp,
    pub all_day: bool,
    pub name: String,
    pub location: String,
    pub link: Option<Url>,
}

#[derive(Default)]
struct Pending {
    start: Option<(Timestamp, Option<Date>)>,
    end: Option<Option<Timestamp>>,
    name: String,
    location: String,
    link: Option<Url>,
    cancelled: bool,
}

fn timestamp(key: &str, value: &str, local: &TimeZone) -> Option<(Timestamp, Option<Date>)> {
    if value.len() == 8 {
        let date = Date::strptime("%Y%m%d", value).ok()?;
        return Some((date.to_zoned(local.clone()).ok()?.timestamp(), Some(date)));
    }
    let raw = value.strip_suffix('Z').unwrap_or(value);
    if raw.len() != 15 {
        return None;
    }
    let time = DateTime::strptime("%Y%m%dT%H%M%S", raw).ok()?;
    let tzid = key
        .split(';')
        .filter_map(|s| s.split_once('='))
        .find(|(k, _)| k.eq_ignore_ascii_case("TZID"));
    let zone = if value.ends_with('Z') {
        TimeZone::UTC
    } else if let Some((_, name)) = tzid {
        let name = zone_name(name.trim_matches('"'));
        if name.len() > 96 || name.starts_with('/') || name.contains(['.', '\\']) {
            return None;
        }
        TimeZone::get(name).ok()?
    } else {
        local.clone()
    };
    Some((zone.to_timestamp(time).ok()?, None))
}

// Outlook exports Windows time zone keys. Jiff's system-zone mapping is private.
fn zone_name(name: &str) -> &str {
    match name {
        "Kaliningrad Standard Time" => "Europe/Kaliningrad",
        "Russian Standard Time" => "Europe/Moscow",
        "Russia Time Zone 3" => "Europe/Samara",
        "Ekaterinburg Standard Time" => "Asia/Yekaterinburg",
        "Omsk Standard Time" => "Asia/Omsk",
        "North Asia Standard Time" => "Asia/Krasnoyarsk",
        "North Asia East Standard Time" => "Asia/Irkutsk",
        "Yakutsk Standard Time" => "Asia/Yakutsk",
        "Vladivostok Standard Time" => "Asia/Vladivostok",
        "Magadan Standard Time" => "Asia/Magadan",
        "Russia Time Zone 11" => "Asia/Kamchatka",
        "GMT Standard Time" => "Europe/London",
        "W. Europe Standard Time" => "Europe/Berlin",
        "Eastern Standard Time" => "America/New_York",
        "Central Standard Time" => "America/Chicago",
        "Mountain Standard Time" => "America/Denver",
        "Pacific Standard Time" => "America/Los_Angeles",
        _ => name,
    }
}

fn display(text: &str) -> String {
    let mut chars = text.chars();
    let mut result = String::new();
    while let Some(mut c) = chars.next() {
        if c == '\\' {
            c = match chars.next() {
                Some('N' | 'n') => ' ',
                Some(other) => other,
                None => break,
            };
        }
        if !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
            result.push(c);
        }
        if result.len() >= 512 {
            break;
        }
    }
    result
}

impl Pending {
    fn property(&mut self, key: &str, value: &str, local: &TimeZone) {
        let name = key
            .split(';')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        match name.as_str() {
            "STATUS" => self.cancelled |= value.eq_ignore_ascii_case("CANCELLED"),
            "DTSTART" => self.start = timestamp(key, value, local),
            "DTEND" => self.end = Some(timestamp(key, value, local).map(|t| t.0)),
            "SUMMARY" => self.name = display(value),
            "LOCATION"
            | "DESCRIPTION"
            | "URL"
            | "CONFERENCE"
            | "X-GOOGLE-CONFERENCE"
            | "X-MICROSOFT-SKYPETEAMSMEETINGURL" => {
                if name == "LOCATION" {
                    self.location = display(value);
                }
                if self.link.is_none() {
                    self.link = conference::extract(&value.replace("\\n", " "));
                }
            }
            _ => {}
        }
    }

    fn finish(self, local: &TimeZone) -> Option<Event> {
        let (start, day) = self.start?;
        let end = match (self.end, day) {
            (Some(end), _) => end?,
            (None, Some(d)) => d.tomorrow().ok()?.to_zoned(local.clone()).ok()?.timestamp(),
            _ => start,
        };
        if self.cancelled || end < start {
            return None;
        }
        Some(Event {
            start,
            end,
            all_day: day.is_some(),
            name: if self.name.trim().is_empty() {
                tr("Untitled event", "Событие без названия").into()
            } else {
                self.name
            },
            location: self.location,
            link: self.link,
        })
    }
}

pub(super) fn parse(text: &str, local: &TimeZone) -> Result<Vec<Event>, RpcError> {
    let invalid = || {
        RpcError::new(tr(
            "Invalid or oversized iCalendar data",
            "Некорректные данные iCalendar или превышен лимит размера",
        ))
    };
    let mut lines = text.trim_start_matches('\u{feff}').lines().peekable();
    if !lines
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("BEGIN:VCALENDAR"))
    {
        return Err(invalid());
    }
    let mut events = Vec::new();
    let mut event = None;
    let mut depth = 0_usize;
    while let Some(line) = lines.next() {
        let mut line = line.to_owned();
        while let Some(next) = lines.next_if(|s| s.starts_with([' ', '\t'])) {
            line.push_str(&next[1..]);
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if key.eq_ignore_ascii_case("BEGIN") {
            if depth == 0 && value.eq_ignore_ascii_case("VEVENT") {
                event = Some(Pending::default());
            }
            depth += 1;
        } else if key.eq_ignore_ascii_case("END") {
            if depth == 0 && value.eq_ignore_ascii_case("VCALENDAR") {
                return Ok(events);
            }
            depth = depth.checked_sub(1).ok_or_else(invalid)?;
            if depth == 0
                && value.eq_ignore_ascii_case("VEVENT")
                && let Some(item) = event.take().and_then(|v| v.finish(local))
            {
                if events.len() == MAX_EVENTS {
                    return Err(invalid());
                }
                events.push(item);
            }
        } else if depth == 0 && line.eq_ignore_ascii_case("METHOD:CANCEL") {
            return Ok(vec![]);
        } else if depth == 1
            && let Some(event) = &mut event
        {
            event.property(key, value, local);
        }
    }
    Err(invalid())
}
