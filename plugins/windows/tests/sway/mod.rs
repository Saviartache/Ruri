use super::*;
use serde_json::json;

fn output(id: u64, apps: &[&str]) -> Value {
    let rect = json!({"x": -300, "y": 10, "width": 300, "height": 200});
    let nodes: Vec<_> = apps
        .iter()
        .enumerate()
        .map(|(i, name)| json!({"id": i + 1, "app_id": name, "rect": rect, "visible": true}))
        .collect();
    json!({
        "type": "output", "id": id, "rect": rect,
        "nodes": [{
            "type": "workspace", "id": 50, "focus": [3, 2, 1], "nodes": nodes,
            "rect": {"x": -300, "y": 30, "width": 300, "height": 180}
        }]
    })
}

#[test]
fn follows_focus_order_and_excludes_the_launcher() {
    let root = json!({"nodes": [output(8, &["first", "editor", "ruri"])]});
    let (tree, screens) = Tree::parse(&root, true).unwrap();
    assert_eq!(screens[0].area.y, 30);
    assert_eq!(tree.active, Some(2));
    assert_eq!(tree.clients[0].name, "editor");
    assert_eq!(tree.clients.len(), 2);
}

#[test]
fn empty_active_workspace_never_targets_a_different_display() {
    let root = json!({
        "nodes": [output(8, &["other"]), output(9, &["ruri"])], "focus": [9, 8]
    });
    let (tree, screens) = Tree::parse(&root, false).unwrap();
    assert_eq!(screens[0].area.y, 10);
    assert_eq!(tree.active, None);
    assert_eq!(tree.clients.len(), 1);
}
