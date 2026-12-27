//! Window integration, background jobs, reading state and persistence.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::epub::EpubBook;
use crate::library::{self, Entry};
use crate::model::{
    Action, BookIndex, ErrorKind, Notice, NoticeMessage, Preferences, ReaderError, ReadingPosition,
    ReadingProfile, Severity, Target, ThemeMode, ThemePref, TocNode, APP_NAME, FONT_SIZE_MAX,
    FONT_SIZE_MIN, MIN_TEXT_WIDTH_WITH_SIDEBAR, SETTINGS_VERSION,
};
use crate::platform::{self, I18n, Palette};
use crate::reader::{
    self, parse_chapter, ImagePayload, ParsedChapter, ReaderOutput, ReaderTexts, ReaderView,
    StartPosition,
};
use crate::settings::{AppData, Organization, Storage};
use crate::shelf::chapter::{self, Editor};
use crate::shelf::{Command, Shelf};
use crate::ui::{Chrome, ChromeState, Phase};
mod backup;
mod collection;
mod fullscreen;
mod navigation;
mod speech;
mod statistics;
mod titlebar;
use collection::file_dialog;

/// Delay after the last scroll before the reading position is written.
const POSITION_SAVE_DELAY: Duration = Duration::from_millis(800);
/// Delay after the last sidebar resize before preferences are written.
const PREFS_SAVE_DELAY: Duration = Duration::from_millis(350);
/// Upper bound of image resources preloaded for one chapter.
const MAX_IMAGES_PER_CHAPTER: usize = 24;

struct LoadedChapter {
    chapter_path: String,
    parsed: ParsedChapter,
    images: ImagePayload,
}

struct OpenedBookData {
    embedded: Option<reader::fonts::SystemFont>,
    book: EpubBook,
    chapter_idx: usize,
    chapter: LoadedChapter,
    start: StartPosition,
    position_reset: bool,
}

struct ChapterLoad {
    chapter_idx: usize,
    start: StartPosition,
    chapter: LoadedChapter,
}

enum LibraryResult {
    BackupSaved,
    RestoreReady(PathBuf),
    Refresh {
        entries: Vec<Entry>,
        errors: Vec<(String, ReaderError)>,
        languages: BTreeMap<String, String>,
    },
    ChapterSaved(Box<OpenedBookData>),
    Saved(String, Option<Box<Organization>>),
    Deleted(String),
    Done,
    Opened(Box<OpenedBookData>),
}

