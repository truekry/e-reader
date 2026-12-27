//! Integration tests for the public i18n and settings/storage APIs.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use e_reader::model::{
    Language, LanguagePref, Preferences, ReaderError, ReadingPosition, ThemePref, COLUMN_WIDTH_MAX,
    COLUMN_WIDTH_MIN, FONT_SIZE_MAX, FONT_SIZE_MIN, LINE_HEIGHT_MAX, LINE_HEIGHT_MIN, MARGIN_MAX,
    MARGIN_MIN, SETTINGS_VERSION, SIDEBAR_WIDTH_MAX, SIDEBAR_WIDTH_MIN,
};
use e_reader::platform::i18n::effective_language;
use e_reader::platform::{normalize_language_tag, I18n};
use e_reader::settings::{AppData, Storage};

const EN_JSON: &str = include_str!("../assets/i18n/en.json");

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "e-reader-it-{tag}-{}-{nanos}-{n}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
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

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn position(book_id: &str, chapter: &str, block: usize, char_offset: usize) -> ReadingPosition {
    ReadingPosition {
        book_id: book_id.to_owned(),
        chapter: chapter.to_owned(),
        block,
        char_offset,
    }
}

fn sample_data() -> AppData {
    let mut data = AppData {
        version: SETTINGS_VERSION,
        preferences: Preferences {
            language: LanguagePref::De,
            theme: ThemePref::Dark,
            font_size: 28.0,
            line_height: 1.75,
            max_column_width: 810.0,
            margin: 40.0,
            sidebar_open: false,
            sidebar_width: 320.0,
            ..Preferences::default()
        },
        ..AppData::default()
    };
    data.positions.insert(
        "book-a".into(),
        position("book-a", "OEBPS/text/ch1.xhtml", 4, 17),
    );
    data.positions.insert(
        "book-b".into(),
        position("book-b", "OEBPS/text/kapitel.xhtml", 7, 0),
    );
    data
}

fn json_object(raw: &str) -> serde_json::Map<String, serde_json::Value> {
    serde_json::from_str::<serde_json::Value>(raw)
        .expect("valid catalog JSON")
        .as_object()
        .expect("catalog is a JSON object")
        .clone()
}

// ---------------------------------------------------------------------------
// i18n
// ---------------------------------------------------------------------------

#[test]
fn language_preference_and_system_language_resolution() {
    assert_eq!(
        effective_language(LanguagePref::System, Language::En),
        Language::En
    );
    assert_eq!(
        effective_language(LanguagePref::System, Language::De),
        Language::De
    );
    assert_eq!(
        effective_language(LanguagePref::System, Language::Fr),
        Language::Fr
    );
    assert_eq!(
        effective_language(LanguagePref::System, Language::Es),
        Language::Es
    );
    assert_eq!(
        effective_language(LanguagePref::Fr, Language::De),
        Language::Fr,
        "manual choice wins"
    );
    assert_eq!(
        effective_language(LanguagePref::En, Language::De),
        Language::En
    );
    assert_eq!(
        effective_language(LanguagePref::Es, Language::Fr),
        Language::Es
    );

    assert_eq!(normalize_language_tag("de_AT.UTF-8"), Language::De);
    assert_eq!(normalize_language_tag("fr-CA"), Language::Fr);
    assert_eq!(normalize_language_tag("es-MX"), Language::Es);
    assert_eq!(normalize_language_tag("DE"), Language::De);
    assert_eq!(normalize_language_tag("de_DE@euro"), Language::De);
    assert_eq!(normalize_language_tag("en-US"), Language::En);
    assert_eq!(normalize_language_tag("ru-RU"), Language::En);
    assert_eq!(normalize_language_tag(""), Language::En);
    assert_eq!(normalize_language_tag("not a tag"), Language::En);
}

