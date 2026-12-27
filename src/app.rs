//! Coordinator: window integration, background jobs, reading state and
//! persistence. Owned by the coordinator.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::epub::EpubBook;
use crate::library::{self, Entry};
use crate::model::{
    Action, BookIndex, ErrorKind, Notice, NoticeMessage, Preferences, ReaderError, ReadingPosition,
    Severity, Target, ThemeMode, ThemePref, TocNode, APP_NAME, FONT_SIZE_MAX, FONT_SIZE_MIN,
    MIN_TEXT_WIDTH_WITH_SIDEBAR, SETTINGS_VERSION,
};
use crate::platform::{self, I18n, Palette};
use crate::reader::{
    self, parse_chapter, ImagePayload, ParsedChapter, ReaderOutput, ReaderTexts, ReaderView,
    StartPosition,
};
use crate::settings::{AppData, Storage};
use crate::shelf::chapter::{self, Editor};
use crate::shelf::{Command, Shelf};
use crate::ui::{Chrome, ChromeState, Phase};
mod collection;
mod fullscreen;
mod speech;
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
    Refresh(Vec<Entry>, Vec<(String, ReaderError)>),
    ChapterSaved(Box<OpenedBookData>),
    Saved,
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
        result: Result<OpenedBookData, ReaderError>,
    },
    ChapterLoaded {
        seq: u64,
        book_id: String,
        result: Result<ChapterLoad, ReaderError>,
    },
}

struct LoadedBook {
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
    }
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
        book,
        chapter_idx,
        chapter,
        start,
        position_reset,
    })
}

pub struct ReaderApp {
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
    /// Last heard or saved reading position held until the view stops following speech.
    position_override: Option<ReadingPosition>,
    /// A manual in-chapter jump or scroll during read-aloud must not be undone by the highlight.
    speech_manual: bool,
    reader: ReaderView,
    view: ViewState,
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
    last_focus: bool,
    /// Last raw system theme reported by the windowing backend, so only actual
    /// changes override the registry check.
    last_raw_theme: Option<egui::Theme>,
}

