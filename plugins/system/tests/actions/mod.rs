use super::*;
use ruri_plugin_sdk::{Invocation, Manifest, Mode};

#[test]
fn sensitive_commands_always_request_confirmation() {
    let manifest: Manifest = serde_json::from_str(include_str!("../../manifest.json")).unwrap();
    assert!(manifest.commands.iter().all(|c| c.mode == Mode::Action));
    for id in ["logout", "empty", "eject"] {
        assert!(manifest.commands.iter().any(|c| c.id == id));
        let call = Invocation {
            action_id: id.into(),
            ..Invocation::default()
        };
        assert!(matches!(
            execute(Method::CommandExecute(call.clone())).unwrap(),
            Outcome::RequestConfirmation { action_id, .. } if action_id == id
        ));
        assert!(execute(Method::ViewEvent(call)).is_err());
    }
}