#[test]
fn four_catalogs_produce_distinct_interface_languages() {
    let cases = [
        (LanguagePref::En, Language::En, "en"),
        (LanguagePref::De, Language::En, "de"),
        (LanguagePref::Fr, Language::En, "fr"),
        (LanguagePref::Es, Language::En, "es"),
    ];
    let mut open_labels = BTreeSet::new();
    for (pref, system, code) in cases {
        let i18n = I18n::load(pref, system);
        assert_eq!(i18n.language().code(), code);
        assert_eq!(
            i18n.tr("app.name"),
            "e-reader",
            "{code}: app name stays e-reader"
        );
        let open = i18n.tr("start.open_button");
        assert_ne!(open, "start.open_button", "{code}: key must be translated");
        open_labels.insert(open);

        // A few representative keys must not fall back to the key itself.
        for key in [
            "start.drop_hint",
            "header.open",
            "toc.title",
            "settings.title",
            "error.title",
            "reader.next_chapter",
            "notice.anchor_missing",
        ] {
            let text = i18n.tr(key);
            assert!(!text.is_empty(), "{code}: empty translation for {key}");
            assert_ne!(text, key, "{code}: untranslated {key}");
        }
    }
    assert_eq!(
        open_labels.len(),
        4,
        "each language has its own open-button label: {open_labels:?}"
    );

    for (pref, expected) in [
        (LanguagePref::En, "Copy"),
        (LanguagePref::De, "Kopieren"),
        (LanguagePref::Fr, "Copier"),
        (LanguagePref::Es, "Copiar"),
    ] {
        assert_eq!(I18n::load(pref, Language::En).tr("reader.copy"), expected);
    }

    // System preference follows the given system language; manual choice overrides it.
    let system_fr = I18n::load(LanguagePref::System, Language::Fr);
    assert_eq!(system_fr.language(), Language::Fr);
    assert_eq!(
        system_fr.tr("header.open"),
        I18n::load(LanguagePref::Fr, Language::En).tr("header.open")
    );
    let manual_de = I18n::load(LanguagePref::De, Language::Fr);
    assert_eq!(manual_de.language(), Language::De);
    assert_eq!(manual_de.tr("header.open"), "Öffnen");
}

#[test]
fn catalogs_share_the_same_non_empty_key_set() {
    let en = json_object(EN_JSON);
    assert!(!en.is_empty());
    assert!(en.contains_key("app.name"));
    for code in ["en", "de", "fr", "es"] {
        let raw = match code {
            "en" => EN_JSON,
            "de" => I18n::catalog_json(Language::De),
            "fr" => I18n::catalog_json(Language::Fr),
            "es" => I18n::catalog_json(Language::Es),
            _ => unreachable!(),
        };
        let catalog = json_object(raw);
        let en_keys: BTreeSet<&String> = en.keys().collect();
        let keys: BTreeSet<&String> = catalog.keys().collect();
        assert_eq!(keys, en_keys, "{code}.json key set differs from en.json");
        for (key, value) in &catalog {
            let text = value
                .as_str()
                .unwrap_or_else(|| panic!("{code}.json: {key} is not a string"));
            assert!(!text.trim().is_empty(), "{code}.json: {key} is empty");
        }
    }
}

#[test]
fn translations_substitute_placeholders_and_errors() {
    for code in ["en", "de", "fr", "es"] {
        let language = normalize_language_tag(code);
        let i18n = I18n::load(
            match language {
                Language::En => LanguagePref::En,
                Language::De => LanguagePref::De,
                Language::Fr => LanguagePref::Fr,
                Language::Es => LanguagePref::Es,
            },
            Language::En,
        );
        let loading = i18n.tr_args("loading.book", &[("name", "Mein Buch.epub")]);
        assert!(loading.contains("Mein Buch.epub"), "{code}: {loading}");
        assert!(!loading.contains("{name}"), "{code}: {loading}");

        let size = i18n.tr_args("settings.font_size_value", &[("value", "20")]);
        assert!(size.contains("20"), "{code}: {size}");
        assert!(!size.contains("{value}"), "{code}: {size}");

        let line = i18n.tr_args("settings.line_height_value", &[("value", "1.50")]);
        assert!(line.contains("1.50"), "{code}: {line}");
        assert!(!line.contains("{value}"), "{code}: {line}");

        let limit_err = ReaderError::limit("32 MiB");
        let text = i18n.error(&limit_err);
        assert_ne!(
            text,
            limit_err.kind.key(),
            "{code}: limit error must be translated"
        );
        assert!(text.contains("32 MiB"), "{code}: {text}");
        assert!(!text.contains("{limit}"), "{code}: {text}");

        let missing_err = ReaderError::missing_chapter("OEBPS/text/ch2.xhtml");
        let text = i18n.error(&missing_err);
        assert!(text.contains("OEBPS/text/ch2.xhtml"), "{code}: {text}");
        assert!(!text.contains("{path}"), "{code}: {text}");

        let not_found = ReaderError::file_not_found("C:\\Bücher\\Übung.epub");
        let text = i18n.error(&not_found);
        assert!(text.contains("C:\\Bücher\\Übung.epub"), "{code}: {text}");
        assert!(!text.contains("{path}"), "{code}: {text}");

        let io_err = ReaderError::io("Zugriff verweigert");
        let text = i18n.error(&io_err);
        assert!(text.contains("Zugriff verweigert"), "{code}: {text}");
        assert!(!text.contains("{detail}"), "{code}: {text}");
    }
}

