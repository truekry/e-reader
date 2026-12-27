//! Versioned, atomically written settings and reading positions.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::model::{
    ErrorKind, Preferences, ReaderError, ReadingPosition, ReadingProfile, SETTINGS_VERSION,
};

/// Longest accepted bookmark name in Unicode scalar values.
pub const BOOKMARK_NAME_MAX: usize = 120;
/// Longest stored automatic bookmark excerpt in Unicode scalar values
/// (a single trailing `…` is added when the text is cut).
pub const BOOKMARK_EXCERPT_MAX: usize = 90;

/// One persistent bookmark of a book.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bookmark {
    pub position: ReadingPosition,
    /// Optional user-given name; `None` falls back to chapter title and excerpt.
    #[serde(default)]
    pub name: Option<String>,
    /// Short excerpt at the stored position (empty when unavailable).
    #[serde(default)]
    pub excerpt: String,
}

/// Trim a bookmark name, enforce the length limit and drop empty names.
pub fn clean_bookmark_name(name: Option<String>) -> Option<String> {
    let trimmed = name?.trim().to_owned();
    if trimmed.is_empty() {
        return None;
    }
    let mut clean: String = trimmed.chars().take(BOOKMARK_NAME_MAX).collect();
    clean.truncate(clean.trim_end().len());
    (!clean.is_empty()).then_some(clean)
}

/// Normalize a bookmark excerpt: single line, trimmed, capped with `…`.
pub fn clean_bookmark_excerpt(excerpt: &str) -> String {
    let flat: String = excerpt
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let trimmed = flat.trim();
    if trimmed.chars().count() > BOOKMARK_EXCERPT_MAX {
        let mut cut: String = trimmed.chars().take(BOOKMARK_EXCERPT_MAX).collect();
        cut.truncate(cut.trim_end().len());
        cut.push('…');
        cut
    } else {
        trimmed.to_owned()
    }
}

fn valid_position(key: &str, pos: &ReadingPosition) -> bool {
    !key.is_empty()
        && key == pos.book_id
        && !pos.chapter.trim().is_empty()
        && !pos.chapter.contains('\0')
        && pos.block < usize::MAX
        && pos.char_offset < usize::MAX
}

/// Progress from which a book counts as read.
pub const FINISHED_PROGRESS: f32 = 0.995;
/// Longest accepted free-text library field (genre, series, language).
pub const LIBRARY_TEXT_MAX: usize = 80;
/// Longest accepted tag or collection name.
pub const LIBRARY_TAG_MAX: usize = 40;
/// Maximum tags or collections on one book.
pub const LIBRARY_TAG_COUNT_MAX: usize = 40;

/// Reading status of a library book, derived from its reading progress.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum ReadingStatus {
    #[default]
    Unread,
    Reading,
    Read,
}

/// Personal library data of one book (favorites, organization, reading progress).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BookRecord {
    /// Reading progress across the whole book (0.0..=1.0).
    pub progress: f32,
    /// Unix seconds of the first open, 0 when never opened.
    pub opened: i64,
    /// Unix seconds when the book was first finished, 0 while never completed.
    pub finished: i64,
    pub favorite: bool,
    pub genre: String,
    /// Series name; empty when the book is not part of a series.
    pub series: String,
    /// Volume number inside the series; 0 = unnumbered.
    pub series_index: u32,
    /// Language code (for example `de` or `en`), editable in the library.
    pub language: String,
    pub tags: Vec<String>,
    /// Names of collections this book belongs to.
    pub collections: Vec<String>,
}

impl BookRecord {
    pub fn status(&self) -> ReadingStatus {
        if self.finished > 0 || self.progress >= FINISHED_PROGRESS {
            ReadingStatus::Read
        } else if self.opened > 0 || self.progress > 0.0 {
            ReadingStatus::Reading
        } else {
            ReadingStatus::Unread
        }
    }

    /// Editable organization fields without progress or statistics.
    pub fn organization(&self) -> Organization {
        Organization {
            favorite: self.favorite,
            genre: self.genre.clone(),
            series: self.series.clone(),
            series_index: self.series_index,
            language: self.language.clone(),
            tags: self.tags.clone(),
            collections: self.collections.clone(),
        }
    }

    /// Replace the editable organization fields, keeping progress and dates.
    pub fn apply_organization(&mut self, organization: &Organization) {
        self.favorite = organization.favorite;
        self.genre = organization.genre.clone();
        self.series = organization.series.clone();
        self.series_index = organization.series_index;
        self.language = organization.language.clone();
        self.tags = organization.tags.clone();
        self.collections = organization.collections.clone();
    }
}

/// Editable organization fields of one book as handed over by the shelf.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Organization {
    pub favorite: bool,
    pub genre: String,
    pub series: String,
    pub series_index: u32,
    pub language: String,
    pub tags: Vec<String>,
    pub collections: Vec<String>,
}

/// Local reading statistics. Idle pauses are not counted in `reading_seconds`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReadingStats {
    /// Active reading time in seconds.
    pub reading_seconds: u64,
    /// Words read forward while reading.
    pub words_read: u64,
}

impl ReadingStats {
    /// Average reading speed; `None` until at least one minute was tracked.
    pub fn words_per_minute(&self) -> Option<u32> {
        (self.reading_seconds >= 60).then(|| {
            ((self.words_read as f64 * 60.0 / self.reading_seconds as f64).round())
                .clamp(0.0, f64::from(u32::MAX)) as u32
        })
    }
}

/// Trim a single-line library text and cap its length.
pub fn clean_library_text(value: &str) -> String {
    let flat: String = value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    flat.trim().chars().take(LIBRARY_TEXT_MAX).collect()
}

/// Clean a tag or collection name; empty or overlong names become `None`.
pub fn clean_library_name(value: &str) -> Option<String> {
    let flat: String = value.chars().filter(|c| !c.is_control()).collect();
    let trimmed = flat.trim();
    if trimmed.is_empty() || trimmed.chars().count() > LIBRARY_TAG_MAX {
        return None;
    }
    Some(trimmed.to_owned())
}

fn clean_library_names(names: &[String], limit: Option<usize>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for name in names {
        if limit.is_some_and(|limit| out.len() >= limit) {
            break;
        }
        if let Some(clean) = clean_library_name(name) {
            if seen.insert(clean.to_ascii_lowercase()) {
                out.push(clean);
            }
        }
    }
    out
}

/// Persisted state: schema version, preferences, reading positions and
/// bookmarks by book id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppData {
    pub version: u32,
    pub preferences: Preferences,
    pub positions: BTreeMap<String, ReadingPosition>,
    pub bookmarks: BTreeMap<String, Vec<Bookmark>>,
    /// Personal library data per book id (favorites, organization, progress).
    pub library: BTreeMap<String, BookRecord>,
    /// Named collections in creation order.
    pub collections: Vec<String>,
    /// Local reading statistics.
    pub stats: ReadingStats,
    /// Voice chosen per book (`book id` → `voice id`); the global voice is
    /// `preferences.voice_id`.
    pub book_voices: BTreeMap<String, String>,
    /// Last sentence heard per book (for resuming after a restart).
    pub speech_positions: BTreeMap<String, ReadingPosition>,
    /// Typography, layout, reading-mode and colour profile per book id.
    pub reading_profiles: BTreeMap<String, ReadingProfile>,
}

impl Default for AppData {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            preferences: Preferences::default(),
            positions: BTreeMap::new(),
            bookmarks: BTreeMap::new(),
            library: BTreeMap::new(),
            collections: Vec::new(),
            stats: ReadingStats::default(),
            book_voices: BTreeMap::new(),
            speech_positions: BTreeMap::new(),
            reading_profiles: BTreeMap::new(),
        }
    }
}

