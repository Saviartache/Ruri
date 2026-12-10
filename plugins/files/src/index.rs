use crate::path::{decode, encode};
use rusqlite::{Connection, Result, params};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Default)]
pub(crate) enum Body {
    #[default]
    Unchanged,
    Remove,
    Text(String),
}

pub(crate) struct Record {
    pub path: PathBuf,
    pub folder: bool,
    pub size: u64,
    pub modified: i64,
    pub body: Body,
}

impl Record {
    pub fn new(path: PathBuf, folder: bool, size: u64, modified: i64) -> Self {
        Self {
            path,
            folder,
            size,
            modified,
            body: Body::Unchanged,
        }
    }
}

pub(crate) struct Index {
    pub connection: Connection,
}

impl Index {
    pub fn open(path: &Path) -> Result<Self> {
        let connection = Connection::open(path)?;
        connection.busy_timeout(Duration::from_secs(2))?;
        connection.execute_batch(include_str!("schema.sql"))?;
        Ok(Self { connection })
    }

    pub fn reader(path: &Path) -> Result<Self> {
        let connection =
            Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        connection.busy_timeout(Duration::from_millis(250))?;
        connection.execute_batch("PRAGMA temp_store = MEMORY;")?;
        Ok(Self { connection })
    }

    pub fn resolve(&self, id: i64) -> Result<PathBuf> {
        self.connection.query_row(
            "SELECT path FROM files WHERE id=?1 AND generation>=(SELECT minimum FROM state)",
            [id],
            |row| decode(row.get(0)?),
        )
    }

    pub fn configure(&self, key: &str) -> Result<()> {
        let tx = self.connection.unchecked_transaction()?;
        let changed = tx.execute(
            "UPDATE state SET minimum=generation+1, policy=?1 WHERE policy<>?1",
            [key],
        )?;
        if changed != 0 {
            tx.execute("INSERT INTO bodies(bodies) VALUES('delete-all')", [])?;
        }
        tx.commit()
    }

    pub fn upsert(&mut self, batch: &[Record], generation: i64) -> Result<()> {
        if batch.is_empty() {
            return Ok(());
        }
        let tx = self.connection.transaction()?;
        let mut stmt = tx.prepare_cached(
            "INSERT INTO files(path,name,folded,location,folder,ext,size,modified,generation)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
             ON CONFLICT(path) DO UPDATE SET
               folder=excluded.folder, size=excluded.size, modified=excluded.modified,
               generation=excluded.generation",
        )?;
        for item in batch {
            let path = &item.path;
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let parent = path.parent().unwrap_or(Path::new("")).to_string_lossy();
            let ext = path.extension().unwrap_or_default().to_string_lossy();
            let key = encode(path);
            stmt.execute(params![
                key,
                name,
                name.to_lowercase(),
                parent.to_lowercase(),
                item.folder,
                ext.to_lowercase(),
                i64::try_from(item.size)
                    .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?,
                item.modified,
                generation,
            ])?;
            match &item.body {
                Body::Unchanged => {}
                Body::Text(text) => {
                    tx.prepare_cached(
                        "INSERT OR REPLACE INTO bodies(rowid,body)
                         SELECT id,?2 FROM files WHERE path=?1",
                    )?
                    .execute(params![key, text])?;
                }
                Body::Remove => {
                    tx.prepare_cached(
                        "DELETE FROM bodies WHERE rowid=(SELECT id FROM files WHERE path=?1)",
                    )?
                    .execute([key])?;
                }
            }
        }
        drop(stmt);
        tx.commit()
    }
}