#[test]
fn sleep_timer_and_chapter_end_keys_exist_and_format_in_all_catalogs() {
    let keys = [
        "header.sleep_timer",
        "header.sleep_remaining",
        "header.sleep_minutes",
        "header.sleep_cancel",
        "header.sleep_done",
        "header.sleep_chapter",
        "header.sleep_chapter_short",
        "header.sleep_chapter_active",
        "header.sleep_chapter_done",
    ];
    for (pref, code) in [
        (LanguagePref::En, "en"),
        (LanguagePref::De, "de"),
        (LanguagePref::Fr, "fr"),
        (LanguagePref::Es, "es"),
    ] {
        let i18n = I18n::load(pref, Language::En);
        for key in keys {
            let text = i18n.tr(key);
            assert_ne!(text, key, "{code}: untranslated {key}");
            assert!(!text.trim().is_empty(), "{code}: empty {key}");
        }
        let remaining = i18n.tr_args("header.sleep_remaining", &[("time", "04:59")]);
        assert!(remaining.contains("04:59"), "{code}: {remaining}");
        assert!(!remaining.contains('{'), "{code}: {remaining}");
        let minutes = i18n.tr_args("header.sleep_minutes", &[("minutes", "15")]);
        assert!(minutes.contains("15"), "{code}: {minutes}");
        assert!(!minutes.contains('{'), "{code}: {minutes}");
        let chapter = i18n.tr("header.sleep_chapter");
        assert!(
            !chapter.contains('{'),
            "{code}: unexpected placeholder in {chapter}"
        );
    }
}

#[test]
fn missing_single_key_falls_back_to_english_then_to_the_key() {
    let original_fr = json_object(I18n::catalog_json(Language::Fr));
    let fallback_open = json_object(EN_JSON)
        .get("header.open")
        .and_then(|v| v.as_str())
        .expect("en header.open")
        .to_owned();

    // Simulate a French catalog with one missing key and one empty key.
    let mut fr_without_key = original_fr.clone();
    fr_without_key.remove("header.open");
    fr_without_key.insert("toc.title".into(), serde_json::Value::String(String::new()));
    let custom_fr = serde_json::to_string(&fr_without_key).expect("serialize custom fr");

    let i18n = I18n::from_catalogs(Language::Fr, &custom_fr, EN_JSON);
    assert_eq!(i18n.language(), Language::Fr);
    assert_eq!(
        i18n.tr("header.open"),
        fallback_open,
        "removed key falls back to English"
    );
    assert_eq!(
        i18n.tr("toc.title"),
        json_object(EN_JSON)
            .get("toc.title")
            .and_then(|v| v.as_str())
            .unwrap(),
        "empty value falls back to English"
    );
    assert_eq!(
        i18n.tr("header.contents"),
        original_fr
            .get("header.contents")
            .and_then(|v| v.as_str())
            .unwrap(),
        "other keys keep the French text"
    );
    assert_eq!(
        i18n.tr("no.such.key"),
        "no.such.key",
        "unknown key resolves to the key"
    );

    // Real catalogs never depend on the fallback: every English key exists in French.
    let real_fr = I18n::load(LanguagePref::Fr, Language::En);
    for key in json_object(EN_JSON).keys() {
        assert_ne!(real_fr.tr(key), key.as_str(), "French catalog lacks {key}");
    }
    for (pref, code) in [
        (LanguagePref::En, "en"),
        (LanguagePref::De, "de"),
        (LanguagePref::Fr, "fr"),
        (LanguagePref::Es, "es"),
    ] {
        let i18n = I18n::load(pref, Language::En);
        for key in json_object(EN_JSON).keys() {
            assert_ne!(i18n.tr(key), key.as_str(), "{code} catalog lacks {key}");
        }
    }
}

