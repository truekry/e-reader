//! Shared data types and pure helpers used by every module.
//!
//! Owned by the coordinator. Module owners must not change the public shape
//! without asking the coordinator first.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Name used for the window, executable, data directory and archive.
pub const APP_NAME: &str = "e-reader";
/// Schema version of the persisted application state.
pub const SETTINGS_VERSION: u32 = 1;

// ---------------------------------------------------------------------------
// Book structure
// ---------------------------------------------------------------------------

/// A location inside an EPUB archive.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Target {
    /// Normalized archive path (forward slashes, no leading slash).
    pub path: String,
    /// Optional fragment identifier without the leading `#`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fragment: Option<String>,
}

impl Target {
    pub fn new(path: impl Into<String>, fragment: Option<String>) -> Self {
        Self {
            path: path.into(),
            fragment,
        }
    }
}

/// One entry of the table of contents. Labels keep the original book text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TocNode {
    pub label: String,
    pub target: Option<Target>,
    pub children: Vec<TocNode>,
}

/// One item of the EPUB spine (reading order).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChapterRef {
    /// Normalized archive path of the XHTML document.
    pub path: String,
    /// Optional short label (from the TOC or the first heading).
    pub title: Option<String>,
}

/// Result of opening and indexing a book.
#[derive(Clone, Debug, PartialEq)]
pub struct BookIndex {
    /// Stable book id: hex SHA-256 of the file bytes.
    pub id: String,
    /// Book title from the package metadata (never empty; fallback "Untitled").
    pub title: String,
    /// Ordered chapters (spine).
    pub chapters: Vec<ChapterRef>,
    /// Usable table of contents, or `None` when the book has none.
    pub toc: Option<Vec<TocNode>>,
}

impl BookIndex {
    pub fn has_toc(&self) -> bool {
        self.toc.as_ref().is_some_and(|nodes| !nodes.is_empty())
    }

    /// Spine index of an archive path.
    pub fn chapter_index(&self, path: &str) -> Option<usize> {
        self.chapters.iter().position(|c| c.path == path)
    }
}

/// XHTML source of a chapter, fetched off the UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChapterSource {
    pub path: String,
    pub xhtml: String,
}

/// Binary resource (image) fetched off the UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    pub path: String,
    pub media_type: String,
    pub data: Vec<u8>,
}

// ---------------------------------------------------------------------------
// Reading position
// ---------------------------------------------------------------------------

/// Persistent reading position. `block` indexes the parsed blocks of the
/// chapter and `char_offset` counts Unicode scalar values in the normalized
/// plain text of that block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadingPosition {
    pub book_id: String,
    pub chapter: String,
    pub block: usize,
    pub char_offset: usize,
}

// ---------------------------------------------------------------------------
// Preferences
// ---------------------------------------------------------------------------

/// Language choice: follow the system or force one of the four catalogs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum LanguagePref {
    #[default]
    System,
    En,
    De,
    Fr,
    Es,
}

/// Resolved interface language.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum Language {
    #[default]
    En,
    De,
    Fr,
    Es,
}

impl Language {
    /// Lower-case language code, also used as catalog file name.
    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::De => "de",
            Self::Fr => "fr",
            Self::Es => "es",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum ThemePref {
    #[default]
    System,
    Light,
    Dark,
    /// True-black palette for OLED panels.
    Oled,
    /// Warm paper palette.
    Sepia,
}

/// Concrete appearance after resolving the system preference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThemeMode {
    Light,
    Dark,
    Oled,
    Sepia,
}

/// How the reading surface presents a chapter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum ReadingMode {
    /// Continuous vertical scrolling (the original behaviour).
    #[default]
    Scroll,
    /// One page per screen, turned as a whole.
    SinglePage,
    /// Two pages side by side, turned as a spread.
    DoublePage,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum ReadingFont {
    #[default]
    Serif,
    Sans,
}

pub const FONT_SIZE_MIN: f32 = 12.0;
pub const COVER_WIDTH_MIN: f32 = 100.;
pub const COVER_WIDTH_MAX: f32 = 260.;
pub const COVER_WIDTH_DEFAULT: f32 = 160.;
pub const FONT_SIZE_MAX: f32 = 40.0;
pub const LINE_HEIGHT_MIN: f32 = 1.1;
pub const LINE_HEIGHT_MAX: f32 = 2.0;
/// Read-aloud tempo multiplier bounds (1.0 is normal speed).
pub const SPEECH_RATE_MIN: f32 = 0.5;
pub const SPEECH_RATE_MAX: f32 = 2.0;
pub const COLUMN_WIDTH_MIN: f32 = 400.0;
pub const COLUMN_WIDTH_MAX: f32 = 1000.0;
pub const MARGIN_MIN: f32 = 8.0;
pub const MARGIN_MAX: f32 = 64.0;
pub const SIDEBAR_WIDTH_MIN: f32 = 200.0;
pub const SIDEBAR_WIDTH_MAX: f32 = 420.0;
pub const SIDEBAR_WIDTH_DEFAULT: f32 = 260.0;
/// Below this many logical points left for the text column the sidebar
/// overlays the reader instead of docking beside it.
pub const MIN_TEXT_WIDTH_WITH_SIDEBAR: f32 = 420.0;
/// Paragraph spacing multiplier around blocks (0.5..=2.5, 0.05 steps).
pub const PARAGRAPH_SPACING_MIN: f32 = 0.5;
pub const PARAGRAPH_SPACING_MAX: f32 = 2.5;
/// Extra letter spacing in logical points (0.0..=4.0, 0.1 steps).
pub const LETTER_SPACING_MIN: f32 = 0.0;
pub const LETTER_SPACING_MAX: f32 = 4.0;
/// Automatic scrolling speed in logical points per second (10..=300).
pub const AUTO_SCROLL_SPEED_MIN: f32 = 10.0;
pub const AUTO_SCROLL_SPEED_MAX: f32 = 300.0;

// ---------------------------------------------------------------------------
// Keyboard shortcuts
// ---------------------------------------------------------------------------

/// Most key combinations one command may carry (zoom in uses two by default).
pub const MAX_BINDINGS_PER_COMMAND: usize = 2;

/// Every command that can be bound to a key combination in the preferences.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ShortcutCommand {
    Library,
    OpenFile,
    ToggleContents,
    ZoomIn,
    ZoomOut,
    PrevChapter,
    NextChapter,
    LineUp,
    LineDown,
    PageUp,
    PageDown,
    StartReading,
    PauseReading,
    StopReading,
    VolumeDown,
    VolumeUp,
    Search,
    Bookmark,
    NextMatch,
    PreviousMatch,
    ToggleFullscreen,
    GoTo,
    Back,
    Forward,
}

/// Keys that can be part of a binding. Kept independent of egui so the
/// preferences stay plain serializable data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BindingKey {
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    PageUp,
    PageDown,
    Home,
    End,
    Space,
    Enter,
    Tab,
    Plus,
    Equals,
    Minus,
    F3,
    F11,
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
}

impl BindingKey {
    /// Short technical caption used in shortcut labels (not localized).
    pub fn label(self) -> &'static str {
        match self {
            Self::ArrowLeft => "Left",
            Self::ArrowRight => "Right",
            Self::ArrowUp => "Up",
            Self::ArrowDown => "Down",
            Self::PageUp => "Page Up",
            Self::PageDown => "Page Down",
            Self::Home => "Home",
            Self::End => "End",
            Self::Space => "Space",
            Self::Enter => "Enter",
            Self::Tab => "Tab",
            Self::Plus => "Plus",
            Self::Equals => "=",
            Self::Minus => "-",
            Self::F3 => "F3",
            Self::F11 => "F11",
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
            Self::E => "E",
            Self::F => "F",
            Self::G => "G",
            Self::H => "H",
            Self::I => "I",
            Self::J => "J",
            Self::K => "K",
            Self::L => "L",
            Self::M => "M",
            Self::N => "N",
            Self::O => "O",
            Self::P => "P",
            Self::Q => "Q",
            Self::R => "R",
            Self::S => "S",
            Self::T => "T",
            Self::U => "U",
            Self::V => "V",
            Self::W => "W",
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
        }
    }
}

