use super::*;
use ruri_plugin_sdk::Manifest;

const SCREEN: Rect = Rect {
    x: -1921,
    y: -35,
    w: 1921,
    h: 1081,
};

#[test]
fn all_snap_commands_handle_negative_origins_and_odd_sizes() {
    let m: Manifest = serde_json::from_str(include_str!("../../manifest.json")).unwrap();
    let options = Options::from_settings(&Settings::new());
    assert!(options.taskbar);
    for command in m.commands {
        let id = command.id.as_str();
        if matches!(
            id,
            "saved"
                | "capture"
                | "layout"
                | "create"
                | "import"
                | "export"
                | "move"
                | "resize"
                | "minimize"
                | "minimize_display"
                | "restore"
                | "maximize"
                | "fullscreen"
                | "next_display"
                | "previous_display"
        ) {
            continue;
        }
        let r = options
            .place(id, SCREEN, SCREEN)
            .unwrap_or_else(|| panic!("{id}"));
        assert!(r.x >= SCREEN.x && r.y >= SCREEN.y && r.w > 0 && r.h > 0);
        assert!(r.x + r.w <= 0 && r.y + r.h <= SCREEN.y + SCREEN.h);
    }
}

#[test]
fn display_conversion_clamps_oversized_windows() {
    let target = Rect {
        x: 40,
        y: 0,
        w: 1080,
        h: 1920,
    };
    assert_eq!(SCREEN.project(SCREEN, target), target);
    assert_eq!(SCREEN.fit(target).w, target.w);
}

#[test]
fn adjacent_columns_align_with_exact_gaps_and_cycle_predictably() {
    let options = Options::from_settings(&Settings::new());
    let place = |id, current| options.place(id, SCREEN, current).unwrap();
    let left = place("left_half", SCREEN);
    let right = place("right_half", SCREEN);
    assert_eq!(left.x, SCREEN.x + 4);
    assert_eq!(right.x - left.x - left.w, 4);
    assert_eq!(right.x + right.w, -4);
    let larger = place("left_half", left);
    assert_eq!(larger, place("first_two_thirds", SCREEN));
    let smaller = place("left_half", larger);
    assert_eq!(smaller, place("first_third", SCREEN));
    assert_eq!(place("left_half", smaller), left);
}