#[test]
fn reading_comfort_keys_exist_and_format_in_all_catalogs() {
    let keys = [
        "nav.go",
        "nav.back",
        "nav.forward",
        "nav.resume",
        "nav.chapter",
        "nav.read",
        "nav.listen",
        "nav.percent",
        "progress.title",
        "progress.book",
        "progress.chapter",
        "progress.percent",
        "progress.remaining_reading",
        "progress.remaining_listening",
        "time.hours_minutes",
        "time.minutes",
        "time.less_than_minute",
        "footnote.title",
        "footnote.missing",
        "settings.theme.sepia",
        "settings.reader_colors",
        "settings.reader_colors_hint",
        "settings.reader_bg",
        "settings.reader_text",
        "settings.reader_bg_default",
        "settings.reader_text_default",
        "settings.text_layout",
        "settings.justify",
        "settings.hyphenation",
        "settings.paragraph_spacing",
        "settings.paragraph_spacing_value",
        "settings.letter_spacing",
        "settings.letter_spacing_value",
        "settings.reading_mode",
        "settings.mode.scroll",
        "settings.mode.single",
        "settings.mode.double",
        "settings.auto_scroll",
        "settings.auto_chapter",
        "header.scroll_mode_only",
        "header.scroll_faster",
        "header.scroll_slower",
        "settings.auto_scroll_speed",
        "settings.auto_scroll_speed_value",
        "settings.profile_hint",
    ];
    let placeholder_cases: [(&str, &[(&str, &str)]); 8] = [
        ("progress.chapter", &[("current", "2"), ("total", "5")]),
        ("progress.percent", &[("value", "42")]),
        ("progress.remaining_reading", &[("time", "12 min")]),
        ("progress.remaining_listening", &[("time", "1 h 5 min")]),
        ("time.hours_minutes", &[("hours", "1"), ("minutes", "5")]),
        ("time.minutes", &[("minutes", "12")]),
        ("settings.paragraph_spacing_value", &[("value", "1.35")]),
        ("settings.letter_spacing_value", &[("value", "0.5")]),
    ];
    for (pref, code) in [
        (LanguagePref::En, "en"),
        (LanguagePref::De, "de"),
        (LanguagePref::Fr, "fr"),
        (LanguagePref::Es, "es"),
    ] {
        let i18n = I18n::load(pref, Language::En);
        for key in keys {
            let text = i18n.tr(key);
            assert_ne!(text, key, "{code}: untranslated {key}");
            assert!(!text.trim().is_empty(), "{code}: empty {key}");
        }
        for (key, args) in placeholder_cases {
            let text = i18n.tr_args(key, args);
            assert_ne!(text, key, "{code}: untranslated {key}");
            assert!(
                !text.contains('{'),
                "{code}: unreplaced placeholder in {key}: {text}"
            );
            for (_, value) in args {
                assert!(
                    text.contains(value),
                    "{code}: {key} missing {value}: {text}"
                );
            }
        }
        let book_label = match code {
            "de" => "Buch",
            "en" => "Book",
            "fr" => "Livre",
            "es" => "Libro",
            _ => unreachable!(),
        };
        assert_eq!(
            i18n.tr("progress.book"),
            book_label,
            "{code}: progress.book"
        );
        for command in [
            e_reader::model::ShortcutCommand::GoTo,
            e_reader::model::ShortcutCommand::Back,
            e_reader::model::ShortcutCommand::Forward,
        ] {
            let key = command.key();
            assert_ne!(i18n.tr(key), key, "{code}: shortcut label {key}");
        }
    }
    let en = I18n::load(LanguagePref::En, Language::En);
    assert_eq!(
        en.tr_args("progress.chapter", &[("current", "2"), ("total", "5")]),
        "Chapter 2 of 5"
    );
    assert_eq!(en.tr("footnote.title"), "Footnote");
    assert_eq!(en.tr("progress.book"), "Book");
    assert_eq!(en.tr("settings.theme.sepia"), "Sepia");
}

