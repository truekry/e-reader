//! Portable library database: one SQLite file holding imported books, their
//! metadata and the original plus current EPUB bytes.
//!
//! - SQLite runs in rollback-journal mode (`DELETE`), so at rest the library
//!   is a single portable file without `-wal`/`-shm` sidecars.
//! - Multi-statement work (import, open, save) runs in `IMMEDIATE`
//!   transactions; returning early drops the transaction and rolls it back.
//! - `Entry::id` is always the SHA-256 of the original imported file bytes,
//!   even after conversion to EPUB or later edits.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use sha2::{Digest, Sha256};

use crate::epub::EpubBook;
use crate::model::ReaderError;

const ENTRY_COLUMNS: &str =
    "id, title, author, description, format, words, added, last_read, cover";

const SCHEMA: &str = "
PRAGMA foreign_keys = ON;
CREATE TABLE IF NOT EXISTS books (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    author TEXT NOT NULL,
    description TEXT NOT NULL,
    format TEXT NOT NULL,
    words INTEGER NOT NULL,
    added INTEGER NOT NULL,
    last_read INTEGER NOT NULL,
    cover BLOB
);
CREATE TABLE IF NOT EXISTS files (
    id TEXT PRIMARY KEY NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    original BLOB NOT NULL,
    current BLOB
);
CREATE TABLE IF NOT EXISTS book_language (
    id TEXT PRIMARY KEY NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    language TEXT NOT NULL
)";

/// One book of the library.
#[derive(Clone, Debug)]
pub struct Entry {
    /// SHA-256 (lower-case hex) of the original imported file bytes.
    pub id: String,
    pub title: String,
    pub author: String,
    pub description: String,
    /// Lower-case extension of the imported file ("epub", "txt", ...).
    pub format: String,
    /// Word count over the plain text of all chapters.
    pub words: usize,
    /// Unix seconds when the book was imported.
    pub added: i64,
    /// Unix seconds of the last [`open`], 0 before the first read.
    pub last_read: i64,
    /// Small encoded cover thumbnail, if any.
    pub cover: Option<Vec<u8>>,
}

/// Editable state of a book: its metadata plus the plain text of every chapter.
#[derive(Clone, Debug)]
pub struct Draft {
    pub entry: Entry,
    pub chapters: Vec<ChapterEdit>,
}

/// One chapter as plain text in the editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChapterEdit {
    pub title: String,
    pub text: String,
}

/// All books, most recently read first, then newest import first.
pub fn list(db: &Path) -> Result<Vec<Entry>, ReaderError> {
    let conn = connect(db)?;
    let sql = format!(
        "SELECT {ENTRY_COLUMNS} FROM books ORDER BY last_read DESC, added DESC, rowid DESC"
    );
    let mut stmt = conn.prepare(&sql).map_err(db_err)?;
    let rows = stmt.query_map([], entry_from_row).map_err(db_err)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db_err)
}

/// Import a file and return its id (SHA-256 of the original bytes).
///
/// Non-EPUB files are converted to EPUB with [`crate::formats::convert`].
/// Importing a file whose id is already in the library returns that id and
/// leaves the existing entry, its edits and its bytes untouched.
pub fn import(db: &Path, path: &Path) -> Result<String, ReaderError> {
    const LIMIT: u64 = 128 * 1024 * 1024;
    let mut original = Vec::new();
    let file = std::fs::File::open(path).map_err(|error| ReaderError::from_io(path, &error))?;
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= LIMIT)
    {
        return Err(ReaderError::limit("128 MiB"));
    }
    file.take(LIMIT + 1)
        .read_to_end(&mut original)
        .map_err(|error| ReaderError::from_io(path, &error))?;
    if original.len() as u64 > LIMIT {
        return Err(ReaderError::limit("128 MiB"));
    }
    let id = sha256_hex(&original);
    let format = if original.starts_with(b"%PDF-") {
        "pdf".to_owned()
    } else {
        format_of(path)
    };

    let mut conn = connect(db)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_err)?;
    let exists: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM books WHERE id = ?1)",
            [id.as_str()],
            |row| row.get(0),
        )
        .map_err(db_err)?;
    if exists {
        return Ok(id);
    }

    // Keep an untouched EPUB just once. Opening a book only updates the small metadata row.
    let converted = (format != "epub")
        .then(|| crate::formats::convert(path, &original))
        .transpose()?;
    let current = converted.as_ref().unwrap_or(&original);
    let book = EpubBook::open_bytes(current.clone())?;
    let title = book.index().title.clone();
    let language = normalized_language(&book);
    let (author, description, cover, chapters) = crate::edition::inspect(&book, current)?;
    let words = count_words(&chapters);
    let added = now_secs();

    tx.execute(
        "INSERT INTO books
             (id, title, author, description, format, words, added, last_read, cover)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)",
        params![
            id.as_str(),
            title.as_str(),
            author.as_str(),
            description.as_str(),
            format.as_str(),
            sql_words(words),
            added,
            cover.as_deref(),
        ],
    )
    .map_err(db_err)?;
    tx.execute(
        "INSERT INTO files(id, original, current) VALUES (?1, ?2, ?3)",
        params![id, original, converted],
    )
    .map_err(db_err)?;
    if !language.is_empty() {
        tx.execute(
            "INSERT OR REPLACE INTO book_language(id, language) VALUES (?1, ?2)",
            params![id.as_str(), language.as_str()],
        )
        .map_err(db_err)?;
    }
    tx.commit().map_err(db_err)?;
    Ok(id)
}