impl ReaderApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_path: Option<PathBuf>) -> Self {
        let mut app = Self::with_storage(cc.egui_ctx.clone(), Storage::discover(), initial_path);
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
            position_override: None,
            speech_manual: false,
            reader: ReaderView::new(),
            view: ViewState::default(),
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
            last_focus: false,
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
        if self.storage.read_only() {
            self.storage_notice_once();
            return;
        }
        if self.storage.save(&self.data).is_err() {
            self.storage_notice_once();
        }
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
        let book_id = self.view.book.as_ref().map(|book| book.index.id.clone());
        let old_language = self.data.preferences.language;
        let old_volume = self.data.preferences.volume;
        let old_voice = self.data.preferences.voice_id.clone();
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
        let font_changed = clean.system_font != self.data.preferences.system_font;
        let volume_changed = clean.volume != old_volume;
        self.data.preferences = clean;
        if volume_changed {
            if let Some(session) = &self.speech {
                session.set_volume(self.data.preferences.volume);
                self.ctx.request_repaint();
            }
        }
        if font_changed {
            self.load_reading_font();
        }
        if self.data.preferences.language != old_language {
            self.i18n = I18n::load(self.data.preferences.language, self.system_lang);
        }
        self.refresh_palette();
        self.prefs_due = Some(Instant::now() + PREFS_SAVE_DELAY);
    }

    fn load_reading_font(&mut self) {
        let Some(name) = self.data.preferences.system_font.clone() else {
            reader::fonts::apply_system_font(&self.ctx, None);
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
        prefs.volume = (prefs.volume as i32 + delta).clamp(0, 100) as u32;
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
                    if self.data.preferences.system_font.as_ref() != Some(&name) {
                        continue;
                    }
                    if font.is_none() {
                        self.data.preferences.system_font = None;
                        self.show_notice(Notice::key(
                            0,
                            Severity::Warning,
                            "settings.font_missing",
                        ));
                    }
                    reader::fonts::apply_system_font(&self.ctx, font);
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
                        Ok(opened) => self.finish_open(path, opened),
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
        if self.library_busy || self.shelf.editing() || self.editor.is_some() {
            return;
        }
        self.stop_speech();
        self.save_reading_now();
        self.position_override = None;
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
            .and_then(|book| open_book_worker(book, &positions));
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
        let OpenedBookData {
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
        self.reader
            .set_chapter(&index.id, &chapter_path, parsed, images, start);
        self.view.book = Some(LoadedBook {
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
        if let Some(book_id) = self.view.book.as_ref().map(|b| b.index.id.clone()) {
            self.apply_book_voice(&book_id, book_language.as_deref());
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
        self.request_chapter(ChapterRequest {
            index: next as usize,
            start: StartPosition::ChapterStart,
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
            if self.speech.as_ref().is_some_and(|session| !session.preview) {
                // Respect a deliberate jump while read-aloud keeps marking
                // sentences; only the hearing position keeps advancing.
                self.speech_manual = true;
            } else if self.pending_speech.take().is_some() {
                self.chrome.speech.cancel_sleep_timer();
            }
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
                    self.close_sidebar_if_overlay();
                    self.chrome.bookmarks.close();
                    self.chrome.search.open();
                    self.ctx.request_repaint();
                }
            }
            Action::Bookmark => {
                if let Some(pos) = self.reader.current_position() {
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
                if self.fullscreen.active() {
                    self.fullscreen.toggle(&self.ctx);
                }
                self.chrome.close_tools();
                self.chrome.source = None;
                self.chrome.search = Default::default();
                self.stop_speech();
                self.save_reading_now();
                self.position_override = None;
                self.chrome.speech.active_voice_id = None;
                self.open_seq += 1;
                self.chapter_seq += 1;
                self.view = ViewState::default();
                self.reader = ReaderView::new();
                self.retry_action = None;
                self.clear_transient_notice();
                self.refresh_shelf(Vec::new());
            }
            Action::OpenDialog => self.open_dialog(),
            Action::OpenPath(path) => self.request_open(path),
            Action::Jump(target) => self.jump_to(target),
            Action::PrevChapter => self.step_chapter(-1),
            Action::NextChapter => self.step_chapter(1),
            Action::SetPreferences(prefs) => self.apply_ui_preferences(prefs),
            Action::ResetPreferences => self.apply_preferences(Preferences::default()),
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
        if self.editor.is_some()
            || self.chrome.settings_open()
            || self.dialog_in_flight
            || self.library_busy
            || (ctx.text_edit_focused() && !self.chrome.tools_open())
            || self.shelf.editing()
            || self.library_error.is_some()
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
        if self.editor.is_none()
            && !self.chrome.settings_open()
            && ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            if egui::Popup::is_any_open(&ctx) {
                egui::Popup::close_all(&ctx);
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            } else if self.chrome.tools_open() {
                self.chrome.close_tools();
                ctx.memory_mut(|m| m.stop_text_input());
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            } else if self.reader.selection.take().is_some() {
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            }
        }
        self.handle_shortcuts(&ctx);

        let bars_visible = self.fullscreen.bars_visible(&ctx, self.chrome.tools_open());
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
            let ReaderApp {
                chrome,
                reader,
                data,
                i18n,
                palette,
                view,
                notice,
                toc_pin,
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
            let mut menu = Vec::new();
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
                if input_enabled && !busy {
                    edit = chapter::gesture(ui, i18n, reader, &mut menu);
                }
                reader.show(
                    ui,
                    &data.preferences,
                    palette,
                    texts,
                    has_prev,
                    has_next,
                    input_enabled,
                )
            };
            let mut actions = chrome.show(ui, state, &mut callback);
            if chrome.search.is_open() && chrome.search.highlight != self.reader.search_rect {
                chrome.search.highlight = self.reader.search_rect;
                ctx.request_repaint();
            }
            if search_was_open && !chrome.tools_open() && !chrome.settings_open() {
                ctx.memory_mut(|m| m.request_focus(chapter::document_id()));
            }
            actions.extend(menu);
            if chrome.settings_open() {
                ctx.request_discard("opening settings");
            }
            if let Some(bar) = bar {
                self.reading_status(ui, bar);
            }
            self.sync_bookmarks();
            if let Some(pos) = self.chrome.destination.take() {
                self.go_to_position(pos);
            }
            if edit && actions.is_empty() && !self.dialog_in_flight && !self.chrome.settings_open()
            {
                self.edit_current_chapter();
            }
            actions
        };

        if !self.speech_manual
            && self.speech.as_ref().is_some_and(|session| !session.preview)
            && !self.reader.follows_speech()
        {
            self.speech_manual = true;
            self.position_override = None;
        }

        // Escape leaves fullscreen after popups, dialogs and settings had their turn.
        if self.fullscreen.active()
            && self.editor.is_none()
            && !self.chrome.settings_open()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.fullscreen.toggle(&ctx);
        }

        if !self.fullscreen.active() {
            titlebar::resize(&ctx);
        }
        self.update_toc_pin();

        for action in actions {
            self.handle_action(action);
        }
        self.handle_speech();

        let now = Instant::now();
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
