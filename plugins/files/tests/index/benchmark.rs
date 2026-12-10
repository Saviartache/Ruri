use super::{Fixture, Record, query};
use std::hint::black_box;
use std::time::Instant;

#[test]
fn metadata_benchmark() {
    let temp = Fixture::new();
    let mut db = temp.open();
    let start = Instant::now();
    for batch in 0..2_000 {
        let rows: Vec<_> = (batch * 500..(batch + 1) * 500)
            .map(|n| {
                let path = format!("/data/Проекты/{:04}/Отчёт-{:06}.pdf", n / 100, n);
                Record::new(path.into(), false, n, 1_750_000_000)
            })
            .collect();
        db.upsert(&rows, 0).unwrap();
        if matches!(batch, 199 | 1_999) {
            let size = (batch + 1) * 500;
            let rows: i64 = db
                .connection
                .query_row("SELECT count(*) FROM files", [], |r| r.get(0))
                .unwrap();
            assert_eq!(rows, size as i64);
            println!("{size} records, elapsed {:?}", start.elapsed());
            for input in ["от", "ОТЧЁТ", "1234", "type:file ext:pdf 000123", "проекты"]
            {
                let mut timings = Vec::new();
                for i in 0..101 {
                    let now = Instant::now();
                    let hits = query::search(&db.connection, black_box(input), 50).unwrap();
                    let time = now.elapsed();
                    assert!(!hits.is_empty());
                    assert!(hits.len() <= 50);
                    if i != 0 {
                        timings.push(time);
                    }
                }
                timings.sort_unstable();
                println!("{input} p50 {:?} p95 {:?}", timings[49], timings[94]);
            }
        }
    }
}