fn normalized_language(book: &EpubBook) -> String {
    book.language()
        .map(|code| code.trim().to_ascii_lowercase())
        .filter(|code| !code.is_empty() && code.len() <= 32)
        .unwrap_or_default()
}

/// Language codes of the stored books by id; books without metadata are absent.
/// A manually chosen language in `state.json` takes precedence over this value.
///
/// Books imported before 0.10 have no `book_language` row yet; each such book is
/// read once and stored (an empty row marks "checked, no language"), so later
/// scans only query the small table. Unreadable books are skipped that way and
/// never hide the rest of the library.
pub fn languages(db: &Path) -> Result<BTreeMap<String, String>, ReaderError> {
    let mut conn = connect(db)?;
    let pending: Vec<String> = {
        let mut stmt = conn
            .prepare(
                "SELECT b.id FROM books b
                 LEFT JOIN book_language l ON l.id = b.id
                 WHERE l.id IS NULL ORDER BY b.id",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(db_err)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db_err)?
    };
    if !pending.is_empty() {
        let mut found = Vec::with_capacity(pending.len());
        for id in pending {
            let bytes: Option<Vec<u8>> = conn
                .query_row(
                    "SELECT coalesce(current, original) FROM files WHERE id = ?1",
                    [id.as_str()],
                    |row| row.get(0),
                )
                .optional()
                .map_err(db_err)?;
            let language = bytes
                .and_then(|bytes| EpubBook::open_bytes(bytes).ok())
                .map(|book| normalized_language(&book))
                .unwrap_or_default();
            found.push((id, language));
        }
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        for (id, language) in found {
            tx.execute(
                "INSERT OR IGNORE INTO book_language(id, language) VALUES (?1, ?2)",
                params![id.as_str(), language.as_str()],
            )
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)?;
    }
    let mut stmt = conn
        .prepare("SELECT id, language FROM book_language WHERE language <> ''")
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(db_err)?;
    rows.collect::<rusqlite::Result<BTreeMap<_, _>>>()
        .map_err(db_err)
}

/// Open the stored EPUB and mark the book as read now.
///
/// Errors (including an unknown id) leave `last_read` unchanged.
pub fn open(db: &Path, id: &str) -> Result<EpubBook, ReaderError> {
    let mut conn = connect(db)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_err)?;
    let bytes: Option<Vec<u8>> = tx
        .query_row(
            "SELECT coalesce(current, original) FROM files WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .optional()
        .map_err(db_err)?;
    let bytes = bytes.ok_or_else(|| missing(id))?;
    let mut book = EpubBook::open_bytes(bytes)?;
    book.set_id(id.to_owned());
    tx.execute(
        "UPDATE books SET last_read = ?1 WHERE id = ?2",
        params![now_secs(), id],
    )
    .map_err(db_err)?;
    tx.commit().map_err(db_err)?;
    Ok(book)
}

/// Remove a book from the library. Deleting an unknown id is a no-op.
pub fn delete(db: &Path, id: &str) -> Result<(), ReaderError> {
    let conn = connect(db)?;
    conn.execute("DELETE FROM books WHERE id = ?1", [id])
        .map_err(db_err)?;
    Ok(())
}

/// Load the metadata and plain-text chapters of a stored book for editing.
pub fn edit(db: &Path, id: &str) -> Result<Draft, ReaderError> {
    let conn = connect(db)?;
    let sql = format!("SELECT {ENTRY_COLUMNS}, coalesce(current, original) FROM books JOIN files USING(id) WHERE id = ?1");
    let (entry, current): (Entry, Vec<u8>) = conn
        .query_row(&sql, [id], |row| Ok((entry_from_row(row)?, row.get(9)?)))
        .optional()
        .map_err(db_err)?
        .ok_or_else(|| missing(id))?;
    let mut book = EpubBook::open_bytes(current.clone())?;
    book.set_id(id.to_owned());
    let (_author, _description, _cover, chapters) = crate::edition::inspect(&book, &current)?;
    Ok(Draft { entry, chapters })
}

/// Persist an edited [`Draft`]: metadata (`title`, `author`, `description`,
/// `cover`), the word count over `draft.chapters`, and the rewritten EPUB.
///
/// The original bytes are never touched, so `export(.., true)` keeps
/// returning the file as imported. `id`, `format`, `added` and `last_read`
/// in `draft.entry` are ignored.
pub fn save(db: &Path, draft: Draft) -> Result<(), ReaderError> {
    save_book(db, &draft.entry, Some(&draft))
}

pub(crate) fn save_metadata(db: &Path, entry: &Entry) -> Result<(), ReaderError> {
    save_book(db, entry, None)
}

fn save_book(db: &Path, entry: &Entry, draft: Option<&Draft>) -> Result<(), ReaderError> {
    let id = &entry.id;
    let mut conn = connect(db)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_err)?;
    let current: Option<Vec<u8>> = tx
        .query_row(
            "SELECT coalesce(current, original) FROM files WHERE id = ?1",
            [id.as_str()],
            |row| row.get(0),
        )
        .optional()
        .map_err(db_err)?;
    let Some(current) = current else {
        return Err(missing(id));
    };
    let (bytes, words) = if let Some(draft) = draft {
        (
            crate::edition::rewrite(current, draft)?,
            Some(sql_words(count_words(&draft.chapters))),
        )
    } else {
        (
            crate::edition::rewrite_parts(&EpubBook::open_bytes(current)?, Some(entry), [])?,
            None,
        )
    };
    tx.execute(
        "UPDATE books
         SET title = ?1, author = ?2, description = ?3, words = coalesce(?4,words), cover = ?5
         WHERE id = ?6",
        params![
            entry.title.as_str(),
            entry.author.as_str(),
            entry.description.as_str(),
            words,
            entry.cover.as_deref(),
            id.as_str(),
        ],
    )
    .map_err(db_err)?;
    tx.execute(
        "UPDATE files SET current = ?1 WHERE id = ?2",
        params![bytes, id],
    )
    .map_err(db_err)?;
    tx.commit().map_err(db_err)?;
    Ok(())
}