enum WorkerResult {
    SystemFonts(Vec<String>),
    ReadingFont(String, Option<reader::fonts::SystemFont>),
    Speech(u64, crate::tts::Event),
    Voices(crate::tts::voices::Catalog, bool),
    Dictionary(Result<Vec<crate::tts::dictionary::Rule>, &'static str>),
    Library(Result<LibraryResult, ReaderError>),
    PickedFile(Option<PathBuf>),
    BookOpened {
        seq: u64,
        path: PathBuf,
        result: Result<Box<OpenedBookData>, ReaderError>,
    },
    ChapterLoaded {
        seq: u64,
        book_id: String,
        result: Result<ChapterLoad, ReaderError>,
    },
}

struct LoadedBook {
    embedded: Option<reader::fonts::SystemFont>,
    source_path: PathBuf,
    book: EpubBook,
    index: BookIndex,
    chapter_idx: usize,
    chapter_path: String,
}

struct Opening {
    file_name: String,
}

#[derive(Clone)]
struct ChapterRequest {
    index: usize,
    start: StartPosition,
}

#[derive(Clone)]
enum RetryAction {
    Open(PathBuf),
    Chapter(ChapterRequest),
}

#[derive(Default)]
struct ViewState {
    book: Option<LoadedBook>,
    opening: Option<Opening>,
    pending_chapter: Option<ChapterRequest>,
    open_error: Option<ReaderError>,
}

fn resolve_theme_mode(pref: ThemePref, system: ThemeMode) -> ThemeMode {
    match pref {
        ThemePref::System => system,
        ThemePref::Light => ThemeMode::Light,
        ThemePref::Dark => ThemeMode::Dark,
        ThemePref::Oled => ThemeMode::Oled,
        ThemePref::Sepia => ThemeMode::Sepia,
    }
}

/// Preferences handed to the reader callback: keep the profile values but
/// pause auto-scroll while an overlay owns the surface, a chapter loads, or
/// read-aloud is still loading before its first sentence mark.
fn reader_preferences(display: &Preferences, pause_auto_scroll: bool) -> Preferences {
    let mut prefs = display.clone();
    if pause_auto_scroll {
        prefs.auto_scroll = false;
    }
    prefs
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn load_chapter_worker(book: &EpubBook, chapter_idx: usize) -> Result<LoadedChapter, ReaderError> {
    let index = book.index();
    let Some(chapter_ref) = index.chapters.get(chapter_idx) else {
        return Err(ReaderError::new(ErrorKind::MissingSpine));
    };
    let source = book.chapter(&chapter_ref.path)?;
    let parsed = parse_chapter(&source);

    let mut images: ImagePayload = HashMap::new();
    for block in &parsed.blocks {
        if images.len() >= MAX_IMAGES_PER_CHAPTER {
            break;
        }
        let Some(image) = &block.image else {
            continue;
        };
        let Some(src) = &image.src else {
            continue;
        };
        if images.contains_key(src) {
            continue;
        }
        let payload = match book.resource(src) {
            Ok(resource) if resource.media_type.eq_ignore_ascii_case("image/svg+xml") => {
                reader::svg_png(&resource.data)
            }
            Ok(resource) => Ok(resource.data),
            Err(err) => {
                if err.kind == ErrorKind::InvalidImage {
                    Err(err)
                } else {
                    Err(ReaderError::invalid_image(src.clone()))
                }
            }
        };
        images.insert(src.clone(), payload);
    }

    Ok(LoadedChapter {
        chapter_path: chapter_ref.path.clone(),
        parsed,
        images,
    })
}

fn open_book_worker(
    book: EpubBook,
    positions: &std::collections::BTreeMap<String, ReadingPosition>,
) -> Result<OpenedBookData, ReaderError> {
    let index = book.index().clone();
    if index.chapters.is_empty() {
        return Err(ReaderError::new(ErrorKind::MissingSpine));
    }

    let saved = positions.get(&index.id);
    let (chapter_idx, start, position_reset) = match saved {
        Some(pos) => match index.chapter_index(&pos.chapter) {
            Some(idx) => (
                idx,
                StartPosition::Saved {
                    block: pos.block,
                    char_offset: pos.char_offset,
                },
                false,
            ),
            None => (0, StartPosition::ChapterStart, true),
        },
        None => (0, StartPosition::ChapterStart, false),
    };
    let chapter = load_chapter_worker(&book, chapter_idx)?;
    Ok(OpenedBookData {
        embedded: reader::fonts::book_font(&book),
        book,
        chapter_idx,
        chapter,
        start,
        position_reset,
    })
}

pub struct ReaderApp {
    nav: navigation::Navigation,
    title_icon: egui::TextureHandle,
    shelf: Shelf,
    editor: Option<Editor>,
    entries: Vec<Entry>,
    library_busy: bool,
    library_error: Option<String>,
    ctx: egui::Context,
    storage: Storage,
    data: AppData,
    system_lang: crate::model::Language,
    i18n: I18n,
    detected_theme: ThemeMode,
    palette: Palette,
    /// Apply a changed palette to egui only after the current frame has been
    /// drawn. Calling `Context::set_theme` while panels are being built makes
    /// egui 0.38 drop the text inside scroll areas until the next theme change.
    palette_apply_pending: bool,
    font_apply_pending: bool,
    chrome: Chrome,
    fullscreen: fullscreen::Fullscreen,
    speech: Option<speech::Session>,
    speech_seq: u64,
    pending_speech: Option<speech::PendingSpeech>,
    /// Paused at the last sentence instead of switching chapters; resume starts the next one.
    paused_at_chapter_end: bool,
    /// Last heard or saved reading position held until the view stops following speech.
    position_override: Option<ReadingPosition>,
    /// A manual in-chapter jump or scroll during read-aloud must not be undone by the highlight.
    speech_manual: bool,
    reader: ReaderView,
    view: ViewState,
    stats: statistics::Tracker,
    notice: Option<Notice>,
    next_notice_id: u64,
    storage_notice_shown: bool,
    open_seq: u64,
    chapter_seq: u64,
    tx: Sender<WorkerResult>,
    rx: Receiver<WorkerResult>,
    dialog_in_flight: bool,
    retry_action: Option<RetryAction>,
    pending_anchor_notice: bool,
    /// TOC key of an explicit jump, kept active until the visible position
    /// changes (short chapters cannot always scroll the target to the very top).
    toc_pin: Option<String>,
    toc_pin_position: Option<ReadingPosition>,
    pending_toc_pin: Option<String>,
    position_due: Option<Instant>,
    prefs_due: Option<Instant>,
    /// A failed restore may leave the profile partially swapped; old in-memory
    /// state must never overwrite it on save or drop until manual recovery.
    persist_locked: bool,
    recovery_error: Option<ReaderError>,
    last_focus: bool,
    /// Return keyboard focus to the document once it is interactive again.
    focus_document_pending: bool,
    /// Last raw system theme reported by the windowing backend, so only actual
    /// changes override the registry check.
    last_raw_theme: Option<egui::Theme>,
}

impl ReaderApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        storage: Storage,
        initial_path: Option<PathBuf>,
    ) -> Self {
        let mut app = Self::with_storage(cc.egui_ctx.clone(), storage, initial_path);
        app.scan_voices();
        app.dictionary_job(None);
        let tx = app.tx.clone();
        let ctx = app.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(WorkerResult::SystemFonts(reader::fonts::system_fonts()));
            ctx.request_repaint();
        });
        if app.data.preferences.system_font.is_some() {
            app.load_reading_font();
        }
        app
    }

    fn with_storage(ctx: egui::Context, storage: Storage, initial_path: Option<PathBuf>) -> Self {
        reader::fonts::install(&ctx);
        // Reader bindings own Ctrl +/-; avoid also scaling all of egui.
        ctx.options_mut(|options| options.zoom_with_keyboard = false);

        let mut data = storage.load();
        data.preferences.reading_font = crate::model::ReadingFont::Serif;
        let system_lang = platform::system_language();
        let detected_theme = platform::try_system_theme_mode().unwrap_or(ThemeMode::Light);
        let i18n = I18n::load(data.preferences.language, system_lang);
        let palette = Palette::for_preferences(
            resolve_theme_mode(data.preferences.theme, detected_theme),
            data.preferences.highlight_rgb,
        );
        palette.apply(&ctx);

        let (tx, rx) = mpsc::channel();
        let mut app = Self {
            nav: navigation::Navigation::default(),
            title_icon: crate::ui::load_app_icon(&ctx),
            shelf: Shelf::default(),
            editor: None,
            entries: Vec::new(),
            library_busy: false,
            library_error: None,
            ctx,
            storage,
            data,
            system_lang,
            i18n,
            detected_theme,
            palette,
            palette_apply_pending: false,
            font_apply_pending: false,
            chrome: Chrome::new(),
            fullscreen: fullscreen::Fullscreen::default(),
            speech: None,
            speech_seq: 0,
            pending_speech: None,
            paused_at_chapter_end: false,
            position_override: None,
            speech_manual: false,
            reader: ReaderView::new(),
            view: ViewState::default(),
            stats: statistics::Tracker::default(),
            notice: None,
            next_notice_id: 1,
            storage_notice_shown: false,
            open_seq: 0,
            chapter_seq: 0,
            tx,
            rx,
            dialog_in_flight: false,
            retry_action: None,
            pending_anchor_notice: false,
            toc_pin: None,
            toc_pin_position: None,
            pending_toc_pin: None,
            position_due: None,
            prefs_due: None,
            persist_locked: false,
            recovery_error: None,
            last_focus: false,
            focus_document_pending: false,
            last_raw_theme: None,
        };
        if app.storage.read_only() {
            app.storage_notice_once();
        }
        if let Some(path) = initial_path.filter(|p| !p.as_os_str().is_empty()) {
            app.request_open(path);
        } else {
            app.refresh_shelf(Vec::new());
        }
        app
    }

    // ---------------------------------------------------------------------
    // Notices
    // ---------------------------------------------------------------------

    fn new_notice_id(&mut self) -> u64 {
        let id = self.next_notice_id;
        self.next_notice_id = self.next_notice_id.wrapping_add(1).max(1);
        id
    }

    fn show_notice(&mut self, mut notice: Notice) {
        notice.id = self.new_notice_id();
        self.notice = Some(notice);
    }

    fn storage_notice_once(&mut self) {
        if !self.storage_notice_shown {
            self.storage_notice_shown = true;
            self.show_notice(Notice::key(
                0,
                Severity::Warning,
                "notice.read_only_storage",
            ));
        }
    }

    fn clear_transient_notice(&mut self) {
        let keep = matches!(
            self.notice.as_ref().map(|n| &n.message),
            Some(NoticeMessage::Key("notice.read_only_storage"))
        );
        if !keep {
            self.notice = None;
        }
    }

    // ---------------------------------------------------------------------
    // Persistence
    // ---------------------------------------------------------------------

    fn capture_reader_position(&mut self) -> bool {
        let Some(book) = &self.view.book else {
            return false;
        };
        let visible = self.reader.visible_anchor();
        let mut override_pos: Option<(usize, usize)> = None;
        if let Some(pos) = self.position_override.clone() {
            if pos.book_id == book.index.id && pos.chapter == book.chapter_path {
                if self.reader.follows_speech() {
                    override_pos = Some((pos.block, pos.char_offset));
                } else {
                    self.position_override = None;
                }
            } else {
                self.position_override = None;
            }
        }
        let mut from_speech = false;
        let (block, char_offset) = match override_pos {
            Some(pos) => pos,
            None => {
                let active_speech = self.speech.as_ref().is_some_and(|session| !session.preview)
                    && !self.speech_manual;
                let marked = if active_speech {
                    self.reader
                        .marked_sentence()
                        .map(|sentence| (sentence.block, sentence.start))
                } else {
                    None
                };
                if let Some(anchor) = marked {
                    from_speech = true;
                    anchor
                } else {
                    let Some(anchor) = visible else {
                        return false;
                    };
                    anchor
                }
            }
        };
        let position = ReadingPosition {
            book_id: book.index.id.clone(),
            chapter: book.chapter_path.clone(),
            block,
            char_offset,
        };
        let speech_changed =
            from_speech && self.data.speech_positions.get(&book.index.id) != Some(&position);
        if speech_changed {
            self.data
                .speech_positions
                .insert(book.index.id.clone(), position.clone());
        }
        let same = self.data.positions.get(&book.index.id).is_some_and(|pos| {
            pos.chapter == position.chapter && (pos.block, pos.char_offset) == (block, char_offset)
        });
        if same {
            return speech_changed;
        }
        self.data.positions.insert(book.index.id.clone(), position);
        true
    }

    /// Capture and immediately write the current reading position (book or
    /// chapter switch). No-op when nothing is loaded yet.
    fn save_reading_now(&mut self) {
        let captured = self.capture_reader_position();
        if captured || self.position_due.is_some() || self.prefs_due.is_some() {
            self.persist();
        }
    }

    /// Write the full state now, degrading to memory-only on failure.
    fn persist(&mut self) {
        self.position_due = None;
        self.prefs_due = None;
        if self.persist_locked {
            return;
        }
        if self.storage.read_only() {
            self.storage_notice_once();
            return;
        }
        if self.persist_checked().is_err() {
            self.storage_notice_once();
        }
    }

    /// Write the full state now and report failure; used before snapshots and
    /// for user edits that must not silently stay memory-only.
    fn persist_checked(&mut self) -> Result<(), ReaderError> {
        self.position_due = None;
        self.prefs_due = None;
        if self.persist_locked || self.storage.read_only() {
            return Err(ReaderError::new(ErrorKind::SettingsSave));
        }
        self.storage.save(&self.data)
    }

    pub(super) fn show_recovery_error(&mut self) {
        if !self.persist_locked {
            return;
        }
        // Keep pending speech/dictionary commands from writing to the locked profile.
        self.chrome.speech.command = None;
        self.chrome.speech.dictionary_error = Some("tts.dictionary_write");
        let path = self
            .recovery_error
            .as_ref()
            .and_then(|error| error.params.get("recovery_path"))
            .map_or("", String::as_str);
        self.library_error = Some(
            self.i18n
                .tr_args("backup.recovery_required", &[("path", path)]),
        );
    }

    fn save_due(&mut self, now: Instant) {
        let position_due = self.position_due.is_some_and(|due| now >= due);
        let prefs_due = self.prefs_due.is_some_and(|due| now >= due);
        if position_due || prefs_due {
            self.persist();
        }
    }

    fn save_all(&mut self) {
        self.save_reading_now();
        if self.storage.path().is_some_and(|path| !path.exists()) {
            self.persist();
        }
    }

    // ---------------------------------------------------------------------
    // Preferences, theme and language
    // ---------------------------------------------------------------------

    fn refresh_palette(&mut self) {
        let mode = resolve_theme_mode(self.data.preferences.theme, self.detected_theme);
        let palette = Palette::for_preferences(mode, self.data.preferences.highlight_rgb);
        if palette != self.palette {
            self.palette = palette;
            self.palette_apply_pending = true;
        }
    }

    fn current_preferences(&self) -> Preferences {
        let mut prefs = self.data.preferences.clone();
        if let Some(book_id) = self.view.book.as_ref().map(|book| &book.index.id) {
            if let Some(profile) = self.data.reading_profiles.get(book_id) {
                profile.apply_to(&mut prefs);
            }
        }
        if let Some(active) = &self.chrome.speech.active_voice_id {
            prefs.voice_id = Some(active.clone());
        }
        prefs
    }

    fn apply_preferences(&mut self, prefs: Preferences) {
        self.apply_preferences_with(prefs, false);
    }

    fn apply_ui_preferences(&mut self, prefs: Preferences) {
        self.apply_preferences_with(prefs, true);
    }

    fn apply_preferences_with(&mut self, prefs: Preferences, from_ui: bool) {
        let mut clean = prefs;
        clean.sanitize();
        if self.speech.is_some() || self.pending_speech.is_some() {
            clean.auto_scroll = false;
        }
        let book_id = self.view.book.as_ref().map(|book| book.index.id.clone());
        let old_language = self.data.preferences.language;
        let old_volume = self.data.preferences.volume;
        let old_voice = self.data.preferences.voice_id.clone();
        let old_font = self.current_preferences().system_font;
        let old_active = self
            .chrome
            .speech
            .active_voice_id
            .clone()
            .or_else(|| old_voice.clone());
        let requested_voice = clean.voice_id.clone();
        if let Some(book_id) = &book_id {
            let voice_edit =
                requested_voice != old_active && (from_ui || requested_voice != old_voice);
            if voice_edit {
                match requested_voice.clone() {
                    Some(id) => {
                        self.data.book_voices.insert(book_id.clone(), id);
                    }
                    None => {
                        self.data.book_voices.remove(book_id);
                    }
                }
                self.chrome.speech.active_voice_id = requested_voice.or_else(|| old_voice.clone());
            }
            // A book's active voice is separate from the global preference.
            clean.voice_id = old_voice.clone();
        } else {
            self.chrome.speech.active_voice_id = None;
        }
        // Global preferences stay in `data.preferences`; a reading profile
        // holds only typography, layout, mode and colours of its book.
        let mut global = clean.clone();
        if let Some(book_id) = &book_id {
            let global_reading = ReadingProfile::from_preferences(&self.data.preferences);
            global_reading.apply_to(&mut global);
            let profile = ReadingProfile::from_preferences(&clean);
            if self.data.reading_profiles.get(book_id) != Some(&profile) {
                self.data.reading_profiles.insert(book_id.clone(), profile);
                self.prefs_due = Some(Instant::now() + PREFS_SAVE_DELAY);
            }
        }
        let volume_changed = global.volume != old_volume;
        self.data.preferences = global;
        if volume_changed {
            if let Some(session) = &self.speech {
                session.set_volume(self.data.preferences.volume);
                self.ctx.request_repaint();
            }
        }
        let new_font = self.current_preferences().system_font;
        if new_font != old_font {
            self.load_reading_font();
        }
        if self.data.preferences.language != old_language {
            self.i18n = I18n::load(self.data.preferences.language, self.system_lang);
        }
        self.refresh_palette();
        self.prefs_due = Some(Instant::now() + PREFS_SAVE_DELAY);
    }

    /// Ensure the book has a reading profile, starting one from the global
    /// preferences when the book has never been opened before.
    fn apply_book_profile(&mut self, book_id: &str) {
        if !self.data.reading_profiles.contains_key(book_id) {
            let profile = ReadingProfile::from_preferences(&self.data.preferences);
            self.data
                .reading_profiles
                .insert(book_id.to_owned(), profile);
            self.prefs_due = Some(Instant::now() + PREFS_SAVE_DELAY);
        }
        self.reader.invalidate_layout();
    }

    fn load_reading_font(&mut self) {
        let Some(name) = self.current_preferences().system_font else {
            let embedded = self
                .view
                .book
                .as_ref()
                .and_then(|book| book.embedded.clone());
            reader::fonts::apply_system_font(&self.ctx, embedded);
            self.reader.invalidate_layout();
            self.ctx.request_repaint();
            return;
        };
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let font = reader::fonts::load_system_font(&name);
            let _ = tx.send(WorkerResult::ReadingFont(name, font));
            ctx.request_repaint();
        });
    }

    fn adjust_volume(&mut self, delta: i32) {
        let mut prefs = self.current_preferences();
        if self.view.book.is_some()
            && prefs.auto_scroll
            && prefs.reading_mode == crate::model::ReadingMode::Scroll
        {
            prefs.auto_scroll_speed += delta as f32;
        } else {
            prefs.volume = (prefs.volume as i32 + delta).clamp(0, 100) as u32;
        }
        prefs.sanitize();
        if prefs != self.current_preferences() {
            self.apply_preferences(prefs);
        }
    }

    fn adjust_font_size(&mut self, delta: f32) {
        let mut prefs = self.current_preferences();
        prefs.font_size = (prefs.font_size + delta).clamp(FONT_SIZE_MIN, FONT_SIZE_MAX);
        prefs.sanitize();
        if prefs != self.current_preferences() {
            self.apply_preferences(prefs);
        }
    }

    fn update_system_theme(&mut self, ctx: &egui::Context) {
        let raw_theme = ctx.input(|i| i.raw.system_theme);
        let focused = ctx.input(|i| i.focused);
        let focus_gained = focused && !self.last_focus;

        let mut detected = self.detected_theme;
        if raw_theme != self.last_raw_theme {
            self.last_raw_theme = raw_theme;
            if let Some(theme) = raw_theme {
                detected = match theme {
                    egui::Theme::Light => ThemeMode::Light,
                    egui::Theme::Dark => ThemeMode::Dark,
                };
            }
        }
        if focus_gained {
            if let Some(mode) = platform::try_system_theme_mode() {
                detected = mode;
            } else if raw_theme.is_none() {
                detected = ThemeMode::Light;
            }
        }
        self.last_focus = focused;

        if detected != self.detected_theme {
            self.detected_theme = detected;
            self.refresh_palette();
        }
    }

    // ---------------------------------------------------------------------
    // Background jobs
    // ---------------------------------------------------------------------

    fn handle_worker_results(&mut self) {
        while let Ok(result) = self.rx.try_recv() {
            match result {
                WorkerResult::SystemFonts(fonts) => self.chrome.system_fonts = fonts,
                WorkerResult::ReadingFont(name, font) => {
                    if self.current_preferences().system_font.as_ref() != Some(&name) {
                        continue;
                    }
                    let Some(font) = font else {
                        let book_id = self.view.book.as_ref().map(|b| b.index.id.clone());
                        let mut changed = false;
                        if let Some(profile) = book_id
                            .as_ref()
                            .and_then(|id| self.data.reading_profiles.get_mut(id))
                        {
                            if profile.system_font.as_deref() == Some(name.as_str()) {
                                profile.system_font = None;
                                changed = true;
                            }
                        }
                        if self.data.preferences.system_font.as_deref() == Some(name.as_str()) {
                            self.data.preferences.system_font = None;
                            changed = true;
                        }
                        if changed {
                            self.prefs_due = Some(Instant::now() + PREFS_SAVE_DELAY);
                        }
                        self.show_notice(Notice::key(
                            0,
                            Severity::Warning,
                            "settings.font_missing",
                        ));
                        // Retry with the effective fallback (book embedded font
                        // or default serif), or another stored manual font.
                        self.load_reading_font();
                        self.font_apply_pending = true;
                        continue;
                    };
                    reader::fonts::apply_system_font(&self.ctx, Some(font));
                    self.font_apply_pending = true;
                }
                WorkerResult::Speech(seq, event) => self.speech_event(seq, event),
                WorkerResult::Voices(catalog, missing) => {
                    self.chrome.speech.languages_missing = missing;
                    self.voices_loaded(catalog);
                }
                WorkerResult::Dictionary(result) => self.dictionary_loaded(result),
                WorkerResult::Library(result) => self.finish_library(result),
                WorkerResult::PickedFile(path) => {
                    self.dialog_in_flight = false;
                    if let Some(path) = path {
                        self.request_open(path);
                    }
                }
                WorkerResult::BookOpened { seq, path, result } => {
                    if seq != self.open_seq {
                        continue;
                    }
                    match result {
                        Ok(opened) => self.finish_open(path, *opened),
                        Err(err) => self.fail_open(path, err),
                    }
                }
                WorkerResult::ChapterLoaded {
                    seq,
                    book_id,
                    result,
                } => {
                    if seq != self.chapter_seq {
                        continue;
                    }
                    let matches = self
                        .view
                        .book
                        .as_ref()
                        .is_some_and(|book| book.index.id == book_id);
                    if !matches {
                        continue;
                    }
                    match result {
                        Ok(load) => self.finish_chapter(load),
                        Err(err) => self.fail_chapter(err),
                    }
                }
            }
        }
    }

    fn open_dialog(&mut self) {
        if self.persist_locked {
            self.show_recovery_error();
            return;
        }
        if self.dialog_in_flight {
            return;
        }
        self.dialog_in_flight = true;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let path = file_dialog().pick_file();
            let _ = tx.send(WorkerResult::PickedFile(path));
            ctx.request_repaint();
        });
    }

    fn request_open(&mut self, path: PathBuf) {
        if self.persist_locked {
            self.show_recovery_error();
            return;
        }
        if self.library_busy || self.shelf.editing() || self.editor.is_some() {
            return;
        }
        self.stop_speech();
        self.save_reading_now();
        self.position_override = None;
        self.stats.reset_chapter_view();
        self.open_seq += 1;
        self.chapter_seq += 1;
        self.view.pending_chapter = None;
        self.view.open_error = None;
        self.pending_anchor_notice = false;
        self.retry_action = None;
        self.toc_pin = None;
        self.toc_pin_position = None;
        self.pending_toc_pin = None;
        let seq = self.open_seq;
        let file_name = file_name_of(&path);
        self.view.opening = Some(Opening { file_name });
        let positions = self.data.positions.clone();
        let db = self.storage.data_dir().join("library.sqlite3");
        let read_only = self.storage.read_only();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = if read_only {
                EpubBook::open(&path)
            } else {
                library::import(&db, &path).and_then(|id| library::open(&db, &id))
            }
            .and_then(|book| open_book_worker(book, &positions))
            .map(Box::new);
            let _ = tx.send(WorkerResult::BookOpened { seq, path, result });
            ctx.request_repaint();
        });
    }

    fn finish_open(&mut self, path: PathBuf, opened: OpenedBookData) {
        self.stop_speech();
        self.entries.clear();
        self.shelf.invalidate();
        if self.view.book.is_some() {
            self.save_reading_now();
        }
        let old_font = self.current_preferences().system_font;
        let old_embedded = self
            .view
            .book
            .as_ref()
            .is_some_and(|book| book.embedded.is_some());
        let OpenedBookData {
            embedded,
            book,
            chapter_idx,
            chapter,
            start,
            position_reset,
        } = opened;
        let book_language = book.language().map(str::to_owned);
        let index = book.index().clone();
        let hold_saved = match &start {
            StartPosition::Saved { block, char_offset } if !position_reset => {
                Some((*block, *char_offset))
            }
            _ => None,
        };
        let LoadedChapter {
            chapter_path,
            parsed,
            images,
        } = chapter;
        self.chrome.close_tools();
        self.chrome.search = Default::default();
        self.chrome.bookmarks = Default::default();
        self.chrome.destination = None;
        self.chrome.source = Some(book.clone());
        self.nav.start(book.clone(), self.ctx.clone());
        self.reader
            .set_chapter(&index.id, &chapter_path, parsed, images, start);
        self.view.book = Some(LoadedBook {
            embedded,
            source_path: path,
            book,
            index,
            chapter_idx,
            chapter_path,
        });
        self.position_override = hold_saved.and_then(|(block, char_offset)| {
            self.view.book.as_ref().map(|book| ReadingPosition {
                book_id: book.index.id.clone(),
                chapter: book.chapter_path.clone(),
                block,
                char_offset,
            })
        });
        let book_id = self.view.book.as_ref().map(|b| b.index.id.clone());
        if let Some(book_id) = &book_id {
            self.apply_book_voice(book_id, book_language.as_deref());
            self.apply_book_profile(book_id);
            let record = self.data.library.entry(book_id.clone()).or_default();
            if record.opened == 0 {
                record.opened = statistics::unix_now();
                self.prefs_due = Some(Instant::now() + PREFS_SAVE_DELAY);
            }
        }
        self.stats.start_chapter(Instant::now());
        let new_font = self.current_preferences().system_font;
        let new_embedded = self
            .view
            .book
            .as_ref()
            .is_some_and(|book| book.embedded.is_some());
        if old_font != new_font || (new_font.is_none() && (old_embedded || new_embedded)) {
            self.load_reading_font();
        }
        self.view.opening = None;
        self.view.open_error = None;
        self.view.pending_chapter = None;
        self.retry_action = None;
        self.pending_anchor_notice = false;
        self.toc_pin = None;
        self.toc_pin_position = None;
        self.pending_toc_pin = None;
        self.clear_transient_notice();
        if position_reset {
            self.show_notice(Notice::key(0, Severity::Info, "notice.position_reset"));
        }
        self.position_due = None;
    }

    fn fail_open(&mut self, path: PathBuf, error: ReaderError) {
        self.view.opening = None;
        if self.view.book.is_some() {
            // Keep the previous book open and show a retryable notice.
            self.retry_action = Some(RetryAction::Open(path.clone()));
            self.show_notice(Notice::error(0, error, Some(path)));
        } else {
            self.view.open_error = Some(error);
            self.retry_action = Some(RetryAction::Open(path));
        }
    }

    /// Jump to `fraction` of the chapter text (`0.0..=1.0`).
    fn request_chapter_fraction(&mut self, chapter_idx: usize, fraction: f32) {
        let fraction = if fraction.is_finite() {
            fraction.clamp(0., 1.)
        } else {
            0.
        };
        self.request_chapter(ChapterRequest {
            index: chapter_idx,
            start: StartPosition::Fraction(fraction),
        });
    }

    fn request_chapter(&mut self, req: ChapterRequest) {
        let Some((book_handle, book_id, chapter_count)) = self.view.book.as_ref().map(|book| {
            (
                book.book.clone(),
                book.index.id.clone(),
                book.index.chapters.len(),
            )
        }) else {
            return;
        };
        if req.index >= chapter_count {
            return;
        }
        self.stop_speech();
        self.save_reading_now();
        self.stats.reset_chapter_view();
        self.chapter_seq += 1;
        let seq = self.chapter_seq;
        let index = req.index;
        let start = req.start.clone();
        self.view.pending_chapter = Some(req);
        self.retry_action = None;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = load_chapter_worker(&book_handle, index).map(|chapter| ChapterLoad {
                chapter_idx: index,
                start,
                chapter,
            });
            let _ = tx.send(WorkerResult::ChapterLoaded {
                seq,
                book_id,
                result,
            });
            ctx.request_repaint();
        });
    }

    fn finish_chapter(&mut self, load: ChapterLoad) {
        let Some(book_id) = self.view.book.as_ref().map(|b| b.index.id.clone()) else {
            return;
        };
        let ChapterLoad {
            chapter_idx,
            start,
            chapter,
        } = load;
        let LoadedChapter {
            chapter_path,
            parsed,
            images,
        } = chapter;
        self.reader
            .set_chapter(&book_id, &chapter_path, parsed, images, start);
        if let Some(book) = self.view.book.as_mut() {
            book.chapter_idx = chapter_idx;
            book.chapter_path = chapter_path;
        }
        self.position_override = None;
        self.view.pending_chapter = None;
        self.retry_action = None;
        self.toc_pin = self.pending_toc_pin.take();
        self.toc_pin_position = None;
        self.clear_transient_notice();
        if self.pending_anchor_notice {
            self.pending_anchor_notice = false;
            self.show_notice(Notice::key(0, Severity::Warning, "notice.anchor_missing"));
        }
        self.position_due = None;
        self.stats.start_chapter(Instant::now());
        self.finish_pending_speech();
    }

    fn fail_chapter(&mut self, error: ReaderError) {
        let Some(req) = self.view.pending_chapter.take() else {
            return;
        };
        self.pending_speech = None;
        self.pending_anchor_notice = false;
        let Some(source_path) = self.view.book.as_ref().map(|b| b.source_path.clone()) else {
            return;
        };
        self.retry_action = Some(RetryAction::Chapter(req));
        self.show_notice(Notice::error(0, error, Some(source_path)));
    }

    // ---------------------------------------------------------------------
    // Actions and shortcuts
    // ---------------------------------------------------------------------

    fn sidebar_is_overlay(&self) -> bool {
        self.ctx.content_rect().width() - self.data.preferences.sidebar_width
            < MIN_TEXT_WIDTH_WITH_SIDEBAR
    }

    fn close_sidebar_if_overlay(&mut self) {
        if self.data.preferences.sidebar_open && self.sidebar_is_overlay() {
            self.data.preferences.sidebar_open = false;
            self.capture_reader_position();
            self.persist();
        }
    }

    fn jump_to(&mut self, target: Target) {
        let Some(book) = self.view.book.as_ref() else {
            return;
        };
        self.pending_anchor_notice = false;
        self.pending_toc_pin = None;
        self.toc_pin = None;
        self.toc_pin_position = None;
        let Some(idx) = book.index.chapter_index(&target.path) else {
            // The target document is not part of the spine: show the chapter
            // start and point out that the anchor is missing.
            let base = self
                .view
                .pending_chapter
                .as_ref()
                .map(|r| r.index)
                .unwrap_or(book.chapter_idx);
            self.close_sidebar_if_overlay();
            if base != 0 {
                self.pending_anchor_notice = true;
                self.request_chapter(ChapterRequest {
                    index: 0,
                    start: StartPosition::ChapterStart,
                });
            } else {
                self.show_notice(Notice::key(0, Severity::Warning, "notice.anchor_missing"));
            }
            return;
        };
        self.close_sidebar_if_overlay();
        self.pending_toc_pin = self
            .view
            .book
            .as_ref()
            .and_then(|b| b.index.toc.as_ref())
            .and_then(|toc| find_toc_key(toc, &target, ""));
        self.request_chapter(ChapterRequest {
            index: idx,
            start: StartPosition::Target {
                fragment: target.fragment,
            },
        });
    }

    fn step_chapter(&mut self, delta: i32) {
        // A boundary turn from the reading surface loads the previous chapter
        // at its end; the header button still opens the chapter start.
        let boundary = self.reader.take_chapter_step();
        let from_boundary = matches!((delta, boundary), (-1, Some(false)) | (1, Some(true)));
        let Some(book) = self.view.book.as_ref() else {
            return;
        };
        let base = self
            .view
            .pending_chapter
            .as_ref()
            .map(|r| r.index)
            .unwrap_or(book.chapter_idx) as i64;
        let next = base + i64::from(delta);
        if next < 0 || next as usize >= book.index.chapters.len() {
            return;
        }
        self.pending_anchor_notice = false;
        self.pending_toc_pin = None;
        self.toc_pin = None;
        self.toc_pin_position = None;
        let start = if from_boundary && delta < 0 {
            StartPosition::Fraction(1.0)
        } else {
            StartPosition::ChapterStart
        };
        self.request_chapter(ChapterRequest {
            index: next as usize,
            start,
        });
    }

    fn retry(&mut self) {
        match self.retry_action.clone() {
            Some(RetryAction::Open(path)) => self.request_open(path),
            Some(RetryAction::Chapter(req)) => {
                self.notice = None;
                self.request_chapter(req);
            }
            None => {}
        }
    }

    fn sync_bookmarks(&mut self) {
        if let Some(book) = &self.view.book {
            if self.chrome.bookmarks.sync(
                &mut self.data,
                &book.index,
                book.chapter_idx,
                self.reader.parsed(),
            ) {
                self.persist();
            }
        }
    }

    fn go_to_position(&mut self, pos: ReadingPosition) {
        let Some(book) = self
            .view
            .book
            .as_ref()
            .filter(|b| b.index.id == pos.book_id)
        else {
            return;
        };
        let Some(index) = book.index.chapter_index(&pos.chapter) else {
            return;
        };
        let local = index == book.chapter_idx;
        self.close_sidebar_if_overlay();
        self.pending_toc_pin = None;
        self.toc_pin = None;
        self.pending_anchor_notice = false;
        if local {
            self.chapter_seq += 1;
            self.view.pending_chapter = None;
            self.position_override = None;
            if self.paused_at_chapter_end {
                // A deliberate jump cancels the chapter-end pause without moving the reading position.
                self.speech_manual = true;
                self.stop_speech();
            } else if self.speech.as_ref().is_some_and(|session| !session.preview) {
                // Respect a deliberate jump while read-aloud keeps marking
                // sentences; only the hearing position keeps advancing.
                self.speech_manual = true;
            } else if self.pending_speech.take().is_some() {
                self.chrome.speech.cancel_sleep_timer();
            }
            self.stats.reset_chapter_view();
            self.reader.seek(pos.block, pos.char_offset);
        } else {
            self.request_chapter(ChapterRequest {
                index,
                start: StartPosition::Saved {
                    block: pos.block,
                    char_offset: pos.char_offset,
                },
            });
        }
        self.ctx.request_repaint();
    }

    fn handle_action(&mut self, action: Action) {
        match action {
            Action::Search => {
                if self.view.book.is_some() {
                    self.nav.close_dialog();
                    self.close_sidebar_if_overlay();
                    self.chrome.bookmarks.close();
                    self.chrome.search.open();
                    self.ctx.request_repaint();
                }
            }
            Action::Bookmark => {
                if let Some(pos) = self.reader.current_position() {
                    self.nav.close_dialog();
                    self.close_sidebar_if_overlay();
                    self.chrome.search.close();
                    self.chrome.bookmarks.add(pos, self.reader.parsed());
                    self.sync_bookmarks();
                    self.ctx.request_repaint();
                }
            }
            Action::NextMatch => self.chrome.search.step(true),
            Action::PreviousMatch => self.chrome.search.step(false),
            Action::Library => {
                self.focus_document_pending = false;
                if self.fullscreen.active() {
                    self.fullscreen.toggle(&self.ctx);
                }
                self.nav.reset();
                self.chrome.close_tools();
                self.chrome.source = None;
                self.chrome.search = Default::default();
                self.stop_speech();
                self.save_reading_now();
                self.position_override = None;
                self.chrome.speech.active_voice_id = None;
                self.open_seq += 1;
                self.chapter_seq += 1;
                self.stats.reset_chapter_view();
                self.view = ViewState::default();
                self.reader = ReaderView::new();
                self.load_reading_font();
                self.retry_action = None;
                self.clear_transient_notice();
                self.refresh_shelf(Vec::new());
            }
            Action::OpenDialog => self.open_dialog(),
            Action::OpenPath(path) => self.request_open(path),
            Action::Jump(target) => {
                self.remember_jump();
                self.jump_to(target);
            }
            Action::PrevChapter => self.step_chapter(-1),
            Action::NextChapter => self.step_chapter(1),
            Action::SetPreferences(prefs) => self.apply_ui_preferences(prefs),
            Action::ResetPreferences => {
                if let Some(book) = &self.view.book {
                    self.data.reading_profiles.remove(&book.index.id);
                }
                ReadingProfile::default().apply_to(&mut self.data.preferences);
                self.apply_preferences(Preferences::default());
            }
            Action::ToggleSidebar => {
                if self.view.book.is_some() {
                    let mut prefs = self.current_preferences();
                    prefs.sidebar_open = !prefs.sidebar_open;
                    self.apply_preferences(prefs);
                }
            }
            Action::CloseSidebar => {
                if self.data.preferences.sidebar_open {
                    let mut prefs = self.current_preferences();
                    prefs.sidebar_open = false;
                    self.apply_preferences(prefs);
                }
                if self.view.book.is_some() {
                    self.focus_document_pending = true;
                }
            }
            Action::SetSidebarWidth(width) => {
                let mut prefs = self.data.preferences.clone();
                prefs.sidebar_width = width;
                prefs.sanitize();
                if (prefs.sidebar_width - self.data.preferences.sidebar_width).abs() > f32::EPSILON
                {
                    self.data.preferences = prefs;
                    self.prefs_due = Some(Instant::now() + PREFS_SAVE_DELAY);
                }
            }
            Action::Retry => self.retry(),
            Action::DismissNotice => self.notice = None,
            Action::AnchorMissing => {
                self.show_notice(Notice::key(0, Severity::Warning, "notice.anchor_missing"));
            }
            Action::PositionReset => {
                self.position_override = None;
                self.show_notice(Notice::key(0, Severity::Info, "notice.position_reset"));
            }
            Action::CloseSettings => {}
            Action::ToggleFullscreen => {
                if self.view.book.is_some() || self.fullscreen.active() {
                    self.fullscreen.toggle(&self.ctx);
                }
            }
            Action::SpeakFrom(block, offset) => self.speak_from(block, offset),
            Action::SpeakSelection => self.speak_selection(),
        }
    }

    /// Keep the TOC entry of an explicit jump active until the visible reading
    /// position moves away from where the jump landed.
    fn update_toc_pin(&mut self) {
        if self.toc_pin.is_none() {
            return;
        }
        let Some(pos) = self.reader.current_position() else {
            return;
        };
        match &self.toc_pin_position {
            None => self.toc_pin_position = Some(pos),
            Some(prev) if *prev != pos => {
                self.toc_pin = None;
                self.toc_pin_position = None;
            }
            _ => {}
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let search_open = self.chrome.search.is_open();
        let search_input = search_open && ctx.text_edit_focused();
        if self.editor.is_some()
            || self.chrome.settings_open()
            || self.dialog_in_flight
            || self.library_busy
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer().is_some())
            || (self.chrome.tools_open() && !search_open)
            || (ctx.text_edit_focused() && !search_input)
            || self.shelf.editing()
            || self.library_error.is_some()
            || self.nav.note_open()
            || self.nav.dialog_open()
            || self.reader.zoom.is_some()
        {
            return;
        }
        use crate::model::ShortcutCommand::*;
        use crate::tts::{Command as SpeechCommand, Playback};
        for command in platform::pressed_commands(ctx, &self.data.preferences.keyboard) {
            if ctx.text_edit_focused()
                && !matches!(
                    command,
                    Search | Bookmark | NextMatch | PreviousMatch | ToggleFullscreen
                )
            {
                continue;
            }
            match command {
                Library => self.handle_action(Action::Library),
                OpenFile => self.open_dialog(),
                ToggleContents => self.handle_action(Action::ToggleSidebar),
                ZoomIn => self.adjust_font_size(1.0),
                ZoomOut => self.adjust_font_size(-1.0),
                PrevChapter => self.handle_action(Action::PrevChapter),
                NextChapter => self.handle_action(Action::NextChapter),
                Search => self.handle_action(Action::Search),
                Bookmark => self.handle_action(Action::Bookmark),
                NextMatch => self.handle_action(Action::NextMatch),
                PreviousMatch => self.handle_action(Action::PreviousMatch),
                ToggleFullscreen => self.handle_action(Action::ToggleFullscreen),
                GoTo => self.open_navigation(),
                Back => self.navigate(false),
                Forward => self.navigate(true),
                VolumeUp => self.adjust_volume(5),
                VolumeDown => self.adjust_volume(-5),
                StartReading if self.speech.is_none() => {
                    self.chrome.speech.command = Some(SpeechCommand::Toggle);
                }
                PauseReading
                    if matches!(
                        self.chrome.speech.playback,
                        Playback::Playing | Playback::Paused
                    ) =>
                {
                    self.chrome.speech.command = Some(SpeechCommand::Toggle);
                }
                StopReading => self.chrome.speech.command = Some(SpeechCommand::Stop),
                StartReading | PauseReading => {}
                LineUp | LineDown | PageUp | PageDown => {}
            }
        }
    }
}