/// One key combination: key plus required Ctrl/Alt and optional Shift.
///
/// Two bindings claim the same key presses only when key, Ctrl, Alt and Shift
/// all match, so `F3` and `Shift+F3` can coexist. A binding without Shift
/// still matches an extra Shift press (so `Ctrl+=` works as `Ctrl++` on
/// layouts where `+` needs Shift and Shift+PageDown keeps paging), unless an
/// explicit Shift binding for the same key exists; that one wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyBinding {
    pub key: BindingKey,
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub shift: bool,
}

impl KeyBinding {
    pub const fn new(key: BindingKey) -> Self {
        Self {
            key,
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    pub const fn ctrl(key: BindingKey) -> Self {
        Self {
            key,
            ctrl: true,
            alt: false,
            shift: false,
        }
    }

    pub const fn alt(key: BindingKey) -> Self {
        Self {
            key,
            ctrl: false,
            alt: true,
            shift: false,
        }
    }

    pub const fn shift(key: BindingKey) -> Self {
        Self {
            key,
            ctrl: false,
            alt: false,
            shift: true,
        }
    }

    pub const fn alt_shift(key: BindingKey) -> Self {
        Self {
            key,
            ctrl: false,
            alt: true,
            shift: true,
        }
    }

    /// Caption such as `Ctrl+O`, `Alt+Left` or `Page Down`.
    pub fn label(&self) -> String {
        let mut out = String::new();
        if self.ctrl {
            out.push_str("Ctrl+");
        }
        if self.alt {
            out.push_str("Alt+");
        }
        if self.shift {
            out.push_str("Shift+");
        }
        out.push_str(self.key.label());
        out
    }

    /// Whether both bindings would claim the same key presses.
    pub fn conflicts_with(&self, other: &Self) -> bool {
        self.key == other.key
            && self.ctrl == other.ctrl
            && self.alt == other.alt
            && self.shift == other.shift
    }
}

impl ShortcutCommand {
    /// Canonical order: settings list, sanitize priority and matching order.
    pub const ALL: [ShortcutCommand; 24] = [
        Self::Library,
        Self::OpenFile,
        Self::ToggleContents,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::PrevChapter,
        Self::NextChapter,
        Self::LineUp,
        Self::LineDown,
        Self::PageUp,
        Self::PageDown,
        Self::StartReading,
        Self::PauseReading,
        Self::StopReading,
        Self::VolumeDown,
        Self::VolumeUp,
        Self::Search,
        Self::Bookmark,
        Self::NextMatch,
        Self::PreviousMatch,
        Self::ToggleFullscreen,
        Self::GoTo,
        Self::Back,
        Self::Forward,
    ];

    /// Translation key of the command name.
    pub fn key(self) -> &'static str {
        match self {
            Self::Library => "shortcut.library",
            Self::OpenFile => "shortcut.open_file",
            Self::ToggleContents => "shortcut.toggle_contents",
            Self::ZoomIn => "shortcut.zoom_in",
            Self::ZoomOut => "shortcut.zoom_out",
            Self::PrevChapter => "shortcut.prev_chapter",
            Self::NextChapter => "shortcut.next_chapter",
            Self::LineUp => "shortcut.line_up",
            Self::LineDown => "shortcut.line_down",
            Self::PageUp => "shortcut.page_up",
            Self::PageDown => "shortcut.page_down",
            Self::StartReading => "shortcut.start_reading",
            Self::PauseReading => "shortcut.pause_reading",
            Self::StopReading => "shortcut.stop_reading",
            Self::VolumeDown => "shortcut.volume_down",
            Self::VolumeUp => "shortcut.volume_up",
            Self::Search => "shortcut.search",
            Self::Bookmark => "shortcut.bookmark",
            Self::NextMatch => "shortcut.next_match",
            Self::PreviousMatch => "shortcut.previous_match",
            Self::ToggleFullscreen => "shortcut.toggle_fullscreen",
            Self::GoTo => "nav.go",
            Self::Back => "nav.back",
            Self::Forward => "nav.forward",
        }
    }

    /// Factory bindings for navigation and playback.
    pub fn default_bindings(self) -> Vec<KeyBinding> {
        match self {
            Self::Library => vec![KeyBinding::ctrl(BindingKey::L)],
            Self::OpenFile => vec![KeyBinding::ctrl(BindingKey::O)],
            Self::ToggleContents => vec![KeyBinding::ctrl(BindingKey::T)],
            Self::ZoomIn => vec![
                KeyBinding::ctrl(BindingKey::Plus),
                KeyBinding::ctrl(BindingKey::Equals),
            ],
            Self::ZoomOut => vec![KeyBinding::ctrl(BindingKey::Minus)],
            Self::PrevChapter => vec![KeyBinding::alt(BindingKey::ArrowLeft)],
            Self::NextChapter => vec![KeyBinding::alt(BindingKey::ArrowRight)],
            Self::LineUp => vec![KeyBinding::new(BindingKey::ArrowUp)],
            Self::LineDown => vec![KeyBinding::new(BindingKey::ArrowDown)],
            Self::PageUp => vec![KeyBinding::new(BindingKey::PageUp)],
            Self::PageDown => vec![KeyBinding::new(BindingKey::PageDown)],
            Self::StartReading => vec![KeyBinding::ctrl(BindingKey::R)],
            Self::PauseReading => vec![KeyBinding::ctrl(BindingKey::P)],
            Self::StopReading => vec![KeyBinding::ctrl(BindingKey::S)],
            Self::VolumeDown => vec![KeyBinding::ctrl(BindingKey::ArrowDown)],
            Self::VolumeUp => vec![KeyBinding::ctrl(BindingKey::ArrowUp)],
            Self::Search => vec![KeyBinding::ctrl(BindingKey::F)],
            Self::Bookmark => vec![KeyBinding::ctrl(BindingKey::B)],
            Self::NextMatch => vec![KeyBinding::new(BindingKey::F3)],
            Self::PreviousMatch => vec![KeyBinding::shift(BindingKey::F3)],
            Self::ToggleFullscreen => vec![KeyBinding::new(BindingKey::F11)],
            Self::GoTo => vec![KeyBinding::ctrl(BindingKey::G)],
            // Alt+Left/Right stay the chapter shortcuts, so history uses Shift.
            Self::Back => vec![KeyBinding::alt_shift(BindingKey::ArrowLeft)],
            Self::Forward => vec![KeyBinding::alt_shift(BindingKey::ArrowRight)],
        }
    }
}

/// Key combinations of one command; an empty list disables the command.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShortcutBindings {
    pub command: ShortcutCommand,
    #[serde(default)]
    pub keys: Vec<KeyBinding>,
}

/// All configurable key bindings. Missing commands fall back to their
/// defaults during [`Self::sanitize`]; duplicates are dropped so one key
/// combination never triggers two commands.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyboardShortcuts {
    pub entries: Vec<ShortcutBindings>,
}

impl Default for KeyboardShortcuts {
    fn default() -> Self {
        Self::with_defaults()
    }
}

impl KeyboardShortcuts {
    pub fn with_defaults() -> Self {
        Self {
            entries: ShortcutCommand::ALL
                .iter()
                .map(|&command| ShortcutBindings {
                    command,
                    keys: command.default_bindings(),
                })
                .collect(),
        }
    }

    /// Bindings of `command` (empty when unbound or unknown).
    pub fn keys_for(&self, command: ShortcutCommand) -> &[KeyBinding] {
        self.entries
            .iter()
            .find(|entry| entry.command == command)
            .map(|entry| entry.keys.as_slice())
            .unwrap_or(&[])
    }

    /// Command that already uses `binding` (ignoring the `except` slot).
    pub fn owner_of(
        &self,
        binding: &KeyBinding,
        except: Option<(ShortcutCommand, usize)>,
    ) -> Option<ShortcutCommand> {
        for entry in &self.entries {
            for (slot, key) in entry.keys.iter().enumerate() {
                if key.conflicts_with(binding) && except != Some((entry.command, slot)) {
                    return Some(entry.command);
                }
            }
        }
        None
    }

    /// Bind `binding` to `slot` (replacing it, or appending when `slot` is the
    /// current length). Returns the owning command when the combination is
    /// already taken; the bindings stay unchanged in that case.
    pub fn assign(
        &mut self,
        command: ShortcutCommand,
        slot: usize,
        binding: KeyBinding,
    ) -> Result<(), ShortcutCommand> {
        if let Some(owner) = self.owner_of(&binding, Some((command, slot))) {
            return Err(owner);
        }
        let entry = self.entry_mut(command);
        if slot < entry.keys.len() {
            entry.keys[slot] = binding;
        } else {
            entry.keys.push(binding);
        }
        Ok(())
    }