/// Commit only if this is still the edition that was open when editing began.
pub(crate) fn commit_chapter(
    db: &Path,
    old: &EpubBook,
    new: &EpubBook,
    word_delta: i64,
) -> Result<(), ReaderError> {
    let mut conn = connect(db)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_err)?;
    let id = &old.index().id;
    let changed = tx
        .execute(
            "UPDATE files SET current=?1 WHERE id=?2 AND coalesce(current, original)=?3",
            params![new.bytes(), id, old.bytes()],
        )
        .map_err(db_err)?;
    if changed != 1 {
        return Err(ReaderError::io("Library edition changed. Reopen the book."));
    }
    tx.execute(
        "UPDATE books SET words=max(0,words+?1) WHERE id=?2",
        params![word_delta, id],
    )
    .map_err(db_err)?;
    tx.commit().map_err(db_err)
}

/// Write a stored book to `path`: `original = true` exports the file exactly
/// as imported, `false` exports the current (converted and/or edited) EPUB.
///
/// The file is written to a temporary sibling first and renamed into place,
/// and `path` is refused when it resolves to the library database itself.
pub fn export(db: &Path, id: &str, path: &Path, original: bool) -> Result<(), ReaderError> {
    let conn = connect(db)?;
    let sql = if original {
        "SELECT original FROM files WHERE id = ?1"
    } else {
        "SELECT coalesce(current, original) FROM files WHERE id = ?1"
    };
    let bytes: Option<Vec<u8>> = conn
        .query_row(sql, [id], |row| row.get(0))
        .optional()
        .map_err(db_err)?;
    let bytes = bytes.ok_or_else(|| missing(id))?;
    // shortcut: hard links to the database file are not detected; compare file
    // identities here if exports can be pointed at linked copies.
    if same_file(db, path) {
        return Err(ReaderError::io(
            "export target is the library database file",
        ));
    }
    write_atomic(path, &bytes)
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn connect(db: &Path) -> Result<Connection, ReaderError> {
    let conn = Connection::open(db).map_err(db_err)?;
    conn.busy_timeout(Duration::from_secs(5)).map_err(db_err)?;
    if conn
        .query_row("PRAGMA page_count", [], |row| row.get::<_, i64>(0))
        .map_err(db_err)?
        == 0
    {
        conn.execute_batch("PRAGMA auto_vacuum = FULL;")
            .map_err(db_err)?;
    }
    // Rollback journal keeps the library a single file; never leave a WAL sidecar.
    let _: String = conn
        .query_row("PRAGMA journal_mode = DELETE", [], |row| row.get(0))
        .map_err(db_err)?;
    conn.execute_batch(SCHEMA).map_err(db_err)?;
    Ok(conn)
}

fn db_err(error: rusqlite::Error) -> ReaderError {
    ReaderError::io(format!("library database: {error}"))
}

fn missing(id: &str) -> ReaderError {
    ReaderError::unknown(format!("library: no book with id {id}"))
}

fn entry_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: row.get(0)?,
        title: row.get(1)?,
        author: row.get(2)?,
        description: row.get(3)?,
        format: row.get(4)?,
        words: row.get::<_, i64>(5)?.max(0) as usize,
        added: row.get(6)?,
        last_read: row.get(7)?,
        cover: row.get(8)?,
    })
}