impl AppData {
    /// Clamp preferences and drop unusable positions and bookmarks.
    pub fn sanitize(&mut self) {
        self.preferences.sanitize();
        self.positions.retain(|key, pos| valid_position(key, pos));
        self.bookmarks.retain(|key, list| {
            list.retain(|bookmark| valid_position(key, &bookmark.position));
            let mut seen = std::collections::BTreeSet::new();
            list.retain(|bookmark| {
                let pos = &bookmark.position;
                seen.insert((pos.chapter.clone(), pos.block, pos.char_offset))
            });
            for bookmark in list.iter_mut() {
                bookmark.name = clean_bookmark_name(bookmark.name.take());
                bookmark.excerpt = clean_bookmark_excerpt(&bookmark.excerpt);
            }
            !list.is_empty()
        });
        self.book_voices.retain(|book, voice| {
            !book.trim().is_empty()
                && !book.contains('\0')
                && !voice.trim().is_empty()
                && voice.len() <= 256
                && !voice.contains('\0')
        });
        self.speech_positions
            .retain(|key, pos| valid_position(key, pos));
        self.reading_profiles
            .retain(|book, _| !book.trim().is_empty() && !book.contains('\0'));
        for profile in self.reading_profiles.values_mut() {
            profile.sanitize();
        }
        self.collections = clean_library_names(&self.collections, None);
        let known_collections: HashSet<String> = self
            .collections
            .iter()
            .map(|name| name.to_ascii_lowercase())
            .collect();
        self.library
            .retain(|key, _| !key.trim().is_empty() && !key.contains('\0'));
        for record in self.library.values_mut() {
            record.progress = if record.progress.is_finite() {
                record.progress.clamp(0.0, 1.0)
            } else {
                0.0
            };
            record.opened = record.opened.max(0);
            record.finished = record.finished.max(0);
            record.genre = clean_library_text(&record.genre);
            record.series = clean_library_text(&record.series);
            record.language = clean_library_text(&record.language);
            record.series_index = record.series_index.min(9999);
            record.tags = clean_library_names(&record.tags, Some(LIBRARY_TAG_COUNT_MAX));
            record.collections =
                clean_library_names(&record.collections, Some(LIBRARY_TAG_COUNT_MAX));
            record
                .collections
                .retain(|name| known_collections.contains(&name.to_ascii_lowercase()));
        }
        self.stats.reading_seconds = self.stats.reading_seconds.min(u64::MAX / 2);
        self.stats.words_read = self.stats.words_read.min(u64::MAX / 2);
    }

    /// Number of finished books; a book counts once via `finished` or status.
    pub fn finished_books(&self) -> usize {
        self.library
            .values()
            .filter(|record| record.finished > 0 || record.status() == ReadingStatus::Read)
            .count()
    }
}

/// Where and how state is stored.
#[derive(Clone, Debug)]
pub struct Storage {
    path: Option<PathBuf>,
    data_dir: PathBuf,
    portable: bool,
    read_only: bool,
}

