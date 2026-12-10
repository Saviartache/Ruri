PRAGMA journal_mode = WAL;
PRAGMA temp_store = MEMORY;
PRAGMA synchronous = NORMAL;
PRAGMA cache_size = -4096;
CREATE TABLE IF NOT EXISTS files (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    path BLOB NOT NULL UNIQUE,
    name TEXT NOT NULL,
    folded TEXT NOT NULL,
    location TEXT NOT NULL,
    folder INTEGER NOT NULL,
    ext TEXT NOT NULL,
    size INTEGER NOT NULL,
    modified INTEGER NOT NULL,
    generation INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS by_name ON files(folded);
CREATE INDEX IF NOT EXISTS by_ext ON files(ext, folded);
CREATE INDEX IF NOT EXISTS by_kind ON files(folder, folded);
CREATE VIRTUAL TABLE IF NOT EXISTS names USING fts5(
    folded, content='files', content_rowid='id',
    tokenize='trigram case_sensitive 1'
);
CREATE VIRTUAL TABLE IF NOT EXISTS parents USING fts5(
    location, content='files', content_rowid='id',
    tokenize='trigram case_sensitive 1'
);
CREATE VIRTUAL TABLE IF NOT EXISTS bodies USING fts5(
    body, content='', contentless_delete=1, tokenize='trigram case_sensitive 1'
);
CREATE TRIGGER IF NOT EXISTS bodies_delete AFTER DELETE ON files BEGIN
    DELETE FROM bodies WHERE rowid=old.id;
END;
CREATE TRIGGER IF NOT EXISTS files_insert AFTER INSERT ON files BEGIN
    INSERT INTO names(rowid,folded) VALUES(new.id,new.folded);
    INSERT INTO parents(rowid,location) VALUES(new.id,new.location);
END;
CREATE TRIGGER IF NOT EXISTS files_delete AFTER DELETE ON files BEGIN
    INSERT INTO names(names,rowid,folded) VALUES('delete',old.id,old.folded);
    INSERT INTO parents(parents,rowid,location) VALUES('delete',old.id,old.location);
END;
CREATE TABLE IF NOT EXISTS state (
    id INTEGER PRIMARY KEY CHECK(id=1),
    generation INTEGER NOT NULL,
    minimum INTEGER NOT NULL,
    policy TEXT NOT NULL
) STRICT;
INSERT OR IGNORE INTO state VALUES(1,0,0,'');
