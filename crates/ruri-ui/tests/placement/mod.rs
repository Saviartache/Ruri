use super::centered;
use crate::{App, Config, Control};

#[test]
fn both_window_sizes_keep_the_same_monitor_center() {
    let mut app = App::new(Default::default(), Config::default(), Vec::new());
    let _ = app.control(Control::Show);
    let search = app.size();
    let _ = app.control(Control::Settings);
    let settings = app.size();
    assert!(settings.width > search.width && settings.height > search.height);
    let _ = app.back();
    assert_eq!(app.size(), search);
    for (x, y, width, height) in [(0., 0., 1920., 1080.), (-2560., -720., 2560., 1440.)] {
        for scale in [1.0, 1.25, 1.5] {
            for size in [search, settings] {
                let w = f64::from(size.width) * scale;
                let h = f64::from(size.height) * scale;
                assert_eq!(centered(x, width, w) + w / 2., x + width / 2.);
                assert_eq!(centered(y, height, h) + h / 2., y + height / 2.);
            }
        }
    }
}

#[test]
fn small_screen_keeps_the_leading_edge_visible() {
    assert_eq!(centered(-480., 480., 850.), -480.);
}