    /// Remove the binding in `slot` (no-op when the slot is empty).
    pub fn remove(&mut self, command: ShortcutCommand, slot: usize) {
        let entry = self.entry_mut(command);
        if slot < entry.keys.len() {
            entry.keys.remove(slot);
        }
    }

    /// Restore the factory bindings of one command.
    pub fn reset_command(&mut self, command: ShortcutCommand) {
        self.entry_mut(command).keys = command.default_bindings();
    }

    /// Fill in missing commands with defaults, cap the list length per command
    /// and drop duplicate key combinations (earlier command in [`ShortcutCommand::ALL`]
    /// keeps the combination). Idempotent.
    pub fn sanitize(&mut self) {
        let mut clean: Vec<ShortcutBindings> = Vec::with_capacity(ShortcutCommand::ALL.len());
        for &command in &ShortcutCommand::ALL {
            let mut keys = match self.entries.iter().find(|entry| entry.command == command) {
                Some(entry) => entry.keys.clone(),
                None => command.default_bindings(),
            };
            keys.truncate(MAX_BINDINGS_PER_COMMAND);
            clean.push(ShortcutBindings { command, keys });
        }
        let mut seen: Vec<KeyBinding> = Vec::new();
        for entry in &mut clean {
            entry.keys.retain(|binding| {
                if seen.iter().any(|used| used.conflicts_with(binding)) {
                    false
                } else {
                    seen.push(*binding);
                    true
                }
            });
        }
        self.entries = clean;
    }

    fn entry_mut(&mut self, command: ShortcutCommand) -> &mut ShortcutBindings {
        if let Some(pos) = self
            .entries
            .iter()
            .position(|entry| entry.command == command)
        {
            return &mut self.entries[pos];
        }
        self.entries.push(ShortcutBindings {
            command,
            keys: Vec::new(),
        });
        self.entries.last_mut().expect("entry was just pushed")
    }
}

/// All user preferences. `#[serde(default)]` lets older or partial files load.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub language: LanguagePref,
    pub theme: ThemePref,
    /// User-chosen highlight colour as RGB; `None` keeps the theme default.
    #[serde(default)]
    pub highlight_rgb: Option<[u8; 3]>,
    pub reading_font: ReadingFont,
    pub system_font: Option<String>,
    /// Reading font size in logical points (12..=40, whole points).
    pub font_size: f32,
    /// Line height as a multiple of the font size (1.1..=2.0, 0.05 steps).
    pub line_height: f32,
    /// Maximum column width in logical points (400..=1000, 10-point steps).
    pub max_column_width: f32,
    /// Inner margin of the reading column in logical points (8..=64).
    pub margin: f32,
    /// Whether the table-of-contents sidebar is open.
    pub sidebar_open: bool,
    /// Width of the table-of-contents sidebar in logical points (200..=420).
    pub sidebar_width: f32,
    /// Preferred shelf cover width in logical points.
    pub cover_width: f32,
    /// Configurable keyboard shortcuts (persisted with the preferences).
    pub keyboard: KeyboardShortcuts,
    /// Stable id of the last chosen TTS voice (`<variant>/<stem>`), if any.
    #[serde(default)]
    pub voice_id: Option<String>,
    pub sentence_pause_ms: u32,
    pub line_pause_ms: u32,
    pub paragraph_pause_ms: u32,
    /// Read-aloud output volume in percent (0..=100).
    pub volume: u32,
    /// Read-aloud tempo multiplier (0.5..=2.0, 0.05 steps) without pitch change.
    #[serde(default = "default_speech_rate")]
    pub speech_rate: f32,
    /// Scroll view, single page or double page.
    #[serde(default)]
    pub reading_mode: ReadingMode,
    /// Even line edges (full justification).
    #[serde(default)]
    pub justify: bool,
    /// Break long words at syllable boundaries with a hyphen.
    #[serde(default)]
    pub hyphenation: bool,
    /// Multiplier for paragraph spacing around blocks (0.5..=2.5).
    #[serde(default = "default_paragraph_spacing")]
    pub paragraph_spacing: f32,
    /// Extra spacing between characters in points (0.0..=4.0).
    #[serde(default)]
    pub letter_spacing: f32,
    /// Continuously advance the scroll view while reading.
    #[serde(default)]
    pub auto_scroll: bool,
    /// Auto-scroll speed in logical points per second (10..=300).
    #[serde(default = "default_auto_scroll_speed")]
    pub auto_scroll_speed: f32,
    /// Continue past a chapter boundary without a separate chapter command.
    pub auto_chapter: bool,
    /// Custom reading surface background; `None` keeps the theme colour.
    #[serde(default)]
    pub reader_bg_rgb: Option<[u8; 3]>,
    /// Custom reading text colour; `None` keeps the theme colour.
    #[serde(default)]
    pub reader_text_rgb: Option<[u8; 3]>,
}

fn default_speech_rate() -> f32 {
    1.0
}

fn default_paragraph_spacing() -> f32 {
    1.0
}

fn default_auto_scroll_speed() -> f32 {
    40.0
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: LanguagePref::System,
            theme: ThemePref::System,
            highlight_rgb: None,
            reading_font: ReadingFont::Serif,
            system_font: None,
            font_size: 20.0,
            line_height: 1.5,
            max_column_width: 720.0,
            margin: 24.0,
            sidebar_open: true,
            sidebar_width: SIDEBAR_WIDTH_DEFAULT,
            cover_width: COVER_WIDTH_DEFAULT,
            keyboard: KeyboardShortcuts::default(),
            voice_id: None,
            sentence_pause_ms: 200,
            line_pause_ms: 350,
            paragraph_pause_ms: 600,
            volume: 100,
            speech_rate: 1.0,
            reading_mode: ReadingMode::Scroll,
            justify: false,
            hyphenation: false,
            paragraph_spacing: 1.0,
            letter_spacing: 0.0,
            auto_scroll: false,
            auto_scroll_speed: 40.0,
            auto_chapter: true,
            reader_bg_rgb: None,
            reader_text_rgb: None,
        }
    }
}

/// Typography, layout, reading-mode and colour preferences stored per book.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReadingProfile {
    pub reading_mode: ReadingMode,
    pub reading_font: ReadingFont,
    pub system_font: Option<String>,
    pub font_size: f32,
    pub line_height: f32,
    pub max_column_width: f32,
    pub margin: f32,
    pub justify: bool,
    pub hyphenation: bool,
    pub paragraph_spacing: f32,
    pub letter_spacing: f32,
    pub reader_bg_rgb: Option<[u8; 3]>,
    pub reader_text_rgb: Option<[u8; 3]>,
}

impl Default for ReadingProfile {
    fn default() -> Self {
        Self::from_preferences(&Preferences::default())
    }
}

impl ReadingProfile {
    pub fn from_preferences(prefs: &Preferences) -> Self {
        Self {
            reading_mode: prefs.reading_mode,
            reading_font: prefs.reading_font,
            system_font: prefs.system_font.clone(),
            font_size: prefs.font_size,
            line_height: prefs.line_height,
            max_column_width: prefs.max_column_width,
            margin: prefs.margin,
            justify: prefs.justify,
            hyphenation: prefs.hyphenation,
            paragraph_spacing: prefs.paragraph_spacing,
            letter_spacing: prefs.letter_spacing,
            reader_bg_rgb: prefs.reader_bg_rgb,
            reader_text_rgb: prefs.reader_text_rgb,
        }
    }

    /// Copy the profile values into `prefs`; global settings stay untouched.
    pub fn apply_to(&self, prefs: &mut Preferences) {
        prefs.reading_mode = self.reading_mode;
        prefs.reading_font = self.reading_font;
        prefs.system_font = self.system_font.clone();
        prefs.font_size = self.font_size;
        prefs.line_height = self.line_height;
        prefs.max_column_width = self.max_column_width;
        prefs.margin = self.margin;
        prefs.justify = self.justify;
        prefs.hyphenation = self.hyphenation;
        prefs.paragraph_spacing = self.paragraph_spacing;
        prefs.letter_spacing = self.letter_spacing;
        prefs.reader_bg_rgb = self.reader_bg_rgb;
        prefs.reader_text_rgb = self.reader_text_rgb;
    }