impl Storage {
    /// Discover the storage location for the running executable.
    pub fn discover() -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        let config_root = non_empty_env("APPDATA")
            .or_else(|| non_empty_env("USERPROFILE").map(|p| p.join("AppData").join("Roaming")));
        Self::with_paths(&exe_dir, config_root.as_deref())
    }

    /// Resolve the storage location for an explicit executable directory and
    /// user configuration root. A `portable.flag` file next to the executable
    /// switches to `<exe_dir>/data/state.json`; otherwise
    /// `<config_root>/e-reader/state.json` is used.
    pub fn with_paths(exe_dir: &Path, config_root: Option<&Path>) -> Self {
        let portable = exe_dir.join("portable.flag").is_file();
        let data_dir = if portable {
            exe_dir.join("data")
        } else if let Some(root) = config_root {
            root.join("e-reader")
        } else {
            exe_dir.join("data")
        };
        let mut storage = Self {
            path: Some(data_dir.join("state.json")),
            data_dir,
            portable,
            read_only: false,
        };
        // shortcut: a write probe at startup decides whether persistence works at all;
        // any later write failure also degrades to memory-only.
        if !storage.probe_writable() {
            storage.read_only = true;
            storage.path = None;
        }
        storage
    }

    /// Check that the data directory can hold and rename files.
    fn probe_writable(&self) -> bool {
        if fs::create_dir_all(&self.data_dir).is_err() {
            return false;
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let probe = self
            .data_dir
            .join(format!(".write-probe-{}-{stamp}", std::process::id()));
        let renamed = probe.with_extension("probe-renamed");
        let ok = (|| -> std::io::Result<()> {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&probe)?;
            file.write_all(b"ok")?;
            file.sync_all()?;
            drop(file);
            fs::rename(&probe, &renamed)?;
            Ok(())
        })()
        .is_ok();
        let _ = fs::remove_file(&probe);
        let _ = fs::remove_file(&renamed);
        ok
    }

    pub fn portable(&self) -> bool {
        self.portable
    }

    pub fn read_only(&self) -> bool {
        self.read_only
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// One reader per local profile, including across Windows sessions. The
    /// mutex survives profile restores and disappears on exit, even after a crash.
    pub fn try_lock_profile(&self) -> std::io::Result<Option<std::os::windows::io::OwnedHandle>> {
        use sha2::{Digest, Sha256};
        use std::os::windows::io::{FromRawHandle, OwnedHandle};
        use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
        use windows_sys::Win32::System::Threading::CreateMutexW;

        let path = match self.data_dir.canonicalize() {
            Ok(path) => path,
            Err(_) if self.read_only && !self.data_dir.try_exists()? => {
                std::path::absolute(&self.data_dir)?
            }
            Err(error) => return Err(error),
        };
        let id = Sha256::digest(path.to_string_lossy().to_uppercase().as_bytes());
        let name: Vec<_> = format!("Global\\e-reader-{id:x}\0")
            .encode_utf16()
            .collect();
        // SAFETY: name is NUL-terminated. Each non-null result owns one handle.
        let raw = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if raw.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        Ok((!exists).then_some(handle))
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Load state. Any I/O, parse or version problem yields defaults.
    pub fn load(&self) -> AppData {
        let Some(path) = &self.path else {
            return AppData::default();
        };
        let Ok(bytes) = fs::read(path) else {
            return AppData::default();
        };
        let Ok(text) = String::from_utf8(bytes) else {
            return AppData::default();
        };
        let Ok(mut data) = serde_json::from_str::<AppData>(&text) else {
            return AppData::default();
        };
        if data.version != SETTINGS_VERSION {
            return AppData::default();
        }
        data.sanitize();
        data
    }

    /// Atomically write state via a temporary file and rename. On failure the
    /// store degrades to memory-only (`read_only()` becomes true) and returns
    /// `error.settings_save`.
    pub fn save(&mut self, data: &AppData) -> Result<(), ReaderError> {
        if self.read_only {
            return Ok(());
        }
        let Some(path) = self.path.clone() else {
            return Ok(());
        };
        let fail = |storage: &mut Self| {
            storage.read_only = true;
            storage.path = None;
            ReaderError::new(ErrorKind::SettingsSave)
        };
        if fs::create_dir_all(&self.data_dir).is_err() {
            return Err(fail(self));
        }
        let mut clean = data.clone();
        clean.version = SETTINGS_VERSION;
        clean.sanitize();
        let Ok(json) = serde_json::to_vec_pretty(&clean) else {
            return Err(fail(self));
        };
        let tmp = self.data_dir.join("state.json.tmp");
        let write_result = (|| -> std::io::Result<()> {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(&json)?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            drop(file);
            // On Windows `rename` replaces an existing destination file.
            fs::rename(&tmp, &path)?;
            Ok(())
        })();
        if write_result.is_err() {
            let _ = fs::remove_file(&tmp);
            return Err(fail(self));
        }
        Ok(())
    }
}

fn non_empty_env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;
    use crate::model::{
        BindingKey, KeyBinding, LanguagePref, ReadingFont, ShortcutCommand, ThemePref,
        LINE_HEIGHT_MAX, LINE_HEIGHT_MIN,
    };

    /// Self-cleaning unique temporary directory.
    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(tag: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "e-reader-test-{tag}-{}-{nanos}-{n}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create test dir");
            Self { path }
        }

        fn exe_dir(&self) -> PathBuf {
            let exe = self.path.join("exe");
            fs::create_dir_all(&exe).expect("create exe dir");
            exe
        }

        fn config_root(&self) -> PathBuf {
            let root = self.path.join("config");
            fs::create_dir_all(&root).expect("create config root");
            root
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn sample_position(
        book_id: &str,
        chapter: &str,
        block: usize,
        offset: usize,
    ) -> ReadingPosition {
        ReadingPosition {
            book_id: book_id.to_owned(),
            chapter: chapter.to_owned(),
            block,
            char_offset: offset,
        }
    }

    fn sample_data() -> AppData {
        let mut data = AppData {
            version: SETTINGS_VERSION,
            preferences: Preferences {
                language: LanguagePref::Fr,
                theme: ThemePref::Dark,
                font_size: 28.0,
                line_height: 1.75,
                max_column_width: 810.0,
                margin: 40.0,
                sidebar_open: false,
                sidebar_width: 320.0,
                cover_width: 215.0,
                ..Preferences::default()
            },
            ..AppData::default()
        };
        data.positions.insert(
            "book-a".into(),
            sample_position("book-a", "OEBPS/ch1.xhtml", 4, 17),
        );
        data.positions.insert(
            "book-b".into(),
            sample_position("book-b", "text/kapitel.xhtml", 0, 0),
        );
        data
    }

    #[test]
    fn default_data_is_versioned() {
        let data = AppData::default();
        assert_eq!(data.version, SETTINGS_VERSION);
        assert_eq!(data.preferences, Preferences::default());
        assert!(data.positions.is_empty());
    }

    #[test]
    fn portable_flag_selects_local_data_dir() {
        let dir = TestDir::new("portable");
        let exe = dir.exe_dir();
        let root = dir.config_root();
        fs::write(exe.join("portable.flag"), b"").unwrap();

        let storage = Storage::with_paths(&exe, Some(&root));
        assert!(storage.portable());
        assert!(!storage.read_only());
        assert_eq!(storage.data_dir(), exe.join("data"));
        assert_eq!(
            storage.path(),
            Some(exe.join("data").join("state.json").as_path())
        );
        // The portable folder exists after the write probe, the config root is untouched.
        assert!(exe.join("data").is_dir());
        assert!(!root.join("e-reader").exists());
    }

    #[test]
    fn non_portable_uses_config_root() {
        let dir = TestDir::new("nonportable");
        let exe = dir.exe_dir();
        let root = dir.config_root();

        let storage = Storage::with_paths(&exe, Some(&root));
        assert!(!storage.portable());
        assert!(!storage.read_only());
        assert_eq!(storage.data_dir(), root.join("e-reader"));
        assert_eq!(
            storage.path(),
            Some(root.join("e-reader").join("state.json").as_path())
        );
        assert!(root.join("e-reader").is_dir());
        // No local data folder is created next to the executable.
        assert!(!exe.join("data").exists());
    }

    #[test]
    fn profile_lock_blocks_shared_appdata_but_allows_independent_portable_data() {
        let dir = TestDir::new("instance");
        let exe = dir.exe_dir();
        let root = dir.config_root();
        let first = Storage::with_paths(&exe, Some(&root));
        let other = Storage::with_paths(&dir.path, Some(&root));
        let guard = first.try_lock_profile().unwrap().unwrap();
        assert!(other.try_lock_profile().unwrap().is_none());
        fs::write(exe.join("portable.flag"), b"").unwrap();
        let portable = Storage::with_paths(&exe, Some(&root));
        let _independent = portable.try_lock_profile().unwrap().unwrap();
        assert!(portable.try_lock_profile().unwrap().is_none());
        drop(guard);
        assert!(other.try_lock_profile().unwrap().is_some());
    }

    #[test]
    fn missing_file_loads_defaults() {
        let dir = TestDir::new("missing");
        let exe = dir.exe_dir();
        let storage = Storage::with_paths(&exe, None);
        assert!(!storage.read_only());
        assert!(!exe.join("data").join("state.json").exists());
        assert_eq!(storage.load(), AppData::default());
    }

    #[test]
    fn save_load_roundtrip() {
        let dir = TestDir::new("roundtrip");
        let exe = dir.exe_dir();
        fs::write(exe.join("portable.flag"), b"").unwrap();
        let mut storage = Storage::with_paths(&exe, None);
        let data_dir = storage.data_dir().to_path_buf();
        let state_path = storage.path().expect("writable").to_path_buf();

        let data = sample_data();
        storage.save(&data).unwrap();

        // State file exists, no temp file is left behind.
        assert!(state_path.is_file());
        assert!(!data_dir.join("state.json.tmp").exists());

        // JSON carries the version and pretty-printed content.
        let raw = fs::read_to_string(&state_path).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["version"], serde_json::json!(SETTINGS_VERSION));
        assert_eq!(parsed["preferences"]["font_size"], serde_json::json!(28.0));
        assert!(raw.ends_with('\n'));

        assert_eq!(storage.load(), data);

        // A second save atomically replaces the file.
        let mut changed = data.clone();
        changed.preferences.font_size = 16.0;
        changed
            .positions
            .insert("book-c".into(), sample_position("book-c", "c.xhtml", 2, 9));
        storage.save(&changed).unwrap();
        assert_eq!(storage.load(), changed);
        assert!(!data_dir.join("state.json.tmp").exists());
    }

    #[test]
    fn save_sanitizes_clone_without_modifying_input() {
        let dir = TestDir::new("save-sanitize");
        let exe = dir.exe_dir();
        fs::write(exe.join("portable.flag"), b"").unwrap();
        let mut storage = Storage::with_paths(&exe, None);

        let mut data = AppData {
            version: 99,
            preferences: Preferences {
                font_size: 999.0,
                line_height: 9.0,
                max_column_width: 1.0,
                margin: 500.0,
                sidebar_width: 5.0,
                ..Preferences::default()
            },
            ..AppData::default()
        };
        data.positions
            .insert("book-a".into(), sample_position("book-a", "a.xhtml", 1, 2));
        // Mismatched key/book id and empty chapter must be dropped.
        data.positions
            .insert("book-x".into(), sample_position("book-y", "a.xhtml", 0, 0));
        data.positions
            .insert("book-empty".into(), sample_position("book-empty", "", 0, 0));
        let original = data.clone();

        storage.save(&data).unwrap();
        assert_eq!(data, original, "save must not mutate the caller's data");

        let loaded = storage.load();
        assert_eq!(loaded.version, SETTINGS_VERSION);
        assert_eq!(loaded.preferences.font_size, 40.0);
        assert_eq!(loaded.preferences.line_height, LINE_HEIGHT_MAX);
        assert_eq!(loaded.preferences.max_column_width, 400.0);
        assert_eq!(loaded.preferences.margin, 64.0);
        assert_eq!(loaded.preferences.sidebar_width, 200.0);
        assert_eq!(loaded.positions.len(), 1);
        assert!(loaded.positions.contains_key("book-a"));

        let raw = fs::read_to_string(storage.path().unwrap()).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["version"], serde_json::json!(SETTINGS_VERSION));
        assert_eq!(parsed["preferences"]["font_size"], serde_json::json!(40.0));
        assert!(parsed["positions"].get("book-x").is_none());
    }

    #[test]
    fn load_sanitizes_preferences_and_drops_bad_positions() {
        let dir = TestDir::new("load-sanitize");
        let exe = dir.exe_dir();
        let storage = Storage::with_paths(&exe, None);
        let state_path = storage.path().expect("writable").to_path_buf();

        let raw = r#"{
            "version": 1,
            "preferences": {
                "font_size": 99,
                "line_height": 0.05,
                "max_column_width": 5000,
                "margin": 0,
                "sidebar_width": 9999,
                "sidebar_open": false
            },
            "positions": {
                "good": { "book_id": "good", "chapter": "OEBPS/ch1.xhtml", "block": 3, "char_offset": 12 },
                "mismatch": { "book_id": "other", "chapter": "a.xhtml", "block": 0, "char_offset": 0 },
                "empty-chapter": { "book_id": "empty-chapter", "chapter": "", "block": 0, "char_offset": 0 },
                "blank-chapter": { "book_id": "blank-chapter", "chapter": "   ", "block": 0, "char_offset": 0 },
                "huge-block": { "book_id": "huge-block", "chapter": "a.xhtml", "block": 18446744073709551615, "char_offset": 0 },
                "": { "book_id": "", "chapter": "a.xhtml", "block": 0, "char_offset": 0 }
            }
        }"#;
        fs::write(&state_path, raw).unwrap();

        let loaded = storage.load();
        assert_eq!(loaded.version, SETTINGS_VERSION);
        assert_eq!(loaded.preferences.font_size, 40.0);
        assert_eq!(loaded.preferences.line_height, LINE_HEIGHT_MIN);
        assert_eq!(loaded.preferences.max_column_width, 1000.0);
        assert_eq!(loaded.preferences.margin, 8.0);
        assert_eq!(loaded.preferences.sidebar_width, 420.0);
        assert!(!loaded.preferences.sidebar_open);
        // Untouched fields keep their defaults.
        assert_eq!(loaded.preferences.language, LanguagePref::System);
        assert_eq!(loaded.preferences.theme, ThemePref::System);
        assert_eq!(loaded.positions.len(), 1);
        assert_eq!(
            loaded.positions.get("good"),
            Some(&sample_position("good", "OEBPS/ch1.xhtml", 3, 12))
        );
    }

    #[test]
    fn load_accepts_min_and_max_preference_bounds() {
        let dir = TestDir::new("bounds");
        let exe = dir.exe_dir();
        let mut storage = Storage::with_paths(&exe, None);

        for (font_size, line_height, width, margin, sidebar) in [
            (12.0_f32, 1.1_f32, 400.0_f32, 8.0_f32, 200.0_f32),
            (40.0, 2.0, 1000.0, 64.0, 420.0),
        ] {
            let data = AppData {
                version: SETTINGS_VERSION,
                preferences: Preferences {
                    font_size,
                    line_height,
                    max_column_width: width,
                    margin,
                    sidebar_width: sidebar,
                    ..Preferences::default()
                },
                ..AppData::default()
            };
            storage.save(&data).unwrap();
            assert_eq!(storage.load(), data);
        }
    }

    #[test]
    fn wrong_version_returns_defaults() {
        let dir = TestDir::new("version");
        let exe = dir.exe_dir();
        let storage = Storage::with_paths(&exe, None);
        let state_path = storage.path().expect("writable").to_path_buf();

        fs::write(
            &state_path,
            r#"{"version": 2, "preferences": {"font_size": 30.0}, "positions": {}}"#,
        )
        .unwrap();
        assert_eq!(storage.load(), AppData::default());

        fs::write(
            &state_path,
            r#"{"version": 0, "preferences": {"font_size": 30.0}, "positions": {}}"#,
        )
        .unwrap();
        assert_eq!(storage.load(), AppData::default());
    }

    #[test]
    fn corrupt_configuration_returns_defaults() {
        let dir = TestDir::new("corrupt");
        let exe = dir.exe_dir();
        let storage = Storage::with_paths(&exe, None);
        let state_path = storage.path().expect("writable").to_path_buf();

        for bytes in [
            &b"{not json"[..],
            &b""[..],
            &b"[1, 2, 3]"[..],
            &b"{\"version\": \"one\"}"[..],
            &b"\xff\xfe{\"version\": 1}"[..],
            &b"{\"version\": 1, \"positions\": {\"a\": {\"book_id\": \"a\"}}}"[..],
        ] {
            fs::write(&state_path, bytes).unwrap();
            assert_eq!(
                storage.load(),
                AppData::default(),
                "corrupt bytes {:?} must yield defaults",
                String::from_utf8_lossy(bytes)
            );
        }

        // A directory where the state file is expected is an I/O error, not a panic.
        fs::remove_file(&state_path).unwrap();
        fs::create_dir(&state_path).unwrap();
        assert_eq!(storage.load(), AppData::default());
    }

    #[test]
    fn missing_fields_use_serde_defaults() {
        let dir = TestDir::new("defaults");
        let exe = dir.exe_dir();
        let storage = Storage::with_paths(&exe, None);
        let state_path = storage.path().expect("writable").to_path_buf();

        fs::write(&state_path, r#"{"preferences": {"font_size": 30}}"#).unwrap();
        let loaded = storage.load();
        assert_eq!(loaded.version, SETTINGS_VERSION);
        assert_eq!(loaded.preferences.font_size, 30.0);
        assert_eq!(loaded.preferences.line_height, 1.5);
        assert_eq!(loaded.preferences.max_column_width, 720.0);
        assert_eq!(loaded.preferences.margin, 24.0);
        assert_eq!(loaded.preferences.language, LanguagePref::System);
        assert_eq!(loaded.preferences.theme, ThemePref::System);
        assert!(loaded.preferences.sidebar_open);
        assert_eq!(loaded.preferences.sidebar_width, 260.0);
        assert!(loaded.positions.is_empty());

        fs::write(&state_path, r#"{"version": 1}"#).unwrap();
        assert_eq!(storage.load(), AppData::default());

        fs::write(
            &state_path,
            r#"{"version": 1, "preferences": {"language": "De", "theme": "Dark"}}"#,
        )
        .unwrap();
        let loaded = storage.load();
        assert_eq!(loaded.preferences.language, LanguagePref::De);
        assert_eq!(loaded.preferences.theme, ThemePref::Dark);
        assert_eq!(loaded.preferences.font_size, 20.0);
    }

    #[test]
    fn read_only_when_portable_data_dir_is_blocked() {
        let dir = TestDir::new("readonly-portable");
        let exe = dir.exe_dir();
        fs::write(exe.join("portable.flag"), b"").unwrap();
        // A file where the data directory should be: creating `data/` fails
        // reliably on Windows.
        fs::write(exe.join("data"), b"blocked").unwrap();

        let mut storage = Storage::with_paths(&exe, None);
        assert!(storage.portable());
        assert!(storage.read_only());
        assert_eq!(storage.path(), None);
        assert_eq!(storage.data_dir(), exe.join("data"));
        assert_eq!(storage.load(), AppData::default());

        // save() is a no-op and does not touch the blocking file.
        let result = storage.save(&sample_data());
        assert!(result.is_ok());
        assert_eq!(fs::read(exe.join("data")).unwrap(), b"blocked");
        assert!(storage.read_only());
        assert_eq!(storage.path(), None);
        assert!(!exe.join("data").join("state.json").exists());
    }

    #[test]
    fn read_only_when_config_root_is_a_file() {
        let dir = TestDir::new("readonly-config");
        let exe = dir.exe_dir();
        let blocked_root = dir.path.join("blocked-root");
        fs::write(&blocked_root, b"not a directory").unwrap();

        let mut storage = Storage::with_paths(&exe, Some(&blocked_root));
        assert!(!storage.portable());
        assert!(storage.read_only());
        assert_eq!(storage.path(), None);
        assert_eq!(storage.load(), AppData::default());
        assert!(storage.save(&sample_data()).is_ok());
        assert_eq!(fs::read(&blocked_root).unwrap(), b"not a directory");
    }

    #[test]
    fn runtime_save_failure_degrades_to_memory_once() {
        let dir = TestDir::new("runtime-fail");
        let exe = dir.exe_dir();
        fs::write(exe.join("portable.flag"), b"").unwrap();
        let mut storage = Storage::with_paths(&exe, None);
        assert!(!storage.read_only());
        let data_dir = storage.data_dir().to_path_buf();

        let data = sample_data();
        storage.save(&data).unwrap();
        assert!(data_dir.join("state.json").is_file());

        // Replace the data directory with a file: the next save cannot even
        // create the directory.
        fs::remove_dir_all(&data_dir).unwrap();
        fs::write(&data_dir, b"blocked").unwrap();

        let err = storage.save(&data).unwrap_err();
        assert_eq!(err.kind, ErrorKind::SettingsSave);
        assert!(err.params.is_empty());
        assert!(storage.read_only());
        assert_eq!(storage.path(), None);

        // Subsequent saves are silent no-ops, load() returns defaults.
        assert!(storage.save(&data).is_ok());
        assert!(storage.save(&data).is_ok());
        assert_eq!(storage.load(), AppData::default());
        assert_eq!(fs::read(&data_dir).unwrap(), b"blocked");
    }

    #[test]
    fn rename_failure_cleans_temp_file_and_keeps_old_state() {
        let dir = TestDir::new("rename-fail");
        let exe = dir.exe_dir();
        fs::write(exe.join("portable.flag"), b"").unwrap();
        let mut storage = Storage::with_paths(&exe, None);
        let data_dir = storage.data_dir().to_path_buf();
        let state_path = storage.path().expect("writable").to_path_buf();

        let first = sample_data();
        storage.save(&first).unwrap();

        // Make the destination read-only so the atomic replace fails while the
        // old state file stays intact.
        let mut perms = fs::metadata(&state_path).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&state_path, perms).unwrap();

        let mut second = first.clone();
        second.preferences.font_size = 32.0;
        let result = storage.save(&second);

        // Restore write access before inspecting/cleaning up.
        let mut perms = fs::metadata(&state_path).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        fs::set_permissions(&state_path, perms).unwrap();

        match result {
            Ok(()) => {
                // Some filesystems allow replacing read-only files; then the
                // new state must be complete and no temp file may remain.
                assert_eq!(storage.load(), second);
            }
            Err(err) => {
                assert_eq!(err.kind, ErrorKind::SettingsSave);
                assert!(storage.read_only());
                assert_eq!(storage.path(), None);
                assert!(!data_dir.join("state.json.tmp").exists());
                let raw = fs::read_to_string(&state_path).unwrap();
                let parsed: AppData = serde_json::from_str(&raw).unwrap();
                assert_eq!(parsed, first, "old state must stay intact");
                // Further saves are no-ops.
                assert!(storage.save(&second).is_ok());
                assert_eq!(storage.load(), AppData::default());
            }
        }
        assert!(!data_dir.join("state.json.tmp").exists());

        // A directory at the destination path always fails the rename.
        fs::remove_file(&state_path).unwrap();
        fs::create_dir(&state_path).unwrap();
        let mut storage2 = Storage::with_paths(&exe, None);
        let err = storage2.save(&first).unwrap_err();
        assert_eq!(err.kind, ErrorKind::SettingsSave);
        assert!(storage2.read_only());
        assert_eq!(storage2.path(), None);
        assert!(!data_dir.join("state.json.tmp").exists());
        assert!(state_path.is_dir());
        assert!(storage2.save(&first).is_ok());
        fs::remove_dir(&state_path).unwrap();
    }

    #[test]
    fn sanitize_is_idempotent_and_keeps_valid_positions() {
        let mut data = sample_data();
        data.positions
            .insert("bad".into(), sample_position("different", "a.xhtml", 0, 0));
        data.preferences.font_size = 1.0;
        data.sanitize();
        assert_eq!(data.preferences.font_size, 12.0);
        assert_eq!(data.positions.len(), 2);
        assert!(!data.positions.contains_key("bad"));
        let after = data.clone();
        data.sanitize();
        assert_eq!(data, after);
    }

    #[test]
    fn state_written_by_0_4_1_loads_saves_and_reloads() {
        let dir = TestDir::new("legacy-041");
        let exe = dir.exe_dir();
        let mut storage = Storage::with_paths(&exe, None);
        let state_path = storage.path().expect("writable").to_path_buf();

        // Complete state as written by e-reader 0.4.1: schema version 1,
        // all preference fields of that release, no highlight_rgb/voice_id.
        let legacy = r#"{
            "version": 1,
            "preferences": {
                "language": "De",
                "theme": "Dark",
                "reading_font": "Sans",
                "font_size": 28.0,
                "line_height": 1.75,
                "max_column_width": 810.0,
                "margin": 40.0,
                "sidebar_open": false,
                "sidebar_width": 320.0,
                "cover_width": 215.0,
                "keyboard": {
                    "entries": [
                        { "command": "OpenFile", "keys": [{ "key": "K", "ctrl": true, "alt": false, "shift": false }] }
                    ]
                }
            },
            "positions": {
                "book-a": { "book_id": "book-a", "chapter": "OEBPS/text/ch1.xhtml", "block": 4, "char_offset": 17 },
                "book-b": { "book_id": "book-b", "chapter": "OEBPS/text/kapitel.xhtml", "block": 7, "char_offset": 0 }
            }
        }"#;
        fs::write(&state_path, legacy).unwrap();

        let mut loaded = storage.load();
        assert_eq!(SETTINGS_VERSION, 1);
        assert_eq!(loaded.version, 1);
        assert_eq!(loaded.preferences.language, LanguagePref::De);
        assert_eq!(loaded.preferences.theme, ThemePref::Dark);
        assert_eq!(loaded.preferences.reading_font, ReadingFont::Sans);
        assert_eq!(loaded.preferences.font_size, 28.0);
        assert_eq!(loaded.preferences.line_height, 1.75);
        assert_eq!(loaded.preferences.max_column_width, 810.0);
        assert_eq!(loaded.preferences.margin, 40.0);
        assert!(!loaded.preferences.sidebar_open);
        assert_eq!(loaded.preferences.sidebar_width, 320.0);
        assert_eq!(loaded.preferences.cover_width, 215.0);
        assert_eq!(loaded.preferences.highlight_rgb, None);
        assert_eq!(loaded.preferences.voice_id, None);
        assert_eq!(
            loaded
                .preferences
                .keyboard
                .keys_for(ShortcutCommand::OpenFile),
            &[KeyBinding::ctrl(BindingKey::K)]
        );
        assert_eq!(
            loaded.positions.get("book-a"),
            Some(&sample_position("book-a", "OEBPS/text/ch1.xhtml", 4, 17))
        );
        assert_eq!(
            loaded.positions.get("book-b"),
            Some(&sample_position("book-b", "OEBPS/text/kapitel.xhtml", 7, 0))
        );
        assert_eq!(loaded.positions.len(), 2);

        // Saving the legacy state keeps version 1 and all old values; the new
        // fields are written as null and load back as None.
        storage.save(&loaded).unwrap();
        let raw = fs::read_to_string(&state_path).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["version"], serde_json::json!(1));
        assert_eq!(parsed["preferences"]["font_size"], serde_json::json!(28.0));
        assert_eq!(parsed["preferences"]["theme"], serde_json::json!("Dark"));
        assert_eq!(
            parsed["preferences"]["cover_width"],
            serde_json::json!(215.0)
        );
        assert!(parsed["preferences"]["highlight_rgb"].is_null());
        assert!(parsed["preferences"]["voice_id"].is_null());
        assert_eq!(storage.load(), loaded);
        assert_eq!(storage.load().positions.len(), 2);

        // New fields roundtrip, and clearing them returns to the defaults.
        loaded.preferences.highlight_rgb = Some([0x2E, 0x86, 0xDE]);
        loaded.preferences.voice_id = Some("english/alba".into());
        storage.save(&loaded).unwrap();
        let raw = fs::read_to_string(&state_path).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(
            parsed["preferences"]["highlight_rgb"],
            serde_json::json!([0x2E, 0x86, 0xDE])
        );
        assert_eq!(
            parsed["preferences"]["voice_id"],
            serde_json::json!("english/alba")
        );
        assert_eq!(storage.load(), loaded);

        loaded.preferences.highlight_rgb = None;
        loaded.preferences.voice_id = None;
        storage.save(&loaded).unwrap();
        let cleared = storage.load();
        assert_eq!(cleared.preferences.highlight_rgb, None);
        assert_eq!(cleared.preferences.voice_id, None);
        assert_eq!(cleared.positions.len(), 2);
    }

    fn sample_bookmark(book_id: &str, chapter: &str, block: usize, offset: usize) -> Bookmark {
        Bookmark {
            position: sample_position(book_id, chapter, block, offset),
            name: Some("My spot".into()),
            excerpt: "Short excerpt".into(),
        }
    }

    #[test]
    fn bookmarks_save_load_roundtrip_and_legacy_files_default_empty() {
        let dir = TestDir::new("bookmarks");
        let exe = dir.exe_dir();
        fs::write(exe.join("portable.flag"), b"").unwrap();
        let mut storage = Storage::with_paths(&exe, None);

        let mut data = sample_data();
        assert!(data.bookmarks.is_empty());
        data.bookmarks.insert(
            "book-a".into(),
            vec![
                sample_bookmark("book-a", "OEBPS/ch1.xhtml", 4, 17),
                Bookmark {
                    position: sample_position("book-a", "OEBPS/ch2.xhtml", 0, 0),
                    name: None,
                    excerpt: "First words".into(),
                },
            ],
        );
        storage.save(&data).unwrap();
        let raw = fs::read_to_string(storage.path().unwrap()).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["bookmarks"]["book-a"].as_array().unwrap().len(), 2);
        assert_eq!(storage.load(), data);

        // Files written before bookmarks existed load with an empty map.
        let state_path = storage.path().unwrap().to_path_buf();
        let legacy = r#"{
            "version": 1,
            "preferences": { "font_size": 24.0 },
            "positions": {}
        }"#;
        fs::write(&state_path, legacy).unwrap();
        let loaded = storage.load();
        assert_eq!(loaded.preferences.font_size, 24.0);
        assert!(loaded.bookmarks.is_empty());
    }

    #[test]
    fn sanitize_drops_bad_and_duplicate_bookmarks_and_cleans_text_fields() {
        let mut data = AppData::default();
        let mut long_excerpt = "Word ".repeat(40);
        long_excerpt.push('\n');
        long_excerpt.push_str("tail");
        let long_name = format!("  {}  ", "x".repeat(500));
        data.bookmarks.insert(
            "book-a".into(),
            vec![
                Bookmark {
                    position: sample_position("book-a", "a.xhtml", 1, 2),
                    name: Some(long_name),
                    excerpt: long_excerpt,
                },
                // Exact duplicate position is dropped.
                Bookmark {
                    position: sample_position("book-a", "a.xhtml", 1, 2),
                    name: Some("Second".into()),
                    excerpt: "Second".into(),
                },
                // Blank name falls back to the excerpt.
                Bookmark {
                    position: sample_position("book-a", "a.xhtml", 2, 0),
                    name: Some("   ".into()),
                    excerpt: "  Clean me\t ".into(),
                },
                // Mismatched book id, blank chapter and max values are dropped.
                Bookmark {
                    position: sample_position("other", "a.xhtml", 0, 0),
                    name: None,
                    excerpt: String::new(),
                },
                Bookmark {
                    position: sample_position("book-a", "  ", 0, 0),
                    name: None,
                    excerpt: String::new(),
                },
                Bookmark {
                    position: sample_position("book-a", "a.xhtml", usize::MAX, 0),
                    name: None,
                    excerpt: String::new(),
                },
            ],
        );
        data.bookmarks.insert("book-empty".into(), Vec::new());
        data.sanitize();

        assert!(!data.bookmarks.contains_key("book-empty"));
        let list = &data.bookmarks["book-a"];
        assert_eq!(list.len(), 2);
        let name = list[0].name.as_deref().unwrap();
        assert_eq!(name.chars().count(), BOOKMARK_NAME_MAX);
        assert!(!name.starts_with(' ') && !name.ends_with(' '));
        assert!(list[0].excerpt.ends_with('…'));
        assert!(list[0].excerpt.chars().count() <= BOOKMARK_EXCERPT_MAX + 1);
        assert!(!list[0].excerpt.contains('\n'));
        assert_eq!(list[1].name, None);
        assert_eq!(list[1].excerpt, "Clean me");

        let after = data.clone();
        data.sanitize();
        assert_eq!(data, after, "sanitize must be idempotent");
    }

    #[test]
    fn bookmark_text_helpers_trim_and_cap_values() {
        assert_eq!(
            clean_bookmark_name(Some("  Name  ".into())),
            Some("Name".into())
        );
        assert_eq!(clean_bookmark_name(Some("   ".into())), None);
        assert_eq!(clean_bookmark_name(None), None);
        let capped = clean_bookmark_name(Some("y".repeat(999))).unwrap();
        assert_eq!(capped.chars().count(), BOOKMARK_NAME_MAX);

        assert_eq!(clean_bookmark_excerpt("  a\tb  "), "a b");
        let long = "z".repeat(300);
        let cut = clean_bookmark_excerpt(&long);
        assert_eq!(cut.chars().count(), BOOKMARK_EXCERPT_MAX + 1);
        assert!(cut.ends_with('…'));
        assert_eq!(
            clean_bookmark_excerpt(&cut),
            cut,
            "already capped text stays"
        );
    }

    #[test]
    fn speech_rate_voice_and_listening_position_survive_restart_and_legacy_files() {
        let dir = TestDir::new("speech-state");
        let exe = dir.exe_dir();
        fs::write(exe.join("portable.flag"), b"").unwrap();
        let mut storage = Storage::with_paths(&exe, None);

        let mut data = sample_data();
        data.preferences.speech_rate = 1.65;
        data.book_voices
            .insert("book-a".into(), "german/juergen".into());
        data.speech_positions.insert(
            "book-a".into(),
            sample_position("book-a", "OEBPS/ch2.xhtml", 7, 42),
        );
        storage.save(&data).unwrap();

        // Fresh storage instance simulates an application restart.
        let reloaded = Storage::with_paths(&exe, None).load();
        assert_eq!(reloaded.preferences.speech_rate, 1.65);
        assert_eq!(
            reloaded.book_voices.get("book-a").map(String::as_str),
            Some("german/juergen")
        );
        assert_eq!(
            reloaded.speech_positions.get("book-a"),
            Some(&sample_position("book-a", "OEBPS/ch2.xhtml", 7, 42))
        );

        // Older profiles without the new fields keep their values and get defaults.
        let state_path = storage.path().unwrap().to_path_buf();
        let legacy = r#"{
            "version": 1,
            "preferences": { "font_size": 26.0, "voice_id": "english/anna", "volume": 70 },
            "positions": {
                "book-old": { "book_id": "book-old", "chapter": "ch1.xhtml", "block": 1, "char_offset": 3 }
            },
            "bookmarks": {}
        }"#;
        fs::write(&state_path, legacy).unwrap();
        let loaded = storage.load();
        assert_eq!(loaded.preferences.font_size, 26.0);
        assert_eq!(loaded.preferences.voice_id.as_deref(), Some("english/anna"));
        assert_eq!(loaded.preferences.volume, 70);
        assert_eq!(loaded.preferences.speech_rate, 1.0);
        assert_eq!(
            loaded.positions.get("book-old"),
            Some(&sample_position("book-old", "ch1.xhtml", 1, 3))
        );
        assert!(loaded.book_voices.is_empty());
        assert!(loaded.speech_positions.is_empty());
    }

    #[test]
    fn sanitize_drops_bad_book_voices_and_speech_positions() {
        let mut data = AppData::default();
        data.book_voices
            .insert("book-a".into(), "german/juergen".into());
        data.book_voices
            .insert("  ".into(), "german/juergen".into());
        data.book_voices.insert("book-b".into(), "   ".into());
        data.book_voices.insert("book-c".into(), "x".repeat(257));
        data.book_voices
            .insert("book\0d".into(), "english/alba".into());
        data.book_voices
            .insert("book-e".into(), "english/al\0ba".into());

        data.speech_positions.insert(
            "book-a".into(),
            sample_position("book-a", "ch1.xhtml", 2, 5),
        );
        data.speech_positions.insert(
            "book-a-wrong".into(),
            sample_position("book-b", "ch1.xhtml", 0, 0),
        );
        data.speech_positions.insert(
            "book-empty".into(),
            sample_position("book-empty", " ", 0, 0),
        );

        data.sanitize();
        assert_eq!(data.book_voices.len(), 1);
        assert_eq!(
            data.book_voices.get("book-a").map(String::as_str),
            Some("german/juergen")
        );
        assert_eq!(data.speech_positions.len(), 1);
        assert_eq!(
            data.speech_positions.get("book-a"),
            Some(&sample_position("book-a", "ch1.xhtml", 2, 5))
        );

        let after = data.clone();
        data.sanitize();
        assert_eq!(data, after, "sanitize must be idempotent");
    }

    #[test]
    fn book_reading_profiles_roundtrip_and_sanitize() {
        let dir = TestDir::new("profiles");
        let mut storage = Storage::with_paths(&dir.exe_dir(), Some(&dir.config_root()));
        let mut data = AppData::default();
        let profile = ReadingProfile {
            reading_mode: crate::model::ReadingMode::DoublePage,
            font_size: 26.0,
            justify: true,
            hyphenation: true,
            paragraph_spacing: 1.4,
            letter_spacing: 0.6,
            margin: 40.0,
            reader_bg_rgb: Some([0x10, 0x14, 0x18]),
            reader_text_rgb: Some([0xE0, 0xC0, 0x80]),
            ..ReadingProfile::default()
        };
        data.reading_profiles
            .insert("book-a".into(), profile.clone());
        data.reading_profiles
            .insert("  ".into(), ReadingProfile::default());
        data.reading_profiles.insert(
            "book-b".into(),
            ReadingProfile {
                font_size: 999.0,
                paragraph_spacing: -4.0,
                ..ReadingProfile::default()
            },
        );
        data.sanitize();
        assert!(!data.reading_profiles.contains_key("  "));
        assert_eq!(data.reading_profiles["book-a"], profile);
        assert_eq!(
            data.reading_profiles["book-b"].font_size,
            crate::model::FONT_SIZE_MAX
        );
        assert_eq!(
            data.reading_profiles["book-b"].paragraph_spacing,
            crate::model::PARAGRAPH_SPACING_MIN
        );
        // Global preferences are untouched by stored profiles.
        assert_eq!(data.preferences, Preferences::default());

        storage.save(&data).unwrap();
        let loaded = storage.load();
        assert_eq!(loaded.reading_profiles["book-a"], profile);
        assert_eq!(
            loaded.reading_profiles["book-b"],
            data.reading_profiles["book-b"]
        );
        assert_eq!(loaded.preferences, Preferences::default());

        // Older files without profiles load with an empty map.
        let legacy: AppData = serde_json::from_str(r#"{"version":1,"preferences":{}}"#).unwrap();
        assert!(legacy.reading_profiles.is_empty());

        let after = data.clone();
        data.sanitize();
        assert_eq!(data, after, "sanitize must be idempotent");
    }

    #[test]
    fn reading_status_organization_keeps_progress_and_dates() {
        assert_eq!(BookRecord::default().status(), ReadingStatus::Unread);
        assert_eq!(
            BookRecord {
                opened: 5,
                ..BookRecord::default()
            }
            .status(),
            ReadingStatus::Reading
        );
        assert_eq!(
            BookRecord {
                progress: 0.01,
                ..BookRecord::default()
            }
            .status(),
            ReadingStatus::Reading
        );
        assert_eq!(
            BookRecord {
                progress: 0.994,
                opened: 5,
                ..BookRecord::default()
            }
            .status(),
            ReadingStatus::Reading
        );
        let finished = BookRecord {
            progress: FINISHED_PROGRESS,
            opened: 10,
            finished: 20,
            ..BookRecord::default()
        };
        assert_eq!(finished.status(), ReadingStatus::Read);
        // Finished once and reopened earlier: status stays Read.
        let reread = BookRecord {
            progress: 0.1,
            opened: 30,
            finished: 20,
            ..BookRecord::default()
        };
        assert_eq!(reread.status(), ReadingStatus::Read);

        let mut record = finished.clone();
        assert!(!record.organization().favorite);
        let edited = Organization {
            favorite: true,
            genre: "Fantasy".into(),
            series: "Reihe".into(),
            series_index: 3,
            language: "de".into(),
            tags: vec!["episch".into()],
            collections: vec!["Favoriten".into()],
        };
        record.apply_organization(&edited);
        assert_eq!(record.organization(), edited);
        assert_eq!(record.progress, finished.progress);
        assert_eq!(record.opened, finished.opened);
        assert_eq!(record.finished, finished.finished);
        assert_eq!(record.status(), ReadingStatus::Read);
    }

    #[test]
    fn reading_stats_words_per_minute() {
        let mut stats = ReadingStats::default();
        assert_eq!(stats.words_per_minute(), None);
        stats.reading_seconds = 59;
        stats.words_read = 120;
        assert_eq!(stats.words_per_minute(), None);
        stats.reading_seconds = 60;
        assert_eq!(stats.words_per_minute(), Some(120));
        stats.reading_seconds = 90;
        stats.words_read = 150;
        assert_eq!(stats.words_per_minute(), Some(100));
        stats.reading_seconds = 60;
        stats.words_read = u64::MAX;
        assert_eq!(stats.words_per_minute(), Some(u32::MAX));
    }

    #[test]
    fn library_cleaning_respects_legal_bounds_and_dedupes() {
        let long = format!("  {}  ", "ä".repeat(LIBRARY_TEXT_MAX + 10));
        let text = clean_library_text(&long);
        assert_eq!(text.chars().count(), LIBRARY_TEXT_MAX);
        assert_eq!(clean_library_text(" a\nb\tc "), "a b c");
        assert_eq!(
            clean_library_text(&"x".repeat(LIBRARY_TEXT_MAX)),
            "x".repeat(LIBRARY_TEXT_MAX)
        );

        assert_eq!(clean_library_name("  sci-fi  "), Some("sci-fi".into()));
        assert_eq!(clean_library_name("   "), None);
        assert_eq!(clean_library_name("a\nb"), Some("ab".into()));
        assert_eq!(clean_library_name("x"), Some("x".into()));
        assert_eq!(
            clean_library_name(&"x".repeat(LIBRARY_TAG_MAX)),
            Some("x".repeat(LIBRARY_TAG_MAX))
        );
        assert_eq!(clean_library_name(&"x".repeat(LIBRARY_TAG_MAX + 1)), None);

        let mut data = AppData::default();
        let mut many: Vec<String> = (0..LIBRARY_TAG_COUNT_MAX + 5)
            .map(|i| format!("tag{i}"))
            .collect();
        many.insert(0, "  TAG0 ".into());
        many.insert(1, "".into());
        many.insert(2, "x".repeat(LIBRARY_TAG_MAX + 1));
        data.collections = many.clone();
        data.collections.push("Neu".into());
        data.library.insert(
            "book".into(),
            BookRecord {
                genre: "  Genre\nName  ".into(),
                series: "x".repeat(LIBRARY_TEXT_MAX + 5),
                language: " de ".into(),
                series_index: u32::MAX,
                tags: many.clone(),
                collections: vec!["neu".into(), "missing".into(), "NEU".into()],
                ..BookRecord::default()
            },
        );
        data.sanitize();
        assert_eq!(data.collections.len(), LIBRARY_TAG_COUNT_MAX + 6);
        assert_eq!(data.collections[0], "TAG0");
        assert_eq!(data.collections[1], "tag1");
        assert_eq!(data.collections[LIBRARY_TAG_COUNT_MAX], "tag40");
        assert_eq!(data.collections.last().map(String::as_str), Some("Neu"));
        let record = &data.library["book"];
        assert_eq!(record.genre, "Genre Name");
        assert_eq!(record.series.chars().count(), LIBRARY_TEXT_MAX);
        assert_eq!(record.language, "de");
        assert_eq!(record.series_index, 9999);
        assert_eq!(record.tags.len(), LIBRARY_TAG_COUNT_MAX);
        assert_eq!(record.tags[0], "TAG0");
        assert!(record
            .tags
            .iter()
            .all(|t| t.chars().count() <= LIBRARY_TAG_MAX));
        // Tags stay capped per book, while the matching global collection
        // survives even though it comes after the first 40 names.
        assert_eq!(record.collections, ["neu"]);

        let mut collections_data = AppData {
            collections: vec!["Favoriten".into(), "Sci-Fi".into()],
            ..AppData::default()
        };
        collections_data.library.insert(
            "a".into(),
            BookRecord {
                collections: vec![
                    " favoriten ".into(),
                    "FAVORITEN".into(),
                    "sci-fi".into(),
                    "Weg".into(),
                ],
                ..BookRecord::default()
            },
        );
        collections_data.sanitize();
        assert_eq!(
            collections_data.library["a"].collections,
            ["favoriten", "sci-fi"]
        );
        let stable = collections_data.clone();
        collections_data.sanitize();
        assert_eq!(collections_data, stable, "sanitize must be idempotent");
    }

    #[test]
    fn library_sanitize_fixes_nonnumeric_and_illegal_values() {
        let mut data = AppData::default();
        data.library.insert(" ".into(), BookRecord::default());
        data.library.insert(
            "nan".into(),
            BookRecord {
                progress: f32::NAN,
                opened: -5,
                finished: -7,
                ..BookRecord::default()
            },
        );
        data.library.insert(
            "inf".into(),
            BookRecord {
                progress: f32::INFINITY,
                ..BookRecord::default()
            },
        );
        data.library.insert(
            "high".into(),
            BookRecord {
                progress: 4.5,
                opened: 3,
                finished: 9,
                ..BookRecord::default()
            },
        );
        data.library.insert(
            "low".into(),
            BookRecord {
                progress: -2.0,
                ..BookRecord::default()
            },
        );
        data.stats.reading_seconds = u64::MAX;
        data.stats.words_read = u64::MAX;
        data.sanitize();
        assert!(!data.library.contains_key(" "));
        assert_eq!(data.library["nan"].progress, 0.0);
        assert_eq!(data.library["nan"].opened, 0);
        assert_eq!(data.library["nan"].finished, 0);
        assert_eq!(data.library["inf"].progress, 0.0);
        assert_eq!(data.library["high"].progress, 1.0);
        assert_eq!(data.library["low"].progress, 0.0);
        assert_eq!(data.stats.reading_seconds, u64::MAX / 2);
        assert_eq!(data.stats.words_read, u64::MAX / 2);
        let after = data.clone();
        data.sanitize();
        assert_eq!(data, after);
    }

    #[test]
    fn library_roundtrip_preserves_existing_state_and_field_name() {
        let dir = TestDir::new("library-roundtrip");
        let mut storage = Storage::with_paths(&dir.exe_dir(), Some(&dir.config_root()));
        let mut data = sample_data();
        data.book_voices.insert("book-a".into(), "de/anna".into());
        data.speech_positions.insert(
            "book-a".into(),
            sample_position("book-a", "ch2.xhtml", 1, 2),
        );
        data.bookmarks.insert(
            "book-a".into(),
            vec![Bookmark {
                position: sample_position("book-a", "ch1.xhtml", 0, 0),
                name: Some("Start".into()),
                excerpt: "Anfang".into(),
            }],
        );
        data.reading_profiles.insert(
            "book-a".into(),
            ReadingProfile {
                font_size: 27.0,
                ..ReadingProfile::default()
            },
        );
        data.collections = vec!["Favoriten".into()];
        data.stats = ReadingStats {
            reading_seconds: 3600,
            words_read: 18000,
        };
        data.library.insert(
            "book-a".into(),
            BookRecord {
                progress: 0.4,
                opened: 100,
                finished: 0,
                favorite: true,
                genre: "Sci-Fi".into(),
                series: "Sternen".into(),
                series_index: 2,
                language: "de".into(),
                tags: vec!["Weltraum".into()],
                collections: vec!["Favoriten".into()],
            },
        );
        storage.save(&data).unwrap();
        let raw = fs::read_to_string(storage.path().unwrap()).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert!(parsed.get("reading_profiles").is_some());
        assert!(parsed.get("profiles").is_none());
        assert!(parsed["library"]["book-a"]["progress"].is_number());
        assert_eq!(parsed["stats"]["words_read"], serde_json::json!(18000));
        assert_eq!(parsed["collections"], serde_json::json!(["Favoriten"]));
        let loaded = storage.load();
        assert_eq!(loaded, data);
        assert_eq!(loaded.book_voices["book-a"], "de/anna");
        assert!(loaded.speech_positions.contains_key("book-a"));
        assert_eq!(loaded.bookmarks["book-a"][0].name.as_deref(), Some("Start"));
        assert_eq!(loaded.reading_profiles["book-a"].font_size, 27.0);
    }

    #[test]
    fn state_from_0_9_loads_library_defaults_and_keeps_old_data() {
        let dir = TestDir::new("legacy-090");
        let exe = dir.exe_dir();
        let storage = Storage::with_paths(&exe, None);
        let state_path = storage.path().expect("writable").to_path_buf();
        let legacy = r#"{
            "version": 1,
            "preferences": { "font_size": 26.0 },
            "positions": {
                "book-a": { "book_id": "book-a", "chapter": "ch1.xhtml", "block": 2, "char_offset": 3 }
            },
            "bookmarks": {
                "book-a": [{ "position": { "book_id": "book-a", "chapter": "ch1.xhtml", "block": 1, "char_offset": 0 }, "name": "Merken", "excerpt": "Text" }]
            },
            "book_voices": { "book-a": "de/anna" },
            "speech_positions": {
                "book-a": { "book_id": "book-a", "chapter": "ch2.xhtml", "block": 4, "char_offset": 5 }
            },
            "reading_profiles": {
                "book-a": { "font_size": 24.0, "line_height": 1.7, "justify": true }
            }
        }"#;
        fs::write(&state_path, legacy).unwrap();
        let loaded = storage.load();
        assert!(loaded.library.is_empty());
        assert!(loaded.collections.is_empty());
        assert_eq!(loaded.stats, ReadingStats::default());
        assert_eq!(loaded.preferences.font_size, 26.0);
        assert_eq!(loaded.positions["book-a"].block, 2);
        assert_eq!(
            loaded.bookmarks["book-a"][0].name.as_deref(),
            Some("Merken")
        );
        assert_eq!(loaded.book_voices["book-a"], "de/anna");
        assert_eq!(loaded.speech_positions["book-a"].block, 4);
        assert_eq!(loaded.reading_profiles["book-a"].font_size, 24.0);
        assert_eq!(loaded.reading_profiles.len(), 1);
    }

    #[test]
    fn library_record_missing_fields_default_and_unknown_fields_ignored() {
        let record: BookRecord =
            serde_json::from_str(r#"{"progress":0.5,"unknown":true}"#).unwrap();
        assert_eq!(record.progress, 0.5);
        assert_eq!(record.opened, 0);
        assert_eq!(record.finished, 0);
        assert!(!record.favorite);
        assert!(record.genre.is_empty());
        assert!(record.series.is_empty());
        assert_eq!(record.series_index, 0);
        assert!(record.language.is_empty());
        assert!(record.tags.is_empty());
        assert!(record.collections.is_empty());
        assert_eq!(record.status(), ReadingStatus::Reading);
        let empty: BookRecord = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, BookRecord::default());
        let stats: ReadingStats = serde_json::from_str(r#"{"reading_seconds":90}"#).unwrap();
        assert_eq!(stats.reading_seconds, 90);
        assert_eq!(stats.words_read, 0);
    }

    #[test]
    fn finished_books_counts_each_book_once() {
        let mut data = AppData::default();
        let read = BookRecord {
            progress: FINISHED_PROGRESS,
            finished: 50,
            ..BookRecord::default()
        };
        let only_status = BookRecord {
            progress: 0.999,
            ..BookRecord::default()
        };
        let only_finished = BookRecord {
            progress: 0.2,
            finished: 60,
            ..BookRecord::default()
        };
        let reading = BookRecord {
            progress: 0.2,
            opened: 1,
            ..BookRecord::default()
        };
        data.library.insert("a".into(), read);
        data.library.insert("b".into(), only_status);
        data.library.insert("c".into(), only_finished);
        data.library.insert("d".into(), reading);
        data.library.insert("e".into(), BookRecord::default());
        assert_eq!(data.library["c"].status(), ReadingStatus::Read);
        assert_eq!(data.finished_books(), 3);
    }

    #[test]
    fn saving_preserves_more_than_40_collections_and_valid_book_mappings() {
        let dir = TestDir::new("collections-many");
        let mut storage = Storage::with_paths(&dir.exe_dir(), Some(&dir.config_root()));
        let mut data = AppData::default();
        let names_a: Vec<String> = (0..31).map(|i| format!("a{i:02}")).collect();
        let names_b: Vec<String> = (0..20).map(|i| format!("b{i:02}")).collect();
        let names_c: Vec<String> = (0..41).map(|i| format!("c{i:02}")).collect();
        data.collections = names_a
            .iter()
            .chain(&names_b)
            .chain(&names_c)
            .cloned()
            .collect();
        data.collections.push("A00".into());
        data.collections.push("  ".into());
        data.library.insert(
            "book-a".into(),
            BookRecord {
                collections: names_a.clone(),
                ..BookRecord::default()
            },
        );
        data.library.insert(
            "book-b".into(),
            BookRecord {
                collections: names_b.clone(),
                ..BookRecord::default()
            },
        );
        data.library.insert(
            "book-c".into(),
            BookRecord {
                collections: names_c.clone(),
                ..BookRecord::default()
            },
        );
        storage.save(&data).unwrap();
        let loaded = storage.load();
        let expected_global: Vec<String> = names_a
            .iter()
            .chain(&names_b)
            .chain(&names_c)
            .cloned()
            .collect();
        assert_eq!(loaded.collections, expected_global);
        assert!(loaded.collections.len() > LIBRARY_TAG_COUNT_MAX);
        assert_eq!(loaded.library["book-a"].collections, names_a);
        assert_eq!(loaded.library["book-b"].collections, names_b);
        // The per-book limit still applies to a single book.
        assert_eq!(loaded.library["book-c"].collections, names_c[..40]);
        let stable = loaded.clone();
        let mut reloaded = loaded;
        reloaded.sanitize();
        assert_eq!(reloaded, stable, "sanitize must be idempotent");
    }
}
