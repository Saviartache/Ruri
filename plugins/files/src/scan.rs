use crate::index::{Index, Record};
use crate::path::{descendants, encode};
use crate::policy::{Filters, Policy};
use rusqlite::{Result, params};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use walkdir::WalkDir;

const BATCH: usize = 512;

fn modified(time: std::io::Result<SystemTime>) -> i64 {
    time.ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |time| time.as_secs() as i64)
}

impl Index {
    fn generation(&self) -> Result<i64> {
        self.connection.query_row(
            "UPDATE state SET generation=generation+1 RETURNING generation",
            [],
            |r| r.get(0),
        )
    }

    pub fn reconcile(&mut self, policy: &Policy, stop: &AtomicBool) -> Result<usize> {
        policy.check_space()?;
        let generation = self.generation()?;
        let mut skipped = 0;
        for root in &policy.roots {
            skipped += self.scan(root, policy, generation, stop)?;
        }
        let mut cursor = 0_i64;
        while !stop.load(Ordering::Relaxed) {
            let mut stmt = self.connection.prepare_cached(
                "DELETE FROM files WHERE id IN (
                    SELECT id FROM files WHERE generation<>?1 AND id>?2 ORDER BY id LIMIT ?3
                 ) RETURNING id",
            )?;
            let mut rows = stmt.query(params![generation, cursor, BATCH as i64])?;
            let mut count = 0;
            while let Some(row) = rows.next()? {
                cursor = cursor.max(row.get::<_, i64>(0)?);
                count += 1;
            }
            if count < BATCH {
                break;
            }
        }
        Ok(skipped)
    }

    fn scan(
        &mut self,
        root: &Path,
        policy: &Policy,
        generation: i64,
        stop: &AtomicBool,
    ) -> Result<usize> {
        let mut batch = Vec::with_capacity(BATCH);
        let mut skipped = 0;
        let Ok(mut filters) = Filters::scan(policy, root) else {
            return Ok(1);
        };
        let mut walker = WalkDir::new(root)
            .follow_links(false)
            .follow_root_links(false)
            .into_iter();
        #[cfg(unix)]
        let mut device = None;
        while let Some(entry) = walker.next() {
            if stop.load(Ordering::Relaxed) {
                return Ok(skipped);
            }
            let Ok(entry) = entry else {
                skipped += 1;
                continue;
            };
            if !entry.file_type().is_file() && !entry.file_type().is_dir() {
                continue;
            }
            #[cfg(unix)]
            let metadata = entry.path().symlink_metadata();
            #[cfg(windows)]
            let metadata = entry.metadata();
            let Ok(meta) = metadata else {
                skipped += 1;
                if entry.file_type().is_dir() {
                    walker.skip_current_dir();
                }
                continue;
            };
            let mut included = (meta.is_file() || meta.is_dir()) && policy.included(entry.path());
            #[cfg(unix)]
            {
                included &= policy.accept_metadata(&meta, &mut device);
            }
            #[cfg(windows)]
            {
                use walkdir::os::windows::MetadataExt;
                included &= policy.attributes_allowed(meta.file_attributes());
            }
            if included {
                included = filters
                    .check(entry.path(), meta.is_dir())
                    .unwrap_or_else(|_| {
                        skipped += 1;
                        false
                    });
            }
            if !included {
                if meta.is_dir() {
                    walker.skip_current_dir();
                }
                continue;
            }
            batch.push(
                Record::new(
                    entry.into_path(),
                    meta.is_dir(),
                    meta.len(),
                    modified(meta.modified()),
                )
                .with_content(policy.content),
            );
            if batch.len() == if policy.content { 32 } else { BATCH } {
                policy.check_space()?;
                self.upsert(&batch, generation)?;
                batch.clear();
            }
        }
        self.upsert(&batch, generation)?;
        Ok(skipped)
    }

    pub fn refresh(
        &mut self,
        policy: &Policy,
        paths: &[PathBuf],
        stop: &AtomicBool,
    ) -> Result<usize> {
        policy.check_space()?;
        let generation = self.generation()?;
        let mut skipped = 0;
        let mut files = Vec::new();
        let mut stale = Vec::new();
        for path in paths {
            if stop.load(Ordering::Relaxed) {
                return Ok(skipped);
            }
            if policy.allows(path) {
                match path.symlink_metadata() {
                    Ok(m) if m.is_file() => {
                        let time = modified(m.modified());
                        files.push(
                            Record::new(path.clone(), false, m.len(), time)
                                .with_content(policy.content),
                        );
                        if !self.was_folder(path)? {
                            continue;
                        }
                    }
                    Ok(m) if m.is_dir() => {
                        skipped += self.scan(path, policy, generation, stop)?;
                    }
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => skipped += 1,
                    _ => {}
                }
            }
            stale.push(path);
        }
        self.remove_stale(stale, generation, stop)?;
        self.upsert(&files, generation)?;
        Ok(skipped)
    }

    fn was_folder(&self, path: &Path) -> Result<bool> {
        self.connection
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM files WHERE path=?1 AND folder=1)")?
            .query_row([encode(path)], |r| r.get(0))
    }

    fn remove_stale(
        &mut self,
        paths: Vec<&PathBuf>,
        generation: i64,
        stop: &AtomicBool,
    ) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut tx = self.connection.transaction()?;
        let mut budget = BATCH;
        for path in paths {
            let (start, end) = descendants(path);
            let raw = encode(path);
            while !stop.load(Ordering::Relaxed) {
                let count = tx
                    .prepare_cached(
                        "DELETE FROM files WHERE id IN (
                            SELECT id FROM files WHERE (path=?1 OR (path>=?2 AND path<?3))
                            AND generation<>?4 LIMIT ?5
                        )",
                    )?
                    .execute(params![raw, start, end, generation, budget as i64])?;
                budget -= count;
                if budget != 0 {
                    break;
                }
                tx.commit()?;
                tx = self.connection.transaction()?;
                budget = BATCH;
            }
        }
        tx.commit()
    }
}