    /// Clamp every value into its documented range. Idempotent.
    pub fn sanitize(&mut self) {
        let mut prefs = Preferences::default();
        self.apply_to(&mut prefs);
        prefs.sanitize();
        *self = Self::from_preferences(&prefs);
    }
}

fn clamp_number(value: f32, fallback: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

impl Preferences {
    /// Clamp every value into its documented range. Idempotent and never panics.
    pub fn sanitize(&mut self) {
        let d = Self::default();
        self.font_size =
            clamp_number(self.font_size, d.font_size, FONT_SIZE_MIN, FONT_SIZE_MAX).round();
        self.line_height = (clamp_number(
            self.line_height,
            d.line_height,
            LINE_HEIGHT_MIN,
            LINE_HEIGHT_MAX,
        ) * 20.0)
            .round()
            / 20.0;
        self.max_column_width = (clamp_number(
            self.max_column_width,
            d.max_column_width,
            COLUMN_WIDTH_MIN,
            COLUMN_WIDTH_MAX,
        ) / 10.0)
            .round()
            * 10.0;
        self.margin = clamp_number(self.margin, d.margin, MARGIN_MIN, MARGIN_MAX).round();
        self.cover_width = clamp_number(
            self.cover_width,
            d.cover_width,
            COVER_WIDTH_MIN,
            COVER_WIDTH_MAX,
        )
        .round();
        self.sidebar_width = (clamp_number(
            self.sidebar_width,
            d.sidebar_width,
            SIDEBAR_WIDTH_MIN,
            SIDEBAR_WIDTH_MAX,
        ) / 10.0)
            .round()
            * 10.0;
        self.keyboard.sanitize();
        self.sentence_pause_ms = self.sentence_pause_ms.min(5000);
        self.line_pause_ms = self.line_pause_ms.min(5000);
        self.paragraph_pause_ms = self.paragraph_pause_ms.min(5000);
        self.volume = self.volume.min(100);
        self.speech_rate = (clamp_number(
            self.speech_rate,
            d.speech_rate,
            SPEECH_RATE_MIN,
            SPEECH_RATE_MAX,
        ) * 20.0)
            .round()
            / 20.0;
        self.paragraph_spacing = (clamp_number(
            self.paragraph_spacing,
            d.paragraph_spacing,
            PARAGRAPH_SPACING_MIN,
            PARAGRAPH_SPACING_MAX,
        ) * 20.0)
            .round()
            / 20.0;
        self.letter_spacing = (clamp_number(
            self.letter_spacing,
            d.letter_spacing,
            LETTER_SPACING_MIN,
            LETTER_SPACING_MAX,
        ) * 10.0)
            .round()
            / 10.0;
        self.auto_scroll_speed = clamp_number(
            self.auto_scroll_speed,
            d.auto_scroll_speed,
            AUTO_SCROLL_SPEED_MIN,
            AUTO_SCROLL_SPEED_MAX,
        )
        .round();
        self.system_font = self.system_font.take().filter(|name| {
            !name.trim().is_empty() && name.len() <= 256 && !name.contains(['\0', '/', '\\'])
        });
        if self
            .voice_id
            .as_deref()
            .is_some_and(|id| id.trim().is_empty())
        {
            self.voice_id = None;
        }
    }

    /// Sanitized copy.
    pub fn sanitized(mut self) -> Self {
        self.sanitize();
        self
    }
}

// ---------------------------------------------------------------------------
// Actions sent from the UI to the coordinator
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Return to the library/shelf view (header button and shortcut).
    Library,
    /// Open the native file chooser (handled off the UI thread).
    OpenDialog,
    /// Open a concrete file.
    OpenPath(std::path::PathBuf),
    /// Jump to a TOC or internal-link target.
    Jump(Target),
    /// Go to the previous spine chapter.
    PrevChapter,
    /// Go to the next spine chapter.
    NextChapter,
    /// Replace all preferences (already edited by the settings window).
    SetPreferences(Preferences),
    /// Restore default preferences; the reading position is kept.
    ResetPreferences,
    /// Toggle the contents sidebar.
    ToggleSidebar,
    /// Close the contents sidebar (Escape or selection in overlay mode).
    CloseSidebar,
    /// The user resized the docked sidebar.
    SetSidebarWidth(f32),
    /// Retry the last failed open.
    Retry,
    /// Remove the current notice.
    DismissNotice,
    /// Reader reported that a requested fragment was not found.
    AnchorMissing,
    /// Reader reported that a saved position was invalid and fell back to start.
    PositionReset,
    /// Settings window Escape/close request (no state change in the coordinator).
    CloseSettings,
    /// Open the in-book search dialog.
    Search,
    /// Set a bookmark at the first visible text position.
    Bookmark,
    /// Jump to the next search match.
    NextMatch,
    /// Jump to the previous search match.
    PreviousMatch,
    /// Toggle fullscreen and restore the previous window view on exit.
    ToggleFullscreen,
    /// Read aloud from the given block and character offset.
    SpeakFrom(usize, usize),
    /// Read aloud only the current text selection.
    SpeakSelection,
}

// ---------------------------------------------------------------------------
// Notices and errors
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NoticeMessage {
    Error(ReaderError),
    /// Static translation key, e.g. `notice.anchor_missing`.
    Key(&'static str),
}

/// Transient message shown by the UI. At most one is visible at a time.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub id: u64,
    pub severity: Severity,
    pub message: NoticeMessage,
    /// When set, the notice offers a retry button that sends `Action::Retry`.
    pub retry_path: Option<std::path::PathBuf>,
}

impl Notice {
    pub fn key(id: u64, severity: Severity, key: &'static str) -> Self {
        Self {
            id,
            severity,
            message: NoticeMessage::Key(key),
            retry_path: None,
        }
    }

    pub fn error(id: u64, error: ReaderError, retry_path: Option<std::path::PathBuf>) -> Self {
        Self {
            id,
            severity: Severity::Error,
            message: NoticeMessage::Error(error),
            retry_path,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    FileNotFound,
    PermissionDenied,
    Io,
    InvalidArchive,
    NotEpub,
    MissingContainer,
    MissingPackage,
    MissingSpine,
    MissingChapter,
    Xml,
    LimitExceeded,
    UnsupportedDrm,
    InvalidImage,
    SettingsSave,
    Unknown,
}

impl ErrorKind {
    /// Translation key; parameters are listed in `docs/INTERFACES.md`.
    pub fn key(self) -> &'static str {
        match self {
            Self::FileNotFound => "error.file_not_found",
            Self::PermissionDenied => "error.permission_denied",
            Self::Io => "error.io",
            Self::InvalidArchive => "error.invalid_archive",
            Self::NotEpub => "error.not_epub",
            Self::MissingContainer => "error.missing_container",
            Self::MissingPackage => "error.missing_package",
            Self::MissingSpine => "error.missing_spine",
            Self::MissingChapter => "error.missing_chapter",
            Self::Xml => "error.xml",
            Self::LimitExceeded => "error.limit_exceeded",
            Self::UnsupportedDrm => "error.unsupported_drm",
            Self::InvalidImage => "error.invalid_image",
            Self::SettingsSave => "error.settings_save",
            Self::Unknown => "error.unknown",
        }
    }
}

/// Structured error: kind plus named parameters for translation.
///
/// Parameter names in use: `path`, `detail`, `limit`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReaderError {
    pub kind: ErrorKind,
    pub params: BTreeMap<String, String>,
}

impl ReaderError {
    pub fn new(kind: ErrorKind) -> Self {
        Self {
            kind,
            params: BTreeMap::new(),
        }
    }

    pub fn with_param(mut self, key: &str, value: impl Into<String>) -> Self {
        self.params.insert(key.to_owned(), value.into());
        self
    }

    pub fn file_not_found(path: impl AsRef<Path>) -> Self {
        Self::new(ErrorKind::FileNotFound).with_param("path", path.as_ref().display().to_string())
    }

    pub fn permission_denied(path: impl AsRef<Path>) -> Self {
        Self::new(ErrorKind::PermissionDenied)
            .with_param("path", path.as_ref().display().to_string())
    }