impl eframe::App for ReaderApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_worker_results();
        if (self.library_busy || self.chrome.speech.saving)
            && ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        self.update_system_theme(&ctx);
        self.sync_bookmarks();
        let search_was_open = self.chrome.search.is_open();
        let tools_were_open = self.chrome.tools_open();
        let dialog_was_open = self.editor.is_some() || self.chrome.settings_open();
        let mut restore_focus = false;
        if self.editor.is_none()
            && !self.chrome.settings_open()
            && ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            if egui::Popup::is_any_open(&ctx) {
                egui::Popup::close_all(&ctx);
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            } else if self.reader.zoom.is_some() {
                self.reader.close_image();
                restore_focus = true;
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            } else if self.nav.close_note() {
                restore_focus = true;
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            } else if self.nav.close_dialog() {
                ctx.memory_mut(|m| m.stop_text_input());
                restore_focus = true;
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            } else if self.chrome.tools_open() {
                self.chrome.close_tools();
                ctx.memory_mut(|m| m.stop_text_input());
                restore_focus = true;
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            } else if self.reader.selection.take().is_some() {
                restore_focus = true;
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            } else if ctx.memory(|m| m.top_modal_layer().is_some()) {
                // The topmost modal consumes Escape and closes itself.
            }
        }
        self.handle_shortcuts(&ctx);

        let bars_visible = self.fullscreen.bars_visible(
            &ctx,
            self.chrome.tools_open() || self.nav.dialog_open() || self.nav.note_open(),
        );
        self.chrome.set_bars_visible(bars_visible);
        let bar = bars_visible.then(|| self.titlebar(ui));
        let actions = if self.editor.is_some() {
            self.show_chapter_editor(ui);
            Vec::new()
        } else if self.chrome.settings_open() {
            let actions = self.settings_and_notices(ui);
            if !self.chrome.settings_open() {
                ctx.request_discard("return from settings");
            }
            actions
        } else if self.view.book.is_none()
            && self.view.opening.is_none()
            && self.view.open_error.is_none()
        {
            self.show_shelf(ui)
        } else {
            let display_prefs = self.current_preferences();
            let overlay_open =
                self.nav.note_open() || self.nav.dialog_open() || self.reader.zoom.is_some();
            let input_dialog_open =
                self.chrome.tools_open() || ctx.memory(|m| m.top_modal_layer().is_some());
            // Protect the chapter position even before the first sentence is marked.
            let speech_loading = self.pending_speech.is_some()
                || (self.speech.as_ref().is_some_and(|session| !session.preview)
                    && self.reader.marked_sentence().is_none());
            let pause_auto_scroll = overlay_open
                || input_dialog_open
                || speech_loading
                || self.view.pending_chapter.is_some()
                || self.view.opening.is_some();
            let reader_prefs = reader_preferences(&display_prefs, pause_auto_scroll);
            let ReaderApp {
                chrome,
                reader,
                data,
                i18n,
                palette,
                view,
                notice,
                toc_pin,
                focus_document_pending,
                ..
            } = self;

            let (phase, busy) = if let Some(book) = &view.book {
                (
                    Phase::Reading {
                        index: &book.index,
                        chapter: book.chapter_idx,
                    },
                    view.pending_chapter.is_some() || view.opening.is_some(),
                )
            } else if let Some(opening) = &view.opening {
                (
                    Phase::Loading {
                        file_name: &opening.file_name,
                    },
                    false,
                )
            } else if let Some(error) = &view.open_error {
                (Phase::OpenError { error }, false)
            } else {
                (Phase::Start, false)
            };

            let active_toc = if data.preferences.sidebar_open {
                compute_active_toc(view, reader, toc_pin.as_deref())
            } else {
                None
            };
            let state = ChromeState {
                prefs: &display_prefs,
                i18n,
                palette,
                phase,
                busy,
                notice: notice.as_ref(),
                active_toc: active_toc.as_deref(),
            };
            let mut edit = false;
            let mut document_drawn = false;
            let mut menu = Vec::new();
            // Custom book colours only affect the reading surface; the chrome
            // keeps the theme palette.
            let reader_palette = (*palette)
                .with_reader_colors(display_prefs.reader_bg_rgb, display_prefs.reader_text_rgb);
            reader.search_hit = chrome
                .search
                .active()
                .filter(|h| {
                    view.book
                        .as_ref()
                        .is_some_and(|b| b.chapter_idx == h.chapter)
                })
                .map(|h| (h.block, h.start, h.end));
            let mut callback = |ui: &mut egui::Ui,
                                texts: &ReaderTexts,
                                has_prev: bool,
                                has_next: bool,
                                input_enabled: bool|
             -> ReaderOutput {
                let show_input =
                    input_enabled && !overlay_open && !input_dialog_open && !speech_loading;
                if show_input && !busy {
                    edit = chapter::gesture(ui, i18n, reader, &mut menu);
                    document_drawn = true;
                }
                reader.show(
                    ui,
                    &reader_prefs,
                    &reader_palette,
                    texts,
                    has_prev,
                    has_next,
                    show_input,
                )
            };
            let mut actions = ui
                .scope(|ui| {
                    if overlay_open {
                        ui.disable();
                    }
                    chrome.show(ui, state, &mut callback)
                })
                .inner;
            // egui drops focus when the document is absent during a chapter load.
            if busy && ctx.memory(|m| m.has_focus(chapter::document_id())) {
                *focus_document_pending = true;
            } else if *focus_document_pending && document_drawn && view.book.is_some() {
                ctx.memory_mut(|m| m.request_focus(chapter::document_id()));
                *focus_document_pending = false;
            }
            if chrome.search.is_open() && chrome.search.highlight != self.reader.search_rect {
                chrome.search.highlight = self.reader.search_rect;
                ctx.request_repaint();
            }
            if search_was_open
                && !chrome.tools_open()
                && !self.nav.dialog_open()
                && !chrome.settings_open()
            {
                ctx.memory_mut(|m| m.request_focus(chapter::document_id()));
            }
            actions.extend(menu);
            if chrome.settings_open() {
                ctx.request_discard("opening settings");
            }
            self.navigation_ui(ui, bar.unwrap_or(egui::Rect::NOTHING));
            if let Some(bar) = bar {
                self.reading_status(ui, bar);
            }
            self.sync_bookmarks();
            if let Some(pos) = self.chrome.destination.take() {
                self.remember_jump();
                self.go_to_position(pos);
            }
            if edit && actions.is_empty() && !self.dialog_in_flight && !self.chrome.settings_open()
            {
                self.edit_current_chapter();
            }
            actions
        };
        if dialog_was_open && self.editor.is_none() && !self.chrome.settings_open() {
            restore_focus = true;
        }
        if tools_were_open && !self.chrome.tools_open() {
            restore_focus = true;
        }

        // Escape leaves fullscreen after popups, dialogs and settings had their turn.
        if self.fullscreen.active()
            && self.editor.is_none()
            && !self.chrome.settings_open()
            && ctx.memory(|m| m.top_modal_layer().is_none())
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.fullscreen.toggle(&ctx);
            restore_focus = true;
        }
        if restore_focus && self.view.book.is_some() {
            ctx.memory_mut(|m| m.request_focus(chapter::document_id()));
        }

        if !self.fullscreen.active() {
            titlebar::resize(&ctx);
        }
        self.update_toc_pin();

        for action in actions {
            self.handle_action(action);
        }
        if self.persist_locked
            && matches!(
                self.chrome.speech.command,
                Some(crate::tts::Command::Save(_))
            )
        {
            self.chrome.speech.command = None;
            self.show_recovery_error();
        }
        self.handle_speech();

        let now = Instant::now();
        self.update_reading_stats(&ctx, now);
        self.update_sleep_timer(now);
        if self.capture_reader_position() {
            self.position_due = Some(now + POSITION_SAVE_DELAY);
        }
        self.save_due(now);

        let mut next_wake: Option<Duration> = None;
        for due in [self.position_due, self.prefs_due].into_iter().flatten() {
            let wait = due.saturating_duration_since(now);
            next_wake = Some(next_wake.map_or(wait, |current| current.min(wait)));
        }
        if let Some(remaining) = self.chrome.speech.sleep_remaining(now) {
            let wait = remaining.min(Duration::from_secs(1));
            next_wake = Some(next_wake.map_or(wait, |current| current.min(wait)));
        }
        if let Some(wait) = next_wake {
            ctx.request_repaint_after(wait);
        }

        // Theme/visual changes are applied after the panels have been drawn;
        // switching egui's theme mid-pass hides scroll-area text in 0.38.
        if self.palette_apply_pending {
            self.palette.apply(&ctx);
        }
        if self.palette_apply_pending || self.font_apply_pending {
            self.palette_apply_pending = false;
            self.font_apply_pending = false;
            // egui activates new fonts and theme changes on the next pass.
            self.reader.invalidate_layout();
            ctx.request_repaint();
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.palette.bg.to_normalized_gamma_f32()
    }
}

impl Drop for ReaderApp {
    fn drop(&mut self) {
        self.stop_speech();
        self.save_all();
    }
}

// ---------------------------------------------------------------------------
// Active table-of-contents entry
// ---------------------------------------------------------------------------

struct TocScan<'a> {
    index: &'a BookIndex,
    fragment_anchor: &'a dyn Fn(&str) -> Option<crate::reader::Anchor>,
    anchors_valid: bool,
    current_chapter: usize,
    cur_block: usize,
    cur_offset: usize,
    order: usize,
    best: Option<(usize, String)>,
}

