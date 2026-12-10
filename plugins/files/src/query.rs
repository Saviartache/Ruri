use crate::path::decode;
use rusqlite::{Connection, Result, params};
use std::path::PathBuf;

pub(crate) struct Hit {
    pub id: i64,
    pub path: PathBuf,
    pub folder: bool,
    pub score: f32,
}

#[derive(Default)]
struct Query {
    text: String,
    ext: Option<String>,
    folder: Option<bool>,
}

#[derive(Clone, Copy)]
enum Tier {
    Prefix,
    Name,
    Extension,
    Location,
    Content,
}

impl Query {
    fn parse(input: &str) -> Self {
        let mut query = Self::default();
        let lowered = input.to_lowercase();
        for token in lowered.split_whitespace() {
            match token {
                "type:file" => query.folder = Some(false),
                "type:folder" => query.folder = Some(true),
                _ if token.starts_with("ext:") => {
                    query.ext = Some(token[4..].trim_start_matches('.').to_owned());
                }
                _ => {
                    if !query.text.is_empty() {
                        query.text.push(' ');
                    }
                    query.text.push_str(token);
                }
            }
        }
        query
    }

    fn collect(
        &self,
        db: &Connection,
        limit: usize,
        hits: &mut Vec<Hit>,
        tier: Tier,
    ) -> Result<()> {
        let mut sql = String::from("SELECT f.id,f.path,f.folder,f.folded FROM ");
        let term = matches!(tier, Tier::Name | Tier::Location | Tier::Content)
            .then(|| format!("\"{}\"", self.text.replace('"', "\"\"")));
        sql.push_str(match tier {
            // SQLite BINARY order is UTF-8 byte order. 0xff sorts above any continuation.
            Tier::Prefix => "files f WHERE f.folded>=?2 AND f.folded<CAST(?2||x'ff' AS TEXT)",
            Tier::Name => {
                "names CROSS JOIN files f ON f.id=names.rowid WHERE names MATCH ?1
                 AND substr(f.folded,1,length(?2))<>?2
                 AND (f.ext<>?2 OR instr(f.folded,?2)<=length(f.folded)-length(?2))"
            }
            Tier::Extension => {
                "files f WHERE f.ext=?2 AND instr(f.folded,?2)=length(f.folded)-length(?2)+1"
            }
            Tier::Location => {
                "parents CROSS JOIN files f ON f.id=parents.rowid WHERE parents MATCH ?1
                 AND instr(f.folded,?2)=0"
            }
            Tier::Content => {
                "bodies CROSS JOIN files f ON f.id=bodies.rowid WHERE bodies MATCH ?1
                 AND f.folder=0 AND instr(f.folded,?2)=0 AND instr(f.location,?2)=0"
            }
        });
        sql.push_str(" AND f.generation>=(SELECT minimum FROM state)");
        if self.ext.is_some() {
            sql.push_str(" AND f.ext=?3");
        }
        if self.folder.is_some() {
            sql.push_str(" AND f.folder=?4");
        }
        if matches!(tier, Tier::Prefix | Tier::Extension) {
            sql.push_str(" ORDER BY f.folded,f.id");
        }
        sql.push_str(" LIMIT ?5");
        let mut stmt = db.prepare_cached(&sql)?;
        let mut rows = stmt.query(params![
            term,
            self.text,
            self.ext,
            self.folder,
            (limit - hits.len()) as i64
        ])?;
        while let Some(row) = rows.next()? {
            let score = match tier {
                Tier::Prefix if row.get_ref(3)?.as_str()? == self.text => 1.0,
                Tier::Prefix => 0.9,
                Tier::Name => 0.75,
                Tier::Extension => 0.6,
                Tier::Location => 0.45,
                Tier::Content => 0.35,
            };
            hits.push(Hit {
                id: row.get(0)?,
                path: decode(row.get(1)?)?,
                folder: row.get(2)?,
                score,
            });
        }
        Ok(())
    }
}

pub(crate) fn search(db: &Connection, input: &str, limit: usize) -> Result<Vec<Hit>> {
    let query = Query::parse(input);
    let limit = limit.min(100);
    let mut hits = Vec::with_capacity(limit);
    if limit == 0 || (query.text.is_empty() && query.ext.is_none() && query.folder.is_none()) {
        return Ok(hits);
    }
    query.collect(db, limit, &mut hits, Tier::Prefix)?;
    if query.text.chars().nth(2).is_some() {
        for tier in [Tier::Name, Tier::Extension, Tier::Location, Tier::Content] {
            if hits.len() == limit {
                break;
            }
            query.collect(db, limit, &mut hits, tier)?;
        }
    }
    Ok(hits)
}
