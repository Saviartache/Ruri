use crate::plugin::Windows;
use ruri_plugin_sdk::{Invocation, Method, Outcome, Plugin, View};

#[tokio::test]
async fn editing_commands_requires_no_running_window_manager_or_permissions() {
    let plugin = Windows::default();
    for action in ["create", "import", "capture"] {
        let method = Method::CommandExecute(Invocation {
            action_id: action.into(),
            ..Invocation::default()
        });
        assert!(matches!(
            plugin.invoke(method).await.unwrap(),
            Outcome::PushView(View::Form { id, .. }) if id == action
        ));
    }
}