    pub fn io(detail: impl Into<String>) -> Self {
        Self::new(ErrorKind::Io).with_param("detail", detail)
    }

    /// Map an I/O error on `path` to a structured error.
    pub fn from_io(path: impl AsRef<Path>, err: &std::io::Error) -> Self {
        match err.kind() {
            std::io::ErrorKind::NotFound => Self::file_not_found(path),
            std::io::ErrorKind::PermissionDenied => Self::permission_denied(path),
            _ => Self::io(err.to_string()),
        }
    }

    pub fn limit(limit: impl Into<String>) -> Self {
        Self::new(ErrorKind::LimitExceeded).with_param("limit", limit)
    }

    pub fn xml(detail: impl Into<String>) -> Self {
        Self::new(ErrorKind::Xml).with_param("detail", detail)
    }

    pub fn missing_chapter(path: impl Into<String>) -> Self {
        Self::new(ErrorKind::MissingChapter).with_param("path", path)
    }

    pub fn invalid_image(path: impl Into<String>) -> Self {
        Self::new(ErrorKind::InvalidImage).with_param("path", path)
    }

    pub fn unknown(detail: impl Into<String>) -> Self {
        Self::new(ErrorKind::Unknown).with_param("detail", detail)
    }
}

impl fmt::Display for ReaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.kind.key())?;
        if !self.params.is_empty() {
            write!(f, " {:?}", self.params)?;
        }
        Ok(())
    }
}

impl std::error::Error for ReaderError {}

// ---------------------------------------------------------------------------
// Href resolution (shared by EPUB indexing and XHTML parsing)
// ---------------------------------------------------------------------------

/// Result of resolving a relative reference found in an EPUB document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Href {
    /// Target inside the archive with a normalized path.
    Internal(Target),
    /// Any scheme (`http:`, `https:`, `mailto:`, `data:`, ...) or `//host`.
    /// Never fetched automatically.
    External(String),
    /// Empty or unusable reference.
    Empty,
}

