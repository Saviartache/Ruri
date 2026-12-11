use super::*;
use serde_json::json;

#[test]
fn ejects_once_per_removable_drive_and_skips_system_mounts() {
    let disk = |rm, paths: &[&str]| json!({"type": "disk", "rm": rm, "children": [{"mountpoints": paths}]});
    let devices = json!({"blockdevices": [
        disk(false, &["/media/internal"]),
        disk(true, &["/media/a", "/media/b"]),
        disk(true, &["/run/media/user/drive"]),
        disk(true, &["/media/boot", "/"]),
        disk(true, &["/media/../etc"]),
        disk(true, &[]),
    ]});
    assert_eq!(
        removable(&devices).unwrap(),
        ["/media/a", "/run/media/user/drive"]
    );
    assert!(removable(&Value::Null).is_err());
}
