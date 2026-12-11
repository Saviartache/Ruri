use super::*;

fn app(name: &str, pid: u32) -> Target {
    Target {
        path: name.into(),
        pid,
        started: 100,
        #[cfg(target_os = "linux")]
        window: 10,
    }
}

#[test]
fn observes_only_selected_apps_and_forgets_closed_targets() {
    let delay = Duration::from_secs(300);
    let start = Instant::now();
    let other = app("Other", 23);
    let mut watch = Watch {
        path: "Notes".into(),
        last: None,
    };
    assert_eq!(watch.sample(&other, start, delay), None);
    assert_eq!(watch.sample(&app("Notes", 4), start, delay), None);
    let next = start + delay;
    let reopened = app("Notes", 25);
    assert_eq!(watch.sample(&reopened, next, delay), None);
    assert_eq!(watch.sample(&other, next, delay), None);
    assert_eq!(watch.sample(&other, next + delay, delay), Some(reopened));
    assert_eq!(watch.sample(&other, next + delay * 2, delay), None);
}
