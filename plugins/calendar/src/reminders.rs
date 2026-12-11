use crate::{Schedule, actions};
use jiff::Timestamp;
use ruri_plugin_sdk::{Language, language, tr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn confirm(name: &str, host: &str) -> bool {
    let title = tr("Ruri · Meeting starting", "Ruri · Встреча начинается");
    let question = match language() {
        Language::En => format!("Open this meeting on {host}?"),
        Language::Ru => format!("Открыть встречу на {host}?"),
    };
    // Keep private calendar titles out of Linux process arguments.
    if cfg!(target_os = "linux") {
        dialog(title, &question)
    } else {
        dialog(title, &format!("{name}\n\n{question}"))
    }
}

#[cfg(windows)]
fn dialog(title: &str, question: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_YESNO, MessageBoxW,
    };
    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    let text: Vec<u16> = question.encode_utf16().chain([0]).collect();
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

#[cfg(target_os = "macos")]
fn dialog(title: &str, question: &str) -> bool {
    use objc2_core_foundation::{
        CFString, CFUserNotification, kCFUserNotificationAlternateResponse,
        kCFUserNotificationNoteAlertLevel,
    };
    let mut response = 0;
    // SAFETY: All CFStrings live through the synchronous call. The icon, sound,
    // localization URL and third button are optional. Only explicit Join is accepted.
    let status = unsafe {
        CFUserNotification::display_alert(
            90.0,
            kCFUserNotificationNoteAlertLevel,
            None,
            None,
            None,
            Some(&CFString::from_str(title)),
            Some(&CFString::from_str(question)),
            Some(&CFString::from_str(tr("Cancel", "Отмена"))),
            Some(&CFString::from_str(tr("Join", "Войти"))),
            None,
            &mut response,
        )
    };
    status == 0 && response == kCFUserNotificationAlternateResponse
}

#[cfg(target_os = "linux")]
pub(super) fn available() -> bool {
    use std::path::Path;
    Path::new("/usr/bin/zenity").is_file()
        || (Path::new("/usr/bin/kdialog").is_file() && Path::new("/usr/bin/timeout").is_file())
}

#[cfg(target_os = "linux")]
fn dialog(title: &str, question: &str) -> bool {
    use std::path::Path;
    use std::process::{Command, Stdio};
    let mut command = if Path::new("/usr/bin/zenity").is_file() {
        let mut cmd = Command::new("/usr/bin/zenity");
        cmd.args([
            "--question",
            "--default-cancel",
            "--no-markup",
            "--timeout=90",
        ])
        .args(["--title", title, "--text", question]);
        cmd
    } else {
        let mut cmd = Command::new("/usr/bin/timeout");
        cmd.args([
            "90",
            "/usr/bin/kdialog",
            "--title",
            title,
            "--warningyesno",
            question,
        ]);
        cmd
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

pub(super) fn due(
    schedule: &Mutex<Schedule>,
    last: i64,
    now: i64,
) -> Option<(i64, String, String, String)> {
    let mut schedule = schedule.lock().ok()?;
    schedule.refresh().ok()?;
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
            tokio::task::spawn_blocking(move || due(&data, last, Timestamp::now().as_second()))
                .await
        {
            last = start;
            if let Ok(true) = tokio::task::spawn_blocking(move || confirm(&name, &host)).await {
                let data = schedule.clone();
                let result = tokio::task::spawn_blocking(move || {
                    let mut data = data.lock().ok()?;
                    data.refresh().ok()?;
                    let event = data.resolve(&id).ok()?;
                    if Timestamp::now().as_second() <= event.end.as_second().max(start + 60) {
                        actions::open(event.link.as_ref()?.as_str()).ok()?;
                    }
                    Some(())
                })
                .await;
                if !matches!(result, Ok(Some(()))) {
                    eprintln!("Could not open the calendar meeting");
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
}