impl TocScan<'_> {
    fn walk(&mut self, nodes: &[TocNode], parent: &str) {
        for (i, node) in nodes.iter().enumerate() {
            let key = crate::model::toc_child_key(parent, i);
            self.order += 1;
            if let Some(target) = &node.target {
                if let Some(chapter) = self.index.chapter_index(&target.path) {
                    let position = if chapter < self.current_chapter {
                        Some((0usize, 0usize))
                    } else if chapter == self.current_chapter {
                        match &target.fragment {
                            None => Some((0usize, 0usize)),
                            Some(fragment) => {
                                if self.anchors_valid {
                                    (self.fragment_anchor)(fragment)
                                        .map(|a| (a.block, a.char_offset))
                                } else {
                                    None
                                }
                            }
                        }
                    } else {
                        None
                    };
                    if let Some((block, offset)) = position {
                        if (block, offset) <= (self.cur_block, self.cur_offset) {
                            let better = self
                                .best
                                .as_ref()
                                .is_none_or(|(best_order, _)| self.order >= *best_order);
                            if better {
                                self.best = Some((self.order, key.clone()));
                            }
                        }
                    }
                }
            }
            self.walk(&node.children, &key);
        }
    }
}

/// Key of the TOC node whose target equals `target` (first match in document order).
fn find_toc_key(nodes: &[TocNode], target: &Target, parent: &str) -> Option<String> {
    for (index, node) in nodes.iter().enumerate() {
        let key = crate::model::toc_child_key(parent, index);
        if node.target.as_ref() == Some(target) {
            return Some(key);
        }
        if let Some(found) = find_toc_key(&node.children, target, &key) {
            return Some(found);
        }
    }
    None
}

/// Whether any TOC entry points into `path`. Chapters skipped by the TOC
/// (for example spine chapters missing from the NCX) have no active entry.
fn toc_has_path(nodes: &[TocNode], path: &str) -> bool {
    nodes.iter().any(|node| {
        node.target
            .as_ref()
            .is_some_and(|target| target.path == path)
            || toc_has_path(&node.children, path)
    })
}

fn compute_active_toc(
    view: &ViewState,
    reader: &ReaderView,
    pinned: Option<&str>,
) -> Option<String> {
    if let Some(key) = pinned {
        return Some(key.to_owned());
    }
    let book = view.book.as_ref()?;
    let toc = book.index.toc.as_ref()?;
    let current_path = book.index.chapters.get(book.chapter_idx)?.path.as_str();
    if !toc_has_path(toc, current_path) {
        return None;
    }
    let anchors_valid = reader.chapter_path() == Some(current_path);
    let (cur_block, cur_offset) = reader.visible_anchor().unwrap_or_default();
    let fragment_anchor = |fragment: &str| reader.anchor(fragment);
    let mut scan = TocScan {
        index: &book.index,
        fragment_anchor: &fragment_anchor,
        anchors_valid,
        current_chapter: book.chapter_idx,
        cur_block,
        cur_offset,
        order: 0,
        best: None,
    };
    scan.walk(toc, "");
    scan.best.map(|(_, key)| key)
}