#[test]
fn backup_keys_exist_and_format_in_all_catalogs() {
    use e_reader::model::ErrorKind;
    let keys = [
        "notice.backup_saved",
        "notice.restore_done",
        "backup.confirm_restore",
        "backup.busy",
        "backup.restore_shelf_only",
    ];
    for (pref, code) in [
        (LanguagePref::En, "en"),
        (LanguagePref::De, "de"),
        (LanguagePref::Fr, "fr"),
        (LanguagePref::Es, "es"),
    ] {
        let raw = match code {
            "en" => EN_JSON,
            "de" => I18n::catalog_json(Language::De),
            "fr" => I18n::catalog_json(Language::Fr),
            "es" => I18n::catalog_json(Language::Es),
            _ => unreachable!(),
        };
        let catalog = json_object(raw);
        let i18n = I18n::load(pref, Language::En);
        for key in keys {
            let translated = catalog
                .get(key)
                .and_then(|value| value.as_str())
                .unwrap_or_else(|| panic!("{code}.json: missing {key}"));
            assert!(!translated.trim().is_empty(), "{code}.json: empty {key}");
            assert_ne!(translated, key, "{code}.json: raw key {key}");
            let text = i18n.tr(key);
            assert_eq!(text, translated, "{code}: {key} fell back");
            assert!(
                !text.contains('{'),
                "{code}: unreplaced placeholder in {key}: {text}"
            );
        }
        let confirm = i18n.tr("backup.confirm_restore");
        assert!(
            confirm.contains("e-reader-previous-*"),
            "{code}: previous profile folder missing in backup.confirm_restore: {confirm}"
        );

        let zip = i18n.error(
            &ReaderError::new(ErrorKind::InvalidArchive).with_param("detail", "kaputtes ZIP"),
        );
        assert_ne!(zip, "error.invalid_archive", "{code}: raw ZIP error key");
        assert!(
            zip.contains("ZIP"),
            "{code}: ZIP error not translated: {zip}"
        );
        assert!(
            !zip.contains('{'),
            "{code}: unreplaced placeholder in error.invalid_archive: {zip}"
        );

        let limit = i18n.error(&ReaderError::limit("32 MiB"));
        assert_ne!(limit, "error.limit_exceeded", "{code}: raw limit error key");
        assert!(
            limit.contains("32 MiB"),
            "{code}: limit placeholder missing: {limit}"
        );
        assert!(
            !limit.contains('{'),
            "{code}: unreplaced placeholder in error.limit_exceeded: {limit}"
        );

        let io = i18n.error(&ReaderError::io("Zugriff verweigert"));
        assert_ne!(io, "error.io", "{code}: raw IO error key");
        assert!(
            io.contains("Zugriff verweigert"),
            "{code}: IO detail missing: {io}"
        );
        assert!(
            !io.contains('{'),
            "{code}: unreplaced placeholder in error.io: {io}"
        );
    }
}

// ---------------------------------------------------------------------------
// Settings and storage
// ---------------------------------------------------------------------------

#[test]
fn portable_flag_selects_local_data_folder_otherwise_appdata() {
    let dir = TempDir::new("paths");
    let exe = dir.exe_dir();
    let root = dir.config_root();

    // Non-portable: %APPDATA%\e-reader\state.json
    let storage = Storage::with_paths(&exe, Some(&root));
    assert!(!storage.portable());
    assert!(!storage.read_only());
    assert_eq!(storage.data_dir(), root.join("e-reader"));
    assert_eq!(
        storage.path(),
        Some(root.join("e-reader").join("state.json").as_path())
    );
    assert!(
        !exe.join("data").exists(),
        "non-portable mode must not create a folder next to the exe"
    );

    // Portable: portable.flag next to the exe -> <exe_dir>\data\state.json
    fs::write(exe.join("portable.flag"), b"portable").unwrap();
    let storage = Storage::with_paths(&exe, Some(&root));
    assert!(storage.portable());
    assert_eq!(storage.data_dir(), exe.join("data"));
    assert_eq!(
        storage.path(),
        Some(exe.join("data").join("state.json").as_path())
    );
    assert!(exe.join("data").is_dir());
}

#[test]
fn save_load_roundtrip_is_atomic_and_versioned() {
    let dir = TempDir::new("roundtrip");
    let exe = dir.exe_dir();
    fs::write(exe.join("portable.flag"), b"portable").unwrap();
    let mut storage = Storage::with_paths(&exe, Some(&dir.config_root()));
    let state_path = storage.path().expect("writable state path").to_path_buf();
    assert_eq!(state_path, exe.join("data").join("state.json"));

    let data = sample_data();
    storage.save(&data).expect("first save");
    assert!(state_path.is_file(), "state.json written");
    assert!(
        !exe.join("data").join("state.json.tmp").exists(),
        "temporary file cleaned up"
    );

    let raw = fs::read_to_string(&state_path).expect("read state.json");
    let parsed: serde_json::Value = serde_json::from_str(&raw).expect("state.json is valid JSON");
    assert_eq!(parsed["version"], serde_json::json!(SETTINGS_VERSION));
    assert_eq!(parsed["preferences"]["language"], serde_json::json!("De"));
    assert_eq!(parsed["preferences"]["font_size"], serde_json::json!(28.0));
    assert_eq!(
        parsed["positions"]["book-a"]["char_offset"],
        serde_json::json!(17)
    );
    assert_eq!(storage.load(), data, "loaded state equals saved state");

    // A second save replaces the file atomically and leaves no temp file.
    let mut changed = data.clone();
    changed.preferences.font_size = 16.0;
    changed.preferences.auto_chapter = false;
    changed.preferences.theme = ThemePref::Light;
    changed.positions.insert(
        "book-c".into(),
        position("book-c", "OEBPS/text/ch3.xhtml", 2, 9),
    );
    changed.positions.remove("book-b");
    storage.save(&changed).expect("second save");
    assert!(!exe.join("data").join("state.json.tmp").exists());
    assert_eq!(storage.load(), changed);
}