fn hex_value(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Decode `%XX` escapes. Malformed escapes stay literal; invalid UTF-8 fails.
pub fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_value(bytes[i + 1]), hex_value(bytes[i + 2])) {
                out.push(hi * 16 + lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

/// Normalize an archive path: forward slashes, no leading slash, `.` removed,
/// `..` resolved; `None` if the path escapes the archive root or is empty.
pub fn normalize_archive_path(raw: &str) -> Option<String> {
    if raw.contains('\0') {
        return None;
    }
    let unified = raw.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for part in unified.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn has_uri_scheme(href: &str) -> bool {
    if let Some(pos) = href.find(':') {
        let scheme = &href[..pos];
        let mut chars = scheme.chars();
        if let Some(first) = chars.next() {
            if first.is_ascii_alphabetic()
                && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
            {
                return true;
            }
        }
    }
    false
}

/// Resolve a relative reference against the archive path of the source file.
///
/// - Fragment-only references keep the source file.
/// - Query strings are ignored.
/// - Percent escapes in the path and fragment are decoded.
/// - References with a scheme or `//host` are returned as `External`.
/// - Escaping the archive root yields `Empty`.
pub fn resolve_href(base_file: &str, href: &str) -> Href {
    let href = href.trim();
    if href.is_empty() {
        return Href::Empty;
    }
    if href.starts_with("//") || has_uri_scheme(href) {
        return Href::External(href.to_owned());
    }

    let (before_fragment, fragment_raw) = match href.split_once('#') {
        Some((before, fragment)) => (before, fragment),
        None => (href, ""),
    };
    let fragment = if fragment_raw.is_empty() {
        None
    } else {
        percent_decode(fragment_raw).filter(|f| !f.is_empty())
    };
    let path_part = before_fragment.split('?').next().unwrap_or("");

    let base = normalize_archive_path(base_file).unwrap_or_default();
    if path_part.is_empty() {
        if base.is_empty() {
            return Href::Empty;
        }
        return Href::Internal(Target {
            path: base,
            fragment,
        });
    }

    let Some(decoded) = percent_decode(path_part) else {
        return Href::Empty;
    };
    // `//host` was handled above; a single leading slash is archive-root relative.
    let combined = if decoded.starts_with('/') {
        decoded.trim_start_matches('/').to_owned()
    } else {
        match base.rsplit_once('/') {
            Some((dir, _)) if !dir.is_empty() => format!("{dir}/{decoded}"),
            _ => decoded,
        }
    };

    match normalize_archive_path(&combined) {
        Some(path) => Href::Internal(Target { path, fragment }),
        None => Href::Empty,
    }
}

/// Key of a TOC node: child indices joined with dots ("0", "0.2", "1.0.1").
pub fn toc_child_key(parent: &str, index: usize) -> String {
    if parent.is_empty() {
        index.to_string()
    } else {
        format!("{parent}.{index}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_and_nested_paths() {
        assert_eq!(
            resolve_href("OEBPS/text/ch1.xhtml", "../images/pic%201.png"),
            Href::Internal(Target::new("OEBPS/images/pic 1.png", None))
        );
        assert_eq!(
            resolve_href("OEBPS/text/ch1.xhtml", "chapter2.xhtml#satz%202"),
            Href::Internal(Target::new(
                "OEBPS/text/chapter2.xhtml",
                Some("satz 2".into())
            ))
        );
        assert_eq!(
            resolve_href("OEBPS/text/ch1.xhtml", "#note"),
            Href::Internal(Target::new("OEBPS/text/ch1.xhtml", Some("note".into())))
        );
        assert_eq!(
            resolve_href("OEBPS/text/ch1.xhtml", "./sub/../ch2.xhtml?x=1#top"),
            Href::Internal(Target::new("OEBPS/text/ch2.xhtml", Some("top".into())))
        );
        assert_eq!(
            resolve_href("ch1.xhtml", "ch2.xhtml"),
            Href::Internal(Target::new("ch2.xhtml", None))
        );
    }

    #[test]
    fn rejects_escape_and_marks_external() {
        assert_eq!(
            resolve_href("OEBPS/ch1.xhtml", "../../secret.txt"),
            Href::Empty
        );
        assert_eq!(resolve_href("OEBPS/ch1.xhtml", "../../../"), Href::Empty);
        assert_eq!(
            resolve_href("OEBPS/ch1.xhtml", "https://example.org/a.png"),
            Href::External("https://example.org/a.png".into())
        );
        assert_eq!(
            resolve_href("OEBPS/ch1.xhtml", "//cdn.example.org/a.png"),
            Href::External("//cdn.example.org/a.png".into())
        );
        assert_eq!(resolve_href("OEBPS/ch1.xhtml", ""), Href::Empty);
        assert_eq!(
            resolve_href("OEBPS/ch1.xhtml", "#"),
            Href::Internal(Target::new("OEBPS/ch1.xhtml", None))
        );
        assert_eq!(resolve_href("", "#x"), Href::Empty);
    }

    #[test]
    fn percent_decoding_and_normalization() {
        assert_eq!(percent_decode("a%20b%2Fc"), Some("a b/c".into()));
        assert_eq!(percent_decode("100%"), Some("100%".into()));
        assert_eq!(percent_decode("%66%6F%6F"), Some("foo".into()));
        assert_eq!(
            normalize_archive_path("/a/./b/../c.xhtml"),
            Some("a/c.xhtml".into())
        );
        assert_eq!(normalize_archive_path("a/../../b"), None);
        assert_eq!(normalize_archive_path(""), None);
        assert_eq!(
            normalize_archive_path("a\\b\\c.xhtml"),
            Some("a/b/c.xhtml".into())
        );
    }

    #[test]
    fn preferences_defaults_and_sanitize() {
        let d = Preferences::default();
        assert_eq!(d.volume, 100);
        assert_eq!(d.speech_rate, 1.0);
        assert_eq!(d.font_size, 20.0);
        assert_eq!(d.line_height, 1.5);
        assert_eq!(d.max_column_width, 720.0);
        assert_eq!(d.cover_width, 160.);
        assert_eq!(d.margin, 24.0);
        assert!(d.sidebar_open);
        assert_eq!(d.sidebar_width, 260.0);

        let mut p = Preferences {
            font_size: 99.0,
            line_height: 0.1,
            max_column_width: 5000.0,
            cover_width: 999.,
            margin: f32::NAN,
            sidebar_width: 10.0,
            ..Preferences::default()
        };
        p.sanitize();
        assert_eq!(p.font_size, FONT_SIZE_MAX);
        assert_eq!(p.line_height, LINE_HEIGHT_MIN);
        assert_eq!(p.max_column_width, COLUMN_WIDTH_MAX);
        assert_eq!(p.cover_width, 260.);
        assert_eq!(p.margin, 24.0);
        assert_eq!(p.sidebar_width, SIDEBAR_WIDTH_MIN);

        let mut q = Preferences {
            font_size: -3.0,
            line_height: 9.0,
            max_column_width: 1.0,
            margin: 100.0,
            sidebar_width: 9999.0,
            ..Preferences::default()
        };
        q.sanitize();
        assert_eq!(q.font_size, FONT_SIZE_MIN);
        assert_eq!(q.line_height, LINE_HEIGHT_MAX);
        assert_eq!(q.max_column_width, COLUMN_WIDTH_MIN);
        assert_eq!(q.margin, MARGIN_MAX);
        assert_eq!(q.sidebar_width, SIDEBAR_WIDTH_MAX);

        let before = q.clone();
        q.sanitize();
        assert_eq!(q, before, "sanitize must be idempotent");
    }

    #[test]
    fn highlight_and_voice_preferences_default_missing_and_roundtrip() {
        let defaults = Preferences::default();
        assert_eq!(defaults.highlight_rgb, None);
        assert_eq!(defaults.voice_id, None);

        // State written before these fields existed loads with theme defaults
        // and no selected voice.
        let legacy: Preferences = serde_json::from_str(r#"{"font_size": 24}"#).unwrap();
        assert_eq!(legacy.system_font, None);
        assert_eq!(legacy.volume, 100);
        assert_eq!(
            (
                legacy.sentence_pause_ms,
                legacy.line_pause_ms,
                legacy.paragraph_pause_ms
            ),
            (200, 350, 600)
        );
        assert_eq!(legacy.highlight_rgb, None);
        assert_eq!(legacy.voice_id, None);
        assert_eq!(legacy.speech_rate, 1.0);

        let chosen = Preferences {
            system_font: Some("Georgia".into()),
            sentence_pause_ms: 0,
            line_pause_ms: 455,
            paragraph_pause_ms: 950,
            volume: 65,
            highlight_rgb: Some([0x12, 0x34, 0x56]),
            voice_id: Some("english/alba".into()),
            speech_rate: 1.35,
            ..Preferences::default()
        };
        let json = serde_json::to_string(&chosen).unwrap();
        let loaded: Preferences = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded, chosen);

        let cleared: Preferences =
            serde_json::from_str(r#"{"highlight_rgb": null, "voice_id": null}"#).unwrap();
        assert_eq!(cleared.highlight_rgb, None);
        assert_eq!(cleared.voice_id, None);
    }

    #[test]
    fn sanitize_drops_blank_voice_id_and_keeps_highlight() {
        let mut prefs = Preferences {
            system_font: Some("../not-a-family".into()),
            sentence_pause_ms: u32::MAX,
            volume: 101,
            highlight_rgb: Some([0, 0, 0]),
            voice_id: Some("   ".into()),
            ..Preferences::default()
        };
        prefs.sanitize();
        assert!(prefs.system_font.is_none());
        assert_eq!(prefs.sentence_pause_ms, 5000);
        assert_eq!(prefs.volume, 100);
        assert_eq!(prefs.speech_rate, 1.0, "missing/non-finite rate falls back");
        assert_eq!(prefs.highlight_rgb, Some([0, 0, 0]));
        assert_eq!(prefs.voice_id, None);

        prefs.voice_id = Some("german/juergen".into());
        prefs.speech_rate = 9.0;
        prefs.sanitize();
        assert_eq!(prefs.voice_id.as_deref(), Some("german/juergen"));
        assert_eq!(prefs.speech_rate, SPEECH_RATE_MAX);
        prefs.speech_rate = 0.1;
        prefs.sanitize();
        assert_eq!(prefs.speech_rate, SPEECH_RATE_MIN);
        prefs.speech_rate = 1.234;
        prefs.sanitize();
        assert_eq!(prefs.speech_rate, 1.25, "rounded to 0.05 steps");
        prefs.speech_rate = f32::NAN;
        prefs.sanitize();
        assert_eq!(prefs.speech_rate, 1.0);
        let before = prefs.clone();
        prefs.sanitize();
        assert_eq!(prefs, before, "sanitize must be idempotent");
    }

    #[test]
    fn preferences_json_defaults_missing_fields() {
        let p: Preferences = serde_json::from_str(r#"{"font_size": 30}"#).unwrap();
        assert_eq!(p.font_size, 30.0);
        assert_eq!(p.line_height, 1.5);
        assert_eq!(p.theme, ThemePref::System);

        let bad: Preferences = serde_json::from_str(r#"{"font_size": 30, "unknown": 1}"#).unwrap();
        assert_eq!(bad.font_size, 30.0);
    }

    #[test]
    fn toc_keys() {
        assert_eq!(toc_child_key("", 0), "0");
        assert_eq!(toc_child_key("0", 2), "0.2");
        assert_eq!(toc_child_key("1.0", 1), "1.0.1");
    }

    #[test]
    fn error_constructors_and_keys() {
        let e = ReaderError::from_io(
            "x.epub",
            &std::io::Error::new(std::io::ErrorKind::NotFound, "missing"),
        );
        assert_eq!(e.kind, ErrorKind::FileNotFound);
        assert_eq!(e.params.get("path").map(String::as_str), Some("x.epub"));
        assert_eq!(ErrorKind::LimitExceeded.key(), "error.limit_exceeded");
        assert_eq!(ErrorKind::UnsupportedDrm.key(), "error.unsupported_drm");
    }

    #[test]
    fn shortcut_defaults_keep_the_legacy_shortcuts_and_do_not_conflict() {
        let kb = KeyboardShortcuts::default();
        assert_eq!(
            kb.keys_for(ShortcutCommand::OpenFile),
            &[KeyBinding::ctrl(BindingKey::O)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::ToggleContents),
            &[KeyBinding::ctrl(BindingKey::T)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::ZoomIn),
            &[
                KeyBinding::ctrl(BindingKey::Plus),
                KeyBinding::ctrl(BindingKey::Equals)
            ]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::ZoomOut),
            &[KeyBinding::ctrl(BindingKey::Minus)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::PrevChapter),
            &[KeyBinding::alt(BindingKey::ArrowLeft)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::NextChapter),
            &[KeyBinding::alt(BindingKey::ArrowRight)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::LineUp),
            &[KeyBinding::new(BindingKey::ArrowUp)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::LineDown),
            &[KeyBinding::new(BindingKey::ArrowDown)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::PageUp),
            &[KeyBinding::new(BindingKey::PageUp)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::PageDown),
            &[KeyBinding::new(BindingKey::PageDown)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::Library),
            &[KeyBinding::ctrl(BindingKey::L)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::Search),
            &[KeyBinding::ctrl(BindingKey::F)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::Bookmark),
            &[KeyBinding::ctrl(BindingKey::B)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::NextMatch),
            &[KeyBinding::new(BindingKey::F3)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::PreviousMatch),
            &[KeyBinding::shift(BindingKey::F3)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::ToggleFullscreen),
            &[KeyBinding::new(BindingKey::F11)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::GoTo),
            &[KeyBinding::ctrl(BindingKey::G)]
        );
        // Alt+Left/Right stay chapter shortcuts, so history uses Alt+Shift.
        assert_eq!(
            kb.keys_for(ShortcutCommand::Back),
            &[KeyBinding::alt_shift(BindingKey::ArrowLeft)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::Forward),
            &[KeyBinding::alt_shift(BindingKey::ArrowRight)]
        );

        // No default binding claims the same key presses twice.
        let mut all = Vec::new();
        for command in ShortcutCommand::ALL {
            for binding in kb.keys_for(command) {
                assert!(
                    !all.iter()
                        .any(|used: &KeyBinding| used.conflicts_with(binding)),
                    "{command:?} conflicts via {}",
                    binding.label()
                );
                all.push(*binding);
            }
        }
        assert_eq!(kb, KeyboardShortcuts::with_defaults());
    }

    #[test]
    fn shortcut_assign_reports_conflicts_and_remove_unbinds() {
        let mut kb = KeyboardShortcuts::default();
        // Rebinding PageDown to Space works.
        assert_eq!(
            kb.assign(
                ShortcutCommand::PageDown,
                0,
                KeyBinding::new(BindingKey::Space)
            ),
            Ok(())
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::PageDown),
            &[KeyBinding::new(BindingKey::Space)]
        );
        // Ctrl+O is owned by OpenFile.
        assert_eq!(
            kb.assign(
                ShortcutCommand::PageDown,
                0,
                KeyBinding::ctrl(BindingKey::O)
            ),
            Err(ShortcutCommand::OpenFile)
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::PageDown),
            &[KeyBinding::new(BindingKey::Space)],
            "conflicting assignment must not change anything"
        );
        // Shift distinguishes bindings: F3 and Shift+F3 coexist, identical
        // combinations still conflict.
        assert!(
            KeyBinding::ctrl(BindingKey::Equals).conflicts_with(&KeyBinding {
                key: BindingKey::Equals,
                ctrl: true,
                alt: false,
                shift: false,
            })
        );
        assert!(
            !KeyBinding::ctrl(BindingKey::Equals).conflicts_with(&KeyBinding {
                key: BindingKey::Equals,
                ctrl: true,
                alt: false,
                shift: true,
            })
        );
        assert!(!KeyBinding::new(BindingKey::F3).conflicts_with(&KeyBinding::shift(BindingKey::F3)));
        assert!(
            KeyBinding::shift(BindingKey::F3).conflicts_with(&KeyBinding::shift(BindingKey::F3))
        );
        assert!(!KeyBinding::ctrl(BindingKey::O).conflicts_with(&KeyBinding::alt(BindingKey::O)));
        // Clearing a slot shrinks the list; removing past the end is a no-op.
        kb.remove(ShortcutCommand::ZoomIn, 0);
        assert_eq!(
            kb.keys_for(ShortcutCommand::ZoomIn),
            &[KeyBinding::ctrl(BindingKey::Equals)]
        );
        kb.remove(ShortcutCommand::ZoomIn, 5);
        assert_eq!(kb.keys_for(ShortcutCommand::ZoomIn).len(), 1);
        kb.remove(ShortcutCommand::ZoomIn, 0);
        assert!(kb.keys_for(ShortcutCommand::ZoomIn).is_empty());
        // Adding a second binding appends.
        assert_eq!(
            kb.assign(
                ShortcutCommand::ZoomIn,
                0,
                KeyBinding::ctrl(BindingKey::Equals)
            ),
            Ok(())
        );
        assert_eq!(
            kb.assign(
                ShortcutCommand::ZoomIn,
                1,
                KeyBinding::ctrl(BindingKey::Plus)
            ),
            Ok(())
        );
        assert_eq!(kb.keys_for(ShortcutCommand::ZoomIn).len(), 2);
    }

    #[test]
    fn shortcut_sanitize_restores_missing_defaults_and_drops_duplicates() {
        let mut kb = KeyboardShortcuts {
            entries: vec![
                ShortcutBindings {
                    command: ShortcutCommand::OpenFile,
                    keys: vec![KeyBinding::ctrl(BindingKey::K)],
                },
                ShortcutBindings {
                    command: ShortcutCommand::ToggleContents,
                    keys: vec![
                        KeyBinding::ctrl(BindingKey::K),
                        KeyBinding::ctrl(BindingKey::K),
                    ],
                },
                ShortcutBindings {
                    command: ShortcutCommand::PageDown,
                    keys: Vec::new(),
                },
            ],
        };
        kb.sanitize();
        assert_eq!(kb.entries.len(), ShortcutCommand::ALL.len());
        assert_eq!(
            kb.keys_for(ShortcutCommand::OpenFile),
            &[KeyBinding::ctrl(BindingKey::K)]
        );
        // ToggleContents' duplicate Ctrl+K was dropped; it stays unbound.
        assert!(kb.keys_for(ShortcutCommand::ToggleContents).is_empty());
        // Present-but-empty means intentionally unbound (not replaced by default).
        assert!(kb.keys_for(ShortcutCommand::PageDown).is_empty());
        // Missing commands got their defaults back.
        assert_eq!(
            kb.keys_for(ShortcutCommand::Library),
            &[KeyBinding::ctrl(BindingKey::L)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::ZoomIn),
            &[
                KeyBinding::ctrl(BindingKey::Plus),
                KeyBinding::ctrl(BindingKey::Equals)
            ]
        );
        // Canonical order and idempotence.
        let order: Vec<ShortcutCommand> = kb.entries.iter().map(|e| e.command).collect();
        assert_eq!(order, ShortcutCommand::ALL.to_vec());
        let before = kb.clone();
        kb.sanitize();
        assert_eq!(kb, before);
    }

    #[test]
    fn update_from_0_5_keeps_custom_bindings_and_adds_new_defaults() {
        // A 0.5 state: only the old commands, custom bindings, one unbound command.
        let old = r#"{"keyboard": {"entries": [
            {"command": "OpenFile", "keys": [{"key": "K", "ctrl": true}]},
            {"command": "ToggleContents", "keys": [{"key": "F", "ctrl": true}]},
            {"command": "PageDown", "keys": []}
        ]}}"#;
        let mut prefs: Preferences = serde_json::from_str(old).unwrap();
        prefs.sanitize();

        // Existing choices survive the update.
        assert_eq!(
            prefs.keyboard.keys_for(ShortcutCommand::OpenFile),
            &[KeyBinding::ctrl(BindingKey::K)]
        );
        assert_eq!(
            prefs.keyboard.keys_for(ShortcutCommand::ToggleContents),
            &[KeyBinding::ctrl(BindingKey::F)]
        );
        assert!(prefs
            .keyboard
            .keys_for(ShortcutCommand::PageDown)
            .is_empty());
        // A new default that the user already occupied stays free; the old
        // command keeps Ctrl+F.
        assert!(prefs.keyboard.keys_for(ShortcutCommand::Search).is_empty());
        // All other new commands get their factory bindings.
        assert_eq!(
            prefs.keyboard.keys_for(ShortcutCommand::Bookmark),
            &[KeyBinding::ctrl(BindingKey::B)]
        );
        assert_eq!(
            prefs.keyboard.keys_for(ShortcutCommand::NextMatch),
            &[KeyBinding::new(BindingKey::F3)]
        );
        assert_eq!(
            prefs.keyboard.keys_for(ShortcutCommand::PreviousMatch),
            &[KeyBinding::shift(BindingKey::F3)]
        );
        assert_eq!(
            prefs.keyboard.keys_for(ShortcutCommand::ToggleFullscreen),
            &[KeyBinding::new(BindingKey::F11)]
        );
        // Missing old commands fall back to their defaults.
        assert_eq!(
            prefs.keyboard.keys_for(ShortcutCommand::Library),
            &[KeyBinding::ctrl(BindingKey::L)]
        );
        assert_eq!(prefs.keyboard.entries.len(), ShortcutCommand::ALL.len());
    }

    #[test]
    fn keyboard_shortcuts_persist_with_preferences() {
        let mut prefs = Preferences::default();
        assert_eq!(
            prefs.keyboard.assign(
                ShortcutCommand::PageDown,
                0,
                KeyBinding::new(BindingKey::Space)
            ),
            Ok(())
        );
        let json = serde_json::to_string(&prefs).unwrap();
        let loaded: Preferences = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded, prefs);
        assert_eq!(
            loaded.keyboard.keys_for(ShortcutCommand::PageDown),
            &[KeyBinding::new(BindingKey::Space)]
        );

        // Older state files without `keyboard` load with the factory bindings.
        let legacy: Preferences = serde_json::from_str(r#"{"font_size": 30}"#).unwrap();
        assert_eq!(legacy.keyboard, KeyboardShortcuts::default());
        // Partial keyboard entries are completed by sanitize.
        let mut partial: Preferences = serde_json::from_str(
            r#"{"keyboard": {"entries": [{"command": "OpenFile", "keys": [{"key": "K", "ctrl": true}]}]}}"#,
        )
        .unwrap();
        partial.sanitize();
        assert_eq!(
            partial.keyboard.keys_for(ShortcutCommand::OpenFile),
            &[KeyBinding::ctrl(BindingKey::K)]
        );
        assert_eq!(
            partial.keyboard.keys_for(ShortcutCommand::PageDown),
            &[KeyBinding::new(BindingKey::PageDown)]
        );
    }

    #[test]
    fn oled_theme_preference_serializes_and_defaults_stay_system() {
        let prefs = Preferences::default();
        assert_eq!(prefs.theme, ThemePref::System);
        let json = serde_json::to_string(&Preferences {
            theme: ThemePref::Oled,
            ..Preferences::default()
        })
        .unwrap();
        let loaded: Preferences = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.theme, ThemePref::Oled);
        let legacy: Preferences = serde_json::from_str(r#"{"theme": "Dark"}"#).unwrap();
        assert_eq!(legacy.theme, ThemePref::Dark);
    }

    #[test]
    fn typography_reading_mode_and_color_preferences_default_and_clamp() {
        let defaults = Preferences::default();
        assert_eq!(defaults.reading_mode, ReadingMode::Scroll);
        assert!(!defaults.justify);
        assert!(!defaults.hyphenation);
        assert_eq!(defaults.paragraph_spacing, 1.0);
        assert_eq!(defaults.letter_spacing, 0.0);
        assert!(!defaults.auto_scroll);
        assert_eq!(defaults.auto_scroll_speed, 40.0);
        assert_eq!(defaults.reader_bg_rgb, None);
        assert_eq!(defaults.reader_text_rgb, None);

        // Older files without the new fields load with these defaults.
        let legacy: Preferences = serde_json::from_str(r#"{"font_size": 24}"#).unwrap();
        assert_eq!(legacy.reading_mode, ReadingMode::Scroll);
        assert_eq!(legacy.paragraph_spacing, 1.0);
        assert_eq!(legacy.auto_scroll_speed, 40.0);
        assert_eq!(legacy.reader_bg_rgb, None);

        let mut prefs = Preferences {
            reading_mode: ReadingMode::DoublePage,
            justify: true,
            hyphenation: true,
            paragraph_spacing: 99.0,
            letter_spacing: -2.0,
            auto_scroll: true,
            auto_scroll_speed: 9999.0,
            reader_bg_rgb: Some([0xF4, 0xEC, 0xD8]),
            reader_text_rgb: Some([0x3B, 0x30, 0x24]),
            ..Preferences::default()
        };
        prefs.sanitize();
        assert_eq!(prefs.reading_mode, ReadingMode::DoublePage);
        assert_eq!(prefs.paragraph_spacing, PARAGRAPH_SPACING_MAX);
        assert_eq!(prefs.letter_spacing, LETTER_SPACING_MIN);
        assert_eq!(prefs.auto_scroll_speed, AUTO_SCROLL_SPEED_MAX);
        assert_eq!(prefs.reader_bg_rgb, Some([0xF4, 0xEC, 0xD8]));
        let before = prefs.clone();
        prefs.sanitize();
        assert_eq!(prefs, before, "sanitize must be idempotent");

        let low = Preferences {
            paragraph_spacing: 0.0,
            letter_spacing: 0.14,
            auto_scroll_speed: -5.0,
            ..Preferences::default()
        }
        .sanitized();
        assert_eq!(low.paragraph_spacing, PARAGRAPH_SPACING_MIN);
        assert_eq!(low.letter_spacing, 0.1);
        assert_eq!(low.auto_scroll_speed, AUTO_SCROLL_SPEED_MIN);

        // Sepia and reading mode round-trip through JSON.
        let json = serde_json::to_string(&Preferences {
            theme: ThemePref::Sepia,
            reading_mode: ReadingMode::SinglePage,
            ..Preferences::default()
        })
        .unwrap();
        let loaded: Preferences = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.theme, ThemePref::Sepia);
        assert_eq!(loaded.reading_mode, ReadingMode::SinglePage);
    }

    #[test]
    fn reading_profile_copies_and_applies_only_reading_preferences() {
        let mut prefs = Preferences::default();
        let profile = ReadingProfile {
            reading_mode: ReadingMode::SinglePage,
            font_size: 28.0,
            justify: true,
            hyphenation: true,
            paragraph_spacing: 1.6,
            letter_spacing: 0.8,
            reader_bg_rgb: Some([0x10, 0x14, 0x18]),
            reader_text_rgb: Some([0xE0, 0xC0, 0x80]),
            ..ReadingProfile::default()
        };
        let mut sanitized = profile.clone();
        sanitized.sanitize();
        assert_eq!(sanitized, profile);
        profile.apply_to(&mut prefs);
        assert_eq!(prefs.reading_mode, ReadingMode::SinglePage);
        assert_eq!(prefs.font_size, 28.0);
        assert!(prefs.justify && prefs.hyphenation);
        assert_eq!(prefs.paragraph_spacing, 1.6);
        assert_eq!(prefs.letter_spacing, 0.8);
        assert_eq!(prefs.reader_bg_rgb, Some([0x10, 0x14, 0x18]));
        assert_eq!(prefs.reader_text_rgb, Some([0xE0, 0xC0, 0x80]));
        // Global preferences stay untouched.
        assert_eq!(prefs.language, LanguagePref::System);
        assert_eq!(prefs.theme, ThemePref::System);
        assert_eq!(prefs.volume, 100);
        assert!(!prefs.auto_scroll);

        let mut bad = ReadingProfile {
            font_size: 999.0,
            paragraph_spacing: f32::NAN,
            letter_spacing: 99.0,
            system_font: Some("  ".into()),
            ..ReadingProfile::default()
        };
        bad.sanitize();
        assert_eq!(bad.font_size, FONT_SIZE_MAX);
        assert_eq!(bad.paragraph_spacing, 1.0);
        assert_eq!(bad.letter_spacing, LETTER_SPACING_MAX);
        assert_eq!(bad.system_font, None);

        let back = ReadingProfile::from_preferences(&Preferences::default());
        assert_eq!(back, ReadingProfile::default());
        let before = prefs.clone();
        let again = ReadingProfile::from_preferences(&prefs);
        again.apply_to(&mut prefs);
        assert_eq!(prefs, before);
    }

    #[test]
    fn update_from_0_8_keeps_keyboard_and_adds_navigation_defaults() {
        // A 0.8 state: all old commands present with one custom binding and
        // one command deliberately unbound, no GoTo/Back/Forward entries.
        let mut kb = KeyboardShortcuts::with_defaults();
        kb.entries.retain(|entry| {
            !matches!(
                entry.command,
                ShortcutCommand::GoTo | ShortcutCommand::Back | ShortcutCommand::Forward
            )
        });
        kb.assign(
            ShortcutCommand::OpenFile,
            0,
            KeyBinding::ctrl(BindingKey::K),
        )
        .unwrap();
        kb.remove(ShortcutCommand::PageDown, 0);
        kb.sanitize();
        assert_eq!(
            kb.keys_for(ShortcutCommand::OpenFile),
            &[KeyBinding::ctrl(BindingKey::K)]
        );
        assert!(kb.keys_for(ShortcutCommand::PageDown).is_empty());
        assert_eq!(
            kb.keys_for(ShortcutCommand::PrevChapter),
            &[KeyBinding::alt(BindingKey::ArrowLeft)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::NextChapter),
            &[KeyBinding::alt(BindingKey::ArrowRight)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::GoTo),
            &[KeyBinding::ctrl(BindingKey::G)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::Back),
            &[KeyBinding::alt_shift(BindingKey::ArrowLeft)]
        );
        assert_eq!(
            kb.keys_for(ShortcutCommand::Forward),
            &[KeyBinding::alt_shift(BindingKey::ArrowRight)]
        );
        assert_eq!(kb.entries.len(), ShortcutCommand::ALL.len());

        // A user who already occupied Ctrl+G keeps it; GoTo stays unbound.
        let mut occupied = KeyboardShortcuts::with_defaults();
        occupied.remove(ShortcutCommand::GoTo, 0);
        assert_eq!(
            occupied.assign(ShortcutCommand::Search, 0, KeyBinding::ctrl(BindingKey::G)),
            Ok(())
        );
        occupied.sanitize();
        assert_eq!(
            occupied.keys_for(ShortcutCommand::Search),
            &[KeyBinding::ctrl(BindingKey::G)]
        );
        assert!(occupied.keys_for(ShortcutCommand::GoTo).is_empty());
    }
}
