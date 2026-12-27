//! Portable backup and restore of the local profile.
//!
//! A backup is one ZIP archive written to a user-chosen folder. It contains
//! exactly the three profile files and nothing else:
//!
//! - `library.sqlite3`: a consistent SQLite snapshot (`VACUUM INTO`) with all
//!   originals and edited editions,
//! - `state.json`: the versioned application state (positions, bookmarks,
//!   voices, listening positions, reading profiles and library data),
//! - `pronunciation.json` (optional): the pronunciation dictionary.
//!
//! Restores are validated completely in a fresh staging folder next to the
//! profile before anything is activated. `install` only swaps the managed
//! profile files and leaves foreign files and folders of the profile alone.

use super::*;
use crate::tts::dictionary;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const DB: &str = "library.sqlite3";
const STATE: &str = "state.json";

/// Profile files that a backup contains and a restore may replace.
const MANAGED: [&str; 3] = [DB, STATE, dictionary::FILE_NAME];

/// Limits for archives read during restore. Tests use smaller values.
#[derive(Clone, Copy)]
struct Limits {
    max_archive_bytes: u64,
    max_entries: usize,
    max_db_bytes: u64,
    max_state_bytes: u64,
    max_dictionary_bytes: u64,
}

impl Limits {
    fn max_total_bytes(&self) -> u64 {
        self.max_db_bytes
            .saturating_add(self.max_state_bytes)
            .saturating_add(self.max_dictionary_bytes)
    }

    fn entry_limit(&self, name: &str) -> u64 {
        match name {
            DB => self.max_db_bytes,
            STATE => self.max_state_bytes,
            _ => self.max_dictionary_bytes,
        }
    }
}

const LIMITS: Limits = Limits {
    max_archive_bytes: 2 * 1024 * 1024 * 1024,
    max_entries: 3,
    max_db_bytes: 2 * 1024 * 1024 * 1024,
    max_state_bytes: 16 * 1024 * 1024,
    max_dictionary_bytes: 16 * 1024 * 1024,
};

const BOOK_COLUMNS: [(&str, &str, bool, i64); 9] = [
    ("id", "TEXT", true, 1),
    ("title", "TEXT", true, 0),
    ("author", "TEXT", true, 0),
    ("description", "TEXT", true, 0),
    ("format", "TEXT", true, 0),
    ("words", "INTEGER", true, 0),
    ("added", "INTEGER", true, 0),
    ("last_read", "INTEGER", true, 0),
    ("cover", "BLOB", false, 0),
];

const FILE_COLUMNS: [(&str, &str, bool, i64); 3] = [
    ("id", "TEXT", true, 1),
    ("original", "BLOB", true, 0),
    ("current", "BLOB", false, 0),
];

const LANGUAGE_COLUMNS: [(&str, &str, bool, i64); 2] =
    [("id", "TEXT", true, 1), ("language", "TEXT", true, 0)];

/// Native folder choice for a backup, or file choice plus explicit
/// confirmation for a restore. Not called by tests.
pub(super) fn choose(
    db: &Path,
    restore: bool,
    confirm: &str,
) -> Result<LibraryResult, ReaderError> {
    let dir = db
        .parent()
        .ok_or_else(|| ReaderError::io("profile folder has no parent"))?;
    if restore {
        let Some(archive) = rfd::FileDialog::new()
            .add_filter("e-reader backup", &["zip"])
            .pick_file()
        else {
            return Ok(LibraryResult::Done);
        };
        if rfd::MessageDialog::new()
            .set_title(APP_NAME)
            .set_description(confirm)
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            != rfd::MessageDialogResult::Yes
        {
            return Ok(LibraryResult::Done);
        }
        let staged = prepare_restore(dir, &archive, LIMITS)?;
        Ok(LibraryResult::RestoreReady(staged))
    } else {
        let Some(folder) = rfd::FileDialog::new().pick_folder() else {
            return Ok(LibraryResult::Done);
        };
        backup_to(dir, &folder)?;
        Ok(LibraryResult::BackupSaved)
    }
}

/// Activate a validated staging folder. Only the managed profile files are
/// swapped; foreign files and folders stay untouched. The previous managed
/// files are kept in a sibling `previous` folder and restored on failure.
pub(super) fn install(dir: &Path, staged: &Path) -> Result<(), ReaderError> {
    install_inner(dir, staged, usize::MAX, usize::MAX)
}

