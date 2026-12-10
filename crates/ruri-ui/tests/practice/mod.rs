use super::*;
use std::time::Duration;

#[test]
fn speed_counts_unicode_and_corrections_keep_error_history() {
    let start = Instant::now();
    let mut p = Practice::new(vec!["ёж".into(), "next".into()]);
    p.update(Change::Type('ё'), start);
    p.update(Change::Type('з'), start);
    p.update(Change::Delete, start);
    p.update(Change::Type('ж'), start + Duration::from_secs(2));
    assert_eq!(p.typed, [true, true]);
    assert_eq!((p.attempts, p.errors, p.wpm), (3, 1, 6));
    p.update(Change::Next, start);
    assert_eq!((p.index, p.attempts, p.errors, p.wpm), (1, 0, 0, 0));
    p.update(Change::Restart, start);
    assert_eq!(p.index, 1);
}
