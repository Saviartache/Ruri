use crate::{Schedule, actions};
use jiff::Timestamp;
use ruri_plugin_sdk::{Language, language, tr};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_YESNO, MessageBoxW,
};

fn confirm(name: &str, host: &str) -> bool {
    let title = tr("Ruri · Meeting starting", "Ruri · Встреча начинается");
    let question = match language() {
        Language::En => format!("Open this meeting on {host}?"),
        Language::Ru => format!("Открыть встречу на {host}?"),
    };
    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    let text: Vec<u16> = format!("{name}\n\n{question}")
        .encode_utf16()
        .chain([0])
        .collect();
    // SAFETY: Both strings are live and NUL-terminated until the user dismisses the prompt.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
        ) == IDYES
    }
}

fn due(schedule: &Mutex<Schedule>, last: i64) -> Option<(i64, String, String, String)> {
    let mut schedule = schedule.lock().ok()?;
    schedule.refresh().ok()?;
    let now = Timestamp::now().as_second();
    let (index, event) = schedule.upcoming(now, true).find(|(_, e)| {
        let start = e.start.as_second();
        !e.all_day && start > last && (0..60).contains(&(now - start))
    })?;
    let host = event.link.as_ref()?.host_str()?.to_owned();
    Some((
        event.start.as_second(),
        schedule.id(index),
        event.name.clone(),
        host,
    ))
}

pub(super) async fn run(schedule: Arc<Mutex<Schedule>>) {
    let mut last = i64::MIN;
    loop {
        let data = schedule.clone();
        if let Ok(Some((start, id, name, host))) =
            tokio::task::spawn_blocking(move || due(&data, last)).await
        {
            last = start;
            if let Ok(true) = tokio::task::spawn_blocking(move || confirm(&name, &host)).await {
                let data = schedule.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    let mut data = data.lock().ok()?;
                    data.refresh().ok()?;
                    let event = data.resolve(&id).ok()?;
                    if Timestamp::now().as_second() <= event.end.as_second().max(start + 60) {
                        actions::open(event.link.as_ref()?.as_str()).ok()?;
                    }
                    Some(())
                })
                .await;
            }
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
}