/// `fail_at` and `fail_rollback_at` are test hooks; `usize::MAX` disables them.
fn install_inner(
    dir: &Path,
    staged: &Path,
    fail_at: usize,
    fail_rollback_at: usize,
) -> Result<(), ReaderError> {
    if !staged.is_dir() {
        return Err(ReaderError::io("restore staging folder is missing"));
    }
    if same_or_nested(dir, staged) {
        return Err(ReaderError::io(
            "restore staging folder overlaps the profile folder",
        ));
    }
    validate_profile(staged, &LIMITS)?;

    // Old SQLite sidecars must not survive a swap and be applied to the new
    // database. Abort before any change and never delete them automatically.
    for suffix in ["-journal", "-wal", "-shm"] {
        let path = dir.join(format!("{DB}{suffix}"));
        match fs::symlink_metadata(&path) {
            Ok(_) => {
                return Err(ReaderError::io(format!(
                    "profile has an active SQLite sidecar: {}",
                    path.display()
                )))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(ReaderError::from_io(&path, &error)),
        }
    }

    match fs::symlink_metadata(dir) {
        Ok(meta) if meta.file_type().is_dir() => {}
        Ok(_) => return Err(ReaderError::io("profile path is not a folder")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(dir).map_err(|error| ReaderError::from_io(dir, &error))?;
        }
        Err(error) => return Err(ReaderError::from_io(dir, &error)),
    }
    // Refuse before touching anything when a managed name is a folder or link.
    for name in MANAGED {
        let path = dir.join(name);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_file() => {}
            Ok(_) => {
                return Err(ReaderError::io(format!(
                    "profile entry is not a regular file: {name}"
                )))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(ReaderError::from_io(&path, &error)),
        }
    }

    let parent = parent_dir(dir).ok_or_else(|| ReaderError::io("profile folder has no parent"))?;
    let previous = create_unique_dir(parent, "previous")?;
    let mut step = 0usize;
    let mut moved_to_previous: Vec<&str> = Vec::new();
    let mut installed: Vec<&str> = Vec::new();
    let result = (|| -> Result<(), ReaderError> {
        for name in MANAGED {
            if !entry_is_file(&dir.join(name))? {
                continue;
            }
            step += 1;
            if step >= fail_at {
                return Err(ReaderError::io("profile swap interrupted"));
            }
            let src = dir.join(name);
            fs::rename(&src, previous.join(name))
                .map_err(|error| ReaderError::from_io(&src, &error))?;
            moved_to_previous.push(name);
        }
        for name in MANAGED {
            if !entry_is_file(&staged.join(name))? {
                continue;
            }
            step += 1;
            if step >= fail_at {
                return Err(ReaderError::io("profile swap interrupted"));
            }
            let src = staged.join(name);
            fs::rename(&src, dir.join(name)).map_err(|error| ReaderError::from_io(&src, &error))?;
            installed.push(name);
        }
        Ok(())
    })();

    if let Err(error) = result {
        let rollback_problems = rollback_install(
            dir,
            staged,
            &previous,
            &installed,
            &moved_to_previous,
            fail_rollback_at,
        );
        if rollback_problems.is_empty() && !directory_has_entries(&previous) {
            let _ = fs::remove_dir(&previous);
            return Err(error);
        }
        let mut notes = rollback_problems;
        if directory_has_entries(&previous) {
            notes.push(format!(
                "previous profile files remain in {}",
                previous.display()
            ));
        }
        if notes.is_empty() {
            notes.push(format!(
                "previous folder could not be removed: {}",
                previous.display()
            ));
        }
        return Err(ReaderError::io(format!(
            "restore failed ({error}); automatic rollback incomplete: {}; manual recovery may be required",
            notes.join("; ")
        ))
        .with_param("recovery_path", previous.display().to_string()));
    }

    // Staged files were all moved; remove only the now-empty staging folder.
    let _ = fs::remove_dir(staged);
    Ok(())
}

fn rollback_install(
    dir: &Path,
    staged: &Path,
    previous: &Path,
    installed: &[&str],
    moved_to_previous: &[&str],
    fail_rollback_at: usize,
) -> Vec<String> {
    let mut step = 0usize;
    let mut problems = Vec::new();
    for name in installed.iter().rev() {
        let path = dir.join(name);
        if !path.is_file() {
            continue;
        }
        step += 1;
        if step >= fail_rollback_at {
            problems.push(format!("{name} remains in the profile folder"));
            continue;
        }
        if let Err(error) = fs::rename(&path, staged.join(name)) {
            problems.push(format!("{name} could not return to staging: {error}"));
        }
    }
    for name in moved_to_previous.iter().rev() {
        let path = previous.join(name);
        if !path.is_file() {
            continue;
        }
        if fs::symlink_metadata(dir.join(name)).is_ok() {
            problems.push(format!("{name} conflicts with the profile folder"));
            continue;
        }
        step += 1;
        if step >= fail_rollback_at {
            problems.push(format!("{name} remains in {}", previous.display()));
            continue;
        }
        if let Err(error) = fs::rename(&path, dir.join(name)) {
            problems.push(format!("{name} could not be restored: {error}"));
        }
    }
    problems
}

fn directory_has_entries(dir: &Path) -> bool {
    match fs::read_dir(dir) {
        Ok(mut entries) => entries.next().is_some(),
        Err(_) => true,
    }
}

// ---------------------------------------------------------------------------
// Backup
// ---------------------------------------------------------------------------

fn backup_to(dir: &Path, folder: &Path) -> Result<PathBuf, ReaderError> {
    let limits = LIMITS;
    let work = create_unique_dir(folder, "backup-work")?;
    let result = (|| -> Result<PathBuf, ReaderError> {
        snapshot_profile(dir, &work, &limits)?;
        let archive = work.join("backup.zip");
        write_backup_zip(&work, &archive, &limits)?;
        let final_path = unique_archive_path(folder);
        fs::rename(&archive, &final_path)
            .map_err(|error| ReaderError::from_io(&final_path, &error))?;
        Ok(final_path)
    })();
    discard_stage(&work);
    result
}

fn snapshot_profile(dir: &Path, dest: &Path, limits: &Limits) -> Result<(), ReaderError> {
    let state = read_file_limited(&dir.join(STATE), limits.max_state_bytes, "state file bytes")?;
    validate_state(&state)?;
    write_new_file(&dest.join(STATE), &state)?;

    let dict_path = dir.join(dictionary::FILE_NAME);
    if entry_is_file(&dict_path)? {
        let dict = read_file_limited(&dict_path, limits.max_dictionary_bytes, "dictionary bytes")?;
        write_new_file(&dest.join(dictionary::FILE_NAME), &dict)?;
    }

    let source_db = dir.join(DB);
    let meta =
        fs::metadata(&source_db).map_err(|error| ReaderError::from_io(&source_db, &error))?;
    if !meta.is_file() {
        return Err(ReaderError::from_io(
            &source_db,
            &std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a file"),
        ));
    }
    let target_db = dest.join(DB);
    let target = target_db
        .to_str()
        .ok_or_else(|| ReaderError::io("profile path is not valid UTF-8"))?;
    let conn = rusqlite::Connection::open_with_flags(
        &source_db,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(|error| db_error(&error))?;
    conn.busy_timeout(std::time::Duration::from_secs(5))
        .map_err(|error| db_error(&error))?;
    conn.execute_batch("PRAGMA trusted_schema=OFF")
        .map_err(|error| db_error(&error))?;
    conn.execute("VACUUM INTO ?1", [target])
        .map_err(|error| db_error(&error))?;
    drop(conn);

    validate_profile(dest, limits)
}

fn write_backup_zip(dir: &Path, archive: &Path, limits: &Limits) -> Result<(), ReaderError> {
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(archive)
        .map_err(|error| ReaderError::from_io(archive, &error))?;
    let mut out = std::io::BufWriter::new(file);
    {
        let mut writer = zip::ZipWriter::new(&mut out);
        for name in MANAGED {
            let path = dir.join(name);
            if !entry_is_file(&path)? {
                if name == STATE || name == DB {
                    return Err(ReaderError::file_not_found(&path));
                }
                continue;
            }
            let options =
                zip::write::SimpleFileOptions::default().compression_method(if name == DB {
                    zip::CompressionMethod::Stored
                } else {
                    zip::CompressionMethod::Deflated
                });
            writer
                .start_file(name, options)
                .map_err(|error| zip_invalid(error.to_string()))?;
            let mut source =
                fs::File::open(&path).map_err(|error| ReaderError::from_io(&path, &error))?;
            std::io::copy(&mut source, &mut writer)
                .map_err(|error| ReaderError::from_io(&path, &error))?;
        }
        writer
            .finish()
            .map_err(|error| zip_invalid(error.to_string()))?;
    }
    out.flush()
        .map_err(|error| ReaderError::from_io(archive, &error))?;
    let file = out
        .into_inner()
        .map_err(|error| ReaderError::from_io(archive, &error.into_error()))?;
    file.sync_all()
        .map_err(|error| ReaderError::from_io(archive, &error))?;
    let size = fs::metadata(archive)
        .map_err(|error| ReaderError::from_io(archive, &error))?
        .len();
    if size > limits.max_archive_bytes {
        return Err(limit_error(format!(
            "{} bytes per backup archive",
            limits.max_archive_bytes
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Restore
// ---------------------------------------------------------------------------

fn prepare_restore(dir: &Path, archive: &Path, limits: Limits) -> Result<PathBuf, ReaderError> {
    let parent = parent_dir(dir).ok_or_else(|| ReaderError::io("profile folder has no parent"))?;
    let staged = create_unique_dir(parent, "restore")?;
    if let Err(error) = extract_archive(archive, &staged, &limits) {
        discard_stage(&staged);
        return Err(error);
    }
    if let Err(error) = validate_profile(&staged, &limits) {
        discard_stage(&staged);
        return Err(error);
    }
    Ok(staged)
}

fn extract_archive(archive_path: &Path, staged: &Path, limits: &Limits) -> Result<(), ReaderError> {
    let meta =
        fs::metadata(archive_path).map_err(|error| ReaderError::from_io(archive_path, &error))?;
    if !meta.is_file() {
        return Err(zip_invalid("backup path is not a file"));
    }
    if meta.len() > limits.max_archive_bytes {
        return Err(limit_error(format!(
            "{} bytes per backup archive",
            limits.max_archive_bytes
        )));
    }
    let mut file =
        fs::File::open(archive_path).map_err(|error| ReaderError::from_io(archive_path, &error))?;
    if declared_entry_count(&mut file, meta.len()).is_some_and(|count| count > limits.max_entries) {
        return Err(limit_error(format!(
            "{} backup entries",
            limits.max_entries
        )));
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|error| ReaderError::from_io(archive_path, &error))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| zip_invalid(error.to_string()))?;
    if archive.has_duplicate_names() {
        return Err(zip_invalid("duplicate archive entry"));
    }
    if archive.len() > limits.max_entries {
        return Err(limit_error(format!(
            "{} backup entries",
            limits.max_entries
        )));
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut total: u64 = 0;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| zip_invalid(error.to_string()))?;
        if entry.encrypted() {
            return Err(zip_invalid("encrypted archive entry"));
        }
        if entry.is_dir() {
            return Err(zip_invalid("unexpected directory entry"));
        }
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(zip_invalid("unexpected link entry"));
        }
        let name = entry
            .name()
            .map_err(|error| zip_invalid(error.to_string()))?
            .into_owned();
        if !MANAGED.contains(&name.as_str()) {
            return Err(zip_invalid(format!("unexpected archive entry: {name}")));
        }
        if !seen.insert(name.clone()) {
            return Err(zip_invalid(format!("duplicate archive entry: {name}")));
        }
        let limit = limits.entry_limit(&name);
        let declared = entry.size();
        if declared > limit {
            return Err(limit_error(format!("{limit} bytes for {name}")));
        }
        if total.saturating_add(declared) > limits.max_total_bytes() {
            return Err(limit_error(format!(
                "{} bytes extracted from backup",
                limits.max_total_bytes()
            )));
        }
        let target = staged.join(&name);
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|error| ReaderError::from_io(&target, &error))?;
        let copied = {
            let mut limited = (&mut entry).take(limit.saturating_add(1));
            std::io::copy(&mut limited, &mut out)
        };
        drop(out);
        let copied = copied.map_err(|error| zip_invalid(error.to_string()))?;
        if copied > limit {
            return Err(limit_error(format!("{limit} bytes for {name}")));
        }
        total = total.saturating_add(copied);
    }
    if !seen.contains(DB) || !seen.contains(STATE) {
        return Err(zip_invalid("backup is missing library or state file"));
    }
    Ok(())
}

fn validate_profile(dir: &Path, limits: &Limits) -> Result<(), ReaderError> {
    let entries = fs::read_dir(dir).map_err(|error| ReaderError::from_io(dir, &error))?;
    let mut present = std::collections::BTreeSet::new();
    for entry in entries {
        let entry = entry.map_err(|error| ReaderError::from_io(dir, &error))?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| ReaderError::io("profile contains a file name that is not valid UTF-8"))?;
        if !MANAGED.contains(&name.as_str()) {
            return Err(ReaderError::io(format!(
                "profile contains an unexpected entry: {name}"
            )));
        }
        let kind = entry
            .file_type()
            .map_err(|error| ReaderError::from_io(entry.path(), &error))?;
        if !kind.is_file() {
            return Err(ReaderError::io(format!(
                "profile entry is not a regular file: {name}"
            )));
        }
        present.insert(name);
    }
    if !present.contains(DB) {
        return Err(ReaderError::file_not_found(dir.join(DB)));
    }
    if !present.contains(STATE) {
        return Err(ReaderError::file_not_found(dir.join(STATE)));
    }
    let state = read_file_limited(&dir.join(STATE), limits.max_state_bytes, "state file bytes")?;
    validate_state(&state)?;
    if present.contains(dictionary::FILE_NAME) {
        let dict_path = dir.join(dictionary::FILE_NAME);
        let meta =
            fs::metadata(&dict_path).map_err(|error| ReaderError::from_io(&dict_path, &error))?;
        if meta.len() > limits.max_dictionary_bytes {
            return Err(limit_error(format!(
                "{} bytes for {}",
                limits.max_dictionary_bytes,
                dictionary::FILE_NAME
            )));
        }
        dictionary::load(dir)
            .map_err(|error| ReaderError::io(format!("{}: {error}", dictionary::FILE_NAME)))?;
    }
    let db_path = dir.join(DB);
    let meta = fs::metadata(&db_path).map_err(|error| ReaderError::from_io(&db_path, &error))?;
    if meta.len() > limits.max_db_bytes {
        return Err(limit_error(format!(
            "{} bytes for {DB}",
            limits.max_db_bytes
        )));
    }
    validate_db(&db_path)
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

fn validate_state(bytes: &[u8]) -> Result<(), ReaderError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| ReaderError::io(format!("{STATE}: invalid UTF-8")))?;
    let json: serde_json::Value = serde_json::from_str(text)
        .map_err(|_| ReaderError::io(format!("{STATE}: invalid JSON")))?;
    if json.get("version").and_then(serde_json::Value::as_u64) != Some(u64::from(SETTINGS_VERSION))
        || !json
            .get("positions")
            .is_some_and(serde_json::Value::is_object)
        || !json
            .get("preferences")
            .is_some_and(serde_json::Value::is_object)
    {
        return Err(ReaderError::io(format!(
            "{STATE}: unsupported version or incomplete state"
        )));
    }
    // Direct deserialization from the original bytes matches `Storage::load`
    // and rejects duplicate fields instead of silently keeping the last one.
    let data: AppData = serde_json::from_str(text)
        .map_err(|_| ReaderError::io(format!("{STATE}: incompatible state")))?;
    if data.version != SETTINGS_VERSION {
        return Err(ReaderError::io(format!("{STATE}: unsupported version")));
    }
    Ok(())
}

fn validate_db(path: &Path) -> Result<(), ReaderError> {
    let conn =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|error| db_error(&error))?;
    conn.busy_timeout(std::time::Duration::from_secs(5))
        .map_err(|error| db_error(&error))?;
    conn.execute_batch("PRAGMA trusted_schema=OFF")
        .map_err(|error| db_error(&error))?;

    let integrity: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|error| db_error(&error))?;
    if !integrity.eq_ignore_ascii_case("ok") {
        return Err(invalid_db("integrity check failed"));
    }

    let mut fk_check = conn
        .prepare("PRAGMA foreign_key_check")
        .map_err(|error| db_error(&error))?;
    let mut fk_rows = fk_check.query([]).map_err(|error| db_error(&error))?;
    if fk_rows.next().map_err(|error| db_error(&error))?.is_some() {
        return Err(invalid_db("foreign key check failed"));
    }
    drop(fk_rows);
    drop(fk_check);

    let unexpected: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type IN ('view', 'trigger')",
            [],
            |row| row.get(0),
        )
        .map_err(|error| db_error(&error))?;
    if unexpected != 0 {
        return Err(invalid_db("unexpected views or triggers"));
    }

    let mut table_stmt = conn
        .prepare(
            "SELECT name FROM sqlite_master \
             WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .map_err(|error| db_error(&error))?;
    let tables: Vec<String> = table_stmt
        .query_map([], |row| row.get(0))
        .map_err(|error| db_error(&error))?
        .collect::<rusqlite::Result<Vec<String>>>()
        .map_err(|error| db_error(&error))?;
    drop(table_stmt);
    for table in &tables {
        if !matches!(table.as_str(), "books" | "files" | "book_language") {
            return Err(invalid_db(format!("unexpected table: {table}")));
        }
    }
    if !tables.iter().any(|table| table == "books") || !tables.iter().any(|table| table == "files")
    {
        return Err(invalid_db("missing books or files table"));
    }
    check_columns(&conn, "books", &BOOK_COLUMNS)?;
    check_columns(&conn, "files", &FILE_COLUMNS)?;
    check_foreign_key(&conn, "files")?;
    if tables.iter().any(|table| table == "book_language") {
        // Added by the 0.10 library; backups from 0.9 do not contain it.
        check_columns(&conn, "book_language", &LANGUAGE_COLUMNS)?;
        check_foreign_key(&conn, "book_language")?;
        let orphan_languages: bool = conn
            .query_row(
                "SELECT EXISTS(
                     SELECT 1 FROM book_language LEFT JOIN books ON book_language.id = books.id
                     WHERE books.id IS NULL)",
                [],
                |row| row.get(0),
            )
            .map_err(|error| db_error(&error))?;
        if orphan_languages {
            return Err(invalid_db("language row without book"));
        }
    }

    let broken: bool = conn
        .query_row(
            "SELECT
                EXISTS(SELECT 1 FROM books LEFT JOIN files ON books.id = files.id
                       WHERE files.id IS NULL OR files.original IS NULL)
             OR EXISTS(SELECT 1 FROM files LEFT JOIN books ON files.id = books.id
                       WHERE books.id IS NULL)",
            [],
            |row| row.get(0),
        )
        .map_err(|error| db_error(&error))?;
    if broken {
        return Err(invalid_db("book without stored file or orphan file"));
    }
    Ok(())
}