// Keep constants referenced so contract limits stay visible from app.rs.
const _: () = {
    let _ = APP_NAME;
    let _ = SETTINGS_VERSION;
    let _ = MIN_TEXT_WIDTH_WITH_SIDEBAR;
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::toc_child_key;

    #[test]
    fn reader_tools_escape_order_and_persistence_across_languages() {
        use crate::model::LanguagePref::*;
        use eframe::App;
        use egui::{Key, Modifiers};
        let root = std::env::temp_dir().join(format!("reader-tools-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let ctx = egui::Context::default();
        let storage = Storage::with_paths(&root, Some(&root));
        let mut app = ReaderApp::with_storage(ctx.clone(), storage.clone(), None);
        let WorkerResult::Library(result) = app.rx.recv_timeout(Duration::from_secs(10)).unwrap()
        else {
            panic!()
        };
        app.finish_library(result);
        let path = PathBuf::from("tests/fixtures/epub2_nested.epub");
        let book = EpubBook::open(&path).unwrap();
        let id = book.index().id.clone();
        app.finish_open(path, open_book_worker(book, &app.data.positions).unwrap());
        app.data.preferences.sidebar_open = false;
        let mut frame = eframe::Frame::_new_kittest();
        for (language, width, scale) in [
            (De, 480., 2.),
            (En, 1050., 1.),
            (Fr, 540., 1.5),
            (Es, 720., 1.25),
        ] {
            app.i18n = I18n::load(language, app.system_lang);
            let mut render = |app: &mut ReaderApp, events| {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 600.),
                    )),
                    events,
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(scale);
                ctx.run_ui(input, |ui| app.ui(ui, &mut frame))
                    .drop_without_applying_deltas();
            };
            let mut press = |app: &mut ReaderApp, key, modifiers| {
                for pressed in [true, false] {
                    render(
                        app,
                        vec![egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers,
                        }],
                    );
                }
                if key == Key::F && language == De {
                    render(
                        app,
                        vec![egui::Event::Text("EPUB2-ZIELSATZ-KAPITEL".into())],
                    );
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while app.chrome.search.active().is_none() || app.chrome.search.is_busy() {
                        assert!(Instant::now() < deadline, "search did not finish");
                        render(app, vec![]);
                    }
                }
                if key == Key::F3 {
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while app.view.pending_chapter.is_some() {
                        assert!(Instant::now() < deadline, "chapter load timed out");
                        render(app, vec![]);
                    }
                }
            };
            press(&mut app, Key::F11, Modifiers::NONE);
            assert!(app.fullscreen.active());
            press(&mut app, Key::F, Modifiers::CTRL);
            assert!(app.chrome.search.is_open());
            app.reader.selection = Some(((0, 0), (0, 1)));
            for (modifiers, chapter) in [(Modifiers::NONE, 1), (Modifiers::SHIFT, 0)] {
                press(&mut app, Key::F3, modifiers);
                assert_eq!(app.chrome.search.active().unwrap().chapter, chapter);
                assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, chapter);
            }
            assert!(
                app.reader.selection.is_none(),
                "chapter switch clears the selection"
            );
            press(&mut app, Key::Escape, Modifiers::NONE);
            assert!(!app.chrome.tools_open() && app.fullscreen.active());
            assert!(ctx.memory(|m| m.has_focus(chapter::document_id())));
            press(&mut app, Key::B, Modifiers::CTRL);
            assert!(app.chrome.bookmarks.is_open());
            assert!(storage.load().bookmarks.contains_key(&id));
            press(&mut app, Key::Escape, Modifiers::NONE);
            assert!(!app.chrome.tools_open() && app.fullscreen.active());
            app.reader.selection = Some(((0, 0), (0, 1)));
            press(&mut app, Key::Escape, Modifiers::NONE);
            assert!(
                app.reader.selection.is_none() && app.fullscreen.active(),
                "Escape clears the selection before leaving fullscreen"
            );
            press(&mut app, Key::Escape, Modifiers::NONE);
            assert!(!app.fullscreen.active());
        }
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shelf_and_reading_page_settle_without_a_repaint_timer() {
        use eframe::App;
        let root = std::env::temp_dir().join(format!("e-reader-idle-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let ctx = egui::Context::default();
        let storage = Storage::with_paths(&root, Some(&root));
        let mut app = ReaderApp::with_storage(ctx.clone(), storage, None);
        let mut frame = eframe::Frame::_new_kittest();
        let mut settle = |app: &mut ReaderApp, escape: bool| {
            if app.library_busy {
                let WorkerResult::Library(result) =
                    app.rx.recv_timeout(Duration::from_secs(10)).unwrap()
                else {
                    panic!()
                };
                app.finish_library(result);
            }
            assert!(app.library_error.is_none(), "{:?}", app.library_error);
            for step in 0..20 {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000., 720.),
                    )),
                    ..Default::default()
                };
                if escape && step < 2 {
                    input.events.push(egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: step == 0,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                ctx.run_ui(input, |ui| app.ui(ui, &mut frame))
                    .drop_without_applying_deltas();
                app.save_due(Instant::now() + Duration::from_secs(1));
            }
            assert!(!ctx.has_requested_repaint(), "{:?}", ctx.repaint_causes());
        };
        settle(&mut app, false);
        app.command(Command::Settings);
        settle(&mut app, false);
        assert!(app.chrome.settings_open());
        settle(&mut app, true);
        assert!(!app.chrome.settings_open());
        app.refresh_shelf(vec![PathBuf::from("tests/fixtures/epub2_nested.epub")]);
        settle(&mut app, false);
        let id = app.entries[0].id.clone();
        app.command(Command::Open(id.clone()));
        settle(&mut app, false);
        assert!(app.data.positions.contains_key(&id));
        let position = app.reader.current_position();
        app.chrome.open_settings();
        settle(&mut app, false);
        settle(&mut app, true);
        assert_eq!(app.reader.current_position(), position);
        app.handle_action(Action::Library);
        settle(&mut app, false);
        assert!(app.entries[0].last_read > 0);
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn edit_while_reading_then_update_metadata_without_replacing_chapters() {
        use eframe::App;
        use egui::{Event, Key, Modifiers, PointerButton};
        let root = std::env::temp_dir().join(format!("e-reader-edit-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let ctx = egui::Context::default();
        let storage = Storage::with_paths(&root, Some(&root));
        let db = storage.data_dir().join("library.sqlite3");
        let fixture = Path::new("tests/fixtures/epub2_nested.epub");
        let id = library::import(&db, fixture).unwrap();
        let old = library::open(&db, &id).unwrap();
        let before = library::edit(&db, &id).unwrap();
        let mut app = ReaderApp::with_storage(ctx.clone(), storage, None);
        let mut frame = eframe::Frame::_new_kittest();
        let render = |app: &mut ReaderApp, frame: &mut eframe::Frame, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000., 720.),
                )),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| app.ui(ui, frame))
                .drop_without_applying_deltas();
        };
        let finish = |app: &mut ReaderApp| {
            let WorkerResult::Library(result) =
                app.rx.recv_timeout(Duration::from_secs(10)).unwrap()
            else {
                panic!()
            };
            app.finish_library(result);
            assert!(app.library_error.is_none());
        };
        finish(&mut app);
        app.command(Command::Open(id.clone()));
        finish(&mut app);
        for _ in 0..3 {
            render(&mut app, &mut frame, vec![]);
        }
        let pos = egui::pos2(590., 380.);
        for _ in 0..2 {
            for pressed in [true, false] {
                render(
                    &mut app,
                    &mut frame,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
            assert!(
                app.editor.is_none(),
                "word selection must not open the editor"
            );
        }
        app.edit_current_chapter();
        render(&mut app, &mut frame, vec![]);
        let editor = app.editor.as_mut().unwrap();
        editor.draft.text.push_str("\n\nNew last paragraph.");
        editor.draft.title = "Updated chapter".into();
        let key = |key, modifiers| Event::Key {
            key,
            modifiers,
            physical_key: None,
            pressed: true,
            repeat: false,
        };
        render(&mut app, &mut frame, vec![key(Key::S, Modifiers::CTRL)]);
        assert!(app.library_busy);
        finish(&mut app);
        assert!(app.editor.is_none());
        render(&mut app, &mut frame, vec![]);
        assert_eq!(
            app.reader.chapter_path(),
            Some(old.index().chapters[0].path.as_str())
        );
        let mut entry = before.entry.clone();
        entry.title = "Metadata only".into();
        library::save_metadata(&db, &entry).unwrap();
        assert!(library::commit_chapter(&db, &old, &old, 0).is_err());
        let after = library::edit(&db, &id).unwrap();
        assert_eq!(after.entry.title, entry.title);
        assert_eq!(after.entry.words, before.entry.words + 3);
        assert!(after.chapters[0].text.ends_with("New last paragraph."));
        assert_eq!(after.chapters[0].title, "Updated chapter");
        assert_eq!(after.chapters[1..], before.chapters[1..]);
        let export = root.join("original.epub");
        library::export(&db, &id, &export, true).unwrap();
        assert!(std::fs::read(export).unwrap() == std::fs::read(fixture).unwrap());
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn test_app(name: &str) -> (ReaderApp, std::path::PathBuf, eframe::Frame) {
        let root = std::env::temp_dir().join(format!(
            "reader-app-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let ctx = egui::Context::default();
        let storage = Storage::with_paths(&root, Some(&root));
        let mut app = ReaderApp::with_storage(ctx, storage, None);
        if app.library_busy {
            let WorkerResult::Library(result) =
                app.rx.recv_timeout(Duration::from_secs(10)).unwrap()
            else {
                panic!("initial library refresh expected")
            };
            app.finish_library(result);
        }
        (app, root, eframe::Frame::_new_kittest())
    }

    fn render_test_output(
        app: &mut ReaderApp,
        frame: &mut eframe::Frame,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        render_test_output_sized(app, frame, egui::vec2(900., 300.), events)
    }

    fn render_test_output_sized(
        app: &mut ReaderApp,
        frame: &mut eframe::Frame,
        size: egui::Vec2,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        use eframe::App;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let ctx = app.ctx.clone();
        let mut output = ctx.run_ui(input, |ui| app.ui(ui, frame));
        output.textures_delta.clear();
        output
    }

    fn render_test_frame(app: &mut ReaderApp, frame: &mut eframe::Frame, events: Vec<egui::Event>) {
        let _ = render_test_output(app, frame, events);
    }

    #[derive(Clone, Debug)]
    struct TestNode {
        label: Option<String>,
        value: Option<String>,
        names: Vec<String>,
        role: eframe::egui::accesskit::Role,
        focused: bool,
        rect: Option<egui::Rect>,
    }

    fn test_nodes(output: &egui::FullOutput, ppp: f32) -> Vec<TestNode> {
        let Some(update) = output.platform_output.accesskit_update.as_ref() else {
            return Vec::new();
        };
        let ppp = ppp as f64;
        let by_id: std::collections::HashMap<_, _> =
            update.nodes.iter().map(|(id, node)| (*id, node)).collect();
        update
            .nodes
            .iter()
            .map(|(id, node)| {
                let mut names: Vec<String> = node
                    .label()
                    .into_iter()
                    .chain(node.value())
                    .map(str::to_owned)
                    .collect();
                for target in node.labelled_by() {
                    if let Some(target) = by_id.get(target) {
                        names.extend(
                            target
                                .label()
                                .into_iter()
                                .chain(target.value())
                                .map(str::to_owned),
                        );
                    }
                }
                TestNode {
                    label: node.label().map(str::to_owned),
                    value: node.value().map(str::to_owned),
                    names,
                    role: node.role(),
                    focused: update.focus == *id,
                    rect: node.bounds().map(|b| {
                        egui::Rect::from_min_max(
                            egui::pos2((b.x0 / ppp) as f32, (b.y0 / ppp) as f32),
                            egui::pos2((b.x1 / ppp) as f32, (b.y1 / ppp) as f32),
                        )
                    }),
                }
            })
            .collect()
    }

    fn click_test_at(
        app: &mut ReaderApp,
        frame: &mut eframe::Frame,
        pos: egui::Pos2,
        button: egui::PointerButton,
    ) {
        click_test_at_sized(app, frame, egui::vec2(900., 300.), pos, button);
    }

    fn click_test_at_sized(
        app: &mut ReaderApp,
        frame: &mut eframe::Frame,
        size: egui::Vec2,
        pos: egui::Pos2,
        button: egui::PointerButton,
    ) {
        let _ = render_test_output_sized(app, frame, size, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            let _ = render_test_output_sized(
                app,
                frame,
                size,
                vec![egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
    }

    fn key_event(key: egui::Key, modifiers: egui::Modifiers, pressed: bool) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }
    }

    fn key_test(
        app: &mut ReaderApp,
        frame: &mut eframe::Frame,
        key: egui::Key,
        modifiers: egui::Modifiers,
    ) {
        key_test_sized(app, frame, egui::vec2(900., 300.), key, modifiers);
    }

    fn key_test_sized(
        app: &mut ReaderApp,
        frame: &mut eframe::Frame,
        size: egui::Vec2,
        key: egui::Key,
        modifiers: egui::Modifiers,
    ) {
        for pressed in [true, false] {
            let _ = render_test_output_sized(
                app,
                frame,
                size,
                vec![key_event(key, modifiers, pressed)],
            );
        }
    }

    fn open_fixture(app: &mut ReaderApp, frame: &mut eframe::Frame) {
        let path = PathBuf::from("tests/fixtures/epub2_nested.epub");
        let book = EpubBook::open(&path).unwrap();
        app.finish_open(path, open_book_worker(book, &app.data.positions).unwrap());
        render_test_frame(app, frame, Vec::new());
        render_test_frame(app, frame, Vec::new());
    }

    fn settle_library(app: &mut ReaderApp) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.library_busy {
            app.handle_worker_results();
            assert!(Instant::now() < deadline, "library worker timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn wait_for_chapter(app: &mut ReaderApp, frame: &mut eframe::Frame) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            app.handle_worker_results();
            render_test_frame(app, frame, Vec::new());
            render_test_frame(app, frame, Vec::new());
            if app.view.pending_chapter.is_none() && app.view.book.is_some() {
                break;
            }
            assert!(Instant::now() < deadline, "chapter load timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn document_selection_works_after_a_slow_chapter_change() {
        let (mut app, root, mut frame) = test_app("chapter-focus");
        open_fixture(&mut app, &mut frame);
        app.ctx
            .memory_mut(|m| m.request_focus(chapter::document_id()));
        app.view.pending_chapter = Some(ChapterRequest {
            index: 1,
            start: StartPosition::ChapterStart,
        });
        for _ in 0..3 {
            render_test_frame(&mut app, &mut frame, vec![]);
        }
        app.finish_chapter(ChapterLoad {
            chapter_idx: 1,
            start: StartPosition::ChapterStart,
            chapter: load_chapter_worker(&app.view.book.as_ref().unwrap().book, 1).unwrap(),
        });
        render_test_frame(&mut app, &mut frame, vec![]);
        key_test(&mut app, &mut frame, egui::Key::A, egui::Modifiers::CTRL);
        assert!(app
            .reader
            .selected_text()
            .unwrap()
            .contains("EPUB2-ZIELSATZ-KAPITEL-2"));
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn navigation_history_navigates_back_forward_and_resumes_regular() {
        let (mut app, root, mut frame) = test_app("history");
        let path = PathBuf::from("tests/fixtures/epub2_nested.epub");
        let book = EpubBook::open(&path).unwrap();
        app.finish_open(path, open_book_worker(book, &app.data.positions).unwrap());
        let id = app.view.book.as_ref().unwrap().index.id.clone();
        render_test_frame(&mut app, &mut frame, Vec::new());
        let regular = app.reader.current_position().unwrap();
        assert_eq!(regular.chapter, "OEBPS/text/ch1.xhtml");

        // TOC / link jump to chapter 3 records the previous reading place.
        app.handle_action(Action::Jump(Target::new("OEBPS/text/ch3.xhtml", None)));
        wait_for_chapter(&mut app, &mut frame);
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 2);
        assert_eq!(app.nav.history_state(), (1, 0, true));

        // Search/bookmark destinations go through the same history.
        app.chrome.destination = Some(ReadingPosition {
            book_id: id,
            chapter: "OEBPS/text/ch1.xhtml".into(),
            block: 2,
            char_offset: 0,
        });
        render_test_frame(&mut app, &mut frame, Vec::new());
        wait_for_chapter(&mut app, &mut frame);
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 0);
        assert_eq!(app.nav.history_state(), (2, 0, true));

        app.navigate(false);
        wait_for_chapter(&mut app, &mut frame);
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 2);
        assert_eq!(app.nav.history_state(), (1, 1, true));
        app.navigate(false);
        wait_for_chapter(&mut app, &mut frame);
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 0);
        assert_eq!(app.nav.history_state(), (0, 2, true));

        app.navigate(true);
        wait_for_chapter(&mut app, &mut frame);
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 2);
        assert_eq!(app.nav.history_state(), (1, 1, true));

        // Returning to the last regular place clears both history stacks.
        app.resume_regular();
        wait_for_chapter(&mut app, &mut frame);
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 0);
        assert_eq!(app.nav.history_state(), (0, 0, false));
        assert_eq!(
            app.reader.current_position().unwrap().chapter,
            regular.chapter
        );

        // Fraction jumps use the reader's StartPosition::Fraction and end at
        // the last chapter.
        app.remember_jump();
        app.request_chapter_fraction(2, 1.0);
        wait_for_chapter(&mut app, &mut frame);
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 2);
        assert_eq!(app.nav.history_state(), (1, 0, true));

        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reading_profiles_are_isolated_from_global_typography_across_open_shelf_and_reload() {
        use crate::model::{LanguagePref, ReadingFont, ReadingMode};
        let (mut app, root, _frame) = test_app("profiles");
        let storage = app.storage.clone();
        let path = PathBuf::from("tests/fixtures/epub2_nested.epub");
        let open_as = |app: &mut ReaderApp, id: &str| {
            let mut book = EpubBook::open(&path).unwrap();
            book.set_id(id.to_owned());
            app.finish_open(
                path.clone(),
                open_book_worker(book, &app.data.positions).unwrap(),
            );
        };

        // Global typography starts at 20 pt; A gets its own 32 pt profile.
        open_as(&mut app, "book-a");
        assert_eq!(app.data.preferences.font_size, 20.0);
        assert_eq!(
            app.data.reading_profiles.get("book-a"),
            Some(&ReadingProfile::default())
        );
        app.data
            .book_voices
            .insert("book-a".into(), "voice-a".into());
        app.data
            .book_voices
            .insert("book-b".into(), "voice-other".into());

        let mut prefs = app.current_preferences();
        prefs.language = LanguagePref::En;
        prefs.reading_font = ReadingFont::Sans;
        prefs.font_size = 32.0;
        prefs.line_height = 1.7;
        prefs.max_column_width = 640.0;
        prefs.margin = 36.0;
        prefs.reading_mode = ReadingMode::SinglePage;
        prefs.justify = true;
        prefs.hyphenation = true;
        prefs.paragraph_spacing = 1.6;
        prefs.letter_spacing = 0.8;
        prefs.reader_bg_rgb = Some([1, 2, 3]);
        prefs.reader_text_rgb = Some([4, 5, 6]);
        prefs.volume = 42;
        prefs.speech_rate = 1.25;
        prefs.auto_scroll = true;
        prefs.auto_scroll_speed = 77.0;
        app.apply_preferences(prefs);

        let profile_a = app.data.reading_profiles.get("book-a").cloned().unwrap();
        assert_eq!(profile_a.font_size, 32.0);
        assert_eq!(profile_a.reading_font, ReadingFont::Sans);
        assert_eq!(profile_a.reading_mode, ReadingMode::SinglePage);
        assert_eq!(profile_a.reader_bg_rgb, Some([1, 2, 3]));
        assert_eq!(profile_a.reader_text_rgb, Some([4, 5, 6]));
        assert_eq!(app.current_preferences().font_size, 32.0);
        assert_eq!(
            app.current_preferences().reading_mode,
            ReadingMode::SinglePage
        );
        // Global typography stays at 20 pt; global-only fields are updated.
        assert_eq!(app.data.preferences.font_size, 20.0);
        assert_eq!(app.data.preferences.reading_font, ReadingFont::Serif);
        assert_eq!(app.data.preferences.reading_mode, ReadingMode::Scroll);
        assert_eq!(app.data.preferences.reader_bg_rgb, None);
        assert_eq!(app.data.preferences.language, LanguagePref::En);
        assert_eq!(app.data.preferences.volume, 42);
        assert_eq!(app.data.preferences.speech_rate, 1.25);
        assert!(app.data.preferences.auto_scroll);
        assert_eq!(app.data.preferences.auto_scroll_speed, 77.0);
        assert_eq!(
            app.data.book_voices.get("book-a").map(String::as_str),
            Some("voice-a")
        );
        assert_eq!(
            app.data.book_voices.get("book-b").map(String::as_str),
            Some("voice-other")
        );

        // Back to library: the shelf sees the global 20 pt typography.
        app.handle_action(Action::Library);
        settle_library(&mut app);
        assert!(app.view.book.is_none());
        let shelf = app.current_preferences();
        assert_eq!(shelf.font_size, 20.0);
        assert_eq!(shelf.reading_mode, ReadingMode::Scroll);
        assert_eq!(shelf.reading_font, ReadingFont::Serif);
        assert_eq!(shelf.reader_bg_rgb, None);
        assert_eq!(shelf.language, LanguagePref::En);
        assert_eq!(shelf.volume, 42);
        assert!(shelf.auto_scroll);

        // First open of B uses the global 20 pt typography, not A's 32.
        open_as(&mut app, "book-b");
        assert_eq!(
            app.data.reading_profiles.get("book-b"),
            Some(&ReadingProfile::default())
        );
        assert_eq!(app.current_preferences().font_size, 20.0);
        assert_eq!(app.current_preferences().reading_mode, ReadingMode::Scroll);
        assert_eq!(app.current_preferences().reader_bg_rgb, None);
        assert_eq!(app.data.preferences.font_size, 20.0);
        assert_eq!(app.data.reading_profiles.get("book-a"), Some(&profile_a));

        // Direct switch A -> B also restores each profile independently.
        open_as(&mut app, "book-a");
        assert_eq!(app.current_preferences().font_size, 32.0);
        assert_eq!(
            app.current_preferences().reading_mode,
            ReadingMode::SinglePage
        );
        assert_eq!(app.current_preferences().reader_bg_rgb, Some([1, 2, 3]));
        assert_eq!(app.data.preferences.font_size, 20.0);
        open_as(&mut app, "book-b");
        assert_eq!(app.current_preferences().font_size, 20.0);
        assert_eq!(app.data.reading_profiles.get("book-a"), Some(&profile_a));
        assert_eq!(app.data.preferences.font_size, 20.0);

        // Global typography remains editable in the shelf and seeds new books.
        app.handle_action(Action::Library);
        settle_library(&mut app);
        let mut shelf_prefs = app.current_preferences();
        shelf_prefs.reading_font = ReadingFont::Sans;
        shelf_prefs.font_size = 24.0;
        shelf_prefs.reading_mode = ReadingMode::DoublePage;
        shelf_prefs.reader_bg_rgb = Some([7, 8, 9]);
        shelf_prefs.reader_text_rgb = Some([10, 11, 12]);
        app.apply_preferences(shelf_prefs);
        assert_eq!(app.data.preferences.font_size, 24.0);
        assert_eq!(app.data.preferences.reading_mode, ReadingMode::DoublePage);
        assert_eq!(app.data.preferences.reader_bg_rgb, Some([7, 8, 9]));
        assert_eq!(app.data.reading_profiles.get("book-a"), Some(&profile_a));
        assert_eq!(
            app.data.reading_profiles.get("book-b"),
            Some(&ReadingProfile::default())
        );
        assert_eq!(app.data.preferences.language, LanguagePref::En);
        assert_eq!(app.data.preferences.volume, 42);
        assert!(app.data.preferences.auto_scroll);

        open_as(&mut app, "book-c");
        let profile_c = app.data.reading_profiles.get("book-c").cloned().unwrap();
        assert_eq!(profile_c.font_size, 24.0);
        assert_eq!(profile_c.reading_font, ReadingFont::Sans);
        assert_eq!(profile_c.reading_mode, ReadingMode::DoublePage);
        assert_eq!(profile_c.reader_bg_rgb, Some([7, 8, 9]));
        assert_eq!(app.current_preferences().font_size, 24.0);
        assert_eq!(app.data.preferences.font_size, 24.0);
        assert_eq!(app.data.reading_profiles.get("book-a"), Some(&profile_a));

        // Save and reload preserves global fields, every profile and voices.
        app.persist();
        drop(app);
        let loaded = storage.load();
        assert_eq!(loaded.preferences.font_size, 24.0);
        assert_eq!(loaded.preferences.reading_mode, ReadingMode::DoublePage);
        assert_eq!(loaded.preferences.reading_font, ReadingFont::Sans);
        assert_eq!(loaded.preferences.reader_bg_rgb, Some([7, 8, 9]));
        assert_eq!(loaded.preferences.language, LanguagePref::En);
        assert_eq!(loaded.preferences.volume, 42);
        assert_eq!(loaded.preferences.speech_rate, 1.25);
        assert!(loaded.preferences.auto_scroll);
        assert_eq!(loaded.preferences.auto_scroll_speed, 77.0);
        assert_eq!(loaded.reading_profiles.get("book-a"), Some(&profile_a));
        assert_eq!(
            loaded.reading_profiles.get("book-b"),
            Some(&ReadingProfile::default())
        );
        assert_eq!(loaded.reading_profiles.get("book-c"), Some(&profile_c));
        assert_eq!(
            loaded.book_voices.get("book-a").map(String::as_str),
            Some("voice-a")
        );
        assert_eq!(
            loaded.book_voices.get("book-b").map(String::as_str),
            Some("voice-other")
        );

        // A fresh process opens the shelf with global values and applies each
        // profile again without touching the global typography.
        let ctx2 = egui::Context::default();
        let mut app2 = ReaderApp::with_storage(ctx2, storage, None);
        settle_library(&mut app2);
        assert_eq!(app2.current_preferences().font_size, 24.0);
        assert_eq!(app2.data.preferences.language, LanguagePref::En);
        open_as(&mut app2, "book-a");
        assert_eq!(app2.current_preferences().font_size, 32.0);
        assert_eq!(
            app2.current_preferences().reading_mode,
            ReadingMode::SinglePage
        );
        assert_eq!(app2.current_preferences().reader_bg_rgb, Some([1, 2, 3]));
        assert_eq!(app2.data.preferences.font_size, 24.0);
        open_as(&mut app2, "book-b");
        assert_eq!(app2.current_preferences().font_size, 20.0);
        assert_eq!(app2.data.preferences.font_size, 24.0);
        assert_eq!(app2.data.reading_profiles.get("book-a"), Some(&profile_a));
        app2.handle_action(Action::ResetPreferences);
        assert_eq!(
            app2.current_preferences().font_size,
            Preferences::default().font_size
        );
        assert_eq!(
            app2.data.reading_profiles.get("book-b"),
            Some(&ReadingProfile::default())
        );
        assert_eq!(app2.data.reading_profiles.get("book-a"), Some(&profile_a));
        assert_eq!(
            app2.data.book_voices.get("book-a").map(String::as_str),
            Some("voice-a")
        );
        drop(app2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn deleting_a_book_also_removes_its_reading_profile() {
        let (mut app, root, _frame) = test_app("delete-profile");
        app.data
            .reading_profiles
            .insert("gone".into(), ReadingProfile::default());
        app.data
            .reading_profiles
            .insert("kept".into(), ReadingProfile::default());
        app.finish_library(Ok(LibraryResult::Deleted("gone".into())));
        assert!(!app.data.reading_profiles.contains_key("gone"));
        assert!(app.data.reading_profiles.contains_key("kept"));
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn organize_keeps_progress_and_dates_and_tracks_collections() {
        use crate::settings::{BookRecord, Organization};
        let (mut app, root, _frame) = test_app("organize");
        let id = "book-1".to_string();
        app.data.library.insert(
            id.clone(),
            BookRecord {
                progress: 0.42,
                opened: 100,
                finished: 200,
                favorite: false,
                genre: String::new(),
                series: String::new(),
                series_index: 0,
                language: String::new(),
                tags: Vec::new(),
                collections: vec!["Alt".into()],
            },
        );
        app.data.library.insert(
            "book-2".into(),
            BookRecord {
                collections: vec!["Alt".into()],
                ..BookRecord::default()
            },
        );
        app.data.collections = vec!["Alt".into()];

        let edited = Organization {
            favorite: true,
            genre: "Fantasy".into(),
            series: "Reihe".into(),
            series_index: 3,
            language: "fr".into(),
            tags: vec!["episch".into()],
            collections: vec!["Sommer".into()],
        };
        app.command(Command::Organize(id.clone(), edited.clone()));
        let record = app.data.library.get(&id).unwrap();
        assert_eq!(record.progress, 0.42);
        assert_eq!(record.opened, 100);
        assert_eq!(record.finished, 200);
        assert_eq!(record.organization(), edited);
        assert!(app.data.collections.iter().any(|name| name == "Sommer"));
        assert!(app.data.collections.iter().any(|name| name == "Alt"));
        let saved = app.storage.load();
        assert_eq!(saved.library.get(&id), Some(record));
        assert!(saved.collections.iter().any(|name| name == "Sommer"));

        // Removing the collection from its last user removes it from the named list.
        app.command(Command::Organize(
            id.clone(),
            Organization {
                collections: Vec::new(),
                ..edited
            },
        ));
        assert!(app.data.library[&id].collections.is_empty());
        assert!(app.data.collections.iter().any(|name| name == "Alt"));
        assert!(!app.data.collections.iter().any(|name| name == "Sommer"));
        app.command(Command::Organize("book-2".into(), Organization::default()));
        assert!(app.data.collections.is_empty());
        assert_eq!(app.data.library[&id].progress, 0.42);
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refresh_applies_book_language_only_when_manual_unset() {
        use crate::settings::{BookRecord, ReadingStatus};
        let (mut app, root, _frame) = test_app("languages");
        let db = app.storage.data_dir().join("library.sqlite3");
        let id = library::import(&db, &PathBuf::from("tests/fixtures/epub2_nested.epub")).unwrap();

        // Simulate old 0.9 data: no language table, an opened book without
        // language metadata and never-opened imported book.
        let raw = rusqlite::Connection::open(&db).unwrap();
        raw.execute("DROP TABLE book_language", []).unwrap();
        raw.execute(
            "INSERT INTO books
                 (id, title, author, description, format, words, added, last_read, cover)
             VALUES ('legacy-nolang', 'Ohne Sprache', '', '', 'epub', 10, 1, 1_700_000_055, NULL)",
            [],
        )
        .unwrap();
        raw.execute(
            "INSERT INTO files (id, original, current) VALUES ('legacy-nolang', ?1, NULL)",
            rusqlite::params![b"not an epub".to_vec()],
        )
        .unwrap();
        drop(raw);

        app.refresh_shelf(Vec::new());
        settle_library(&mut app);
        assert!(app.library_error.is_none());
        let unread = &app.data.library[&id];
        assert_eq!(unread.language, "de");
        assert_eq!(unread.opened, 0);
        assert_eq!(unread.progress, 0.0);
        assert_eq!(unread.finished, 0);
        assert_eq!(unread.status(), ReadingStatus::Unread);
        let legacy = &app.data.library["legacy-nolang"];
        assert_eq!(legacy.language, "");
        assert_eq!(legacy.opened, 1_700_000_055);
        assert_eq!(legacy.progress, 0.0);
        assert_eq!(legacy.finished, 0);
        assert_eq!(legacy.status(), ReadingStatus::Reading);

        // Existing manual language, opened, progress and finished are kept.
        let raw = rusqlite::Connection::open(&db).unwrap();
        raw.execute(
            "UPDATE books SET last_read = 1_700_000_099 WHERE id = ?1",
            [id.as_str()],
        )
        .unwrap();
        drop(raw);
        app.data.library.insert(
            id.clone(),
            BookRecord {
                progress: 0.3,
                opened: 11,
                finished: 22,
                language: "fr".into(),
                ..BookRecord::default()
            },
        );
        app.refresh_shelf(Vec::new());
        settle_library(&mut app);
        assert_eq!(app.data.library[&id].language, "fr");
        assert_eq!(app.data.library[&id].opened, 11);
        assert_eq!(app.data.library[&id].finished, 22);
        assert_eq!(app.data.library[&id].progress, 0.3);

        // An empty language is filled from the book metadata.
        app.data.library.get_mut(&id).unwrap().language.clear();
        app.refresh_shelf(Vec::new());
        settle_library(&mut app);
        assert_eq!(app.data.library[&id].language, "de");
        assert_eq!(app.data.library[&id].opened, 11);
        assert_eq!(app.data.library[&id].finished, 22);
        assert_eq!(app.storage.load().library[&id].language, "de");

        // Pre-0.10 library without language rows migrates on refresh, no re-import.
        let raw = rusqlite::Connection::open(&db).unwrap();
        raw.execute("DROP TABLE book_language", []).unwrap();
        drop(raw);
        app.data.library.remove(&id);
        app.refresh_shelf(Vec::new());
        settle_library(&mut app);
        assert_eq!(app.data.library[&id].language, "de");
        assert_eq!(app.data.library[&id].opened, 1_700_000_099);
        assert_eq!(app.data.library[&id].progress, 0.0);
        assert_eq!(app.data.library[&id].finished, 0);
        assert_eq!(app.data.library[&id].status(), ReadingStatus::Reading);
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn deleting_book_removes_library_record_collections_and_maps() {
        use crate::settings::BookRecord;
        let (mut app, root, _frame) = test_app("delete-record");
        let id = "gone".to_string();
        let position = ReadingPosition {
            book_id: id.clone(),
            chapter: "ch.xhtml".into(),
            block: 1,
            char_offset: 2,
        };
        app.data.library.insert(
            id.clone(),
            BookRecord {
                favorite: true,
                collections: vec!["Solo".into()],
                ..BookRecord::default()
            },
        );
        app.data.collections = vec!["Solo".into()];
        app.data
            .library
            .insert("kept".into(), BookRecord::default());
        app.data.positions.insert(id.clone(), position.clone());
        app.data.bookmarks.insert(id.clone(), Vec::new());
        app.data.book_voices.insert(id.clone(), "voice".into());
        app.data.speech_positions.insert(id.clone(), position);
        app.data
            .reading_profiles
            .insert(id.clone(), ReadingProfile::default());

        app.finish_library(Ok(LibraryResult::Deleted(id.clone())));
        assert!(!app.data.library.contains_key(&id));
        assert!(app.data.library.contains_key("kept"));
        assert!(!app.data.positions.contains_key(&id));
        assert!(!app.data.bookmarks.contains_key(&id));
        assert!(!app.data.book_voices.contains_key(&id));
        assert!(!app.data.speech_positions.contains_key(&id));
        assert!(!app.data.reading_profiles.contains_key(&id));
        assert!(app.data.collections.is_empty());
        let saved = app.storage.load();
        assert!(!saved.library.contains_key(&id));
        assert!(saved.library.contains_key("kept"));
        assert!(!saved.positions.contains_key(&id));
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restore_reloads_all_state_and_ignores_stale_workers_and_saves() {
        use crate::model::{LanguagePref, ReadingFont, ThemePref};
        use crate::settings::{BookRecord, ReadingStats};
        use crate::tts::dictionary::{self, Rule};
        let (mut app, root, _frame) = test_app("restore");
        app.data.preferences.font_size = 14.0;
        app.data.library.insert("old".into(), BookRecord::default());
        app.persist();

        let staged = root.join("e-reader-restore-test");
        std::fs::create_dir_all(&staged).unwrap();
        let staged_db = staged.join("library.sqlite3");
        let id = library::import(
            &staged_db,
            &PathBuf::from("tests/fixtures/epub3_two_ids.epub"),
        )
        .unwrap();
        let chapter = library::open(&staged_db, &id).unwrap().index().chapters[0]
            .path
            .clone();
        let mut restored = AppData::default();
        restored.preferences.language = LanguagePref::Fr;
        restored.preferences.reading_font = ReadingFont::Serif;
        restored.preferences.font_size = 28.0;
        restored.preferences.theme = ThemePref::Sepia;
        restored.stats = ReadingStats {
            reading_seconds: 1234,
            words_read: 567,
        };
        restored.library.insert(
            id.clone(),
            BookRecord {
                progress: 0.65,
                opened: 1_700_000_000,
                finished: 0,
                favorite: true,
                genre: "Roman".into(),
                series: "Reihe".into(),
                series_index: 3,
                language: "de".into(),
                tags: vec!["Tag".into()],
                collections: vec!["Sommer".into()],
            },
        );
        restored.collections = vec!["Sommer".into()];
        restored.positions.insert(
            id.clone(),
            ReadingPosition {
                book_id: id.clone(),
                chapter: chapter.clone(),
                block: 1,
                char_offset: 0,
            },
        );
        restored
            .book_voices
            .insert(id.clone(), "voice-restored".into());
        restored.speech_positions.insert(
            id.clone(),
            ReadingPosition {
                book_id: id.clone(),
                chapter,
                block: 0,
                char_offset: 0,
            },
        );
        restored
            .reading_profiles
            .insert(id.clone(), ReadingProfile::default());
        restored.sanitize();
        let mut state_bytes = serde_json::to_vec_pretty(&restored).unwrap();
        state_bytes.push(b'\n');
        std::fs::write(staged.join("state.json"), state_bytes).unwrap();
        let rules = vec![Rule {
            language: None,
            phrase: "Test".into(),
            spoken: "Testwort".into(),
            case_sensitive: false,
        }];
        dictionary::save(&staged, &rules).unwrap();

        app.position_due = Some(Instant::now());
        app.prefs_due = Some(Instant::now());
        app.library_error = Some("old error".into());
        let old_open_seq = app.open_seq;
        let old_chapter_seq = app.chapter_seq;
        let stale_book =
            EpubBook::open(&PathBuf::from("tests/fixtures/epub2_nested.epub")).unwrap();
        let stale_open = open_book_worker(stale_book, &app.data.positions).unwrap();

        app.finish_library(Ok(LibraryResult::RestoreReady(staged)));
        assert!(app.library_error.is_none(), "{:?}", app.library_error);
        assert_eq!(app.data, restored);
        assert_eq!(app.i18n.language(), crate::model::Language::Fr);
        assert_eq!(
            app.palette,
            Palette::for_preferences(ThemeMode::Sepia, restored.preferences.highlight_rgb)
        );
        assert!(app.position_due.is_none() && app.prefs_due.is_none());
        assert_ne!(app.open_seq, old_open_seq);
        assert_ne!(app.chapter_seq, old_chapter_seq);
        assert!(matches!(
            app.notice.as_ref().map(|notice| &notice.message),
            Some(NoticeMessage::Key("notice.restore_done"))
        ));

        let deadline = Instant::now() + Duration::from_secs(10);
        while app.library_busy || app.chrome.speech.saving {
            app.handle_worker_results();
            assert!(Instant::now() < deadline, "restored reload timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
        app.handle_worker_results();
        assert!(app.entries.iter().any(|entry| entry.id == id));
        assert!(!app.entries.iter().any(|entry| entry.id == "old"));
        assert_eq!(app.chrome.speech.rules, rules);
        assert!(app.chrome.speech.dictionary_error.is_none());

        // A late worker result from before the restore must be ignored.
        app.tx
            .send(WorkerResult::BookOpened {
                seq: old_open_seq,
                path: PathBuf::from("stale.epub"),
                result: Ok(Box::new(stale_open)),
            })
            .unwrap();
        app.handle_worker_results();
        assert!(app.view.book.is_none());
        assert!(app.library_error.is_none());

        // A late save callback only writes restored data, never the old profile.
        app.save_due(Instant::now() + Duration::from_secs(5));
        let saved = app.storage.load();
        assert_eq!(saved.stats, restored.stats);
        assert_eq!(saved.library, restored.library);
        assert!(saved.positions.contains_key(&id));
        assert!(!saved.positions.contains_key("old"));
        let state_path = app.storage.path().unwrap().to_path_buf();
        let dir = app.storage.data_dir().to_path_buf();
        let restored_state_bytes = std::fs::read(&state_path).unwrap();
        let previous = std::fs::read_dir(&root)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| {
                path.is_dir()
                    && path.file_name().is_some_and(|name| {
                        name.to_string_lossy().starts_with("e-reader-previous-")
                    })
            })
            .expect("previous profile folder");
        let previous_state = std::fs::read(previous.join("state.json")).unwrap();

        // Ordinary install failure (sidecar): clean only our own staging folder,
        // keep sidecar, foreign file, previous profile and live profile intact.
        let foreign = dir.join("keep.txt");
        std::fs::write(&foreign, b"keep").unwrap();
        let sidecar = dir.join("library.sqlite3-journal");
        std::fs::write(&sidecar, b"journal").unwrap();
        let staged_sidecar = root.join("e-reader-restore-sidecar");
        std::fs::create_dir(&staged_sidecar).unwrap();
        for name in ["state.json", "library.sqlite3", "pronunciation.json"] {
            if dir.join(name).is_file() {
                std::fs::copy(dir.join(name), staged_sidecar.join(name)).unwrap();
            }
        }
        let db_bytes = std::fs::read(dir.join("library.sqlite3")).unwrap();
        app.finish_library(Ok(LibraryResult::RestoreReady(staged_sidecar.clone())));
        let sidecar_error = app.library_error.clone().expect("sidecar install error");
        assert!(
            sidecar_error.contains("active SQLite sidecar"),
            "{sidecar_error}"
        );
        assert!(!app.persist_locked);
        assert!(
            !staged_sidecar.exists(),
            "own restore staging must be cleaned"
        );
        assert!(sidecar.is_file(), "active sidecar must stay for recovery");
        assert_eq!(std::fs::read(&foreign).unwrap(), b"keep");
        assert_eq!(
            std::fs::read(previous.join("state.json")).unwrap(),
            previous_state
        );
        assert_eq!(std::fs::read(&state_path).unwrap(), restored_state_bytes);
        assert_eq!(
            std::fs::read(dir.join("library.sqlite3")).unwrap(),
            db_bytes
        );
        app.library_error = None;

        drop(app);
        assert_eq!(
            std::fs::read(&state_path).unwrap(),
            restored_state_bytes,
            "drop must not write any previous state after a successful restore"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn locked_profile_is_not_overwritten_by_save_or_drop() {
        use crate::tts::dictionary::Rule;
        let (mut app, root, mut frame) = test_app("persist-lock");
        app.data.preferences.font_size = 21.0;
        app.persist();
        let state_path = app.storage.path().unwrap().to_path_buf();
        let db = app.storage.data_dir().join("library.sqlite3");
        let fixture = PathBuf::from("tests/fixtures/epub2_nested.epub");
        let id = library::import(&db, &fixture).unwrap();
        let entry = library::list(&db).unwrap()[0].clone();
        app.refresh_shelf(Vec::new());
        settle_library(&mut app);
        let entries_before = app.entries.len();
        let before = std::fs::read(&state_path).unwrap();
        let db_before = std::fs::read(&db).unwrap();
        let dict_path = app
            .storage
            .data_dir()
            .join(crate::tts::dictionary::FILE_NAME);

        app.persist_locked = true;
        let recovery_path = "C:/data/e-reader-previous-1";
        app.recovery_error = Some(
            ReaderError::io("manual recovery may be required")
                .with_param("recovery_path", recovery_path),
        );
        app.data.preferences.font_size = 42.0;
        app.position_due = Some(Instant::now());
        app.prefs_due = Some(Instant::now());

        // Direct dictionary write path is blocked as well.
        app.dictionary_job(Some(vec![Rule::default()]));
        assert!(!app.chrome.speech.saving);
        assert!(!dict_path.exists());

        // No profile command, import, open (date), edit or dictionary save may run.
        app.command(Command::Import);
        app.command(Command::Open(id.clone()));
        app.command(Command::Delete(id.clone()));
        app.command(Command::Edit(id.clone()));
        app.command(Command::Save(entry.clone(), None));
        app.command(Command::Organize(id.clone(), Organization::default()));
        app.command(Command::Backup);
        app.command(Command::Restore);
        app.refresh_shelf(vec![fixture.clone()]);
        app.request_open(fixture.clone());
        app.open_dialog();
        app.edit_current_chapter();
        app.chrome.speech.dictionary_error = None;
        app.chrome.speech.command = Some(crate::tts::Command::Save(vec![Rule::default()]));
        app.handle_speech();
        assert!(app.chrome.speech.command.is_none());
        assert!(!dict_path.exists());
        app.chrome.speech.dictionary_error = None;
        app.chrome.speech.command = Some(crate::tts::Command::Save(vec![Rule::default()]));
        render_test_frame(&mut app, &mut frame, Vec::new());
        assert!(!app.library_busy);
        assert!(app.editor.is_none());
        assert!(!app.dialog_in_flight);
        assert!(app.view.opening.is_none());
        assert!(app.chrome.speech.command.is_none());
        assert_eq!(app.entries.len(), entries_before);
        assert_eq!(library::list(&db).unwrap()[0].last_read, entry.last_read);
        assert_eq!(std::fs::read(&db).unwrap(), db_before);
        assert!(!dict_path.exists());
        let expected = app
            .i18n
            .tr_args("backup.recovery_required", &[("path", recovery_path)]);
        assert_eq!(app.library_error.as_deref(), Some(expected.as_str()));
        assert_eq!(std::fs::read(&state_path).unwrap(), before);

        app.persist();
        assert!(app.persist_checked().is_err());
        assert_eq!(std::fs::read(&state_path).unwrap(), before);
        app.position_due = Some(Instant::now());
        app.prefs_due = Some(Instant::now());
        drop(app);
        assert_eq!(std::fs::read(&state_path).unwrap(), before);
        assert!(!dict_path.exists());
        assert_eq!(std::fs::read(&db).unwrap(), db_before);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restore_requires_closed_book_and_failed_install_keeps_profile() {
        let (mut app, root, _frame) = test_app("restore-guard");
        app.data.preferences.font_size = 17.0;
        app.persist();
        let staged = root.join("e-reader-restore-invalid");
        std::fs::create_dir_all(&staged).unwrap();

        app.finish_library(Ok(LibraryResult::RestoreReady(staged.clone())));
        assert!(
            !staged.exists(),
            "ordinary install error cleans own staging"
        );
        assert!(!app.persist_locked);
        assert!(app.library_error.is_some());
        assert_eq!(app.data.preferences.font_size, 17.0);
        assert!(!matches!(
            app.notice.as_ref().map(|notice| &notice.message),
            Some(NoticeMessage::Key("notice.restore_done"))
        ));

        let path = PathBuf::from("tests/fixtures/epub2_nested.epub");
        let book = EpubBook::open(&path).unwrap();
        app.finish_open(path, open_book_worker(book, &app.data.positions).unwrap());
        app.library_error = None;
        let staged_open = root.join("e-reader-restore-open");
        std::fs::create_dir(&staged_open).unwrap();
        std::fs::write(staged_open.join("state.json"), b"{}").unwrap();
        app.finish_library(Ok(LibraryResult::RestoreReady(staged_open.clone())));
        let expected = app.i18n.tr("backup.restore_shelf_only");
        assert_eq!(app.library_error.as_deref(), Some(expected.as_str()));
        assert!(!staged_open.exists(), "rejected staging is cleaned up");
        assert!(app.view.book.is_some());
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn backup_commands_do_not_start_with_read_only_storage() {
        let root = std::env::temp_dir().join(format!(
            "reader-readonly-backup-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("e-reader"), b"blocked").unwrap();
        let ctx = egui::Context::default();
        let storage = Storage::with_paths(&root, Some(&root));
        assert!(storage.read_only());
        let mut app = ReaderApp::with_storage(ctx, storage, None);
        assert!(matches!(
            app.notice.as_ref().map(|notice| &notice.message),
            Some(NoticeMessage::Key("notice.read_only_storage"))
        ));
        app.command(Command::Backup);
        assert!(!app.library_busy);
        app.command(Command::Restore);
        assert!(!app.library_busy);
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn theme_sepia_resolves_for_any_system_theme() {
        assert_eq!(
            resolve_theme_mode(ThemePref::Sepia, ThemeMode::Light),
            ThemeMode::Sepia
        );
        assert_eq!(
            resolve_theme_mode(ThemePref::Sepia, ThemeMode::Dark),
            ThemeMode::Sepia
        );
    }

    #[test]
    fn footnote_popup_keeps_text_stable_reports_missing_and_locks_shortcuts() {
        let (mut app, root, mut frame) = test_app("footnote");
        let path = PathBuf::from("tests/fixtures/epub2_nested.epub");
        let book = EpubBook::open(&path).unwrap();
        app.finish_open(path, open_book_worker(book, &app.data.positions).unwrap());
        render_test_frame(&mut app, &mut frame, Vec::new());
        app.show_footnote(Target::new(
            "OEBPS/text/ch1.xhtml",
            Some("kapitel-1".into()),
        ));
        let deadline = Instant::now() + Duration::from_secs(10);
        let loaded = loop {
            render_test_frame(&mut app, &mut frame, Vec::new());
            if let Some(Some(text)) = app.nav.note_state() {
                assert!(
                    text.contains("Kapitel 1") && text.contains("Anfang"),
                    "{text}"
                );
                break text;
            }
            assert!(Instant::now() < deadline, "footnote did not load");
            std::thread::sleep(Duration::from_millis(5));
        };
        // The worker channel disconnects after one value; later frames must
        // keep the loaded excerpt instead of replacing it with the fallback.
        for _ in 0..8 {
            render_test_frame(&mut app, &mut frame, Vec::new());
            assert_eq!(app.nav.note_state(), Some(Some(loaded.clone())));
        }
        // Popup owns shortcuts: library and go-to must stay inactive.
        key_test(&mut app, &mut frame, egui::Key::L, egui::Modifiers::CTRL);
        assert!(app.view.book.is_some());
        assert!(app.nav.note_state().is_some());
        key_test(&mut app, &mut frame, egui::Key::G, egui::Modifiers::CTRL);
        assert!(!app.nav.dialog_open());
        assert!(app.nav.note_state().is_some());

        key_test(
            &mut app,
            &mut frame,
            egui::Key::Escape,
            egui::Modifiers::NONE,
        );
        assert!(app.nav.note_state().is_none(), "Escape closes the popup");
        render_test_frame(&mut app, &mut frame, Vec::new());
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));

        // Missing targets report the dedicated missing footnote translation.
        app.show_footnote(Target::new(
            "OEBPS/text/ch1.xhtml",
            Some("does-not-exist".into()),
        ));
        let missing = loop {
            render_test_frame(&mut app, &mut frame, Vec::new());
            if let Some(Some(text)) = app.nav.note_state() {
                break text;
            }
            assert!(Instant::now() < deadline, "missing footnote did not show");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(missing, app.i18n.tr("footnote.missing"));
        for _ in 0..8 {
            render_test_frame(&mut app, &mut frame, Vec::new());
            assert_eq!(app.nav.note_state(), Some(Some(missing.clone())));
        }
        key_test(
            &mut app,
            &mut frame,
            egui::Key::Escape,
            egui::Modifiers::NONE,
        );
        assert!(app.nav.note_state().is_none());
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn footnote_popup_go_button_jumps_and_back_returns_to_original() {
        let (mut app, root, mut frame) = test_app("footnote-jump");
        app.ctx.enable_accesskit();
        let path = PathBuf::from("tests/fixtures/epub2_nested.epub");
        let book = EpubBook::open(&path).unwrap();
        app.finish_open(path, open_book_worker(book, &app.data.positions).unwrap());
        render_test_frame(&mut app, &mut frame, Vec::new());
        render_test_frame(&mut app, &mut frame, Vec::new());
        let original = app.reader.current_position().unwrap();
        assert_eq!(original.chapter, "OEBPS/text/ch1.xhtml");
        app.show_footnote(Target::new(
            "OEBPS/text/ch3.xhtml",
            Some("kapitel-3".into()),
        ));
        let deadline = Instant::now() + Duration::from_secs(10);
        let go_label = app.i18n.tr("nav.go");
        let pos = loop {
            let output = render_test_output(&mut app, &mut frame, Vec::new());
            if let Some(Some(text)) = app.nav.note_state() {
                assert!(text.contains("Kapitel 3"), "{text}");
            }
            let nodes = test_nodes(&output, app.ctx.pixels_per_point());
            if let Some(rect) = nodes
                .iter()
                .find(|node| {
                    node.role == eframe::egui::accesskit::Role::Button
                        && node.label.as_deref() == Some(go_label.as_str())
                })
                .and_then(|node| node.rect)
            {
                break rect.center();
            }
            assert!(Instant::now() < deadline, "footnote go button not found");
            std::thread::sleep(Duration::from_millis(5));
        };
        click_test_at(&mut app, &mut frame, pos, egui::PointerButton::Primary);
        wait_for_chapter(&mut app, &mut frame);
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 2);
        assert_eq!(app.nav.history_state(), (1, 0, true));
        assert!(app.nav.note_state().is_none());

        app.navigate(false);
        wait_for_chapter(&mut app, &mut frame);
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 0);
        assert_eq!(app.nav.history_state(), (0, 1, true));
        let back = app.reader.current_position().unwrap();
        assert_eq!(back.chapter, original.chapter);
        assert_eq!(
            (back.block, back.char_offset),
            (original.block, original.char_offset)
        );
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn progress_click_shortcuts_dialog_accessibility_and_summary() {
        let (mut app, root, mut frame) = test_app("progress");
        app.ctx.enable_accesskit();
        let path = PathBuf::from("tests/fixtures/epub2_nested.epub");
        let book = EpubBook::open(&path).unwrap();
        app.finish_open(path, open_book_worker(book, &app.data.positions).unwrap());
        render_test_frame(&mut app, &mut frame, Vec::new());
        let deadline = Instant::now() + Duration::from_secs(10);
        while !app.nav.counts_loaded() {
            render_test_frame(&mut app, &mut frame, Vec::new());
            assert!(Instant::now() < deadline, "progress counts timed out");
            std::thread::sleep(Duration::from_millis(5));
        }

        // Summary carries chapter and book reading/listening times explicitly.
        let chapters = app.view.book.as_ref().unwrap().index.chapters.len();
        let lines = app.progress_summary_for(0, chapters, app.reader.chapter_progress());
        assert_eq!(lines[0], app.i18n.tr("progress.title"));
        assert!(lines.len() >= 4, "{lines:?}");
        let chapter_label = app.i18n.tr("nav.chapter");
        let book_label = app.i18n.tr("progress.book");
        assert!(lines
            .iter()
            .any(|l| l.starts_with(&format!("{chapter_label}:"))));
        assert!(lines
            .iter()
            .any(|l| l.starts_with(&format!("{book_label}:"))));
        let read_key = app.i18n.tr("progress.remaining_reading");
        let listen_key = app.i18n.tr("progress.remaining_listening");
        for line in lines.iter().skip(2) {
            assert!(line.contains(read_key.split("{time}").next().unwrap()));
            assert!(line.contains(read_key.split("{time}").nth(1).unwrap()));
            assert!(line.contains(listen_key.split("{time}").next().unwrap()));
            assert!(line.contains(listen_key.split("{time}").nth(1).unwrap()));
        }

        // A real primary click on the title progress strip jumps by fraction.
        let expected = app.nav.destination_at(0.95).unwrap();
        assert!(
            expected.0 > 0,
            "fixture target must leave the first chapter"
        );
        let pos = egui::pos2(900. * 0.95, 37.);
        click_test_at(&mut app, &mut frame, pos, egui::PointerButton::Primary);
        wait_for_chapter(&mut app, &mut frame);
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, expected.0);
        assert_eq!(app.nav.history_state(), (1, 0, true));

        // Ctrl+G opens the dialog, underlying shortcuts and strip are locked.
        key_test(&mut app, &mut frame, egui::Key::G, egui::Modifiers::CTRL);
        assert!(app.nav.dialog_open());
        let chapter_before = app.view.book.as_ref().unwrap().chapter_idx;
        key_test(&mut app, &mut frame, egui::Key::L, egui::Modifiers::CTRL);
        assert!(app.view.book.is_some(), "library shortcut is blocked");
        assert!(app.nav.dialog_open());
        click_test_at(
            &mut app,
            &mut frame,
            egui::pos2(90., 37.),
            egui::PointerButton::Primary,
        );
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, chapter_before);
        assert!(app.nav.dialog_open());

        // Chapter and percent fields expose accessible names; the dialog also
        // shows the full summary with chapter/book remaining times.
        let output = render_test_output(&mut app, &mut frame, Vec::new());
        let nodes = test_nodes(&output, app.ctx.pixels_per_point());
        let percent_label = app.i18n.tr("nav.percent");
        assert!(
            nodes.iter().any(|node| {
                node.role != eframe::egui::accesskit::Role::Label
                    && node.names.iter().any(|name| name == chapter_label.as_str())
            }),
            "chapter field has an accessible name: {nodes:?}"
        );
        assert!(
            nodes.iter().any(|node| {
                node.role != eframe::egui::accesskit::Role::Label
                    && node.names.iter().any(|name| name == percent_label.as_str())
            }),
            "percent field has an accessible name: {nodes:?}"
        );
        let progress_title = app.i18n.tr("progress.title");
        let text_of = |node: &TestNode| {
            node.label
                .as_deref()
                .or(node.value.as_deref())
                .unwrap_or("")
                .to_owned()
        };
        assert!(nodes.iter().any(|node| text_of(node) == progress_title));
        assert!(nodes
            .iter()
            .any(|node| text_of(node).starts_with(&format!("{chapter_label}:"))));
        assert!(nodes
            .iter()
            .any(|node| text_of(node).starts_with(&format!("{book_label}:"))));
        // Header buttons behind the dialog are disabled as well.
        let library_label = app.i18n.tr("header.library");
        let header_rect = nodes
            .iter()
            .find(|node| {
                node.role == eframe::egui::accesskit::Role::Button
                    && node.label.as_deref() == Some(library_label.as_str())
            })
            .and_then(|node| node.rect)
            .expect("library header button");
        click_test_at(
            &mut app,
            &mut frame,
            header_rect.center(),
            egui::PointerButton::Primary,
        );
        assert!(app.view.book.is_some(), "header click is blocked");
        assert!(app.nav.dialog_open());

        key_test(
            &mut app,
            &mut frame,
            egui::Key::Escape,
            egui::Modifiers::NONE,
        );
        assert!(!app.nav.dialog_open());
        render_test_frame(&mut app, &mut frame, Vec::new());
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));

        // Right-click on the strip opens the dialog as well.
        click_test_at(
            &mut app,
            &mut frame,
            egui::pos2(300., 37.),
            egui::PointerButton::Secondary,
        );
        assert!(app.nav.dialog_open());
        key_test(
            &mut app,
            &mut frame,
            egui::Key::Escape,
            egui::Modifiers::NONE,
        );
        assert!(!app.nav.dialog_open());
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn image_zoom_blocks_underlying_controls_and_escape_closes() {
        let (mut app, root, mut frame) = test_app("zoom");
        app.ctx.enable_accesskit();
        let path = PathBuf::from("tests/fixtures/epub2_nested.epub");
        let book = EpubBook::open(&path).unwrap();
        app.finish_open(path, open_book_worker(book, &app.data.positions).unwrap());
        render_test_frame(&mut app, &mut frame, Vec::new());
        render_test_frame(&mut app, &mut frame, Vec::new());
        let chapter = app.view.book.as_ref().unwrap().chapter_idx;

        app.reader.zoom = Some((egui::TextureId::Managed(0), egui::vec2(48., 48.)));
        let output = render_test_output(&mut app, &mut frame, Vec::new());
        let nodes = test_nodes(&output, app.ctx.pixels_per_point());
        let library_label = app.i18n.tr("header.library");
        let header_rect = nodes
            .iter()
            .find(|node| {
                node.role == eframe::egui::accesskit::Role::Button
                    && node.label.as_deref() == Some(library_label.as_str())
            })
            .and_then(|node| node.rect)
            .expect("library header button");
        click_test_at(
            &mut app,
            &mut frame,
            header_rect.center(),
            egui::PointerButton::Primary,
        );
        assert!(app.view.book.is_some(), "header click is blocked");
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, chapter);

        app.reader.zoom = Some((egui::TextureId::Managed(0), egui::vec2(48., 48.)));
        render_test_frame(&mut app, &mut frame, Vec::new());
        click_test_at(
            &mut app,
            &mut frame,
            egui::pos2(855., 37.),
            egui::PointerButton::Primary,
        );
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, chapter);
        assert_eq!(app.nav.history_state(), (0, 0, false));

        app.reader.zoom = Some((egui::TextureId::Managed(0), egui::vec2(48., 48.)));
        render_test_frame(&mut app, &mut frame, Vec::new());
        click_test_at(
            &mut app,
            &mut frame,
            egui::pos2(450., 200.),
            egui::PointerButton::Primary,
        );
        assert!(app.reader.zoom.is_none(), "click closes the zoom overlay");

        app.reader.zoom = Some((egui::TextureId::Managed(0), egui::vec2(48., 48.)));
        render_test_frame(&mut app, &mut frame, Vec::new());
        key_test(
            &mut app,
            &mut frame,
            egui::Key::Escape,
            egui::Modifiers::NONE,
        );
        assert!(app.reader.zoom.is_none(), "Escape closes the zoom overlay");
        render_test_frame(&mut app, &mut frame, Vec::new());
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reader_preferences_pause_auto_scroll_for_overlay_and_loading_speech() {
        let prefs = Preferences {
            auto_scroll: true,
            auto_scroll_speed: 77.0,
            font_size: 32.0,
            reader_bg_rgb: Some([1, 2, 3]),
            ..Preferences::default()
        };
        let normal = reader_preferences(&prefs, false);
        assert!(normal.auto_scroll);
        assert_eq!(normal.font_size, 32.0);
        assert_eq!(normal.reader_bg_rgb, Some([1, 2, 3]));
        let paused = reader_preferences(&prefs, true);
        assert!(!paused.auto_scroll);
        assert_eq!(paused.auto_scroll_speed, 77.0);
        assert_eq!(paused.font_size, 32.0);
    }

    #[test]
    fn reader_document_tab_shift_f10_menu_blocks_shortcuts_and_escape_in_fullscreen() {
        use eframe::egui::accesskit::Role;
        use egui::{Key, Modifiers};
        let (mut app, root, mut frame) = test_app("reader-menu");
        app.ctx.enable_accesskit();
        open_fixture(&mut app, &mut frame);

        let mut reached = app.ctx.memory(|m| m.has_focus(chapter::document_id()));
        for _ in 0..80 {
            if reached {
                break;
            }
            key_test(&mut app, &mut frame, Key::Tab, Modifiers::NONE);
            reached = app.ctx.memory(|m| m.has_focus(chapter::document_id()));
        }
        assert!(reached, "reader document must be reachable via Tab");

        key_test(&mut app, &mut frame, Key::F11, Modifiers::NONE);
        assert!(app.fullscreen.active());
        key_test(&mut app, &mut frame, Key::G, Modifiers::CTRL);
        render_test_frame(&mut app, &mut frame, Vec::new());
        assert!(
            app.nav.dialog_open(),
            "go-to dialog opens by keyboard in fullscreen"
        );
        key_test(&mut app, &mut frame, Key::Escape, Modifiers::NONE);
        assert!(!app.nav.dialog_open());
        assert!(app.fullscreen.active());
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));

        key_test(&mut app, &mut frame, Key::F10, Modifiers::SHIFT);
        assert!(
            egui::Popup::is_any_open(&app.ctx),
            "Shift+F10 opens the chapter menu"
        );
        let output = render_test_output(&mut app, &mut frame, Vec::new());
        let nodes = test_nodes(&output, app.ctx.pixels_per_point());
        let focused = nodes
            .iter()
            .find(|node| node.focused)
            .expect("focused menu item");
        assert_eq!(focused.role, Role::Button);
        assert_eq!(
            focused.label.as_deref(),
            Some(app.i18n.tr("search.open").as_str()),
            "the chapter menu must open for the focused document"
        );

        let id = app.view.book.as_ref().unwrap().index.id.clone();
        let chapter = app.view.book.as_ref().unwrap().chapter_idx;
        for (key, modifiers) in [
            (Key::L, Modifiers::CTRL),
            (Key::B, Modifiers::CTRL),
            (Key::F, Modifiers::CTRL),
            (Key::G, Modifiers::CTRL),
            (Key::F11, Modifiers::NONE),
            (Key::ArrowRight, Modifiers::ALT),
        ] {
            key_test(&mut app, &mut frame, key, modifiers);
            let book = app.view.book.as_ref().expect("book stays open");
            assert_eq!(book.index.id, id);
            assert_eq!(book.chapter_idx, chapter);
            assert!(!app.chrome.search.is_open());
            assert!(!app.chrome.bookmarks.is_open());
            assert!(!app.nav.dialog_open());
            assert!(app.fullscreen.active());
            assert!(
                egui::Popup::is_any_open(&app.ctx),
                "menu stays open after {key:?}"
            );
        }

        key_test(&mut app, &mut frame, Key::Escape, Modifiers::NONE);
        assert!(!egui::Popup::is_any_open(&app.ctx));
        assert!(app.fullscreen.active(), "closing the menu keeps fullscreen");
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));

        key_test(&mut app, &mut frame, Key::Escape, Modifiers::NONE);
        assert!(!app.fullscreen.active(), "Escape leaves fullscreen");
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));

        key_test(&mut app, &mut frame, Key::F11, Modifiers::NONE);
        assert!(app.fullscreen.active());
        key_test(&mut app, &mut frame, Key::F11, Modifiers::NONE);
        assert!(!app.fullscreen.active(), "F11 leaves fullscreen");
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));

        key_test(&mut app, &mut frame, Key::Menu, Modifiers::NONE);
        assert!(
            egui::Popup::is_any_open(&app.ctx),
            "Menu key opens the chapter menu"
        );
        key_test(&mut app, &mut frame, Key::Escape, Modifiers::NONE);
        assert!(!egui::Popup::is_any_open(&app.ctx));
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn timer_menu_and_settings_block_shortcuts_and_restore_their_own_focus() {
        use eframe::egui::accesskit::Role;
        use egui::{Key, Modifiers};
        let (mut app, root, mut frame) = test_app("timer-menu");
        app.ctx.enable_accesskit();
        open_fixture(&mut app, &mut frame);
        app.chrome.speech.playback = crate::tts::Playback::Playing;
        render_test_frame(&mut app, &mut frame, Vec::new());
        let timer_label = app.i18n.tr("header.sleep_timer");
        let mut reached_timer = false;
        for _ in 0..40 {
            let output = render_test_output(&mut app, &mut frame, Vec::new());
            let nodes = test_nodes(&output, app.ctx.pixels_per_point());
            if nodes.iter().any(|node| {
                node.focused
                    && node.role == Role::Button
                    && node.label.as_deref() == Some(timer_label.as_str())
            }) {
                reached_timer = true;
                break;
            }
            key_test(&mut app, &mut frame, Key::Tab, Modifiers::NONE);
        }
        assert!(reached_timer, "Tab reaches the sleep timer button");
        key_test(&mut app, &mut frame, Key::Enter, Modifiers::NONE);
        render_test_frame(&mut app, &mut frame, Vec::new());
        assert!(egui::Popup::is_any_open(&app.ctx), "timer menu opens");

        let chapter = app.view.book.as_ref().unwrap().chapter_idx;
        for (key, modifiers) in [
            (Key::L, Modifiers::CTRL),
            (Key::B, Modifiers::CTRL),
            (Key::F, Modifiers::CTRL),
            (Key::G, Modifiers::CTRL),
            (Key::F11, Modifiers::NONE),
            (Key::ArrowRight, Modifiers::ALT),
        ] {
            key_test(&mut app, &mut frame, key, modifiers);
            assert!(app.view.book.is_some());
            assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, chapter);
            assert!(!app.chrome.search.is_open());
            assert!(!app.chrome.bookmarks.is_open());
            assert!(!app.nav.dialog_open());
            assert!(!app.fullscreen.active());
            assert!(egui::Popup::is_any_open(&app.ctx));
        }
        key_test(&mut app, &mut frame, Key::Tab, Modifiers::NONE);
        key_test(&mut app, &mut frame, Key::Escape, Modifiers::NONE);
        assert!(!egui::Popup::is_any_open(&app.ctx));
        render_test_frame(&mut app, &mut frame, Vec::new());
        let output = render_test_output(&mut app, &mut frame, Vec::new());
        let nodes = test_nodes(&output, app.ctx.pixels_per_point());
        assert!(
            nodes.iter().any(|node| {
                node.focused
                    && node.role == Role::Button
                    && node.label.as_deref() == Some(timer_label.as_str())
            }),
            "Escape closes the timer menu and restores timer focus, not document focus"
        );
        assert!(!app.ctx.memory(|m| m.has_focus(chapter::document_id())));

        app.chrome.open_settings();
        render_test_frame(&mut app, &mut frame, Vec::new());
        render_test_frame(&mut app, &mut frame, Vec::new());
        assert!(app.chrome.settings_open());
        for (key, modifiers) in [
            (Key::L, Modifiers::CTRL),
            (Key::B, Modifiers::CTRL),
            (Key::F, Modifiers::CTRL),
            (Key::G, Modifiers::CTRL),
            (Key::F11, Modifiers::NONE),
            (Key::ArrowRight, Modifiers::ALT),
        ] {
            key_test(&mut app, &mut frame, key, modifiers);
            assert!(app.view.book.is_some());
            assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, chapter);
            assert!(!app.chrome.search.is_open());
            assert!(!app.chrome.bookmarks.is_open());
            assert!(!app.nav.dialog_open());
            assert!(!app.fullscreen.active());
            assert!(app.chrome.settings_open());
        }
        key_test(&mut app, &mut frame, Key::Escape, Modifiers::NONE);
        assert!(!app.chrome.settings_open());
        for _ in 0..3 {
            render_test_frame(&mut app, &mut frame, Vec::new());
        }
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn focused_bookmark_input_blocks_shortcuts_and_dialog_disables_reader_input() {
        use eframe::egui::accesskit::Role;
        use egui::{Key, Modifiers};
        let (mut app, root, mut frame) = test_app("bookmark-input");
        app.ctx.enable_accesskit();
        open_fixture(&mut app, &mut frame);
        key_test(&mut app, &mut frame, Key::B, Modifiers::CTRL);
        render_test_frame(&mut app, &mut frame, Vec::new());
        assert!(app.chrome.bookmarks.is_open());
        let _ = render_test_output(
            &mut app,
            &mut frame,
            vec![egui::Event::Text("Merken".into())],
        );
        render_test_frame(&mut app, &mut frame, Vec::new());
        let output = render_test_output(&mut app, &mut frame, Vec::new());
        let nodes = test_nodes(&output, app.ctx.pixels_per_point());
        assert!(
            nodes
                .iter()
                .any(|node| node.value.as_deref() == Some("Merken")),
            "bookmark name field holds the typed text: {nodes:?}"
        );
        assert!(
            !nodes.iter().any(|node| node.role == Role::Document),
            "reader document is not interactive behind the dialog"
        );

        let chapter = app.view.book.as_ref().unwrap().chapter_idx;
        key_test(&mut app, &mut frame, Key::F10, Modifiers::SHIFT);
        assert!(
            !egui::Popup::is_any_open(&app.ctx),
            "no chapter menu behind the dialog"
        );
        for (key, modifiers) in [
            (Key::L, Modifiers::CTRL),
            (Key::B, Modifiers::CTRL),
            (Key::F, Modifiers::CTRL),
            (Key::G, Modifiers::CTRL),
            (Key::F11, Modifiers::NONE),
            (Key::ArrowRight, Modifiers::ALT),
        ] {
            key_test(&mut app, &mut frame, key, modifiers);
            assert!(app.view.book.is_some());
            assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, chapter);
            assert!(!app.chrome.search.is_open());
            assert!(!app.nav.dialog_open());
            assert!(!app.fullscreen.active());
            assert!(app.chrome.bookmarks.is_open());
        }
        let output = render_test_output(&mut app, &mut frame, Vec::new());
        let nodes = test_nodes(&output, app.ctx.pixels_per_point());
        assert!(
            nodes
                .iter()
                .any(|node| node.value.as_deref() == Some("Merken")),
            "blocked shortcuts keep the typed bookmark name"
        );
        key_test(&mut app, &mut frame, Key::Escape, Modifiers::NONE);
        assert!(!app.chrome.bookmarks.is_open());
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));

        // A GoTo dialog also disables the document until Escape closes it.
        key_test(&mut app, &mut frame, Key::G, Modifiers::CTRL);
        render_test_frame(&mut app, &mut frame, Vec::new());
        assert!(app.nav.dialog_open());
        app.ctx
            .memory_mut(|m| m.request_focus(chapter::document_id()));
        key_test(&mut app, &mut frame, Key::F10, Modifiers::SHIFT);
        assert!(!egui::Popup::is_any_open(&app.ctx));
        assert!(app.nav.dialog_open());
        key_test(&mut app, &mut frame, Key::Escape, Modifiers::NONE);
        assert!(!app.nav.dialog_open());
        render_test_frame(&mut app, &mut frame, Vec::new());
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bookmark_add_and_overlay_sidebar_close_restore_document_focus() {
        use eframe::egui::accesskit::Role;
        use egui::{Key, Modifiers};
        let (mut app, root, mut frame) = test_app("dialog-focus");
        app.ctx.enable_accesskit();
        open_fixture(&mut app, &mut frame);
        let wide = egui::vec2(1000., 700.);
        for _ in 0..2 {
            let _ = render_test_output_sized(&mut app, &mut frame, wide, Vec::new());
        }

        // Bookmark add dialog confirmed with Enter returns focus to the document.
        key_test_sized(&mut app, &mut frame, wide, Key::B, Modifiers::CTRL);
        render_test_frame(&mut app, &mut frame, Vec::new());
        render_test_frame(&mut app, &mut frame, Vec::new());
        assert!(app.chrome.bookmarks.is_open());
        let _ = render_test_output_sized(
            &mut app,
            &mut frame,
            wide,
            vec![egui::Event::Text("Merken".into())],
        );
        key_test_sized(&mut app, &mut frame, wide, Key::Enter, Modifiers::NONE);
        assert!(!app.chrome.bookmarks.is_open());
        render_test_frame(&mut app, &mut frame, Vec::new());
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));

        // Closing the bookmark add dialog with its button also returns focus.
        key_test_sized(&mut app, &mut frame, wide, Key::B, Modifiers::CTRL);
        render_test_frame(&mut app, &mut frame, Vec::new());
        render_test_frame(&mut app, &mut frame, Vec::new());
        assert!(app.chrome.bookmarks.is_open());
        let close_label = app.i18n.tr("bookmark.close");
        let output = render_test_output_sized(&mut app, &mut frame, wide, Vec::new());
        let nodes = test_nodes(&output, app.ctx.pixels_per_point());
        let close = nodes
            .iter()
            .find(|node| {
                node.role == Role::Button
                    && node.label.as_deref() == Some(close_label.as_str())
                    && node.rect.is_some_and(|rect| rect.top() > 40.)
            })
            .and_then(|node| node.rect)
            .expect("bookmark close button");
        click_test_at_sized(
            &mut app,
            &mut frame,
            wide,
            close.center(),
            egui::PointerButton::Primary,
        );
        assert!(!app.chrome.bookmarks.is_open());
        render_test_frame(&mut app, &mut frame, Vec::new());
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));

        // Overlay sidebar: Escape, close button, scrim click and choosing a TOC
        // entry all return focus to the document.
        let size = egui::vec2(640., 700.);
        app.data.preferences.sidebar_open = true;
        for _ in 0..3 {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        }
        assert!(app.sidebar_is_overlay());
        key_test_sized(&mut app, &mut frame, size, Key::Escape, Modifiers::NONE);
        assert!(!app.data.preferences.sidebar_open);
        for _ in 0..2 {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        }
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));

        app.data.preferences.sidebar_open = true;
        for _ in 0..3 {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        }
        let close_label = app.i18n.tr("toc.close");
        let output = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        let nodes = test_nodes(&output, app.ctx.pixels_per_point());
        let close = nodes
            .iter()
            .find(|node| {
                node.role == Role::Button
                    && node.label.as_deref() == Some(close_label.as_str())
                    && node.rect.is_some()
            })
            .and_then(|node| node.rect)
            .expect("overlay close button");
        click_test_at_sized(
            &mut app,
            &mut frame,
            size,
            close.center(),
            egui::PointerButton::Primary,
        );
        assert!(!app.data.preferences.sidebar_open);
        for _ in 0..2 {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        }
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));

        app.data.preferences.sidebar_open = true;
        for _ in 0..3 {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        }
        click_test_at_sized(
            &mut app,
            &mut frame,
            size,
            egui::pos2(600., 400.),
            egui::PointerButton::Primary,
        );
        assert!(!app.data.preferences.sidebar_open);
        for _ in 0..2 {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        }
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));

        app.data.preferences.sidebar_open = true;
        for _ in 0..3 {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        }
        // Initial focus is the close button; three tabs reach the first TOC row.
        for _ in 0..3 {
            key_test_sized(&mut app, &mut frame, size, Key::Tab, Modifiers::NONE);
        }
        key_test_sized(&mut app, &mut frame, size, Key::Enter, Modifiers::NONE);
        assert!(!app.data.preferences.sidebar_open);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.view.pending_chapter.is_some() {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
            assert!(Instant::now() < deadline, "chapter load timed out");
        }
        for _ in 0..2 {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        }
        assert!(
            app.ctx.memory(|m| m.has_focus(chapter::document_id())),
            "TOC choice returns focus to the loaded document"
        );
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn settings_close_button_and_combo_escape_return_focus() {
        use eframe::egui::accesskit::Role;
        use egui::{Key, Modifiers};
        let size = egui::vec2(1000., 720.);
        let (mut app, root, mut frame) = test_app("settings-focus");
        app.ctx.enable_accesskit();
        open_fixture(&mut app, &mut frame);
        app.chrome.open_settings();
        for _ in 0..3 {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        }
        let back_label = app.i18n.tr("settings.back");
        let output = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        let nodes = test_nodes(&output, app.ctx.pixels_per_point());
        let back = nodes
            .iter()
            .find(|node| {
                node.role == Role::Button
                    && node.label.as_deref() == Some(back_label.as_str())
                    && node.rect.is_some()
            })
            .and_then(|node| node.rect)
            .expect("settings back button");
        click_test_at_sized(
            &mut app,
            &mut frame,
            size,
            back.center(),
            egui::PointerButton::Primary,
        );
        assert!(!app.chrome.settings_open());
        for _ in 0..3 {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        }
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));

        app.chrome.open_settings();
        for _ in 0..3 {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        }
        let typography_label = app.i18n.tr("settings.typography");
        let output = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        let nodes = test_nodes(&output, app.ctx.pixels_per_point());
        let tab = nodes
            .iter()
            .find(|node| {
                node.role == Role::Button
                    && node.label.as_deref() == Some(typography_label.as_str())
                    && node.rect.is_some()
            })
            .and_then(|node| node.rect)
            .expect("typography settings tab");
        click_test_at_sized(
            &mut app,
            &mut frame,
            size,
            tab.center(),
            egui::PointerButton::Primary,
        );
        for _ in 0..3 {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        }
        let mut reached_combo = false;
        for _ in 0..40 {
            let output = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
            let nodes = test_nodes(&output, app.ctx.pixels_per_point());
            if nodes
                .iter()
                .any(|node| node.focused && node.role == Role::ComboBox)
            {
                reached_combo = true;
                break;
            }
            key_test_sized(&mut app, &mut frame, size, Key::Tab, Modifiers::NONE);
        }
        assert!(reached_combo, "Tab reaches the reading font combo box");
        key_test_sized(&mut app, &mut frame, size, Key::Enter, Modifiers::NONE);
        for _ in 0..2 {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        }
        assert!(egui::Popup::is_any_open(&app.ctx), "combo popup opens");
        key_test_sized(&mut app, &mut frame, size, Key::Tab, Modifiers::NONE);
        key_test_sized(&mut app, &mut frame, size, Key::Escape, Modifiers::NONE);
        assert!(
            app.chrome.settings_open(),
            "Escape closes only the combo popup"
        );
        assert!(!egui::Popup::is_any_open(&app.ctx));
        let output = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        let nodes = test_nodes(&output, app.ctx.pixels_per_point());
        assert!(
            nodes
                .iter()
                .any(|node| node.focused && node.role == Role::ComboBox),
            "focus returns to the combo box trigger"
        );
        key_test_sized(&mut app, &mut frame, size, Key::Escape, Modifiers::NONE);
        assert!(!app.chrome.settings_open());
        for _ in 0..3 {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        }
        assert!(app.ctx.memory(|m| m.has_focus(chapter::document_id())));
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shelf_context_menu_and_full_window_details_block_global_shortcuts() {
        use eframe::egui::accesskit::Role;
        use egui::{Key, Modifiers};
        let size = egui::vec2(1000., 700.);
        let (mut app, root, mut frame) = test_app("shelf-menu");
        app.ctx.enable_accesskit();
        app.i18n = I18n::load(crate::model::LanguagePref::En, crate::model::Language::En);
        app.refresh_shelf(vec![PathBuf::from("tests/fixtures/epub2_nested.epub")]);
        settle_library(&mut app);
        assert!(!app.entries.is_empty());
        let title = app.entries[0].title.clone();
        for _ in 0..3 {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        }

        let mut focused_card = false;
        for _ in 0..80 {
            let output = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
            let nodes = test_nodes(&output, app.ctx.pixels_per_point());
            if nodes.iter().any(|node| {
                node.focused
                    && node.role == Role::Button
                    && node
                        .label
                        .as_deref()
                        .is_some_and(|label| label.contains(&title))
            }) {
                focused_card = true;
                break;
            }
            key_test_sized(&mut app, &mut frame, size, Key::Tab, Modifiers::NONE);
        }
        assert!(focused_card, "shelf card must be reachable via Tab");

        key_test_sized(&mut app, &mut frame, size, Key::F10, Modifiers::SHIFT);
        assert!(
            egui::Popup::is_any_open(&app.ctx),
            "Shift+F10 opens card menu"
        );
        let _ = render_test_output_sized(
            &mut app,
            &mut frame,
            size,
            vec![key_event(Key::L, Modifiers::CTRL, true)],
        );
        assert!(!app.library_busy, "Ctrl+L must not start a library refresh");
        assert!(egui::Popup::is_any_open(&app.ctx));
        let _ = render_test_output_sized(
            &mut app,
            &mut frame,
            size,
            vec![key_event(Key::L, Modifiers::CTRL, false)],
        );

        key_test_sized(&mut app, &mut frame, size, Key::Escape, Modifiers::NONE);
        assert!(!egui::Popup::is_any_open(&app.ctx));
        key_test_sized(&mut app, &mut frame, size, Key::F10, Modifiers::SHIFT);
        let output = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        let nodes = test_nodes(&output, app.ctx.pixels_per_point());
        let details = nodes
            .iter()
            .find(|node| node.role == Role::Button && node.label.as_deref() == Some("Book details"))
            .and_then(|node| node.rect)
            .expect("card menu offers details");
        click_test_at_sized(
            &mut app,
            &mut frame,
            size,
            details.center(),
            egui::PointerButton::Primary,
        );
        for _ in 0..3 {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        }
        assert!(app.shelf.editing());
        assert!(app.ctx.memory(|m| m.top_modal_layer().is_none()));
        let output = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        let nodes = test_nodes(&output, app.ctx.pixels_per_point());
        assert!(!nodes.iter().any(|node| node.role == Role::Button
            && node
                .label
                .as_deref()
                .is_some_and(|label| label.contains(&title))));
        let field = |label: &str| {
            nodes
                .iter()
                .find(|node| {
                    node.role == Role::TextInput && node.names.iter().any(|name| name == label)
                })
                .and_then(|node| node.rect)
                .unwrap_or_else(|| panic!("missing field: {label}"))
        };
        assert!(field("Title").left() < 60.);
        assert!(field("Genre").right() > size.x - 60.);
        let _ = render_test_output_sized(
            &mut app,
            &mut frame,
            size,
            vec![key_event(Key::L, Modifiers::CTRL, true)],
        );
        assert!(!app.library_busy, "Ctrl+L must not interrupt editing");
        let _ = render_test_output_sized(
            &mut app,
            &mut frame,
            size,
            vec![key_event(Key::L, Modifiers::CTRL, false)],
        );
        key_test_sized(&mut app, &mut frame, size, Key::Escape, Modifiers::NONE);
        for _ in 0..3 {
            let _ = render_test_output_sized(&mut app, &mut frame, size, Vec::new());
        }
        assert!(app.ctx.memory(|m| m.top_modal_layer().is_none()));
        assert!(!app.shelf.editing());
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn saving_book_details_updates_the_edition_and_the_profile_together() {
        let (mut app, root, _frame) = test_app("book-details");
        app.refresh_shelf(vec![PathBuf::from("tests/fixtures/epub2_nested.epub")]);
        settle_library(&mut app);
        let mut book = app.entries[0].clone();
        let id = book.id.clone();
        app.command(Command::Edit(id.clone()));
        book.title = "Updated edition".into();
        let org = Organization {
            genre: "Mystery".into(),
            favorite: true,
            ..Default::default()
        };
        app.command(Command::Save(book, Some(Box::new(org))));
        settle_library(&mut app);
        assert!(!app.shelf.editing());
        assert_eq!(app.entries[0].title, "Updated edition");
        let saved = app.storage.load();
        assert!(saved.library[&id].favorite);
        assert_eq!(saved.library[&id].genre, "Mystery");
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_book_details_save_keeps_the_draft_and_original_organization() {
        let (mut app, root, _frame) = test_app("book-details-error");
        app.refresh_shelf(vec![PathBuf::from("tests/fixtures/epub2_nested.epub")]);
        settle_library(&mut app);
        let mut book = app.entries[0].clone();
        let id = book.id.clone();
        app.command(Command::Edit(id.clone()));
        let original = app.data.library[&id].clone();
        let org = Box::new(Organization {
            favorite: true,
            collections: vec!["Mystery".into()],
            ..Default::default()
        });
        book.id = "missing".into();
        app.command(Command::Save(book.clone(), Some(org.clone())));
        settle_library(&mut app);
        assert!(app.library_error.take().is_some() && app.shelf.editing());
        assert_eq!(app.data.library[&id], original);
        assert!(!app.data.library.contains_key("missing"));

        // A directory in place of the temporary state file forces the second write to fail.
        std::fs::create_dir(app.storage.data_dir().join("state.json.tmp")).unwrap();
        book.id = id.clone();
        book.title = "Updated edition".into();
        app.command(Command::Save(book, Some(org)));
        settle_library(&mut app);
        assert_eq!(app.entries[0].title, "Updated edition");
        assert_eq!(
            app.library_error,
            Some(app.i18n.tr("error.organization_save"))
        );
        assert!(app.shelf.editing());
        assert_eq!(app.data.library[&id], original);
        assert!(app.data.collections.is_empty());
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn toc_lookup_finds_nested_keys_and_chapter_coverage() {
        let book = crate::sample::sample_book();
        let toc = book.index.toc.as_ref().expect("sample TOC");

        let nested = Target::new(crate::sample::SAMPLE_CHAPTER_1, Some("nested".into()));
        assert_eq!(find_toc_key(toc, &nested, ""), Some("0.0".to_owned()));
        let second = Target::new(
            crate::sample::SAMPLE_CHAPTER_2,
            Some("zweiter-abschnitt".into()),
        );
        assert_eq!(find_toc_key(toc, &second, ""), Some("1.1".to_owned()));
        let missing = Target::new(crate::sample::SAMPLE_CHAPTER_2, Some("fehlt".into()));
        assert_eq!(find_toc_key(toc, &missing, ""), None);
        assert_eq!(toc_child_key("1", 1), "1.1");

        assert!(toc_has_path(toc, crate::sample::SAMPLE_CHAPTER_1));
        assert!(toc_has_path(toc, crate::sample::SAMPLE_CHAPTER_2));
        assert!(!toc_has_path(toc, "OEBPS/sample/skipped.xhtml"));
    }
}
