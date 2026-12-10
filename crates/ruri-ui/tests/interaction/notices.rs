use super::*;
use iced::advanced::subscription::into_recipes;
use iced::futures::{FutureExt, StreamExt, stream};
use std::time::Duration;

fn next_notice(app: &App) -> iced::futures::stream::BoxStream<'static, Message> {
    into_recipes(app.notice.expiry())
        .pop()
        .unwrap()
        .stream(stream::empty().boxed())
}

#[tokio::test(start_paused = true)]
async fn only_the_current_notice_expires_after_five_seconds() {
    let mut app = app();
    let _ = app.control(Control::Show);
    let idle = app.subscription().units();
    app.notice.show(NeonStatus::Info, "Working");
    assert_eq!(app.subscription().units(), idle + 1);
    let mut timer = next_notice(&app);
    assert!(timer.next().now_or_never().is_none());
    tokio::time::advance(Duration::from_millis(4999)).await;
    assert!(timer.next().now_or_never().is_none());
    tokio::time::advance(Duration::from_millis(1)).await;
    let expired = timer.next().now_or_never().unwrap().unwrap();

    app.notice.show(NeonStatus::Info, "Working");
    let _ = app.update(expired);
    assert!(app.notice.current.is_some());
    let mut timer = next_notice(&app);
    let _ = app.update(timer.next().await.unwrap());
    assert!(app.notice.current.is_none());
    assert_eq!(app.subscription().units(), idle);
}

#[test]
fn dismissing_an_error_restores_search_without_dispatching_another_query() {
    let mut app = app();
    let _ = app.control(Control::Show);
    let _ = app.query("отчёт".into());
    let id = app.next_id;
    let _ = app.update(Message::OpenedPath(Err("File unavailable".into())));
    assert_eq!(
        app.notice.current.as_ref().unwrap().status,
        NeonStatus::Error
    );
    assert!(app.update(Message::DismissNotice).units() > 0);
    assert!(app.notice.current.is_none());
    assert_eq!(app.session.search.query, "отчёт");
    assert_eq!(app.next_id, id);
    app.notice.show(NeonStatus::Warning, "Check folders");
    let _ = app.update(Message::Query("отчёт.pdf".into()));
    assert!(app.notice.current.is_none());
    assert_eq!(app.session.search.query, "отчёт.pdf");
}

#[test]
fn hidden_windows_do_not_start_timers_or_replay_dismissed_notices() {
    let mut app = app();
    let idle = app.subscription().units();
    app.notice.show(NeonStatus::Warning, "Check settings");
    assert_eq!(app.subscription().units(), idle);
    let _ = app.control(Control::Show);
    assert_eq!(app.subscription().units(), idle + 1);
    let _ = app.control(Control::Hide);
    let _ = app.control(Control::Show);
    assert!(app.notice.current.is_none());
    assert_eq!(app.subscription().units(), idle);
}

#[test]
fn successful_save_returns_to_search_with_a_success_notice() {
    let mut app = app();
    app.open_preferences();
    let _ = app.update(Message::Saved(Ok(())));
    assert!(app.in_search());
    let notice = app.notice.current.as_ref().unwrap();
    assert_eq!(notice.status, NeonStatus::Success);
    assert_eq!(notice.text, tr("Settings saved", "Настройки сохранены"));
}

#[test]
fn plugin_failure_replaces_progress_and_ignores_late_updates() {
    let mut app = app();
    app.invoke(
        "files".into(),
        Method::CommandExecute(Invocation {
            action_id: "reindex".into(),
            ..Invocation::default()
        }),
    );
    let id = app.next_id;
    let reply = |response| Event::Message {
        plugin: "files".into(),
        response,
    };
    let progress = Response::Progress {
        request_id: id,
        message: "Preparing".into(),
    };
    let _ = app.receive(reply(progress.clone()));
    assert_eq!(
        app.notice.current.as_ref().unwrap().status,
        NeonStatus::Info
    );
    let message = "Add folders in Files settings first";
    let _ = app.receive(reply(Response::Failure {
        id,
        error: ruri_protocol::RpcError::new(message),
    }));
    let _ = app.receive(reply(progress));
    let notice = app.notice.current.as_ref().unwrap();
    assert_eq!(notice.status, NeonStatus::Error);
    assert_eq!(notice.text, message);
}
