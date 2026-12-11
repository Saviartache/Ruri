use super::{Path, installation_root};

#[test]
fn selects_resources_only_inside_an_app_bundle() {
    for (binary, root) in [
        (
            "/Applications/Ruri.app/Contents/MacOS/ruri",
            "/Applications/Ruri.app/Contents/Resources",
        ),
        (
            "/Applications/Standalone/Contents/MacOS/ruri",
            "/Applications/Standalone/Contents/MacOS",
        ),
        ("/Applications/Ruri.app/ruri", "/Applications/Ruri.app"),
        ("/build/debug/ruri", "/build/debug"),
    ] {
        assert_eq!(
            installation_root(Path::new(binary)).unwrap(),
            Path::new(root)
        );
    }
}
