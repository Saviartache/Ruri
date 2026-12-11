use super::*;
use ruri_plugin_sdk::{Invocation, Settings};

#[test]
fn replay_suppression_is_one_shot_and_preserves_the_paste_sequence() {
    let settings = Settings::from([("record".into(), "true".into())]);
    let mut recording = Recording {
        options: Arc::new(Options::from(&settings)),
        history: History::default(),
        dirty: false,
        replay: None,
    };
    recording.history.record("first".into(), 1);
    recording.history.record("second".into(), 2);
    for expected in ["second", "first"] {
        let request = Method::CommandExecute(Invocation {
            action_id: "next".into(),
            ..Default::default()
        });
        assert!(matches!(recording.invoke(request).unwrap(),
            Outcome::HostOperation(HostOperation::Paste(text)) if text == expected));
        assert!(recording.is_replay(expected));
        assert!(!recording.is_replay(expected));
    }
    recording.replay = Some((Instant::now(), fingerprint("first")));
    assert!(!recording.is_replay("another"));
    recording.replay = Some((
        Instant::now() - Duration::from_secs(4),
        fingerprint("first"),
    ));
    assert!(!recording.is_replay("first"));
}