#[test]
fn defaults_match_the_documented_start_values() {
    let defaults = AppData::default();
    assert_eq!(defaults.version, SETTINGS_VERSION);
    let prefs = defaults.preferences;
    assert_eq!(prefs.language, LanguagePref::System);
    assert_eq!(prefs.theme, ThemePref::System);
    assert_eq!(prefs.font_size, 20.0);
    assert_eq!(prefs.line_height, 1.5);
    assert_eq!(prefs.max_column_width, 720.0);
    assert_eq!(prefs.margin, 24.0);
    assert!(prefs.sidebar_open);
    assert_eq!(prefs.sidebar_width, 260.0);
    assert!(defaults.positions.is_empty());
}

#[test]
fn missing_corrupt_or_wrong_version_state_falls_back_to_defaults() {
    let dir = TempDir::new("corrupt");
    let exe = dir.exe_dir();
    let root = dir.config_root();
    let storage = Storage::with_paths(&exe, Some(&root));
    let state_path = storage.path().expect("writable").to_path_buf();

    // Missing file -> defaults.
    assert!(!state_path.exists());
    assert_eq!(storage.load(), AppData::default());

    for broken in [
        &b"{ this is not json"[..],
        &b""[..],
        &b"[1, 2, 3]"[..],
        &b"null"[..],
        &b"{\"version\": 2, \"preferences\": {\"font_size\": 30.0}}"[..],
        &b"{\"version\": 0}"[..],
        &b"{\"version\": \"one\"}"[..],
        &b"\xff\xfe\x00not utf8"[..],
    ] {
        fs::write(&state_path, broken).unwrap();
        assert_eq!(
            storage.load(),
            AppData::default(),
            "broken state bytes must yield defaults"
        );
    }

    // State stays usable afterwards: a valid save loads again.
    let mut storage = storage;
    storage
        .save(&sample_data())
        .expect("save after corrupt state");
    assert_eq!(storage.load(), sample_data());
}

