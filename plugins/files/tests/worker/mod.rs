use super::*;
use crate::query;
use std::path::Path;

#[test]
fn cancelling_queued_rebuild_keeps_loss_signal_even_with_full_queue() {
    let flags = Signals::default();
    let (tx, rx) = sync_channel(1);
    tx.try_send(Some(PathBuf::from("first"))).unwrap();
    flags.rescan.store(true, Ordering::Release);
    flags.lost_events(&tx);
    flags.cancel();
    assert!(flags.recovery.load(Ordering::Acquire));
    assert!(!flags.rescan.load(Ordering::Acquire));
    assert!(rx.try_recv().unwrap().is_some());
    assert!(rx.try_recv().is_err());
}

#[test]
fn interruption_preserves_queued_paths_and_recovery_until_next_event() {
    let mut db = Index::open(Path::new(":memory:")).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .canonicalize()
        .unwrap();
    let policy = Policy::new(root.to_str().unwrap(), "", &root.join("cache")).unwrap();
    let flags = Arc::<Signals>::default();
    flags.recovery.store(true, Ordering::Release);
    let signal = flags.clone();
    db.connection
        .progress_handler(
            1,
            Some(move || {
                signal.cancel();
                false
            }),
        )
        .unwrap();
    let path = root.join("manifest.json");
    apply(&mut db, &policy, &flags, BTreeSet::from([path.clone()]));
    assert!(flags.recovery.load(Ordering::Acquire));
    let items = query::search(&db.connection, "manifest", 1).unwrap();
    assert_eq!(items[0].path, path);
    db.connection
        .progress_handler(0, None::<fn() -> bool>)
        .unwrap();
    apply(&mut db, &policy, &flags, BTreeSet::new());
    assert!(!flags.recovery.load(Ordering::Acquire));
    assert!(
        !query::search(&db.connection, "main.rs", 1)
            .unwrap()
            .is_empty()
    );
}
