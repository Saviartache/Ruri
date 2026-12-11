use super::*;
use ruri_plugin_sdk::{Invocation, Manifest, Mode};

#[tokio::test]
async fn sensitive_commands_always_request_confirmation() {
    let manifest: Manifest = serde_json::from_str(include_str!("../../manifest.json")).unwrap();
    assert!(manifest.commands.iter().all(|c| c.mode == Mode::Action));
    for id in ["logout", "empty", "eject"] {
        assert!(manifest.commands.iter().any(|c| c.id == id));
        let call = Invocation {
            action_id: id.into(),
            ..Invocation::default()
        };
        assert!(matches!(
            execute(Method::CommandExecute(call.clone())).await.unwrap(),
            Outcome::RequestConfirmation { action_id, .. } if action_id == id
        ));
        assert!(execute(Method::ViewEvent(call)).await.is_err());
    }
}

#[tokio::test]
async fn refuses_unrecognized_actions_and_confirmation_replays_for_other_commands() {
    let unknown = Invocation {
        action_id: "invalid-action".into(),
        ..Invocation::default()
    };
    assert!(execute(Method::CommandExecute(unknown)).await.is_err());
    let replay = Invocation {
        action_id: "settings".into(),
        ..Invocation::default()
    };
    assert!(execute(Method::ActionExecute(replay)).await.is_err());
}