#[test]
fn partial_state_uses_field_defaults_and_clamps_limits() {
    let dir = TempDir::new("limits");
    let exe = dir.exe_dir();
    let storage = Storage::with_paths(&exe, Some(&dir.config_root()));
    let state_path = storage.path().expect("writable").to_path_buf();

    // Missing fields take serde defaults; an unknown field is ignored.
    fs::write(
        &state_path,
        r#"{"preferences": {"font_size": 30, "unknown": true}}"#,
    )
    .unwrap();
    let loaded = storage.load();
    assert_eq!(loaded.version, SETTINGS_VERSION);
    assert_eq!(loaded.preferences.font_size, 30.0);
    assert!(loaded.preferences.auto_chapter);
    assert_eq!(loaded.preferences.line_height, 1.5);
    assert_eq!(loaded.preferences.max_column_width, 720.0);
    assert_eq!(loaded.preferences.margin, 24.0);
    assert_eq!(loaded.preferences.sidebar_width, 260.0);
    assert!(loaded.preferences.sidebar_open);
    assert!(loaded.positions.is_empty());

    // Out-of-range values are clamped into the documented ranges; unusable
    // positions (mismatched book id, empty chapter, wrong key) are dropped.
    fs::write(
        &state_path,
        r#"{
            "version": 1,
            "preferences": {"font_size": 200, "line_height": 0.01, "max_column_width": 5000, "margin": 0, "sidebar_width": 9999},
            "positions": {
                "good": {"book_id": "good", "chapter": "OEBPS/text/ch1.xhtml", "block": 3, "char_offset": 12},
                "mismatch": {"book_id": "other", "chapter": "a.xhtml", "block": 0, "char_offset": 0},
                "empty-chapter": {"book_id": "empty-chapter", "chapter": "", "block": 0, "char_offset": 0},
                "wrong-key": {"book_id": "wrong-key", "chapter": "   ", "block": 0, "char_offset": 0}
            }
        }"#,
    )
    .unwrap();
    let loaded = storage.load();
    assert_eq!(loaded.preferences.font_size, FONT_SIZE_MAX);
    assert_eq!(loaded.preferences.line_height, LINE_HEIGHT_MIN);
    assert_eq!(loaded.preferences.max_column_width, COLUMN_WIDTH_MAX);
    assert_eq!(loaded.preferences.margin, MARGIN_MIN);
    assert_eq!(loaded.preferences.sidebar_width, SIDEBAR_WIDTH_MAX);
    assert_eq!(loaded.positions.len(), 1);
    assert_eq!(
        loaded.positions.get("good"),
        Some(&position("good", "OEBPS/text/ch1.xhtml", 3, 12))
    );

    // Saving out-of-range values sanitizes the written state.
    let mut wild = sample_data();
    wild.preferences.font_size = -5.0;
    wild.preferences.line_height = 9.0;
    wild.preferences.max_column_width = 1.0;
    wild.preferences.margin = 500.0;
    wild.preferences.sidebar_width = 5.0;
    wild.positions
        .insert("bad".into(), position("different-book", "a.xhtml", 0, 0));
    let mut storage = storage;
    storage.save(&wild).expect("save sanitized clone");
    let stored = storage.load();
    assert_eq!(stored.preferences.font_size, FONT_SIZE_MIN);
    assert_eq!(stored.preferences.line_height, LINE_HEIGHT_MAX);
    assert_eq!(stored.preferences.max_column_width, COLUMN_WIDTH_MIN);
    assert_eq!(stored.preferences.margin, MARGIN_MAX);
    assert_eq!(stored.preferences.sidebar_width, SIDEBAR_WIDTH_MIN);
    assert!(!stored.positions.contains_key("bad"));
}

#[test]
fn blocked_data_folder_degrades_to_memory_only() {
    // Portable data folder blocked by a file named "data".
    let dir = TempDir::new("blocked-portable");
    let exe = dir.exe_dir();
    fs::write(exe.join("portable.flag"), b"portable").unwrap();
    fs::write(exe.join("data"), b"blocked").unwrap();
    let mut storage = Storage::with_paths(&exe, Some(&dir.config_root()));
    assert!(storage.portable());
    assert!(
        storage.read_only(),
        "unwritable folder must be detected at startup"
    );
    assert_eq!(storage.path(), None);
    assert_eq!(storage.load(), AppData::default());
    assert!(
        storage.save(&sample_data()).is_ok(),
        "saving in read-only mode is a silent no-op"
    );
    assert!(storage.read_only());
    assert_eq!(
        fs::read(exe.join("data")).unwrap(),
        b"blocked",
        "blocking file untouched"
    );

    // Non-portable config root blocked by a file.
    let dir2 = TempDir::new("blocked-config");
    let exe2 = dir2.exe_dir();
    let blocked_root = dir2.path.join("blocked-root");
    fs::write(&blocked_root, b"not a directory").unwrap();
    let mut storage2 = Storage::with_paths(&exe2, Some(&blocked_root));
    assert!(!storage2.portable());
    assert!(storage2.read_only());
    assert_eq!(storage2.path(), None);
    assert!(storage2.save(&sample_data()).is_ok());
    assert_eq!(fs::read(&blocked_root).unwrap(), b"not a directory");
}

#[test]
fn runtime_save_failure_degrades_once_and_keeps_old_state() {
    let dir = TempDir::new("runtime-fail");
    let exe = dir.exe_dir();
    fs::write(exe.join("portable.flag"), b"portable").unwrap();
    let mut storage = Storage::with_paths(&exe, Some(&dir.config_root()));
    let data_dir = storage.data_dir().to_path_buf();
    let state_path = storage.path().expect("writable").to_path_buf();

    let first = sample_data();
    storage.save(&first).expect("initial save");
    assert!(state_path.is_file());

    // Replace the data directory with a file so the next save fails.
    fs::remove_dir_all(&data_dir).unwrap();
    fs::write(&data_dir, b"blocked").unwrap();

    let error = storage.save(&first).expect_err("save must fail once");
    assert_eq!(error.kind, e_reader::model::ErrorKind::SettingsSave);
    assert!(storage.read_only());
    assert_eq!(storage.path(), None);
    assert!(!data_dir.join("state.json.tmp").exists());

    // Subsequent saves are silent no-ops; load() yields defaults.
    let mut second = first.clone();
    second.preferences.font_size = 33.0;
    assert!(storage.save(&second).is_ok());
    assert!(storage.save(&second).is_ok());
    assert_eq!(storage.load(), AppData::default());
    assert_eq!(fs::read(&data_dir).unwrap(), b"blocked");

    // A fresh storage on the same paths is read-only again.
    let again = Storage::with_paths(&exe, Some(&dir.config_root()));
    assert!(again.read_only());
    assert_eq!(again.path(), None);
}