fn check_columns(
    conn: &rusqlite::Connection,
    table: &str,
    expected: &[(&str, &str, bool, i64)],
) -> Result<(), ReaderError> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_xinfo({table})"))
        .map_err(|error| db_error(&error))?;
    let columns: Vec<(String, String, i64, i64, i64)> = stmt
        .query_map([], |row| {
            Ok((
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(5)?,
                row.get(6)?,
            ))
        })
        .map_err(|error| db_error(&error))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| db_error(&error))?;
    if columns.len() != expected.len() {
        return Err(invalid_db(format!("unexpected column count in {table}")));
    }
    for (index, (name, kind, not_null, pk, hidden)) in columns.iter().enumerate() {
        let (want_name, want_kind, want_not_null, want_pk) = expected[index];
        if name != want_name
            || !kind.eq_ignore_ascii_case(want_kind)
            || (*not_null != 0) != want_not_null
            || *pk != want_pk
            || *hidden != 0
        {
            return Err(invalid_db(format!(
                "incompatible column {index} in {table}"
            )));
        }
    }
    Ok(())
}

fn check_foreign_key(conn: &rusqlite::Connection, table: &str) -> Result<(), ReaderError> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA foreign_key_list({table})"))
        .map_err(|error| db_error(&error))?;
    let rows: Vec<(String, String, String, String)> = stmt
        .query_map([], |row| {
            Ok((row.get(2)?, row.get(3)?, row.get(4)?, row.get(6)?))
        })
        .map_err(|error| db_error(&error))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| db_error(&error))?;
    if rows.len() != 1 {
        return Err(invalid_db(format!(
            "{table} table has unexpected foreign keys"
        )));
    }
    let (target, from, to, on_delete) = &rows[0];
    if target != "books" || from != "id" || to != "id" || !on_delete.eq_ignore_ascii_case("CASCADE")
    {
        return Err(invalid_db(format!(
            "{table} table foreign key is incompatible"
        )));
    }
    let mut books_fk = conn
        .prepare("PRAGMA foreign_key_list(books)")
        .map_err(|error| db_error(&error))?;
    let mut books_rows = books_fk.query([]).map_err(|error| db_error(&error))?;
    if books_rows
        .next()
        .map_err(|error| db_error(&error))?
        .is_some()
    {
        return Err(invalid_db("books table has unexpected foreign keys"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn limit_error(limit: impl Into<String>) -> ReaderError {
    ReaderError::limit(limit)
}

fn zip_invalid(detail: impl Into<String>) -> ReaderError {
    ReaderError::new(ErrorKind::InvalidArchive).with_param("detail", detail)
}

fn db_error(error: &rusqlite::Error) -> ReaderError {
    ReaderError::io(format!("library database: {error}"))
}

fn invalid_db(detail: impl Into<String>) -> ReaderError {
    ReaderError::io(format!("library database: {}", detail.into()))
}

fn parent_dir(path: &Path) -> Option<&Path> {
    match path.parent() {
        Some(parent) if parent.as_os_str().is_empty() => Some(Path::new(".")),
        other => other,
    }
}

fn timestamp_parts() -> (u128, u64) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    (nanos, NEXT.fetch_add(1, Ordering::Relaxed))
}

fn create_unique_dir(parent: &Path, label: &str) -> Result<PathBuf, ReaderError> {
    for _ in 0..100 {
        let (nanos, counter) = timestamp_parts();
        let path = parent.join(format!(
            "e-reader-{label}-{}-{nanos}-{counter}",
            std::process::id()
        ));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(ReaderError::from_io(&path, &error)),
        }
    }
    Err(ReaderError::io(format!(
        "cannot create a temporary folder in {}",
        parent.display()
    )))
}

fn unique_archive_path(folder: &Path) -> PathBuf {
    for _ in 0..100 {
        let (nanos, counter) = timestamp_parts();
        let path = folder.join(format!(
            "e-reader-backup-{}-{nanos}-{counter}.zip",
            std::process::id()
        ));
        if !path.exists() {
            return path;
        }
    }
    // Extremely unlikely fallback: still a new path unless the folder races.
    folder.join(format!("e-reader-backup-{}.zip", std::process::id()))
}

/// Remove a restore staging folder only when it is a direct sibling folder
/// named like our own staging (`e-reader-restore-*`). Foreign files stay.
pub(super) fn discard_staged_restore(profile_dir: &Path, staged: &Path) {
    let Ok(meta) = fs::symlink_metadata(staged) else {
        return;
    };
    if !meta.file_type().is_dir() {
        return;
    }
    let (Ok(dir), Ok(stage)) = (fs::canonicalize(profile_dir), fs::canonicalize(staged)) else {
        return;
    };
    let (Some(dir_parent), Some(stage_parent)) = (dir.parent(), stage.parent()) else {
        return;
    };
    if dir == stage || dir_parent != stage_parent {
        return;
    }
    let Some(name) = stage.file_name().and_then(|name| name.to_str()) else {
        return;
    };
    if !name.starts_with("e-reader-restore-") || name.len() <= "e-reader-restore-".len() {
        return;
    }
    discard_stage(staged);
}

/// Remove only files this module created in a fresh staging folder, then the
/// folder itself if it is empty. Never deletes foreign entries.
fn discard_stage(dir: &Path) {
    for name in [DB, STATE, dictionary::FILE_NAME, "backup.zip"] {
        let _ = fs::remove_file(dir.join(name));
    }
    let _ = fs::remove_dir(dir);
}

fn entry_is_file(path: &Path) -> Result<bool, ReaderError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_file() => Ok(true),
        Ok(_) => Err(ReaderError::io(format!(
            "entry is not a regular file: {}",
            path.display()
        ))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(ReaderError::from_io(path, &error)),
    }
}

fn read_file_limited(path: &Path, max: u64, label: &str) -> Result<Vec<u8>, ReaderError> {
    let meta = fs::metadata(path).map_err(|error| ReaderError::from_io(path, &error))?;
    if !meta.is_file() {
        return Err(ReaderError::from_io(
            path,
            &std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a file"),
        ));
    }
    if meta.len() > max {
        return Err(limit_error(format!("{max} bytes for {label}")));
    }
    let file = fs::File::open(path).map_err(|error| ReaderError::from_io(path, &error))?;
    let mut bytes = Vec::new();
    file.take(max.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| ReaderError::from_io(path, &error))?;
    if bytes.len() as u64 > max {
        return Err(limit_error(format!("{max} bytes for {label}")));
    }
    Ok(bytes)
}

fn write_new_file(path: &Path, bytes: &[u8]) -> Result<(), ReaderError> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| ReaderError::from_io(path, &error))?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| ReaderError::from_io(path, &error))
}

fn same_or_nested(a: &Path, b: &Path) -> bool {
    let Ok(a) = fs::canonicalize(a) else {
        return false;
    };
    let Ok(b) = fs::canonicalize(b) else {
        return false;
    };
    a == b || a.starts_with(&b) || b.starts_with(&a)
}

