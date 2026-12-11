use crate::{conference, ics};
use jiff::tz::TimeZone;

#[test]
fn links_are_bound_to_known_services_and_join_paths() {
    for bad in [
        "https://meet.google.com.example.org/abc-defg-hij",
        "https://meet.google.com@evil.example/abc-defg-hij",
        "https://example.com@meet.google.com/abc-defg-hij",
        "https://zoom.us:1234/j/123",
        "https://zoom.us/redirect?url=https://evil.example",
        "http://meet.google.com/abc-defg-hij",
        "file:///C:/test.exe",
        "javascript:alert(1)",
    ] {
        assert!(conference::extract(bad).is_none(), "{bad}");
    }
    let url = conference::extract("Join <https://us02web.zoom.us/j/123456789?pwd=test>").unwrap();
    assert_eq!(url.query(), Some("pwd=test"));
}

#[test]
fn unfolds_ical_lines_converts_zones_and_ignores_nested_alarm_details() {
    let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;TZID=Asia/Yekaterinburg:20261210T170000\r\nDTEND:20261210T130000Z\r\nSUMMARY:Созвон\\, проект\r\nDESCRIPTION:Join https://meet.google.com/abc-\r\n defg-hij\r\nBEGIN:VALARM\r\nSUMMARY:Wrong\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR";
    let events = ics::parse(ics, &TimeZone::UTC).unwrap();
    assert_eq!(events.len(), 1);
    let e = &events[0];
    assert_eq!(e.start.to_string(), "2026-12-10T12:00:00Z");
    assert_eq!(e.end.as_second() - e.start.as_second(), 3600);
    assert_eq!(e.name, "Созвон, проект");
    assert_eq!(e.link.as_ref().unwrap().path(), "/abc-defg-hij");
}

#[test]
fn calendar_dates_are_local_days_even_when_dst_changes() {
    let ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART;VALUE=DATE:20260308\nSUMMARY:Day\nEND:VEVENT\nEND:VCALENDAR";
    let zone = TimeZone::get("America/New_York").unwrap();
    let events = ics::parse(ics, &zone).unwrap();
    assert!(events[0].all_day);
    assert_eq!(
        events[0].end.as_second() - events[0].start.as_second(),
        23 * 3600
    );
}

#[test]
fn invalid_or_cancelled_events_do_not_become_meetings() {
    let text = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nSTATUS:CANCELLED\nDTSTART:20261210T100000Z\nEND:VEVENT\nBEGIN:VEVENT\nDTSTART;TZID=Unknown/Zone:20261210T120000\nEND:VEVENT\nEND:VCALENDAR";
    assert!(ics::parse(text, &TimeZone::UTC).unwrap().is_empty());
}

#[test]
fn outlook_zone_uses_the_exported_zone_instead_of_local_time() {
    let text = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART;TZID=\"Ekaterinburg Standard Time\":20261210T170000\nEND:VEVENT\nEND:VCALENDAR";
    let events = ics::parse(text, &TimeZone::UTC).unwrap();
    assert_eq!(events[0].start.to_string(), "2026-12-10T12:00:00Z");
    let fallback = match ruri_plugin_sdk::language() {
        ruri_plugin_sdk::Language::En => "Untitled event",
        ruri_plugin_sdk::Language::Ru => "Событие без названия",
    };
    assert_eq!(events[0].name, fallback);
}

#[test]
fn schedule_sorts_filters_and_reuses_ids_for_unchanged_files() {
    use crate::schedule::Schedule;
    use ruri_plugin_sdk::Settings;
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/calendar/schedule.ics");
    let mut schedule = Schedule::new(Settings::from([("sources".into(), path.into())]));
    schedule.refresh().unwrap();
    let at = "2026-12-10T13:05:00Z"
        .parse::<jiff::Timestamp>()
        .unwrap()
        .as_second();
    let (index, first) = schedule.upcoming(at, false).next().unwrap();
    assert_eq!(first.name, "Office");
    assert_eq!(schedule.upcoming(at, true).count(), 1);
    assert_eq!(schedule.upcoming(at + 301, false).count(), 1);
    let id = schedule.id(index);
    schedule.refresh().unwrap();
    assert_eq!(schedule.resolve(&id).unwrap().location, "Room 8");
    assert!(schedule.resolve("invalid").is_err());
}

#[test]
fn meeting_prompt_is_only_due_during_the_first_minute_and_once() {
    use crate::{Schedule, reminders::due};
    use ruri_plugin_sdk::Settings;
    use std::sync::Mutex;

    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/calendar/schedule.ics");
    let settings = Settings::from([("sources".into(), path.into())]);
    let schedule = Mutex::new(Schedule::new(settings));
    let at = "2026-12-10T13:30:00Z"
        .parse::<jiff::Timestamp>()
        .unwrap()
        .as_second();
    assert!(due(&schedule, 0, at - 1).is_none());
    let (start, _, name, host) = due(&schedule, 0, at).unwrap();
    assert_eq!(name, "Follow-up");
    assert_eq!(host, "meet.google.com");
    assert_eq!(start, at);
    assert!(due(&schedule, start, at + 1).is_none());
    assert!(due(&schedule, 0, at + 59).is_some());
    assert!(due(&schedule, 0, at + 60).is_none());
}