#[test]
fn positions_are_keyed_by_book_id_and_survive_restart() {
    let dir = TempDir::new("restart");
    let exe = dir.exe_dir();
    fs::write(exe.join("portable.flag"), b"portable").unwrap();
    let root = dir.config_root();

    let mut first_session = Storage::with_paths(&exe, Some(&root));
    let mut data = first_session.load();
    data.preferences.language = LanguagePref::Fr;
    data.preferences.font_size = 24.0;
    data.positions.insert(
        "sha256-of-book-a".into(),
        position("sha256-of-book-a", "OEBPS/text/ch3.xhtml", 5, 22),
    );
    first_session.save(&data).expect("save");

    // Simulated restart: new Storage instance on the same folder.
    let second_session = Storage::with_paths(&exe, Some(&root));
    let restored = second_session.load();
    assert_eq!(restored, data);
    assert_eq!(restored.preferences.language, LanguagePref::Fr);
    assert_eq!(restored.preferences.font_size, 24.0);
    let pos = restored
        .positions
        .get("sha256-of-book-a")
        .expect("position for book");
    assert_eq!(pos.chapter, "OEBPS/text/ch3.xhtml");
    assert_eq!((pos.block, pos.char_offset), (5, 22));

    // Smooth move of the whole portable folder: copy exe folder to a new path
    // with spaces and umlauts, then discover storage relative to that copy.
    let moved = dir.path.join("Umzug Ordner Übung");
    fs::create_dir_all(moved.join("data")).unwrap();
    for entry in fs::read_dir(&exe).unwrap() {
        let entry = entry.expect("dir entry");
        if entry.file_name() == "data" {
            continue;
        }
        fs::copy(entry.path(), moved.join(entry.file_name())).expect("copy file");
    }
    for entry in fs::read_dir(exe.join("data")).unwrap() {
        let entry = entry.expect("data entry");
        fs::copy(entry.path(), moved.join("data").join(entry.file_name())).expect("copy state");
    }
    let moved_storage = Storage::with_paths(&moved, Some(&root));
    assert!(moved_storage.portable());
    assert!(!moved_storage.read_only());
    assert_eq!(moved_storage.data_dir(), moved.join("data"));
    assert_eq!(
        moved_storage.load(),
        data,
        "settings and positions move with the folder"
    );
}

#[test]
fn portable_flag_must_be_a_file_not_a_directory() {
    let dir = TempDir::new("flag-dir");
    let exe = dir.exe_dir();
    let root = dir.config_root();
    fs::create_dir_all(exe.join("portable.flag")).unwrap();
    let storage = Storage::with_paths(&exe, Some(&root));
    assert!(
        !storage.portable(),
        "a directory named portable.flag is not a marker file"
    );
    assert_eq!(storage.data_dir(), root.join("e-reader"));
}

#[test]
fn state_dir_paths_handle_unicode_and_spaces() {
    let dir = TempDir::new("unicode");
    let root = dir
        .path
        .join("Profil Übung mit Leerzeichen")
        .join("AppData");
    fs::create_dir_all(&root).unwrap();
    let exe = dir.path.join("Test Ordner Übung");
    fs::create_dir_all(&exe).unwrap();
    let cache = dir.path.join("cache");
    let _ = cache;
    let mut storage = Storage::with_paths(Path::new(&exe), Some(Path::new(&root)));
    assert!(!storage.read_only());
    let data = sample_data();
    storage.save(&data).expect("save under unicode path");
    assert_eq!(storage.load(), data);
    assert!(root.join("e-reader").join("state.json").is_file());

    // Portable marker in a unicode path too.
    fs::write(exe.join("portable.flag"), b"portable").unwrap();
    let mut portable = Storage::with_paths(Path::new(&exe), Some(Path::new(&root)));
    assert!(portable.portable());
    portable.save(&data).expect("save portable unicode path");
    assert!(exe.join("data").join("state.json").is_file());
    assert_eq!(portable.load(), data);
}