/// Number of entries declared by the EOCD record, checked before
/// `ZipArchive::new` allocates the central directory.
fn declared_entry_count(file: &mut fs::File, len: u64) -> Option<usize> {
    if len < 22 {
        return None;
    }
    let window_len = len.min(22 + 0xFFFF);
    let start = len - window_len;
    let mut window = vec![0u8; window_len as usize];
    file.seek(SeekFrom::Start(start)).ok()?;
    file.read_exact(&mut window).ok()?;
    let position = window.windows(4).rposition(|sig| sig == b"PK\x05\x06")?;
    let eocd = &window[position..];
    if eocd.len() < 22 {
        return None;
    }
    let comment_length = u16::from_le_bytes([eocd[20], eocd[21]]) as usize;
    if position + 22 + comment_length != window.len() {
        return None;
    }
    Some(usize::from(u16::from_le_bytes([eocd[10], eocd[11]])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ErrorKind, ReadingFont, ReadingMode};
    use crate::settings::{BookRecord, Bookmark, ReadingStats, ReadingStatus};
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    struct TestRoot {
        path: PathBuf,
    }

    type ArchiveCase = (&'static str, Vec<(&'static str, Vec<u8>)>);

    impl TestRoot {
        fn new(tag: &str) -> Self {
            let base = std::env::temp_dir();
            let path = create_unique_dir(&base, &format!("test-{tag}")).expect("create test root");
            Self { path }
        }
    }

    impl Drop for TestRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn new_storage(root: &Path) -> Storage {
        let exe = root.join("exe");
        fs::create_dir_all(&exe).expect("create exe folder");
        fs::write(exe.join("portable.flag"), b"").expect("portable flag");
        Storage::with_paths(&exe, None)
    }

    fn fixture_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("epub2_nested.epub")
    }

    fn sample_state(id: &str, chapter: &str) -> AppData {
        let mut data = AppData::default();
        data.preferences.volume = 37;
        data.preferences.speech_rate = 1.5;
        let position = ReadingPosition {
            book_id: id.to_owned(),
            chapter: chapter.to_owned(),
            block: 0,
            char_offset: 2,
        };
        data.positions.insert(id.to_owned(), position.clone());
        data.speech_positions
            .insert(id.to_owned(), position.clone());
        data.book_voices
            .insert(id.to_owned(), "german/juergen".to_owned());
        data.bookmarks.insert(
            id.to_owned(),
            vec![Bookmark {
                position,
                name: Some("Test".to_owned()),
                excerpt: "Absatz".to_owned(),
            }],
        );
        data.reading_profiles.insert(
            id.to_owned(),
            ReadingProfile {
                reading_mode: ReadingMode::DoublePage,
                font_size: 26.0,
                justify: true,
                hyphenation: true,
                paragraph_spacing: 1.4,
                letter_spacing: 0.6,
                margin: 40.0,
                reader_bg_rgb: Some([0x10, 0x14, 0x18]),
                reader_text_rgb: Some([0xE0, 0xC0, 0x80]),
                ..ReadingProfile::default()
            },
        );
        data
    }

    fn sample_rules() -> Vec<dictionary::Rule> {
        vec![dictionary::Rule {
            language: None,
            phrase: "EPUB".to_owned(),
            spoken: "E Pub".to_owned(),
            case_sensitive: false,
        }]
    }

    fn zip_names(path: &Path) -> Vec<String> {
        let file = fs::File::open(path).expect("open zip");
        let mut archive = zip::ZipArchive::new(file).expect("parse zip");
        let mut names = Vec::new();
        for index in 0..archive.len() {
            let entry = archive.by_index(index).expect("entry");
            names.push(entry.name().expect("name").into_owned());
        }
        names.sort();
        names
    }

    fn write_zip(root: &Path, name: &str, entries: &[(&str, &[u8])]) -> PathBuf {
        let path = root.join(name);
        let file = fs::File::create(&path).expect("create zip file");
        let mut writer = ZipWriter::new(file);
        for (entry_name, data) in entries {
            writer
                .start_file(*entry_name, SimpleFileOptions::default())
                .expect("start entry");
            writer.write_all(data).expect("write entry");
        }
        writer.finish().expect("finish zip");
        path
    }

    /// `ZipWriter` refuses duplicate names, so build a normal archive with a
    /// same-length placeholder and patch the name in headers afterwards.
    fn write_duplicate_zip(root: &Path, name: &str, entries: &[(&str, &[u8])]) -> PathBuf {
        let placeholder = "xxxxxxxxxx";
        let path = root.join(name);
        {
            let file = fs::File::create(&path).expect("create zip file");
            let mut writer = ZipWriter::new(file);
            for (entry_name, data) in entries {
                writer
                    .start_file(*entry_name, SimpleFileOptions::default())
                    .expect("start entry");
                writer.write_all(data).expect("write entry");
            }
            writer.finish().expect("finish zip");
        }
        let bytes = fs::read(&path).expect("read zip bytes");
        let patched: Vec<u8> = {
            let mut out = Vec::with_capacity(bytes.len());
            let mut index = 0;
            while index < bytes.len() {
                if bytes[index..].starts_with(placeholder.as_bytes()) {
                    out.extend_from_slice(STATE.as_bytes());
                    index += placeholder.len();
                } else {
                    out.push(bytes[index]);
                    index += 1;
                }
            }
            out
        };
        assert!(patched.len() == bytes.len());
        fs::write(&path, patched).expect("write patched zip");
        path
    }

    fn state_bytes() -> Vec<u8> {
        let mut json = serde_json::to_vec_pretty(&AppData::default()).expect("state json");
        json.push(b'\n');
        json
    }

    fn staged_dirs(parent: &Path) -> Vec<PathBuf> {
        fs::read_dir(parent)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|entry| entry.path())
                    .filter(|path| {
                        path.file_name().is_some_and(|name| {
                            name.to_string_lossy().starts_with("e-reader-restore-")
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn backup_restore_roundtrip_edits_profiles_positions_and_dictionary() {
        let root = TestRoot::new("backup-roundtrip");
        let mut storage = new_storage(&root.path);
        let dir = storage.data_dir().to_path_buf();
        let db = dir.join(DB);
        let fixture = fixture_path();
        let original_bytes = fs::read(&fixture).expect("read fixture");
        let id = library::import(&db, &fixture).expect("import");
        let mut draft = library::edit(&db, &id).expect("edit");
        draft.entry.title = "Geändert".to_owned();
        draft.chapters[0].text = "Geänderter Absatz".to_owned();
        library::save(&db, draft).expect("save edit");
        let edited = library::open(&db, &id).expect("open edited");
        dictionary::save(&dir, &sample_rules()).expect("save dictionary");

        let chapter = edited.index().chapters[0].path.clone();
        let data = sample_state(&id, &chapter);
        storage.save(&data).expect("save state");
        let state_path = dir.join(STATE);
        let mut raw: serde_json::Value =
            serde_json::from_slice(&fs::read(&state_path).expect("read state")).expect("parse");
        // New 0.10 library data and statistics (valid shapes for both the old
        // and new AppData schema) must survive the roundtrip.
        raw["library"] = serde_json::json!({
            id.clone(): {
                "progress": 0.42,
                "opened": 1700000000,
                "finished": 0,
                "favorite": true,
                "genre": "Roman",
                "series": "Beispiel",
                "series_index": 2,
                "language": "de",
                "tags": ["Test"],
                "collections": ["Sommer"]
            }
        });
        raw["collections"] = serde_json::json!(["Sommer"]);
        raw["stats"] = serde_json::json!({"reading_seconds": 3661, "words_read": 1234});
        let mut raw_bytes = serde_json::to_vec_pretty(&raw).expect("serialize");
        raw_bytes.push(b'\n');
        fs::write(&state_path, &raw_bytes).expect("write state");
        let saved_state = storage.load();
        assert_eq!(saved_state.positions, data.positions);
        assert_eq!(saved_state.bookmarks, data.bookmarks);
        assert_eq!(saved_state.reading_profiles, data.reading_profiles);

        // Foreign files and model folders must never enter the backup.
        fs::create_dir_all(dir.join("tts")).expect("tts dir");
        fs::write(dir.join("tts/pocket-tts.exe"), b"model").expect("tts file");
        fs::write(dir.join("foreign.txt"), b"keep").expect("foreign file");

        let backups = root.path.join("backups");
        fs::create_dir_all(&backups).expect("backup folder");
        let archive = backup_to(&dir, &backups).expect("backup");
        assert!(archive.is_file());
        assert_eq!(
            zip_names(&archive),
            vec![
                DB.to_owned(),
                dictionary::FILE_NAME.to_owned(),
                STATE.to_owned()
            ]
        );
        // A second backup gets its own file and leaves the first untouched.
        let archive2 = backup_to(&dir, &backups).expect("second backup");
        assert_ne!(archive, archive2);
        assert!(archive.is_file());
        assert!(fs::read_dir(&backups).expect("backups").all(|entry| {
            !entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .contains("backup-work")
        }));

        // Fresh profile with old data, foreign files and a foreign model folder.
        let fresh_root = root.path.join("fresh");
        fs::create_dir_all(&fresh_root).expect("fresh root");
        let mut fresh = new_storage(&fresh_root);
        let dir2 = fresh.data_dir().to_path_buf();
        let mut old = AppData::default();
        old.preferences.font_size = 14.0;
        fresh.save(&old).expect("save old state");
        fs::create_dir_all(&dir2).expect("data dir");
        fs::create_dir_all(dir2.join("tts")).expect("foreign tts");
        fs::write(dir2.join("tts/model.bin"), b"model").expect("model file");
        fs::write(dir2.join("keep.txt"), b"foreign").expect("foreign file");

        let staged = prepare_restore(&dir2, &archive, LIMITS).expect("prepare restore");
        assert!(staged.is_dir());
        assert_ne!(staged, dir2);
        assert_eq!(staged.parent(), dir2.parent());
        assert_eq!(fresh.load(), old, "staging must not touch the live profile");
        install(&dir2, &staged).expect("install");
        assert!(!staged.exists(), "empty staging folder is removed");

        assert_eq!(fresh.load(), saved_state);
        assert_eq!(
            fs::read(dir2.join(STATE)).expect("restored state"),
            raw_bytes
        );
        let restored = library::open(&dir2.join(DB), &id).expect("open restored");
        assert_eq!(restored.bytes(), edited.bytes());
        assert_eq!(
            library::list(&dir2.join(DB)).expect("list")[0].title,
            "Geändert"
        );
        let exported = root.path.join("exported.epub");
        library::export(&dir2.join(DB), &id, &exported, true).expect("export original");
        assert_eq!(fs::read(&exported).expect("read export"), original_bytes);
        assert_eq!(
            dictionary::load(&dir2).expect("load dictionary"),
            sample_rules()
        );
        assert_eq!(
            fs::read(dir2.join("keep.txt")).expect("foreign file"),
            b"foreign"
        );
        assert_eq!(
            fs::read(dir2.join("tts/model.bin")).expect("model file"),
            b"model"
        );

        // The previous managed files were kept next to the profile.
        let previous = fs::read_dir(dir2.parent().expect("parent"))
            .expect("parent entries")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| {
                path.is_dir()
                    && path.file_name().is_some_and(|name| {
                        name.to_string_lossy().starts_with("e-reader-previous-")
                    })
            })
            .expect("previous profile folder");
        let previous_state: AppData =
            serde_json::from_slice(&fs::read(previous.join(STATE)).expect("previous state"))
                .expect("parse previous state");
        assert_eq!(previous_state.preferences.font_size, 14.0);
    }

    #[test]
    fn restore_accepts_legacy_090_profile_without_dictionary_or_new_fields() {
        let root = TestRoot::new("backup-legacy");
        let storage = new_storage(&root.path);
        let dir = storage.data_dir().to_path_buf();
        let db = dir.join(DB);
        let fixture = fixture_path();
        let id = library::import(&db, &fixture).expect("import");
        let chapter = library::open(&db, &id).expect("open").index().chapters[0]
            .path
            .clone();
        // 0.9 state: version 1, only the fields of that release, no dictionary.
        let legacy = format!(
            r#"{{
  "version": 1,
  "preferences": {{ "font_size": 24.0 }},
  "positions": {{
    "{id}": {{ "book_id": "{id}", "chapter": "{chapter}", "block": 1, "char_offset": 3 }}
  }}
}}
"#
        );
        fs::create_dir_all(&dir).expect("data dir");
        fs::write(dir.join(STATE), &legacy).expect("legacy state");
        assert!(!dir.join(dictionary::FILE_NAME).exists());

        let backups = root.path.join("backups");
        fs::create_dir_all(&backups).expect("backup folder");
        let archive = backup_to(&dir, &backups).expect("legacy backup");
        assert_eq!(
            zip_names(&archive),
            vec![DB.to_owned(), STATE.to_owned()],
            "missing dictionary stays optional"
        );

        let fresh_root = root.path.join("fresh");
        fs::create_dir_all(&fresh_root).expect("fresh root");
        let fresh = new_storage(&fresh_root);
        let dir2 = fresh.data_dir().to_path_buf();
        dictionary::save(&dir2, &sample_rules()).expect("old dictionary");
        let staged = prepare_restore(&dir2, &archive, LIMITS).expect("prepare");
        install(&dir2, &staged).expect("install");
        let loaded = fresh.load();
        assert_eq!(loaded.preferences.font_size, 24.0);
        assert_eq!(
            loaded.positions.get(&id).map(|p| (p.block, p.char_offset)),
            Some((1, 3))
        );
        assert_eq!(library::list(&dir2.join(DB)).expect("list").len(), 1);
        assert!(
            dictionary::load(&dir2).expect("dictionary").is_empty(),
            "restored profile matches the backup without a dictionary"
        );
        // The old dictionary was moved to the previous folder, not deleted.
        let previous = fs::read_dir(dir2.parent().expect("parent"))
            .expect("parent entries")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| {
                path.is_dir()
                    && path.file_name().is_some_and(|name| {
                        name.to_string_lossy().starts_with("e-reader-previous-")
                    })
            })
            .expect("previous folder");
        assert!(previous.join(dictionary::FILE_NAME).is_file());
    }

    #[test]
    fn backup_and_restore_accept_optional_book_language_table() {
        let root = TestRoot::new("backup-language");
        let mut storage = new_storage(&root.path);
        let dir = storage.data_dir().to_path_buf();
        let db = dir.join(DB);
        let id = library::import(&db, &fixture_path()).expect("import");
        storage.save(&AppData::default()).expect("save state");
        {
            let conn = rusqlite::Connection::open(&db).expect("open db");
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS book_language (
                     id TEXT PRIMARY KEY NOT NULL REFERENCES books(id) ON DELETE CASCADE,
                     language TEXT NOT NULL
                 );",
            )
            .expect("create book_language");
            conn.execute(
                "INSERT OR REPLACE INTO book_language (id, language) VALUES (?1, 'de')",
                [id.as_str()],
            )
            .expect("insert language");
        }
        let backups = root.path.join("backups");
        fs::create_dir_all(&backups).expect("backup folder");
        let archive = backup_to(&dir, &backups).expect("backup with book_language");

        let fresh_root = root.path.join("fresh");
        fs::create_dir_all(&fresh_root).expect("fresh root");
        let fresh = new_storage(&fresh_root);
        let dir2 = fresh.data_dir().to_path_buf();
        let staged = prepare_restore(&dir2, &archive, LIMITS).expect("prepare");
        install(&dir2, &staged).expect("install");
        let conn = rusqlite::Connection::open(dir2.join(DB)).expect("open restored db");
        let language: String = conn
            .query_row(
                "SELECT language FROM book_language WHERE id = ?1",
                [id.as_str()],
                |row| row.get(0),
            )
            .expect("language row");
        assert_eq!(language, "de");
        assert_eq!(library::list(&dir2.join(DB)).expect("list")[0].id, id);
    }

    #[test]
    fn backup_refuses_invalid_state_database_or_dictionary() {
        for case in [
            "state",
            "version",
            "duplicate-state",
            "missing-state",
            "db",
            "dictionary",
            "orphan",
        ] {
            let root = TestRoot::new(&format!("backup-invalid-{case}"));
            let mut storage = new_storage(&root.path);
            let dir = storage.data_dir().to_path_buf();
            let db = dir.join(DB);
            let id = library::import(&db, &fixture_path()).expect("import");
            let chapter = library::open(&db, &id).expect("open").index().chapters[0]
                .path
                .clone();
            storage
                .save(&sample_state(&id, &chapter))
                .expect("save state");
            match case {
                "state" => fs::write(dir.join(STATE), b"{").expect("corrupt state"),
                "version" => {
                    let mut raw: serde_json::Value =
                        serde_json::from_slice(&fs::read(dir.join(STATE)).expect("state"))
                            .expect("parse");
                    raw["version"] = serde_json::json!(2);
                    fs::write(
                        dir.join(STATE),
                        serde_json::to_vec(&raw).expect("serialize"),
                    )
                    .expect("write state");
                }
                "duplicate-state" => fs::write(
                    dir.join(STATE),
                    br#"{"version":1,"version":1,"preferences":{},"positions":{}}"#,
                )
                .expect("duplicate state fields"),
                "missing-state" => fs::remove_file(dir.join(STATE)).expect("remove state"),
                "db" => fs::write(&db, b"not a database").expect("corrupt db"),
                "dictionary" => {
                    fs::write(dir.join(dictionary::FILE_NAME), b"{").expect("corrupt dictionary")
                }
                "orphan" => {
                    let conn = rusqlite::Connection::open(&db).expect("open db");
                    conn.execute(
                        "INSERT INTO books
                         (id, title, author, description, format, words, added, last_read, cover)
                         VALUES ('orphan', 'T', 'A', 'D', 'epub', 1, 1, 0, NULL)",
                        [],
                    )
                    .expect("insert orphan");
                }
                _ => unreachable!(),
            }
            let backups = root.path.join("backups");
            fs::create_dir_all(&backups).expect("backup folder");
            assert!(
                backup_to(&dir, &backups).is_err(),
                "invalid profile ({case}) must not produce a backup"
            );
            assert_eq!(
                fs::read_dir(&backups).expect("backups").count(),
                0,
                "no archive or temp folder may remain for case {case}"
            );
        }
    }

    #[test]
    fn restore_rejects_malicious_or_invalid_archives_without_touching_profile() {
        let root = TestRoot::new("restore-invalid");
        let mut storage = new_storage(&root.path);
        let dir = storage.data_dir().to_path_buf();
        let mut old = AppData::default();
        old.preferences.font_size = 17.0;
        storage.save(&old).expect("save old state");
        library::import(&dir.join(DB), &fixture_path()).expect("import old book");
        fs::write(dir.join("keep.txt"), b"keep").expect("foreign file");
        let old_state = fs::read(dir.join(STATE)).expect("old state");
        let old_db = fs::read(dir.join(DB)).expect("old db");
        let state = state_bytes();

        let wrong_schema = root.path.join("wrong-schema.sqlite3");
        {
            let conn = rusqlite::Connection::open(&wrong_schema).expect("open wrong db");
            conn.execute_batch(
                "CREATE TABLE books (id TEXT PRIMARY KEY NOT NULL, title TEXT NOT NULL);
                 CREATE TABLE files (id TEXT PRIMARY KEY NOT NULL, original BLOB NOT NULL, current BLOB);",
            )
            .expect("wrong schema");
            drop(conn);
        }
        let wrong_schema_bytes = fs::read(&wrong_schema).expect("read wrong schema");
        let corrupt_db = b"not an sqlite database";
        let invalid_state = b"{";
        let wrong_version = br#"{"version":2,"preferences":{},"positions":{}}"#;
        let duplicate_state = br#"{"version":1,"version":1,"preferences":{},"positions":{}}"#;
        let incomplete_state = br#"{"version":1,"preferences":{}}"#;
        let bad_dictionary = b"{";

        let cases: Vec<ArchiveCase> = vec![
            (
                "extra-entry",
                vec![
                    (DB, old_db.clone()),
                    (STATE, state.clone()),
                    ("tts/pocket-tts.exe", b"model".to_vec()),
                ],
            ),
            (
                "path-entry",
                vec![
                    (DB, old_db.clone()),
                    (STATE, state.clone()),
                    ("../evil.txt", b"evil".to_vec()),
                ],
            ),
            (
                "absolute-entry",
                vec![
                    (DB, old_db.clone()),
                    (STATE, state.clone()),
                    ("/absolute.txt", b"evil".to_vec()),
                ],
            ),
            ("missing-state", vec![(DB, old_db.clone())]),
            ("missing-db", vec![(STATE, state.clone())]),
            (
                "corrupt-db",
                vec![(DB, corrupt_db.to_vec()), (STATE, state.clone())],
            ),
            (
                "wrong-schema",
                vec![(DB, wrong_schema_bytes), (STATE, state.clone())],
            ),
            (
                "invalid-state",
                vec![(DB, old_db.clone()), (STATE, invalid_state.to_vec())],
            ),
            (
                "wrong-version",
                vec![(DB, old_db.clone()), (STATE, wrong_version.to_vec())],
            ),
            (
                "duplicate-state",
                vec![(DB, old_db.clone()), (STATE, duplicate_state.to_vec())],
            ),
            (
                "incomplete-state",
                vec![(DB, old_db.clone()), (STATE, incomplete_state.to_vec())],
            ),
            (
                "invalid-dictionary",
                vec![
                    (DB, old_db.clone()),
                    (STATE, state.clone()),
                    (dictionary::FILE_NAME, bad_dictionary.to_vec()),
                ],
            ),
        ];

        for (name, entries) in cases {
            let entries: Vec<(&str, &[u8])> = entries
                .iter()
                .map(|(entry_name, data)| (*entry_name, data.as_slice()))
                .collect();
            let archive = write_zip(&root.path, &format!("{name}.zip"), &entries);
            assert!(
                prepare_restore(&dir, &archive, LIMITS).is_err(),
                "archive {name} must be rejected"
            );
            assert_eq!(
                storage.load(),
                old,
                "live state must stay unchanged after {name}"
            );
            assert_eq!(fs::read(dir.join(STATE)).expect("state"), old_state);
            assert_eq!(fs::read(dir.join(DB)).expect("db"), old_db);
            assert_eq!(fs::read(dir.join("keep.txt")).expect("foreign"), b"keep");
            assert!(
                !dir.join("evil.txt").exists(),
                "no extraction outside staging for {name}"
            );
            assert!(
                staged_dirs(dir.parent().expect("parent")).is_empty(),
                "staging folder cleaned for {name}"
            );
        }

        // Non-ZIP input.
        let garbage = root.path.join("garbage.zip");
        fs::write(&garbage, b"not a zip").expect("garbage");
        assert!(prepare_restore(&dir, &garbage, LIMITS).is_err());
        assert!(staged_dirs(dir.parent().expect("parent")).is_empty());

        // Size limits are enforced even when the archive declares more data.
        let base = write_zip(&root.path, "base.zip", &[(DB, &old_db), (STATE, &state)]);
        let mut small = LIMITS;
        small.max_state_bytes = 16;
        assert_eq!(
            prepare_restore(&dir, &base, small)
                .expect_err("oversized state")
                .kind,
            ErrorKind::LimitExceeded
        );
        let mut small = LIMITS;
        small.max_archive_bytes = 16;
        assert_eq!(
            prepare_restore(&dir, &base, small)
                .expect_err("oversized archive")
                .kind,
            ErrorKind::LimitExceeded
        );
        let mut small = LIMITS;
        small.max_entries = 1;
        assert_eq!(
            prepare_restore(&dir, &base, small)
                .expect_err("too many entries")
                .kind,
            ErrorKind::LimitExceeded
        );
        assert!(staged_dirs(dir.parent().expect("parent")).is_empty());

        // Duplicate entries must be rejected even with otherwise valid files.
        let duplicate = write_duplicate_zip(
            &root.path,
            "duplicate-entry.zip",
            &[
                (DB, old_db.as_slice()),
                (STATE, state.as_slice()),
                ("xxxxxxxxxx", state.as_slice()),
            ],
        );
        assert!(prepare_restore(&dir, &duplicate, LIMITS).is_err());
        assert_eq!(storage.load(), old);
        assert!(staged_dirs(dir.parent().expect("parent")).is_empty());

        let _ = fs::remove_file(&wrong_schema);
        assert_eq!(storage.load(), old);
    }

    #[test]
    fn failed_install_rolls_back_previous_files_and_keeps_foreign_entries() {
        let root = TestRoot::new("install-rollback");
        let live_root = root.path.join("live");
        fs::create_dir_all(&live_root).expect("live root");
        let mut live = new_storage(&live_root);
        let dir = live.data_dir().to_path_buf();
        let db = dir.join(DB);
        let id = library::import(&db, &fixture_path()).expect("import");
        let chapter = library::open(&db, &id).expect("open").index().chapters[0]
            .path
            .clone();
        let mut old = sample_state(&id, &chapter);
        old.preferences.font_size = 15.0;
        live.save(&old).expect("save old");
        dictionary::save(&dir, &sample_rules()).expect("old dictionary");
        fs::create_dir_all(dir.join("tts")).expect("tts");
        fs::write(dir.join("tts/model.bin"), b"model").expect("model");
        fs::write(dir.join("keep.txt"), b"keep").expect("foreign");

        let new_state_root = root.path.join("new");
        fs::create_dir_all(&new_state_root).expect("new root");
        let mut new_storage_instance = new_storage(&new_state_root);
        let new_dir = new_storage_instance.data_dir().to_path_buf();
        let new_id = library::import(&new_dir.join(DB), &fixture_path()).expect("import new");
        let new_chapter = library::open(&new_dir.join(DB), &new_id)
            .expect("open new")
            .index()
            .chapters[0]
            .path
            .clone();
        let mut new_data = sample_state(&new_id, &new_chapter);
        new_data.preferences.font_size = 31.0;
        new_storage_instance.save(&new_data).expect("save new");
        dictionary::save(&new_dir, &[]).expect("new dictionary");
        let backups = root.path.join("backups");
        fs::create_dir_all(&backups).expect("backups");
        let archive = backup_to(&new_dir, &backups).expect("backup new");

        let before_state = fs::read(dir.join(STATE)).expect("old state");
        let before_db = fs::read(dir.join(DB)).expect("old db");
        let before_dict = fs::read(dir.join(dictionary::FILE_NAME)).expect("old dict");
        let staged = prepare_restore(&dir, &archive, LIMITS).expect("prepare");
        let staged_db = fs::read(staged.join(DB)).expect("staged db");

        // Fail after moving the live state and installing the staged database.
        assert!(install_inner(&dir, &staged, 5, usize::MAX).is_err());
        assert_eq!(live.load(), old);
        assert_eq!(fs::read(dir.join(STATE)).expect("state"), before_state);
        assert_eq!(fs::read(dir.join(DB)).expect("db"), before_db);
        assert_eq!(
            fs::read(dir.join(dictionary::FILE_NAME)).expect("dict"),
            before_dict
        );
        assert_eq!(fs::read(dir.join("keep.txt")).expect("foreign"), b"keep");
        assert_eq!(
            fs::read(dir.join("tts/model.bin")).expect("model"),
            b"model"
        );
        assert_eq!(
            fs::read(staged.join(DB)).expect("staged db restored"),
            staged_db
        );
        assert!(
            !fs::read_dir(dir.parent().expect("parent"))
                .expect("entries")
                .filter_map(Result::ok)
                .any(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("e-reader-previous-")),
            "empty previous folder is removed after rollback"
        );
        let _ = fs::remove_dir_all(&staged);
    }

    #[test]
    fn install_refuses_non_file_entries_before_touching_live_profile() {
        let root = TestRoot::new("install-blocked");
        let mut storage = new_storage(&root.path);
        let dir = storage.data_dir().to_path_buf();
        storage.save(&AppData::default()).expect("save");
        fs::remove_file(dir.join(STATE)).expect("remove state");
        fs::create_dir(dir.join(STATE)).expect("state is a directory");
        fs::write(dir.join("keep.txt"), b"keep").expect("foreign");

        let other_root = root.path.join("other");
        fs::create_dir_all(&other_root).expect("other root");
        let mut other = new_storage(&other_root);
        let other_dir = other.data_dir().to_path_buf();
        library::import(&other_dir.join(DB), &fixture_path()).expect("import");
        other.save(&AppData::default()).expect("save other");
        // Rename the valid empty profile into a staging folder.
        let staged = other_dir.with_file_name("staged-profile");
        fs::rename(&other_dir, &staged).expect("move staged profile");
        assert!(install(&dir, &staged).is_err());
        assert!(dir.join(STATE).is_dir(), "live directory entry survives");
        assert_eq!(fs::read(dir.join("keep.txt")).expect("foreign"), b"keep");
        assert_eq!(
            fs::read_dir(dir.parent().expect("parent"))
                .expect("entries")
                .filter_map(Result::ok)
                .filter(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("e-reader-previous-"))
                .count(),
            0
        );
        let _ = fs::remove_dir_all(&staged);
    }

    type ArchiveEntries<'a> = Vec<(&'a str, &'a [u8])>;

    type EntrySnapshot = (
        String,
        String,
        String,
        String,
        String,
        usize,
        i64,
        i64,
        Option<Vec<u8>>,
    );

    fn entry_snapshot(entry: &library::Entry) -> EntrySnapshot {
        (
            entry.id.clone(),
            entry.title.clone(),
            entry.author.clone(),
            entry.description.clone(),
            entry.format.clone(),
            entry.words,
            entry.added,
            entry.last_read,
            entry.cover.clone(),
        )
    }

    /// Full 0.10 library roundtrip in fresh temporary profiles: two originals,
    /// edited reading edition, real AppData (favorites, collections, genres,
    /// tags, series volumes 2 and 10, statuses, statistics, 0.9 reading
    /// profiles, positions, speech positions, voices, bookmarks), dictionary,
    /// real `src/library.rs` schema, and rejected faulty archives.
    #[test]
    fn full_010_library_roundtrip_into_fresh_profile() {
        let root = TestRoot::new("backup-010-roundtrip");
        let mut storage = new_storage(&root.path);
        let dir = storage.data_dir().to_path_buf();
        let db = dir.join(DB);
        let fixture_a = fixture_path();
        let fixture_b = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("epub3_two_ids.epub");
        let original_a = fs::read(&fixture_a).expect("read fixture a");
        let original_b = fs::read(&fixture_b).expect("read fixture b");

        let id_a = library::import(&db, &fixture_a).expect("import a");
        let id_b = library::import(&db, &fixture_b).expect("import b");
        assert_ne!(id_a, id_b);

        // Book A: edited reading edition and metadata.
        let mut draft = library::edit(&db, &id_a).expect("edit a");
        assert!(draft.chapters.len() >= 3, "fixture a has three chapters");
        draft.entry.title = "Bearbeitete Ausgabe".to_owned();
        draft.entry.author = "Neue Autorin".to_owned();
        draft.entry.description = "Überarbeitete Beschreibung".to_owned();
        draft.chapters[0].text = "Bearbeiteter erster Absatz der Lesefassung.".to_owned();
        draft.chapters[1].text = "Bearbeiteter zweiter Absatz der Lesefassung.".to_owned();
        library::save(&db, draft.clone()).expect("save edit");

        // Opening A makes it the most recently read book; B stays never opened.
        let chapter_a = library::open(&db, &id_a).expect("open a").index().chapters[0]
            .path
            .clone();
        let book_b = EpubBook::open_bytes(original_b.clone()).expect("open fixture b");
        let chapter_b = book_b.index().chapters[0].path.clone();

        let languages_before = library::languages(&db).expect("languages before");
        assert_eq!(languages_before.get(&id_a).map(String::as_str), Some("de"));
        assert_eq!(languages_before.get(&id_b).map(String::as_str), Some("de"));

        let edited_export = root.path.join("edited-before.epub");
        library::export(&db, &id_a, &edited_export, false).expect("export edited");
        let edited_bytes = fs::read(&edited_export).expect("read edited export");
        assert_ne!(
            edited_bytes, original_a,
            "edited edition differs from original"
        );

        let position_a = ReadingPosition {
            book_id: id_a.clone(),
            chapter: chapter_a.clone(),
            block: 2,
            char_offset: 5,
        };
        let speech_a = ReadingPosition {
            book_id: id_a.clone(),
            chapter: chapter_a.clone(),
            block: 0,
            char_offset: 7,
        };
        let position_b = ReadingPosition {
            book_id: id_b.clone(),
            chapter: chapter_b.clone(),
            block: 0,
            char_offset: 1,
        };
        let speech_b = ReadingPosition {
            book_id: id_b.clone(),
            chapter: chapter_b.clone(),
            block: 2,
            char_offset: 3,
        };
        let bookmarks_a = vec![
            Bookmark {
                position: position_a.clone(),
                name: Some("Anfang".to_owned()),
                excerpt: "Bearbeiteter erster Absatz".to_owned(),
            },
            Bookmark {
                position: speech_a.clone(),
                name: None,
                excerpt: "Zweiter Absatz".to_owned(),
            },
        ];
        let bookmarks_b = vec![Bookmark {
            position: position_b.clone(),
            name: Some("Abschnitt B".to_owned()),
            excerpt: "EPUB3-ZIELSATZ-B".to_owned(),
        }];
        let profile_a = ReadingProfile {
            reading_mode: ReadingMode::DoublePage,
            reading_font: ReadingFont::Sans,
            system_font: Some("Georgia".to_owned()),
            font_size: 26.0,
            line_height: 1.5,
            max_column_width: 720.0,
            margin: 40.0,
            justify: true,
            hyphenation: true,
            paragraph_spacing: 1.4,
            letter_spacing: 0.6,
            reader_bg_rgb: Some([0x10, 0x14, 0x18]),
            reader_text_rgb: Some([0xE0, 0xC0, 0x80]),
        };
        let profile_b = ReadingProfile {
            reading_mode: ReadingMode::SinglePage,
            reading_font: ReadingFont::Serif,
            system_font: None,
            font_size: 18.0,
            line_height: 1.3,
            max_column_width: 600.0,
            margin: 24.0,
            justify: false,
            hyphenation: false,
            paragraph_spacing: 0.9,
            letter_spacing: 0.0,
            reader_bg_rgb: None,
            reader_text_rgb: None,
        };
        let record_a = BookRecord {
            progress: 1.0,
            opened: 1700000100,
            finished: 1700000200,
            favorite: true,
            genre: "Fantasy".to_owned(),
            series: "Chroniken".to_owned(),
            series_index: 2,
            language: "de".to_owned(),
            tags: vec!["Abenteuer".to_owned(), "Klassiker".to_owned()],
            collections: vec!["Favoriten".to_owned(), "Sommer".to_owned()],
        };
        let record_b = BookRecord {
            progress: 0.42,
            opened: 1700000300,
            finished: 0,
            favorite: false,
            genre: "Roman".to_owned(),
            series: "Chroniken".to_owned(),
            series_index: 10,
            language: "en".to_owned(),
            tags: vec!["Sommer".to_owned()],
            collections: vec!["Sommer".to_owned()],
        };
        let stats = ReadingStats {
            reading_seconds: 3661,
            words_read: 12345,
        };
        assert_eq!(stats.words_per_minute(), Some(202));

        let mut data = AppData::default();
        data.preferences.volume = 55;
        data.preferences.speech_rate = 1.25;
        data.positions.insert(id_a.clone(), position_a.clone());
        data.positions.insert(id_b.clone(), position_b.clone());
        data.speech_positions.insert(id_a.clone(), speech_a.clone());
        data.speech_positions.insert(id_b.clone(), speech_b.clone());
        data.book_voices
            .insert(id_a.clone(), "german/juergen".to_owned());
        data.book_voices
            .insert(id_b.clone(), "english/alba".to_owned());
        data.bookmarks.insert(id_a.clone(), bookmarks_a.clone());
        data.bookmarks.insert(id_b.clone(), bookmarks_b.clone());
        data.reading_profiles
            .insert(id_a.clone(), profile_a.clone());
        data.reading_profiles
            .insert(id_b.clone(), profile_b.clone());
        data.library.insert(id_a.clone(), record_a.clone());
        data.library.insert(id_b.clone(), record_b.clone());
        data.collections = vec!["Favoriten".to_owned(), "Sommer".to_owned()];
        data.stats = stats.clone();
        storage.save(&data).expect("save state");
        let rules = sample_rules();
        dictionary::save(&dir, &rules).expect("save dictionary");
        let state_bytes = fs::read(dir.join(STATE)).expect("state bytes");
        let saved_state = storage.load();
        assert_eq!(saved_state.library.get(&id_a), Some(&record_a));
        assert_eq!(saved_state.library.get(&id_b), Some(&record_b));
        assert_eq!(saved_state.collections, ["Favoriten", "Sommer"]);
        assert_eq!(saved_state.stats, stats);
        assert_eq!(saved_state.reading_profiles.get(&id_a), Some(&profile_a));
        assert_eq!(saved_state.reading_profiles.get(&id_b), Some(&profile_b));

        let entries_before: Vec<EntrySnapshot> = library::list(&db)
            .expect("list before")
            .iter()
            .map(entry_snapshot)
            .collect();
        assert_eq!(
            entries_before
                .iter()
                .map(|entry| entry.0.as_str())
                .collect::<Vec<_>>(),
            vec![id_a.as_str(), id_b.as_str()],
            "library order before backup"
        );

        // Real backup reads the actual src/library.rs schema including book_language.
        let backups = root.path.join("backups");
        fs::create_dir_all(&backups).expect("backup folder");
        let archive = backup_to(&dir, &backups).expect("backup 0.10 profile");
        assert_eq!(
            zip_names(&archive),
            vec![
                DB.to_owned(),
                dictionary::FILE_NAME.to_owned(),
                STATE.to_owned()
            ]
        );

        // Fresh empty temporary profile.
        let fresh_root = root.path.join("fresh");
        fs::create_dir_all(&fresh_root).expect("fresh root");
        let fresh = new_storage(&fresh_root);
        let dir2 = fresh.data_dir().to_path_buf();
        let staged = prepare_restore(&dir2, &archive, LIMITS).expect("prepare restore");
        install(&dir2, &staged).expect("install");
        assert!(!staged.exists(), "empty staging folder is removed");

        // State reloads identically, including order and filter basis.
        let loaded = fresh.load();
        assert_eq!(loaded, saved_state, "all state data must be identical");
        assert_eq!(
            fs::read(dir2.join(STATE)).expect("restored state bytes"),
            state_bytes
        );
        assert_eq!(loaded.library.get(&id_a), Some(&record_a));
        assert_eq!(loaded.library.get(&id_b), Some(&record_b));
        assert_eq!(loaded.collections, ["Favoriten", "Sommer"]);
        assert_eq!(loaded.stats, stats);
        assert_eq!(loaded.stats.words_per_minute(), stats.words_per_minute());
        assert_eq!(loaded.positions.get(&id_a), Some(&position_a));
        assert_eq!(loaded.positions.get(&id_b), Some(&position_b));
        assert_eq!(loaded.speech_positions.get(&id_a), Some(&speech_a));
        assert_eq!(loaded.speech_positions.get(&id_b), Some(&speech_b));
        assert_eq!(
            loaded.book_voices.get(&id_a).map(String::as_str),
            Some("german/juergen")
        );
        assert_eq!(
            loaded.book_voices.get(&id_b).map(String::as_str),
            Some("english/alba")
        );
        assert_eq!(loaded.bookmarks.get(&id_a), Some(&bookmarks_a));
        assert_eq!(loaded.bookmarks.get(&id_b), Some(&bookmarks_b));
        assert_eq!(loaded.reading_profiles.get(&id_a), Some(&profile_a));
        assert_eq!(loaded.reading_profiles.get(&id_b), Some(&profile_b));

        assert_eq!(loaded.library[&id_a].status(), ReadingStatus::Read);
        assert_eq!(loaded.library[&id_b].status(), ReadingStatus::Reading);
        assert_eq!(loaded.library.values().filter(|r| r.favorite).count(), 1);
        let mut volumes: Vec<u32> = loaded
            .library
            .values()
            .filter(|r| r.series == "Chroniken")
            .map(|r| r.series_index)
            .collect();
        volumes.sort_unstable();
        assert_eq!(volumes, [2, 10], "numeric volume order survives");
        assert!(loaded.library[&id_a]
            .collections
            .contains(&"Favoriten".to_owned()));
        assert!(loaded.library[&id_b]
            .collections
            .contains(&"Sommer".to_owned()));
        assert!(loaded.library[&id_a].tags.contains(&"Abenteuer".to_owned()));
        assert_eq!(loaded.library[&id_b].language, "en");

        // Library database: order, metadata, languages, edit, originals.
        let restored_db = dir2.join(DB);
        let entries_after: Vec<EntrySnapshot> = library::list(&restored_db)
            .expect("list after")
            .iter()
            .map(entry_snapshot)
            .collect();
        assert_eq!(entries_after, entries_before, "entries and order identical");
        assert_eq!(
            library::languages(&restored_db).expect("languages after"),
            languages_before
        );
        let edited_after = library::edit(&restored_db, &id_a).expect("edit restored");
        assert_eq!(edited_after.chapters, draft.chapters);
        assert_eq!(entry_snapshot(&edited_after.entry), entries_before[0]);

        let restored_export = root.path.join("edited-after.epub");
        library::export(&restored_db, &id_a, &restored_export, false)
            .expect("export edited restored");
        assert_eq!(
            fs::read(&restored_export).expect("edited after"),
            edited_bytes,
            "edited edition identical after reload"
        );
        let original_export_a = root.path.join("orig-a.epub");
        library::export(&restored_db, &id_a, &original_export_a, true).expect("export orig a");
        assert_eq!(
            fs::read(&original_export_a).expect("orig a"),
            original_a,
            "original A unchanged despite edit"
        );
        let original_export_b = root.path.join("orig-b.epub");
        library::export(&restored_db, &id_b, &original_export_b, true).expect("export orig b");
        assert_eq!(fs::read(&original_export_b).expect("orig b"), original_b);
        assert_eq!(dictionary::load(&dir2).expect("dictionary"), rules);

        // Faulty archives based on the real schema stay rejected; profile untouched.
        let restored_db_bytes = fs::read(&restored_db).expect("restored db bytes");
        let restored_state_bytes = fs::read(dir2.join(STATE)).expect("restored state");
        let restored_dict_bytes =
            fs::read(dir2.join(dictionary::FILE_NAME)).expect("restored dictionary");
        let view_db = root.path.join("view.sqlite3");
        fs::copy(&restored_db, &view_db).expect("copy db");
        {
            let conn = rusqlite::Connection::open(&view_db).expect("open copy");
            conn.execute_batch("CREATE VIEW leaked AS SELECT id FROM books;")
                .expect("create view");
        }
        let view_db_bytes = fs::read(&view_db).expect("view db bytes");
        let faulty: [(&str, ArchiveEntries); 3] = [
            (
                "extra-entry",
                vec![
                    (DB, restored_db_bytes.as_slice()),
                    (STATE, restored_state_bytes.as_slice()),
                    (dictionary::FILE_NAME, restored_dict_bytes.as_slice()),
                    ("tts/model.bin", b"model".as_slice()),
                ],
            ),
            (
                "view-schema",
                vec![
                    (DB, view_db_bytes.as_slice()),
                    (STATE, restored_state_bytes.as_slice()),
                ],
            ),
            (
                "broken-db",
                vec![
                    (DB, b"not a database".as_slice()),
                    (STATE, restored_state_bytes.as_slice()),
                ],
            ),
        ];
        for (name, entries) in faulty {
            let bad = write_zip(&root.path, &format!("faulty-{name}.zip"), &entries);
            assert!(
                prepare_restore(&dir2, &bad, LIMITS).is_err(),
                "faulty archive {name} must be rejected"
            );
            assert_eq!(
                fs::read(dir2.join(STATE)).expect("state"),
                restored_state_bytes,
                "state untouched after {name}"
            );
            assert_eq!(
                fs::read(&restored_db).expect("db"),
                restored_db_bytes,
                "db untouched after {name}"
            );
            assert_eq!(fresh.load(), saved_state);
            assert!(
                staged_dirs(dir2.parent().expect("parent")).is_empty(),
                "staging cleaned after {name}"
            );
        }
    }

    fn staged_restore_for(root: &Path, dir: &Path) -> (PathBuf, Vec<u8>, Vec<u8>, Vec<u8>) {
        let other_root = root.join("backup-source");
        fs::create_dir_all(&other_root).expect("backup source root");
        let mut other = new_storage(&other_root);
        let other_dir = other.data_dir().to_path_buf();
        let db = other_dir.join(DB);
        let id = library::import(&db, &fixture_path()).expect("import source");
        let chapter = library::open(&db, &id)
            .expect("open source")
            .index()
            .chapters[0]
            .path
            .clone();
        other
            .save(&sample_state(&id, &chapter))
            .expect("save source state");
        dictionary::save(&other_dir, &sample_rules()).expect("save source dictionary");
        let backups = root.join("backups");
        fs::create_dir_all(&backups).expect("backup folder");
        let archive = backup_to(&other_dir, &backups).expect("backup source");
        let staged = prepare_restore(dir, &archive, LIMITS).expect("prepare restore");
        let staged_db = fs::read(staged.join(DB)).expect("staged db");
        let staged_state = fs::read(staged.join(STATE)).expect("staged state");
        let staged_dict = fs::read(staged.join(dictionary::FILE_NAME)).expect("staged dict");
        (staged, staged_db, staged_state, staged_dict)
    }

    #[test]
    fn install_refuses_stale_sqlite_sidecars_before_touching_live_profile() {
        for suffix in ["-journal", "-wal", "-shm"] {
            let root = TestRoot::new(&format!("install-sidecar{}", &suffix[1..]));
            let live_root = root.path.join("live");
            fs::create_dir_all(&live_root).expect("live root");
            let mut live = new_storage(&live_root);
            let dir = live.data_dir().to_path_buf();
            let db = dir.join(DB);
            let id = library::import(&db, &fixture_path()).expect("import live");
            let chapter = library::open(&db, &id).expect("open live").index().chapters[0]
                .path
                .clone();
            let mut old = sample_state(&id, &chapter);
            old.preferences.font_size = 16.0;
            live.save(&old).expect("save live");
            dictionary::save(&dir, &sample_rules()).expect("save live dictionary");
            fs::write(dir.join("keep.txt"), b"keep").expect("foreign");
            let before_state = fs::read(dir.join(STATE)).expect("state");
            let before_db = fs::read(dir.join(DB)).expect("db");
            let before_dict = fs::read(dir.join(dictionary::FILE_NAME)).expect("dict");

            let sidecar = dir.join(format!("{DB}{suffix}"));
            fs::write(&sidecar, b"stale sidecar").expect("sidecar");
            let (staged, staged_db, staged_state, staged_dict) =
                staged_restore_for(&root.path, &dir);

            let error = install(&dir, &staged).expect_err("sidecar must block install");
            assert_eq!(error.kind, ErrorKind::Io);
            assert!(
                error
                    .params
                    .get("detail")
                    .is_some_and(|detail| detail.contains("sidecar")),
                "error must name the sidecar conflict: {error}"
            );
            assert_eq!(
                fs::read(&sidecar).expect("sidecar kept"),
                b"stale sidecar",
                "sidecar {suffix} must not be deleted"
            );
            assert_eq!(fs::read(dir.join(STATE)).expect("state"), before_state);
            assert_eq!(fs::read(dir.join(DB)).expect("db"), before_db);
            assert_eq!(
                fs::read(dir.join(dictionary::FILE_NAME)).expect("dict"),
                before_dict
            );
            assert_eq!(fs::read(dir.join("keep.txt")).expect("foreign"), b"keep");
            assert_eq!(live.load(), old);
            assert_eq!(fs::read(staged.join(DB)).expect("staged db"), staged_db);
            assert_eq!(
                fs::read(staged.join(STATE)).expect("staged state"),
                staged_state
            );
            assert_eq!(
                fs::read(staged.join(dictionary::FILE_NAME)).expect("staged dict"),
                staged_dict
            );
            assert!(
                !fs::read_dir(dir.parent().expect("parent"))
                    .expect("entries")
                    .filter_map(Result::ok)
                    .any(|entry| entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with("e-reader-previous-")),
                "no previous folder may be created for sidecar {suffix}"
            );
        }
    }

    #[test]
    fn install_reports_preserved_previous_folder_when_rollback_fails() {
        let root = TestRoot::new("install-rollback-fail");
        let live_root = root.path.join("live");
        fs::create_dir_all(&live_root).expect("live root");
        let mut live = new_storage(&live_root);
        let dir = live.data_dir().to_path_buf();
        let db = dir.join(DB);
        let id = library::import(&db, &fixture_path()).expect("import live");
        let chapter = library::open(&db, &id).expect("open live").index().chapters[0]
            .path
            .clone();
        let mut old = sample_state(&id, &chapter);
        old.preferences.font_size = 19.0;
        live.save(&old).expect("save live");
        dictionary::save(&dir, &sample_rules()).expect("save live dictionary");
        let before_state = fs::read(dir.join(STATE)).expect("state");
        let before_db = fs::read(dir.join(DB)).expect("db");
        let (staged, ..) = staged_restore_for(&root.path, &dir);

        // Forward swap fails while installing the staged state; the first
        // rollback rename also fails, so the old files must stay in `previous`.
        let error = install_inner(&dir, &staged, 5, 1).expect_err("install must fail");
        let detail = error.params.get("detail").expect("io error detail").clone();
        assert_eq!(error.kind, ErrorKind::Io);
        assert!(
            detail.contains("manual recovery"),
            "app must see that manual recovery may be needed: {detail}"
        );
        let previous = fs::read_dir(dir.parent().expect("parent"))
            .expect("parent entries")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| {
                path.is_dir()
                    && path.file_name().is_some_and(|name| {
                        name.to_string_lossy().starts_with("e-reader-previous-")
                    })
            })
            .expect("previous folder must be preserved");
        let previous_path = previous.display().to_string();
        assert!(
            detail.contains(&previous_path),
            "error must name the preserved previous folder: {detail}"
        );
        assert_eq!(
            error.params.get("recovery_path").map(String::as_str),
            Some(previous_path.as_str()),
            "structured recovery path must identify the previous profile"
        );
        assert_eq!(
            fs::read(previous.join(DB)).expect("previous db kept"),
            before_db,
            "old library must not be discarded"
        );
        assert_eq!(
            fs::read(previous.join(STATE)).expect("previous state kept"),
            before_state,
            "old state must not be discarded"
        );
        assert!(
            previous.join(dictionary::FILE_NAME).is_file(),
            "old dictionary stays recoverable"
        );
    }

    #[test]
    fn failed_zip_write_cleans_only_known_temp_files() {
        let root = TestRoot::new("backup-zip-cleanup");
        let work = root.path.join("work");
        fs::create_dir(&work).expect("work folder");
        let archive = work.join("backup.zip");
        // Missing library file fails after the temporary ZIP was created.
        assert!(write_backup_zip(&work, &archive, &LIMITS).is_err());
        assert!(archive.is_file(), "partial own ZIP exists until cleanup");
        discard_stage(&work);
        assert!(!archive.exists(), "partial backup.zip must be removed");
        assert!(!work.exists(), "empty work folder must be removed");

        // Cleanup never removes foreign files or a non-empty folder.
        let work2 = root.path.join("work2");
        fs::create_dir(&work2).expect("work2 folder");
        fs::write(work2.join("backup.zip"), b"partial").expect("partial zip");
        fs::write(work2.join("foreign.txt"), b"keep").expect("foreign file");
        discard_stage(&work2);
        assert!(!work2.join("backup.zip").exists());
        assert_eq!(
            fs::read(work2.join("foreign.txt")).expect("foreign kept"),
            b"keep"
        );
        assert!(work2.is_dir(), "non-empty folder must stay");
    }
}