fn format_of(path: &Path) -> String {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .filter(|ext| !ext.is_empty())
        .unwrap_or_else(|| "epub".to_owned())
}

fn count_words(chapters: &[ChapterEdit]) -> usize {
    chapters
        .iter()
        .map(|chapter| chapter.text.split_whitespace().count())
        .fold(0usize, usize::saturating_add)
}

fn sql_words(words: usize) -> i64 {
    i64::try_from(words).unwrap_or(i64::MAX)
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// Canonical path for comparison; a missing final component is resolved via
/// its parent directory so not-yet-existing export targets still compare.
fn normalize_path(path: &Path) -> Option<PathBuf> {
    if let Ok(resolved) = std::fs::canonicalize(path) {
        return Some(resolved);
    }
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path.file_name()?;
    std::fs::canonicalize(parent).ok().map(|dir| dir.join(name))
}

fn same_file(a: &Path, b: &Path) -> bool {
    let (Some(a), Some(b)) = (normalize_path(a), normalize_path(b)) else {
        return false;
    };
    if cfg!(windows) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), ReaderError> {
    let Some(name) = path.file_name() else {
        return Err(ReaderError::io("export path has no file name"));
    };
    let tmp = path.with_file_name(format!(
        ".{}.{}.tmp",
        name.to_string_lossy(),
        std::process::id()
    ));
    let mut file = std::fs::File::create_new(&tmp).map_err(|e| ReaderError::from_io(&tmp, &e))?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    if let Err(error) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(ReaderError::from_io(path, &error));
    }
    if let Err(error) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(ReaderError::from_io(path, &error));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    fn work_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("e-reader-library-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn counts_words_across_chapters() {
        let chapters = vec![
            ChapterEdit {
                title: "A".into(),
                text: " one two\tthree\n".into(),
            },
            ChapterEdit {
                title: "B".into(),
                text: "   ".into(),
            },
            ChapterEdit {
                title: "C".into(),
                text: "four five".into(),
            },
        ];
        assert_eq!(count_words(&chapters), 5);
    }

    #[test]
    fn import_list_open_duplicate_delete() {
        let dir = work_dir("import");
        let db = dir.join("library.db");
        let source = fixture("epub2_nested.epub");
        let original = fs::read(&source).expect("read fixture");

        let id = import(&db, &source).expect("import");
        assert_eq!(id, sha256_hex(&original));

        let entries = list(&db).expect("list");
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.id, id);
        assert_eq!(entry.format, "epub");
        assert!(!entry.title.is_empty());
        assert!(entry.words > 0);
        assert!(entry.added > 0);
        assert_eq!(entry.last_read, 0);

        assert_eq!(import(&db, &source).expect("re-import"), id);
        assert_eq!(
            list(&db).expect("list").len(),
            1,
            "duplicate reuses the row"
        );

        let book = open(&db, &id).expect("open");
        assert_eq!(book.index().id, id);
        assert!(list(&db).expect("list")[0].last_read > 0);
        assert!(open(&db, "missing").is_err());

        delete(&db, &id).expect("delete");
        assert!(list(&db).expect("list").is_empty());
        assert!(open(&db, &id).is_err());
        delete(&db, &id).expect("deleting a missing book is a no-op");

        let names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["library.db".to_string()], "single portable file");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copying_the_database_alone_preserves_books_after_failed_imports() {
        let dir = work_dir("move");
        let db = dir.join("library.db");
        let id = import(&db, &fixture("epub2_nested.epub")).unwrap();
        let duplicate_bytes: bool = connect(&db)
            .unwrap()
            .query_row(
                "SELECT current IS NOT NULL FROM files WHERE id = ?1",
                [&id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!duplicate_bytes);
        for invalid in ["corrupt.epub", "encrypted.epub", "bomb.epub"] {
            assert!(import(&db, &fixture(invalid)).is_err());
        }
        let copied = dir.join("copy.db");
        fs::copy(&db, &copied).unwrap();
        delete(&db, &id).unwrap();
        assert_eq!(list(&copied).unwrap().len(), 1);
        assert_eq!(open(&copied, &id).unwrap().index().id, id);
        assert!(export(&db, &id, &dir.join("deleted.epub"), true).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn edit_save_preserves_untouched_chapters_and_original() {
        let dir = work_dir("edit");
        let db = dir.join("library.db");
        let source = fixture("epub2_nested.epub");
        let original = fs::read(&source).expect("read fixture");
        let id = import(&db, &source).expect("import");

        let before = edit(&db, &id).expect("edit");
        assert!(before.chapters.len() >= 2);
        assert_eq!(before.entry.id, id);

        let mut draft = before.clone();
        draft.chapters[0].text = "eins zwei drei vier fuenf".into();
        draft.chapters[1].title = "Ohne TOC & neu".into();
        draft.entry.title = "Neuer Titel".into();
        draft.entry.author = "Neue Autorin".into();
        let expected_words = count_words(&draft.chapters);
        save(&db, draft).expect("save");

        let after = edit(&db, &id).expect("edit after save");
        assert_eq!(after.entry.title, "Neuer Titel");
        assert_eq!(after.entry.author, "Neue Autorin");
        assert_eq!(after.entry.words, expected_words);
        assert_eq!(list(&db).expect("list")[0].words, expected_words);
        assert_eq!(after.chapters.len(), before.chapters.len());
        assert!(after.chapters[0].text.contains("eins zwei drei"));
        assert_eq!(after.chapters[1].title, "Ohne TOC & neu");
        for (new, old) in after.chapters.iter().zip(&before.chapters).skip(1) {
            assert_eq!(
                new.text.trim(),
                old.text.trim(),
                "unchanged chapter text must be preserved"
            );
        }

        let book = open(&db, &id).expect("open edited");
        assert_eq!(book.index().id, id, "id stays the original file hash");
        let chapter = book
            .chapter(&book.index().chapters[0].path)
            .expect("first chapter after edit");
        assert!(chapter.xhtml.contains("eins zwei drei"));

        // Re-importing the untouched source file must not undo the edits.
        assert_eq!(import(&db, &source).expect("re-import"), id);
        let again = edit(&db, &id).expect("edit after re-import");
        assert_eq!(again.entry.title, "Neuer Titel");
        assert!(again.chapters[0].text.contains("eins zwei drei"));

        let orig_out = dir.join("original.epub");
        let cur_out = dir.join("edited.epub");
        export(&db, &id, &orig_out, true).expect("export original");
        export(&db, &id, &cur_out, false).expect("export current");
        assert_eq!(fs::read(&orig_out).unwrap(), original);
        let edited = fs::read(&cur_out).unwrap();
        assert_ne!(edited, original);
        let reopened = EpubBook::open_bytes(edited).expect("exported book opens");
        assert_eq!(reopened.index().chapters.len(), before.chapters.len());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_refuses_to_overwrite_database() {
        let dir = work_dir("export-guard");
        let db = dir.join("library.db");
        let source = fixture("epub2_nested.epub");
        let id = import(&db, &source).expect("import");
        let db_bytes = fs::read(&db).expect("read db file");

        assert!(export(&db, &id, &db, true).is_err());
        assert!(export(&db, &id, &db, false).is_err());
        assert!(fs::read(&db).unwrap() == db_bytes, "database untouched");

        let spelled = dir.join(".").join("library.db");
        assert!(export(&db, &id, &spelled, true).is_err());
        assert!(fs::read(&db).unwrap() == db_bytes);
        assert_eq!(list(&db).expect("list").len(), 1);

        assert!(export(&db, "missing", &dir.join("out.epub"), true).is_err());
        assert!(edit(&db, "missing").is_err());
        let mut orphan = edit(&db, &id).expect("edit");
        orphan.entry.id = "missing".into();
        assert!(save(&db, orphan).is_err());
        assert_eq!(list(&db).expect("list").len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_records_language_and_delete_removes_it() {
        let dir = work_dir("language");
        let db = dir.join("library.db");
        let id = import(&db, &fixture("epub2_nested.epub")).expect("import");
        let imported = languages(&db).expect("languages");
        assert_eq!(imported.get(&id).map(String::as_str), Some("de"));

        // Re-importing keeps the language row.
        import(&db, &fixture("epub2_nested.epub")).expect("re-import");
        assert_eq!(languages(&db).expect("languages").len(), 1);

        delete(&db, &id).expect("delete");
        assert!(languages(&db).expect("languages").is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pre_0_10_library_migrates_language_once_and_tolerates_unreadable_book() {
        let dir = work_dir("language-migrate");
        let db = dir.join("library.db");
        let id = import(&db, &fixture("epub2_nested.epub")).expect("import");

        // Simulate a 0.9 database: no language table and an unreadable extra book.
        let raw = Connection::open(&db).unwrap();
        raw.execute("DROP TABLE book_language", []).unwrap();
        raw.execute(
            "INSERT INTO books
                 (id, title, author, description, format, words, added, last_read, cover)
             VALUES ('broken', 'Broken', '', '', 'epub', 0, 1, 0, NULL)",
            [],
        )
        .unwrap();
        raw.execute(
            "INSERT INTO files(id, original, current) VALUES ('broken', ?1, NULL)",
            params![b"not an epub".to_vec()],
        )
        .unwrap();
        drop(raw);

        let migrated = languages(&db).expect("migrate languages");
        assert_eq!(migrated.len(), 1);
        assert_eq!(migrated.get(&id).map(String::as_str), Some("de"));

        // Both books have a marker row: the valid one with the language, the
        // unreadable one empty so it is not parsed again.
        let raw = Connection::open(&db).unwrap();
        let broken: Option<String> = raw
            .query_row(
                "SELECT language FROM book_language WHERE id = 'broken'",
                [],
                |row| row.get(0),
            )
            .optional()
            .unwrap();
        assert_eq!(broken.as_deref(), Some(""));
        let valid: String = raw
            .query_row(
                "SELECT language FROM book_language WHERE id = ?1",
                [id.as_str()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(valid, "de");

        // A later scan reads only book_language, not the stored book bytes.
        raw.execute(
            "UPDATE files SET original = ?1, current = NULL WHERE id = ?2",
            params![b"zurueckgesetzt".to_vec(), id.as_str()],
        )
        .unwrap();
        drop(raw);
        let again = languages(&db).expect("second languages");
        assert_eq!(again.len(), 1);
        assert_eq!(again.get(&id).map(String::as_str), Some("de"));
        assert!(!again.contains_key("broken"));

        // The unreadable book stays usable for the rest of the library.
        assert_eq!(list(&db).expect("list").len(), 2);
        delete(&db, &id).expect("delete");
        let left = languages(&db).expect("languages after delete");
        assert!(left.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_non_epub_converts_and_keeps_original() {
        let dir = work_dir("txt");
        let db = dir.join("library.db");
        let source = dir.join("notes.txt");
        let text = b"Chapter One\n\nHello brave world.\n\nSecond paragraph here.\n";
        fs::write(&source, text).unwrap();

        let id = import(&db, &source).expect("import txt");
        assert_eq!(id, sha256_hex(text));
        let entries = list(&db).expect("list");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].format, "txt");
        assert!(entries[0].words > 0);

        let orig_out = dir.join("out.txt");
        export(&db, &id, &orig_out, true).expect("export original txt");
        assert_eq!(fs::read(&orig_out).unwrap(), text);

        let book = open(&db, &id).expect("open converted");
        assert_eq!(book.index().id, id);
        let cur_out = dir.join("out.epub");
        export(&db, &id, &cur_out, false).expect("export converted");
        assert!(EpubBook::open(&cur_out).is_ok());

        let _ = fs::remove_dir_all(&dir);
    }
}
