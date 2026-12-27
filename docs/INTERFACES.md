# e-reader — coordinator contract (v1)

Read this before starting. It fixes file ownership, public APIs, i18n keys and
the egui 0.38 API quirks. The compiling skeleton in `src/` already uses these
signatures. **Do not edit files outside your ownership.** If an interface is
missing, work against the documented signature, and report the needed change
(input/output example) in your final message instead of editing shared files.

## Ownership

| Owner | Files |
|---|---|
| Coordinator | `Cargo.toml`, `Cargo.lock`, `build.rs`, `src/main.rs`, `src/lib.rs`, `src/app.rs`, `src/model.rs`, `src/sample.rs`, `assets/icon/`, `docs/INTERFACES.md`, this file |
| Subagent 1 (EPUB) | `src/epub/**` |
| Subagent 2 (Reader) | `src/reader/**`, `assets/fonts/**` |
| Subagent 3 (UI) | `src/ui/**` |
| Subagent 4 (Platform/Settings) | `src/platform/**`, `src/settings/**`, `assets/i18n/**` |
| Subagent 5 (QA/Delivery) | `tests/**`, `packaging/**`, `docs/**` (except `docs/INTERFACES.md`), `.github/workflows/**` |

Rules:

- Only edit files you own. Do not change dependency versions (coordinator owns
  `Cargo.toml`/`Cargo.lock`). No new dependencies.
- Format only your own files: `rustfmt --edition 2021 <your files>` (avoid
  `cargo fmt --all` while others are working).
- `cargo check`, `cargo test` and `cargo clippy --all-targets -- -D warnings`
  must pass for your code at the end. Clippy runs with `-D warnings`; no
  `#[allow]` for real problems (tests may use targeted allows if unavoidable).
- Never run network requests in the app. External images/links are text only.
- Do not remove working error handling or validation from the stubs.
- The user-facing app name is exactly `e-reader`.

## Toolchain / versions (verified by coordinator probe)

- Rust 1.99.1, Windows 10 x64, MSVC. eframe/egui **0.38.1**, zip 9.10.1,
  quick-xml 0.43.0, image 0.25.10 (png+jpeg), rfd 0.18.0, serde/serde_json,
  sha2 0.10, windows-sys 0.101.0, winresource 0.1.34.
- A probe (system theme via `ctx.input(|i| i.raw.system_theme)`, font family
  switching, manual `ScrollArea::vertical_scroll_offset`, window icon, custom
  `App::ui`) compiled and ran on this machine.

## egui/eframe 0.38 API notes (important — differs from older examples)

- `eframe::App` has **`fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame)`**
  (no `update`). `ui` is the root `Ui`. `on_exit(&mut self, _gl: Option<&glow::Context>)`.
- Panels are unified: `egui::Panel::top("id").show(ui, |ui| ...)`,
  `egui::Panel::left("id").show(ui, |ui| ...)`, `egui::CentralPanel::default().show(ui, |ui| ...)`.
  `TopBottomPanel`/`SidePanel` do **not** exist in 0.38. Panels take `&mut Ui`.
- `egui::Window::new(...).open(&mut bool).show(ui.ctx(), |ui| ...)` and
  `egui::Area::new(egui::Id::unique("...")).show(ui.ctx(), ...)` still take `&Context`.
- Layout: `ui.fonts_mut(|f| f.layout_job(job))`; `TextFormat` uses `italics`
  (not `italic`); `Galley::rows: Vec<PlacedRow>`; `PlacedRow::rect()`,
  `Row::glyphs`, `Row::char_count_excluding_newline()`.
- Dropped files: `ui.ctx().input(|i| i.raw.dropped_files.clone())` yields
  `Vec<Arc<dyn DroppedFile + Send + Sync>>`; path via `file.path()` (`&Path`);
  `hovered_files: Vec<HoveredFile>` with `.path: Option<PathBuf>`.
- Screen size in logical points: `ui.ctx().content_rect().width()`.
- Focused: `ui.ctx().input(|i| i.focused)`; system theme event:
  `ui.ctx().input(|i| i.raw.system_theme)` → `Option<egui::Theme>`.
- Prefer `egui::Id::unique("...")` (not deprecated `Id::new`).

## Shared model (`src/model.rs`, coordinator-owned)

Already implemented, read it. Highlights:

- `Target { path, fragment }`, `TocNode { label, target, children }`,
  `ChapterRef { path, title }`, `BookIndex { id, title, chapters, toc }`,
  `ChapterSource { path, xhtml }`, `Resource { path, media_type, data }`,
  `ReadingPosition { book_id, chapter, block, char_offset }`.
- `Preferences` (+ `LanguagePref`, `Language`, `ThemePref`, `ThemeMode`,
  `ReadingFont`) with defaults: language System, theme System, Serif, 20,
  1.5, 720, 24, sidebar open, width 260; `Preferences::sanitize()` clamps.
  Limits: font 12–40, line 1.1–2.0, column 400–1000, margin 8–64, sidebar
  200–420. `MIN_TEXT_WIDTH_WITH_SIDEBAR = 420.0`.
- `Action` variants: `OpenDialog, OpenPath(PathBuf), Jump(Target),
  PrevChapter, NextChapter, SetPreferences(Preferences), ResetPreferences,
  ToggleSidebar, CloseSidebar, SetSidebarWidth(f32), Retry, DismissNotice,
  AnchorMissing, PositionReset, CloseSettings`.
- `Notice { id, severity, message: NoticeMessage::{Error(ReaderError), Key(&'static str)}, retry_path: Option<PathBuf> }`.
- `ReaderError { kind: ErrorKind, params: BTreeMap<String,String> }`.
  `ErrorKind::key()` → `error.<snake_case>`; params used: `path`, `detail`,
  `limit`. Helpers: `ReaderError::from_io(path, &io_err)`, `file_not_found`,
  `permission_denied`, `io`, `limit`, `xml`, `missing_chapter`,
  `invalid_image`, `unknown`, `with_param`.
- `Href::{Internal(Target), External(String), Empty}` and
  `resolve_href(base_file, href) -> Href`, `normalize_archive_path`,
  `percent_decode` — use these for TOC/NCX/nav resolution, chapter paths,
  image `src` and link `href` resolution. Do not reimplement path logic.
- `toc_child_key(parent, index)` gives the UI/active-TOC key convention
  (`"0"`, `"0.2"`).
- `src/sample.rs`: `sample::sample_book() -> SampleBook { index, chapters,
  resources }` — shared in-memory book (2 chapters, nested TOC, fragments,
  formatting, local + missing + external image).

## Module APIs (fixed; stubs show exact signatures)

### Subagent 1 — `src/epub/` (EPUB 2 + 3 indexing and archive access)

```rust
pub struct EpubBook { /* Clone + Send + Sync */ }
impl EpubBook {
    pub fn open(path: &Path) -> Result<Self, ReaderError>;
    pub fn open_bytes(bytes: Vec<u8>) -> Result<Self, ReaderError>;
    pub fn index(&self) -> &BookIndex;
    pub fn chapter(&self, path: &str) -> Result<ChapterSource, ReaderError>;
    pub fn resource(&self, path: &str) -> Result<Resource, ReaderError>;
}
```

Requirements:
- ZIP access off the UI thread (the coordinator calls these methods only from
  worker threads). `EpubBook` must be `Clone + Send + Sync`; reopening the
  archive per call is fine (store `Arc<[u8]>` + index).
- Determine the package file via `META-INF/container.xml`; parse OPF metadata
  (`dc:title`, `dc:identifier` optional), manifest and spine (linear items; skip
  non-XHTML media types and missing/escape paths). Empty spine →
  `ErrorKind::MissingSpine`. Title fallback: "Untitled" (never empty).
- Book id: hex SHA-256 of the complete file bytes (`sha2` crate).
- TOC: EPUB 3 nav document (manifest item with `properties` containing `nav`;
  nav element with `epub:type="toc"`), else EPUB 2 / fallback NCX
  (`application/x-dtbncx+xml` or spine `toc` attribute). Keep hierarchy and
  fragments; labels are original text with whitespace collapsed. If neither
  yields a usable entry with a target: `toc = None`. A TOC pointing to a
  non-spine path may stay (coordinator falls back to chapter start).
- If `META-INF/encryption.xml` exists → `ErrorKind::UnsupportedDrm`. Reject
  encrypted ZIP entries as `UnsupportedDrm` too.
- Limits (typed `ErrorKind::LimitExceeded` with `limit` param): max ZIP entries
  (e.g. 4096), max single entry uncompressed bytes (e.g. 32 MiB), max total
  uncompressed bytes actually read/extracted (e.g. 128 MiB), max XML nesting
  depth (e.g. 100). Check declared entry sizes before allocation AND enforce
  with a `Read::take(limit + 1)` while reading (zip bomb protection). Reject
  absolute paths / `..` traversal; only access paths inside the archive
  (no filesystem access ever). External DTDs/entities are never fetched;
  quick-xml does not resolve external entities — keep it that way. Scripts in
  books are never executed (irrelevant here, just text).
- Malformed container/OPF/XML → `Xml`/`InvalidArchive`/`NotEpub`/
  `MissingContainer`/`MissingPackage` as appropriate; a non-ZIP file →
  `NotEpub` (or `InvalidArchive` if it looks like a broken ZIP); I/O errors via
  `ReaderError::from_io(path, &e)`.
- `chapter(path)`: normalized path; missing entry → `ReaderError::missing_chapter(path)`;
  decode XHTML as UTF-8 (if the XML declares another encoding, handle it
  gracefully: UTF-8 lossy or quick-xml encoding feature is not enabled —
  document limitation; most EPUBs are UTF-8). Return the raw XHTML string.
- `resource(path)`: find the entry; `InvalidImage` if missing; media type from
  manifest or guess by extension (png/jpeg). Enforce entry size limit.
- Unit tests in `src/epub/` for nested paths, missing TOC, broken archives,
  traversal, limits (small test limits can be parameterised internally).
- Integration fixtures appear in `tests/fixtures/` (Subagent 5):
  `epub2_nested.epub`, `epub3_two_ids.epub`, `no_toc.epub`, `corrupt.epub`,
  `missing_chapter.epub`, `invalid_image.epub`, `missing_container.epub`.

### Subagent 2 — `src/reader/`, `assets/fonts/` (XHTML → blocks → layout)

Fonts are already in `assets/fonts/`: `NotoSerif-{Regular,Bold,Italic,BoldItalic}.ttf`,
`NotoSans-{Regular,Bold,Italic,BoldItalic}.ttf`, `OFL.txt`. Install all eight
as separate named families (e.g. `reading-serif`, `reading-serif-bold`,
`reading-serif-italic`, `reading-serif-bold-italic`, and sans equivalents) so
bold/italic runs and headings use real faces. UI text (egui default style) is
not affected by `prefs.font_size`.

Public API (currently in `src/reader/mod.rs` stub; keep all names/signatures):

```rust
pub enum LinkTarget { Internal(Target), External(String) }
pub struct Run { pub text: String, pub bold: bool, pub italic: bool, pub link: Option<LinkTarget> }
pub struct ImageBlock { pub src: Option<String>, pub alt: String }
pub enum BlockKind { Heading(u8), Paragraph, ListItem { ordered: bool, depth: u8 }, Quote, Image }
pub struct Block { pub kind: BlockKind, pub runs: Vec<Run>, pub image: Option<ImageBlock>, pub plain_text: String }
pub struct Anchor { pub block: usize, pub char_offset: usize }
pub struct ParsedChapter { pub blocks: Vec<Block>, pub anchors: BTreeMap<String, Anchor> }
impl ParsedChapter { pub fn anchor(&self, fragment: &str) -> Option<Anchor>; }
pub fn parse_chapter(source: &ChapterSource) -> ParsedChapter;

pub mod fonts {
    pub fn install(ctx: &egui::Context);
    pub fn family(font: ReadingFont) -> FontFamily;
}

pub type ImagePayload = HashMap<String, Result<Vec<u8>, ReaderError>>; // key = archive path
pub enum StartPosition { ChapterStart, Saved { block: usize, char_offset: usize }, Target { fragment: Option<String> } }
pub struct ReaderOutput { pub link_clicked: Option<Target>, pub prev_clicked: bool, pub next_clicked: bool, pub anchor_missing: bool, pub position_reset: bool }
pub struct ReaderTexts { pub next_chapter: String, pub prev_chapter: String, pub end_of_book: String, pub image_unavailable: String }

pub struct ReaderView { ... }
impl ReaderView {
    pub fn new() -> Self;
    pub fn clear(&mut self);
    pub fn is_loaded(&self) -> bool;
    pub fn chapter_path(&self) -> Option<&str>;
    pub fn set_chapter(&mut self, book_id: &str, chapter_path: &str, parsed: ParsedChapter, images: ImagePayload, start: StartPosition);
    pub fn anchor(&self, fragment: &str) -> Option<Anchor>; // anchor in current chapter for active TOC
    pub fn show(&mut self, ui: &mut egui::Ui, prefs: &Preferences, palette: &Palette, texts: &ReaderTexts, has_prev: bool, has_next: bool, input_enabled: bool) -> ReaderOutput;
    pub fn current_position(&self) -> Option<ReadingPosition>; // first visible text location
    pub fn visible_anchor(&self) -> Option<(usize, usize)>;
    pub fn visible_text(&self, max_chars: usize) -> String; // for tests
}
```

Parsing requirements (`parse_chapter`, never panics):
- XHTML → blocks: headings `h1`–`h6` (level clamped 1–6), paragraphs, emphasis
  (`em/i`, `strong/b`, `u`/`s` may be plain), lists (`ul/ol/li`, nested depth),
  blockquotes, internal links (`<a href>` resolved via
  `crate::model::resolve_href(chapter_path, href)`; internal → `LinkTarget::Internal`,
  external → `LinkTarget::External`, never fetched), images (`<img src alt>`:
  local → `ImageBlock.src = Some(normalized path)`, external/data/etc. → `src = None`
  with alt text preserved), `<br>` line break inside a block, code/pre readable.
- Unknown elements keep their readable text. Capture `id` (and HTML `<a name>`)
  on any element as an anchor, including inside paragraphs; nested block
  elements inside unknown containers must keep reading order. Ignore
  `<head>`, `<script>`, `<style>`, `<title>` content (scripts/styles not shown).
- `Block.plain_text`: runs concatenated, whitespace collapsed (any Unicode
  whitespace run → one space, trimmed). Write your own normalizer; anchors
  inside blocks must use char offsets (Unicode scalar values) into this
  normalized text of the final block. Anchors on block-level ids point to
  `(block_idx, 0)` (or the char offset where text starts). If an id sits on an
  element containing whole blocks (e.g. `<div id="x"><h2>..</h2><p>..`), map
  it to the first block produced inside (offset 0).
- Entities: quick-xml only knows XML entities; add a fallback table for common
  HTML named entities (`nbsp`, `mdash`, `ndash`, `hellip`, `rsquo`, `lsquo`,
  `ldquo`, `rdquo`, `eacute`, `egrave`, `agrave`, `ccedil`, `uuml`, `ouml`,
  `auml`, `szlig`, `amp`, `lt`, `gt`, `quot`, `apos`, ...) and numeric
  `&#...;`/`&#x...;`. Unknown entities should not break parsing.
- Whitespace between inline elements must be preserved sensibly (single space)
  so "Hello <em>world</em>" stays "Hello world".

Layout/rendering requirements (`ReaderView`):
- Centered column: width = `min(prefs.max_column_width, available_width - 2 * effective_margin)`,
  effective margin reduces on narrow windows (never negative; e.g.
  `min(prefs.margin, (available - 300).max(4) / 2)`); generous vertical
  spacing per block kind, headings larger, lists indented/marked, quotes
  indented with `palette.panel_alt` background/left rule, links in
  `palette.link` (underline), bold/italic via real font families, text in
  `palette.text` — never colors from the book, so dark mode stays readable.
- Typography: font size = `prefs.font_size`, line height factor =
  `prefs.line_height` for body text (headings proportional, e.g. 1.6×/1.35×/1.15×
  of font size, line height still ≥ 1.1×); use `TextFormat.line_height:
  Some(size * factor)`, wrap width = column width. Build a `LayoutJob` per
  block with sections for runs; keep a per-block char offset → run mapping only
  as needed for anchors.
- Anchoring/reflow: capture the first visible text location
  `(block_idx, char_offset)` (from the top visible line, first glyph) before
  any layout change; after reflow (font size/family/line height/column
  width/margin/window width/prefs change) recompute block positions and scroll
  so that the line containing that char offset is at the top of the viewport.
  Use a manual `ScrollArea::vertical()` with `show_viewport` +
  `vertical_scroll_offset` (virtualize long chapters: only lay out/draw blocks
  intersecting the viewport ± some overscan; keep layout cache keyed by width +
  typography) so both anchoring and memory bounds work. Smooth scrolling must
  still work; cancel any pending "scroll to target" once the user scrolls or
  after the first layout.
- `StartPosition::Target { fragment: Some(f) }`: after first layout scroll once
  to the anchor (heading visible at the top of the viewport, i.e. its block top
  at viewport top). If the fragment is missing → start at top and return
  `anchor_missing: true` once. `Target { fragment: None }` and `ChapterStart`
  → top. `Saved { block, char_offset }`: clamp/validate (block out of range or
  offset > block char count → start, `position_reset: true` once); otherwise
  scroll so that line is at the top. An explicit Target always wins over Saved
  (the coordinator passes one `StartPosition`).
- `current_position()`: `ReadingPosition` of the first visible text line
  (block index + char offset of its first visible glyph; skip empty blocks like
  images and whitespace). Update after scrolling/layout each frame. Must be
  cheap; it is called every frame by the coordinator.
- Images: decode `ImagePayload` bytes in `set_chapter` (or lazily) with
  `image` (png+jpeg). Before full decode, read dimensions from the header
  (`image::ImageReader::with_guessed_format` → `into_dimensions`) and reject if
  side > 4096 or pixels > 8,000,000; then decode. On any error, or missing key,
  or `src = None`: show alt text (`palette.muted`, italic; if alt is empty use
  `texts.image_unavailable`). Scale local images proportionally to fit column
  width (and a max height of ~0.8 × viewport height) with aspect ratio kept.
  Upload as egui textures; free textures of the previous chapter in
  `set_chapter`/`clear` (bounded memory; at most `MAX_IMAGES_PER_CHAPTER = 24`
  images are preloaded by the coordinator). Image `alt` is also used as
  accessible label.
- Links: clicking an internal link sets `link_clicked = Some(target)` (once);
  external links are displayed (link color) but do nothing (no browser, no
  network). Pointer cursor over links via `ui.interact`/`Response` or
  `ui.link`-like handling.
- Scrolling keyboard: if `input_enabled`, `PageDown` scrolls down by ~0.9 ×
  viewport height, `PageUp` up by the same; do not steal these keys when an
  egui text edit wants keyboard input (`ui.ctx().wants_keyboard_input()`).
  Do not handle Ctrl/Alt shortcuts here (coordinator does).
- Chapter end: after the last block, show a centered labeled button
  `texts.prev_chapter` if `has_prev`, and `texts.next_chapter` if `has_next`
  (sets `prev_clicked`/`next_clicked`); if `!has_next` show `texts.end_of_book`.
  These are regular egui buttons (palette-styled via `Palette::apply`).
- Tests: in `src/reader/` prove (a) parsing of formatting/links/images/anchors
  including in-paragraph IDs, (b) invalid image limit, (c) that the same
  sentence/line remains the top visible one after font size 20→32, sidebar
  column width change and window narrowing. The layout/anchoring tests may use
  `egui::Context::run_ui` headlessly with a fixed `RawInput.screen_rect` (egui
  supports headless passes) or pure layout helpers you expose for tests. If
  headless rendering is not practical, expose pure functions (e.g. layout at
  width → block rects, anchor lookup → scroll y) and test those; document it.

### Subagent 3 — `src/ui/` (views, chrome, navigation, settings window)

Keep the stub's public API; replace the internals completely:

```rust
pub struct Chrome { ... } // transient state: settings_open, expanded TOC nodes, ...
impl Chrome {
    pub fn new() -> Self;
    pub fn settings_open(&self) -> bool;
    pub fn show(&mut self, ui: &mut egui::Ui, state: ChromeState<'_>, reader: &mut ReaderCallback<'_>) -> Vec<Action>;
}
pub struct ChromeState<'a> { pub prefs: &'a Preferences, pub i18n: &'a I18n, pub palette: &'a Palette, pub phase: Phase<'a>, pub busy: bool, pub notice: Option<&'a Notice>, pub active_toc: Option<&'a str> }
pub enum Phase<'a> { Start, Loading { file_name: &'a str }, OpenError { error: &'a ReaderError }, Reading { index: &'a BookIndex, chapter: usize } }
pub type ReaderCallback<'a> = dyn FnMut(&mut egui::Ui, &ReaderTexts, bool /*has_prev*/, bool /*has_next*/, bool /*input_enabled*/) -> ReaderOutput + 'a;
pub fn pick_epub_file() -> Option<PathBuf>; // blocking rfd dialog; called by coordinator worker
```

Dependencies allowed: `crate::model`, `crate::platform::{I18n, Palette}`, `crate::reader::{ReaderOutput, ReaderTexts}` (types only; do not render text
yourself), `crate::sample` only in tests. Use ONLY translation keys from
`assets/i18n/en.json` (`i18n.tr(key)` returns `String`, `i18n.tr_args(key, &[("name", value)])`,
`i18n.error(&err)`), and colours from `state.palette` (no hard-coded colours
except fully transparent). `Palette::apply` has already configured egui
widgets; custom drawing uses palette fields.

Required behaviour:
- **Start** (Phase::Start): calm centered view with app name/icon drawing
  (optional), primary button `start.open_button` → `Action::OpenDialog`, hint
  `start.drop_hint`. When files are hovered (`ctx.input(|i| i.raw.hovered_files)`),
  show a drop overlay with `start.drop_active`; on drop
  (`dropped_files`, use `file.path()`), return `Action::OpenPath(path)` for the
  first `.epub` (case-insensitive) or else the first file. Implement drop
  handling in every phase (not just Start).
- **Header** (all phases except Start): top panel with left group: TOC toggle
  + open button; center: truncated book title with full title tooltip (use
  `index.title`; truncate with ellipsis at available width, e.g. LayoutJob
  with wrap max width/overflow or char budget from measured width); right:
  previous/next chapter symbol buttons (tooltips with shortcuts; only when
  reading), gear settings icon, plus a small spinner when `state.busy`. TOC
  toggle only rendered if `index.has_toc()`. Labels: use keys `header.open` (+
  tooltip), `header.contents`/`header.contents_tooltip`,
  `header.settings_tooltip` (gear icon, tooltip and accessible name),
  `header.prev_chapter`/`header.next_chapter` +
  `_tooltip`. Symbol buttons must have visible text/symbols and accessible
  names/tooltips (e.g. "☰" + label "Contents" or button text "☰ Contents";
  "‹"/"›" for chapters with tooltips; keep it readable at narrow widths: e.g.
  symbol-only chapter buttons, text+symbol TOC button or icon button with
  tooltip + accessible label; ensure they remain labeled for accessibility).
  Header toggle → `Action::ToggleSidebar`; settings → open window; prev/next →
  `Action::PrevChapter`/`NextChapter`.
- **Reading central area**: `CentralPanel::default().frame(Frame::new().fill(palette.bg)).show(ui, ...)`,
  call `reader(ui, &texts, has_prev, has_next, input_enabled)` where
  `texts` is built from `reader.next_chapter`, `reader.prev_chapter`,
  `reader.end_of_book`, `reader.image_unavailable`; `has_prev = chapter > 0`,
  `has_next = chapter + 1 < index.chapters.len()`. Convert `ReaderOutput`:
  `link_clicked → Action::Jump(target)`, `prev_clicked → PrevChapter`,
  `next_clicked → NextChapter`, `anchor_missing → AnchorMissing`,
  `position_reset → PositionReset`. `input_enabled = !settings_open && !sidebar_overlay_open`.
  Also show a slim loading hint when `state.busy` (optional; header spinner is
  enough) — never block reading.
- **TOC sidebar** (only if `index.has_toc()` and `prefs.sidebar_open`):
  - narrow mode if `ctx.content_rect().width() - prefs.sidebar_width < 420.0`:
    overlay `Area` on the left below the header, width = `prefs.sidebar_width`,
    height = rest of window; subtle scrim over the reader, click on scrim,
    `Escape`, or a TOC selection emits `Action::CloseSidebar` (for selection
    emit `Jump`; coordinator closes overlay after a Jump; UI may also emit
    `CloseSidebar` when a target node is selected). UI must give keyboard focus
    to the sidebar/overlay and handle Escape; no resize handle in overlay mode.
  - wide mode: `egui::Panel::left("toc").resizable(true)` (or exact width +
    custom drag handle) with initial width `prefs.sidebar_width`, range 200–420.
    Because `prefs.sidebar_width` can change externally (Reset), keep the
    displayed width driven by prefs (e.g. custom drag handle emitting
    `Action::SetSidebarWidth(new)` on drag; avoid egui's stored panel width
    overriding a reset). Contents: title `toc.title`, close button (tooltip
    `toc.close`) → `Action::CloseSidebar` or `ToggleSidebar`, tree of
    `TocNode`s. Nodes with children get an expand/collapse toggle
    (symbol "▸"/"▾", tooltips `toc.expand`/`toc.collapse`), expanded state per
    node key (`toc_child_key(parent, index)`); nested nodes start collapsed and
    ancestors of the active node auto-expand when `active_toc` changes. Clicking
    a node with a target → `Action::Jump(target)`; clicking a parent without
    target toggles expansion. Active node key == `state.active_toc`: background
    `palette.selection` + strong/bold text; hover uses `palette.panel_alt`
    (no hard-coded colours). Empty labels fallback `toc.empty`/omit. Long
    labels wrap; indentation per depth; sidebar scrolls vertically.
    Dock only if TOC exists — no empty reserved margin otherwise.
  - Toggle button in header; also `Ctrl+T` handled by coordinator.
- **Settings window** (`settings_open`): egui `Window` (or Area modal) titled
  `settings.title`, centered/top, not collapsible, scrollable when window is
  short. Closes via window X, a close button (`settings.close`), or Escape;
  Escape must close settings and not leak to reader. While open, coordinator
  ignores global shortcuts; UI passes `input_enabled=false` to the reader.
  Controls (changes apply immediately: emit `Action::SetPreferences(new_prefs)`):
  - Language: System / English / Deutsch / Français / Español
    (`settings.language.*`, language names stay native).
  - Color scheme: System / Light / Dark / OLED, followed by highlight color.
  - Typography: installed font families in a dropdown (`system_font`),
    embedded Serif fallback. Cover size is configured here only.
  - Read aloud: voice selection, installation status modal, sentence/line/
    paragraph pauses in milliseconds, test playback and pronunciation rules.
  - Sliders with labels and formatted values: font size 12–40 step 1
    (`settings.font_size`, `settings.font_size_value`), line height 1.1–2.0
    step 0.05 (`settings.line_height`, `settings.line_height_value` with
    `{value}` formatted e.g. 1.50×), max column width 400–1000 step 10
    (`settings.max_column_width`, `settings.px_value`), inner margin 8–64 step 1
    (`settings.margin`, `settings.px_value`). Clamp/sanitize via
    `Preferences::sanitize()` before emitting. Build a local `let mut prefs =
    state.prefs.clone()` per frame and emit once if changed.
  - Reset button (`settings.reset`, tooltip `settings.reset_tooltip`) →
    `Action::ResetPreferences`.
  - Every control must be keyboard reachable with a visible focus (egui
    default highlight uses palette visuals; custom widgets must draw focus).
  - Window closes itself (set `settings_open=false`) on Escape/close button; UI
    may push `Action::CloseSettings` (no-op) or nothing.
- **Loading / Error views**:
  - Loading: centered spinner + `loading.book` formatted with `{name}`.
  - OpenError (only when no book is open): `error.title`, `i18n.error(error)`,
    buttons `error.retry` → `Action::Retry`, `error.open_other` →
    `Action::OpenDialog`; keyboard accessible.
  - Notice toast (`state.notice`): overlay at top center (below header), non-
    blocking for reading (don't steal all input; Escape may dismiss? optional),
    colored indicator from palette (error/warning/info), text via
    `i18n.error(e)` or `i18n.tr(key)`, retry button `notice.retry` if
    `retry_path.is_some()` → `Action::Retry`, dismiss `notice.dismiss` →
    `Action::DismissNotice`. Keep it visible and readable in both themes and
    narrow windows; wrap text. Re-show with current notice id (use id in an
    Area id / animation state so a new notice is noticed).
- **Keyboard/focus**: all buttons are real egui buttons (Enter/Space
  activatable), Tab order sensible, focus visible (accent border). Escape:
  settings window first, then overlay sidebar; if neither, nothing. Do not
  use global shortcuts here, except UI-internal Escape. Do not leave empty
  margins when no TOC.
- **Palette/theme**: consume only `state.palette`; light/dark must both look
  calm and readable. Book title/text is never recoloured by book CSS.
- Test what you can headlessly (`egui::Context::run_ui` with synthetic input)
  or document manual checks (light/dark, narrow ≤ 700 pt and wide ≥ 1000 pt,
  with/without TOC, long title). Document these checks in your final message.

### Subagent 4 — `src/platform/`, `src/settings/`, `assets/i18n/`

Keep the stub APIs:

`src/platform/system.rs`:
```rust
pub fn normalize_language_tag(tag: &str) -> Language; // unknown → En
pub fn system_language() -> Language;
pub fn try_system_theme_mode() -> Option<ThemeMode>;
pub fn system_theme_mode() -> ThemeMode; // try_… or Light
```
- `system_language`: `GetUserDefaultLocaleName` (or `GetUserDefaultUILanguage`)
  via windows-sys, normalize. `de_AT.UTF-8`, `fr-CA`, `es-MX` → De/Fr/Es;
  unknown/unavailable → En. Tests for normalization (case, `-`/`_`, `.UTF-8`,
  `@euro`, unknown, empty).
- `try_system_theme_mode`: read `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\AppsUseLightTheme`
  (DWORD: 0 dark, 1 light) with windows-sys `RegGetValueW`; `None` on any
  failure. `system_theme_mode` → `try_…unwrap_or(Light)`.
- Do not add windows-sys features; the coordinator enabled
  `Win32_Foundation`, `Win32_Globalization`, `Win32_System_Registry`. If an
  API is missing, report it instead of editing Cargo.toml.

`src/platform/palette.rs`: keep `Palette` fields and `light()`, `dark()`,
`for_mode()`, `apply(&self, ctx)`. You may improve `apply` (e.g. widget
visuals, focus ring/stroke, rounding, spacing, text styles) while keeping
central colours coherent: calm neutral surfaces, one accent, visible keyboard
focus, readable text/links/active TOC in both modes. `apply` must set
`ctx.set_visuals_of(...)` + `ctx.set_theme(...)` for the concrete mode and
never use `prefs.font_size`. UI/reader use palette fields directly.

`src/platform/i18n.rs`:
```rust
pub fn effective_language(pref: LanguagePref, system: Language) -> Language;
pub struct I18n { ... }
impl I18n {
    pub fn load(pref: LanguagePref, system: Language) -> Self;
    pub fn language(&self) -> Language;
    pub fn tr(&self, key: &str) -> String;               // current → English → key
    pub fn tr_args(&self, key: &str, args: &[(&str, &str)]) -> String;
    pub fn error(&self, error: &ReaderError) -> String;  // kind.key() + params
}
```
- Embed all four catalogs with `include_str!("../../../assets/i18n/xx.json")`.
  `en.json` is the canonical key list (already complete). Translate every key
  into `de.json`, `fr.json`, `es.json` (natural, concise; keep placeholders
  `{name}`, `{value}`, `{path}`, `{detail}`, `{limit}`; keep "e-reader",
  language names and typographic ellipsis). Missing single key → English
  fallback; missing catalog file must not crash (but all four must exist).
- After Subagent 3 writes the UI, grep `src/ui/` for `tr("...")`/`tr_args("...")`
  and add any used-but-missing keys (to all four catalogs) if the coordinator
  key list turns out to be incomplete. Do not rename existing keys.
- Tests: language resolution, all four catalogs have identical key sets and no
  empty values, placeholder consistency, English fallback for a deliberately
  removed key (use a test-only constructor or catalog map if needed), error
  translation with parameters. Do not delete real keys for the fallback test.

`src/settings/mod.rs`: keep `AppData`, `Storage` API (`discover`,
`with_paths(exe_dir, config_root)`, `portable`, `read_only`, `data_dir`,
`path`, `load`, `save`). Requirements:
- `portable.flag` next to exe → `<exe_dir>/data/state.json`; otherwise
  `<config_root>/e-reader/state.json` (`discover` uses `%APPDATA%`, fallback
  `%USERPROFILE%\AppData\Roaming`). `with_paths` must be deterministic for
  tests and must not touch the real user profile.
- Startup write probe; if the folder is not writable → in-memory mode
  (`read_only() == true`, `path() == None`), `load()` returns defaults,
  `save()` is a no-op. If a later save fails (e.g. folder becomes read-only),
  degrade to memory-only, return `Err(ReaderError::new(ErrorKind::SettingsSave))`
  once; subsequent saves are no-ops. Coordinator shows the one-time notice
  via `read_only()`.
- Versioned schema (`version: SETTINGS_VERSION = 1`). `load()`: missing file →
  defaults; corrupt JSON / wrong version / I/O error → defaults (no panic);
  sanitize preferences (`Preferences::sanitize`) and drop unusable positions
  (mismatched book id, empty chapter). Missing fields → serde defaults.
- `save()`: write `state.json.tmp` in same dir, `sync_all`, then rename over
  `state.json` (atomic replace). Validate/sanitize a clone before writing;
  never write partial JSON. Keep temp file cleanup on failure.
- Tests: language selection (i18n), catalog completeness, preference limits
  (sanitize + JSON bounds), corrupt config, wrong version, missing file,
  portable marker path, non-portable path, read-only portable folder (use a
  directory made read-only or an impossible path; on Windows a read-only
  directory attribute does not block file creation — use an invalid path or a
  file where a directory is expected if needed; document), atomic save
  roundtrip, runtime failure degradation.
- Document tested Windows version (Windows 10 22H2 build 19045, 100% scaling;
  note if you can't test other scaling).

### Subagent 6? No — Subagent 5 — `tests/`, `packaging/`, `docs/`, CI

First (within your first minutes) create deterministic EPUB test books in
`tests/fixtures/` with a stdlib-only generator `tests/fixtures/generate_fixtures.py`
(committed outputs, fixed zip timestamps, so reruns are byte-identical or at
least content-stable). Every fixture has a valid `mimetype` entry stored
uncompressed first, `META-INF/container.xml`, OPF, XHTML. Target sentences are
unique ASCII/Umlaut strings used by tests and docs:

- `epub2_nested.epub`: EPUB 2 (`version="2.0"`), NCX with nested `navPoint`s
  (subchapter with `#fragment`), spine with 3 chapters where the NCX skips the
  middle chapter (e.g. chapter 2). Unique sentences: `EPUB2-ZIELSATZ-KAPITEL-1`,
  `EPUB2-ZIELSATZ-KAPITEL-2-NUR-SPINE`, `EPUB2-ZIELSATZ-KAPITEL-3`,
  `EPUB2-ZIELSATZ-UNTERKAPITEL`.
- `epub3_two_ids.epub`: EPUB 3 (`version="3.0"`), manifest nav item
  (`properties="nav"`), two TOC entries pointing to different IDs in the SAME
  XHTML file (e.g. `text/kapitel.xhtml#abschnitt-a`, `#abschnitt-b`), plus a
  nested entry, formatting (em/strong/list/blockquote), a local PNG image and
  a local JPEG image (`images/...`), an external image URL `https://…` and an
  external link `https://example.org/` that must never be fetched. Unique
  sentences: `EPUB3-ZIELSATZ-A`, `EPUB3-ZIELSATZ-B`, `EPUB3-ZIELSATZ-ENDE`.
- `no_toc.epub`: EPUB 3 without nav/NCX, 3 spine chapters with unique sentences
  `NOTOC-ZIELSATZ-1/2/3`.
- `corrupt.epub`: invalid/truncated ZIP bytes.
- `missing_chapter.epub`: valid ZIP/OPF whose spine references a missing XHTML
  file (e.g. first chapter exists? include a first valid chapter and a second
  missing chapter so navigation can hit it).
- `missing_container.epub`: valid ZIP without `META-INF/container.xml`.
- `invalid_image.epub`: chapter references a local `.png` with invalid bytes
  (alt text "Kaputtes Bild") and a missing image; chapter text still readable.
- optional `encrypted.epub`: adds `META-INF/encryption.xml` to check
  `UnsupportedDrm`.
- optional `epub3_nav_fallback_ncx.epub` / `bomb.epub` if useful.

Then:
- Integration tests in `tests/*.rs` using the library crate `e_reader::...`
  (APIs in this contract): EPUB indexing/TOC/spine/chapter/resource/error
  cases/limits, reader parsing + anchors + typography/position tests from
  Subagent 2, i18n/settings tests from Subagent 4, sample book, plus
  end-to-end data flow tests (open fixture → resolve TOC target → parse chapter
  → anchor position → sentence present at anchor; "Weiter" follows spine even
  when NCX skips a chapter; two IDs in same file land on different blocks;
  invalid image stays readable; corrupt/zip-bomb fixtures return errors).
  Coordinate with modules' own unit tests — do not duplicate everything; focus
  on acceptance criteria. Integration tests must compile against the contract.
  Do not edit other modules if a test fails: report the failure to the
  coordinator (message + expected/actual) in your final report; if you can,
  rerun after modules land.
- `packaging/package.ps1` (PowerShell): runs/assumes `cargo build --locked --release`
  (or has a `-SkipBuild` switch), creates `dist/e-reader-<version>-windows-x64.zip`
  containing at least: `e-reader.exe`, `portable.flag`, `README.md` (short
  manual in EN/DE/FR/ES), `LICENSES.md` (project MIT license + third-party
  notices + font OFL texts/license file), `assets/fonts/` (fonts + OFL),
  `assets/i18n/` (4 catalogs), `assets/icon/e-reader.ico` and docs
  (short system requirements/known limitations). Also copy the ZIP's contents
  into `dist/e-reader-<version>-windows-x64/` for inspection. Verify zip
  contents, size, SHA-256. Must handle paths with spaces/umlauts.
- `docs/`: `TESTPROTOKOLL.md` (test matrix: passed / failed / not executed,
  honest about what was not run — GUI checks requiring human eyes, real fresh
  Windows user profile vs. simulated fresh env with redirected APPDATA, other
  DPI scalings), `MEASUREMENTS.md` (package size, exe size, start time, memory
  on the test book; measurement method/conditions), `LIMITATIONS.md`,
  `SYSTEMVORRAUSSETZUNGEN.md` (Windows 10 x64 or later, no installer, no Rust,
  OpenGL-capable graphics via eframe glow, ~requirements). `README` in all 4
  languages goes into the ZIP (source can live in `packaging/README-portable.md`).
  Do not overwrite `docs/INTERFACES.md`.
- CI: `.github/workflows/windows.yml` (windows-latest, stable Rust: fmt check,
  clippy `--locked --all-targets -- -D warnings`, test `--locked`, release
  build, packaging, upload artifact). Windows only. Keep it simple.
- Startup checks: launch the decrypted EXE from a path with spaces and umlauts
  (e.g. `dist/Test Ordner Übung/e-reader.exe`) with redirected `APPDATA` to a
  fresh temp folder (simulated fresh profile) and `--` no Rust needed (the exe
  is standalone). Verify process stays alive a few seconds, then close it
  (Stop-Process) and check whether a data file was created (without
  portable.flag → under redirected APPDATA). Try a book as argument if the
  app is functional at that time (`e-reader.exe <fixture.epub>`). Report the
  actual results; never claim tests you did not run.

## i18n keys (canonical list — `assets/i18n/en.json`)

All keys currently in `assets/i18n/en.json` must exist in en/de/fr/es:
`app.name`, `start.*` (`open_button`, `drop_hint`, `drop_active`), `header.*`
(`open`, `open_tooltip`, `contents`, `contents_tooltip`, `settings_tooltip`,
`prev_chapter`, `prev_chapter_tooltip`, `next_chapter`,
`next_chapter_tooltip`, `busy`), `toc.*` (`title`, `close`, `expand`,
`collapse`, `resize`, `empty`), `settings.*` (`title`, `close`, `appearance`,
`theme`, `theme.system`, `theme.light`, `theme.dark`, `language`,
`language.system`, `language.en`, `language.de`, `language.fr`,
`language.es`, `typography`, `reading_font`, `font.serif`, `font.sans`,
`font_size`, `line_height`, `max_column_width`, `margin`,
`font_size_value` (`{value}`), `line_height_value` (`{value}`), `px_value`
(`{value}`), `reset`, `reset_tooltip`), `loading.book` (`{name}`),
`error.*` (`title`, `retry`, `open_other`, `file_not_found` `{path}`,
`permission_denied` `{path}`, `io` `{detail}`, `invalid_archive`, `not_epub`,
`missing_container`, `missing_package`, `missing_spine`, `missing_chapter`
`{path}`, `xml` `{detail}`, `limit_exceeded` `{limit}`, `unsupported_drm`,
`invalid_image` `{path}`, `settings_save`, `unknown` `{detail}`), `reader.*`
(`prev_chapter`, `next_chapter`, `end_of_book`, `image_unavailable`,
`chapter_loading`, `copy`), `notice.*` (`anchor_missing`, `position_reset`,
`read_only_storage`, `dismiss`, `retry`).

## 0.7.0 notes

- **Chapter editing:** The editor opens via right-click → Edit chapter, not by
  double-clicking book text (double-click selects a word; bookmark
  double-click still jumps). The label is `edit_chapter` in the localized `T`
  strings in `src/shelf.rs` (DE/EN/FR/ES); edits affect only the book text.
- **Selection/copy:** Drag selects across lines and paragraphs; double-click
  selects a word, triple-click a paragraph. With a selection the context menu
  offers `reader.copy` (Kopieren/Copy/Copier/Copiar, in all four catalogs);
  right-clicking inside a selection keeps it and Search/Bookmarks remain.
  Choosing Copy or pressing Ctrl+C copies the same plain text (paragraph breaks
  kept, visual line wraps omitted). Esc clears the selection.
- **Settings:** A gear icon (`Icon::Gear`) replaces the former `Aa` buttons in
  the book header and narrow shelf view, with tooltips and accessible names in
  DE/EN/FR/ES (`header.settings_tooltip`; shelf `settings`); the
  `header.settings` key is removed.
- **Preview limit:** `PREVIEW_TEST_MAX_CHARS = 120` in `src/ui/speech.rs` caps
  the test sentence at 120 Unicode scalar values, including paste; umlauts
  count as one character.

## 0.8.0 notes

- **Speech rate:** `Preferences.speech_rate` (default 1.0, `SPEECH_RATE_MIN = 0.5`,
  `SPEECH_RATE_MAX = 2.0`, sanitized to 0.05 steps; non-finite falls back to
  1.0). Settings slider under `settings.speech_rate` / `settings.speech_rate_value`
  (`{value}`). The value is passed to `tts::run` and stretches each sentence
  with streaming WSOLA (`src/tts/stretch.rs`), which aims to keep the pitch as
  unchanged as possible; depending on the voice, artifacts can occur. It
  applies from the next playback start. Preview is stretched as well.
- **Timed speech pipeline:** `tts::run(root, voice, sentences, rules, pauses,
  rate, start, control, emit)` starts at absolute sentence index `start`;
  `Event::SegmentStarted(index)` uses the absolute index into the full
  `sentences` slice. `Command::StepSentence(delta)` steps one sentence (keeps
  paused state). `SpeechUi` holds `sleep_deadline: Option<Instant>` with
  `sleep_remaining(now)`, `start_sleep_timer(now, minutes)`,
  `cancel_sleep_timer()`. Sleep timer counts down the runtime from its start
  (no fixed time of day), offers 5/10/15/30/60
  minutes, survives automatic chapter changes, pauses playback (or a pending
  chapter continuation) at zero with notice `header.sleep_done`, and is cleared
  by stop (`stop_speech`) and manual chapter change.
- **Automatic chapter continuation:** after `Event::Finished` in normal
  playback, the next spine chapter loads and starts at sentence 0; chapters
  without readable sentences are skipped; at book end playback stops. Manual
  chapter navigation (`request_chapter`, e.g. TOC/prev/next chapter) still
  stops speech. Chapters are only continued when settings and chapter editor are
  closed.
- **Targeted start / selection:** `Action::SpeakFrom(block, offset)` starts at
  the sentence containing `(block, offset)` (`tts::sentence::sentence_index_at`,
  else the next one); `Action::SpeakSelection` plays `selection_sentences()`
  clipped exactly to the current selection and stops at its end (`continues =
  false`, never spills into the next chapter). Context menu in
  `src/shelf/chapter.rs`: right-click records the text cursor at the pointer;
  menu entries `speech.read_from_here` and, only with a selection,
  `speech.read_selection`. `ReaderView` exposes `chapter_sentences()`,
  `selection_sentences()`, and `marked_sentence()`; `speech_sentences()` is now
  the suffix of `chapter_sentences()` from the visible anchor.
- **Hearing position:** `AppData.speech_positions: BTreeMap<String,
  ReadingPosition>` stores the last heard sentence position per book; saved
  through the usual debounced state save. `ReaderView::follows_speech()` reports
  whether the view still follows the spoken sentence. Manual scroll input
  (mouse wheel, scroll keys, scrollbar drag) or `seek` (search/bookmark jump in
  the same chapter) clears it; programmatic follow scrolling and layout reflows
  do not. If read-aloud is active (non-preview), `speech_manual` is not yet set
  and `!reader.follows_speech()`, `src/app.rs` sets `speech_manual` and clears
  any pending `position_override`. Manual scrolling or an in-chapter jump
  therefore takes precedence for the reading position while `speech_positions`
  keeps advancing. Manual chapter changes still stop playback. Stop sets the
  marked sentence as reading position only when `speech_manual` is false; after
  manual scrolling or a jump, stop does not jump back to the heard sentence.
  Without manual scrolling or a jump, the last heard sentence remains the
  reading position across repeated saves (`mark_sentence(None)` re-arms follow
  mode at the next playback start). Starting read-aloud resumes at the stored
  hearing position only if both stored positions are in the current chapter and
  `sentence_index_at` resolves them to the same sentence (same sentence, not
  exact `(block, char_offset)` equality); otherwise it starts at the visible
  anchor. Preview (`Session.preview`) never marks or stores positions.
- **Voice per book:** `SpeechUi.active_voice_id` is the effective voice for the
  open book, separate from the global `preferences.voice_id`;
  `SpeechUi::selected` falls back to `preferences.voice_id` when no active id is
  set. `current_preferences()` returns the effective preferences with
  `active_voice_id` overlaid on `preferences.voice_id` for settings and reader;
  `display_prefs` is its per-frame snapshot in the UI pass.
  `AppData.book_voices: BTreeMap<String, String>` maps book id
  to the explicitly chosen book voice. `apply_book_voice(book_id, language)`
  sets `active_voice_id` to the stored book id (even if the voice is missing;
  missing-voice warning stays), else to a suggestion from
  `tts::voices::suggest_voice(&voices, language, current)` (`language_for_tag`
  maps `de*` → `german`, `en*` → `english` only), else to the global
  preference. The suggestion is only preselected via `active_voice_id`; it does
  not write `book_voices` and does not change `preferences.voice_id`. A matching
  current voice is kept; unknown language or no matching installed voice keeps
  the global choice. `apply_preferences_with` stores a book voice and updates
  `active_voice_id` only when the voice is actually changed in the UI while a
  book is open, and keeps the global `preferences.voice_id` unchanged; without
  an open book the UI voice choice updates the global preference. Deleting a
  book removes its `book_voices` and `speech_positions` entries.
  `EpubBook::language() -> Option<&str>` returns the first non-empty
  `dc:language` from OPF metadata (regional suffix kept). `AppData.version`
  remains 1; both maps and `speech_rate` deserialize with defaults for older
  profiles.
- **Header layout:** `src/ui/header.rs` uses `wide = available_width >= 640.0`
  and `spacious = wide && available_width >= 540.0`; in spacious mode Stop,
  Pause/Resume and sleep timer show their labels, otherwise compact icon
  buttons with tooltip and accessible name. Previous/next sentence are always
  compact icon buttons (visible during Playing/Paused; stepping works paused).
  Sleep timer button appears whenever `playback != Idle` and shows `MM:SS`
  remaining time while active.
- **New i18n keys (all four catalogs):** `settings.speech_rate`,
  `settings.speech_rate_value` (`{value}`), `header.prev_sentence`,
  `header.next_sentence`, `header.sleep_timer`, `header.sleep_remaining`
  (`{time}`), `header.sleep_minutes` (`{minutes}`), `header.sleep_cancel`,
  `header.sleep_done`, `speech.read_selection`, `speech.read_from_here`.
- **Windows system voices:** reviewed as alternative, not integrated (no new
  engine/dependency); details in [WINDOWS-STIMMEN.md](WINDOWS-STIMMEN.md).
- **Still open:** 0.8.0 feature check marks and test protocol are tracked
  separately; do not infer test status from these interface notes.

## 0.9.0 notes

- **Shared model (`src/model.rs`):** `ThemePref::Sepia` and
  `ThemeMode::Sepia`; `ReadingMode { Scroll, SinglePage, DoublePage }`
  (default `Scroll`). `Preferences` adds `reading_mode`, `justify`,
  `hyphenation`, `paragraph_spacing` (default 1.0, 0.5..=2.5 in 0.05 steps),
  `letter_spacing` (default 0.0, 0.0..=4.0 in 0.1 steps), `auto_scroll`
  (default false), `auto_scroll_speed` (default 40, 10..=300 rounded),
  `reader_bg_rgb` and `reader_text_rgb` (`Option<[u8; 3]>`). All fields use
  `#[serde(default)]`; `sanitize()` clamps and rounds them.
  `ReadingProfile` holds only `reading_mode`, `reading_font`, `system_font`,
  `font_size`, `line_height`, `max_column_width`, `margin`, `justify`,
  `hyphenation`, `paragraph_spacing`, `letter_spacing`, `reader_bg_rgb`,
  `reader_text_rgb`, with `from_preferences`, `apply_to`, `Default` and
  `sanitize`; it never contains theme, voice/speech, auto-scroll or shortcut
  settings. `ShortcutCommand` gains `GoTo`, `Back`, `Forward` (`ALL` is now 24
  entries); defaults are Ctrl+G, Alt+Shift+Left, Alt+Shift+Right. Alt+Left/Right
  stay `PrevChapter`/`NextChapter`. Old 0.8 shortcut entries are kept and
  missing new commands get their defaults; an already occupied key keeps its
  existing binding and leaves the new command unbound.
- **Settings/state (`src/settings/mod.rs`):** `AppData.reading_profiles:
  BTreeMap<String, ReadingProfile>` is persisted in `state.json`; schema
  `version` remains 1, missing `reading_profiles` loads empty, and `sanitize()`
  drops invalid book keys and sanitizes each profile. Deleting a book removes
  its profile, book voice and speech position. `pronunciation.json` remains
  separate and unchanged.
- **Profile lifecycle (`src/app.rs`):** `current_preferences()` starts from
  the global `data.preferences` and overlays the open book's profile (and
  active book voice) for UI/reader use. `apply_preferences_with` always keeps
  the global preferences free of per-book reading values; with an open book it
  writes the reading fields into that book's `ReadingProfile`, without a book
  it updates global preferences. `apply_book_profile(book_id)` creates a
  profile from current global preferences on first open and invalidates layout;
  it does not change global preferences or other books. `ResetPreferences`
  removes the open book's profile and applies defaults while other profiles
  remain. `ReaderApp` owns `nav: navigation::Navigation`, reset on book close.
  Esc closes image zoom, footnote popup and Go-to dialog before other layers;
  restoring focus to `chapter::document_id()`.
- **Navigation (`src/app/navigation.rs`):** `Navigation` stores `back`/
  `forward` stacks (max 256 entries), `regular` first regular position and
  Go-to dialog state. `remember_jump()` records the current position before
  jumps: `Action::Jump` (TOC/internal links), `chrome.destination`
  (search/bookmark), progress-bar/dialog jumps and footnote Go to. New jumps
  clear `forward`; `navigate(forward)` moves between stacks;
  `resume_regular()` returns to `regular` and clears both stacks. History is
  in-memory per open book, not persisted. `open_navigation()` opens the Go-to
  dialog; dialog controls are `nav.back` (enabled when back non-empty),
  `nav.forward`, `nav.resume` (enabled when `regular` exists), chapter
  `DragValue` 1..=chapter count (labelled by `nav.chapter`) and percent slider
  0..=100 (labelled by `nav.percent`, disabled until count worker delivers),
  followed by the full progress summary lines. `Navigation::start(book, ctx)`
  computes cumulative chapter word counts on a worker from parsed
  `block.plain_text` `split_whitespace`, each chapter at least 1 word;
  `progress(chapter, fraction) -> Option<(f32, usize, usize)>` returns weighted
  fraction, words left in chapter and words left in book;
  `destination(fraction)` maps a weighted fraction back to
  `(chapter, local_fraction)`. `progress` returns `None` until counts are
  ready. The clickable progress strip is the bottom 6 px of the window title
  bar (`Panel::top("titlebar")`, not under the menu/header bar; an open Go-to
  dialog, footnote or zoom hides/blocks it and the surrounding controls):
  primary click seeks to that weighted fraction (or opens Go-to if counts are
  not ready), secondary click opens Go-to; hover tooltip joins the full summary
  lines and accessibility label is `nav.go`.
  `progress_summary_lines(chapter_idx, chapter_count, chapter_progress)`
  returns `progress.title`, `progress.chapter` (`{current}`, `{total}`) with
  optional `progress.percent` (`{value}`), a `nav.chapter` line and a
  `progress.book` line; both remaining-time lines use
  `progress.remaining_reading`/`progress.remaining_listening` (`{time}`).
  Times come from `format_duration`: zero -> `time.minutes` with 0, positive
  <1 min -> `time.less_than_minute`, >=60 min -> `time.hours_minutes`
  (`{hours}`, `{minutes}`), otherwise ceil `time.minutes`; reading uses
  220 wpm, listening 150 wpm × validated `speech_rate` (`valid_speech_rate`
  clamps 0.5..=2.0, fallback 1.0). The same summary (chapter number,
  percentage, chapter and book remaining times) is shown in the Go-to dialog so
  narrow windows still expose the full details in all four languages. The
  centered title-bar caption is shortened/omitted when width does not permit
  (`src/app/titlebar.rs` uses `reading_minutes`/`listening_minutes`). `Ctrl+G`
  (`GoTo`) opens the same dialog; while it is open, underlying header,
  shortcuts and strip are blocked.
- **Footnotes (`src/app/navigation.rs`, `src/reader/parse.rs`):** local anchor
  `<a>` links with `type` token `noteref` (local XML name strips `epub:`) or
  `role="doc-noteref"` become `LinkTarget::Footnote(Target)`; other internal
  links stay `LinkTarget::Internal`, external links `LinkTarget::External`.
  Clicking a footnote emits `ReaderView.footnote`/`take_footnote()` without
  navigating. `show_footnote(target)` loads the target chapter on a worker,
  extracts `footnote_excerpt` = clicked anchor block's `plain_text` and shows a
  modal (placeholder until delivered) with strong title `footnote.title`,
  `nav.go` (jump, records history) and `notice.dismiss` buttons; Esc/dismiss
  closes and restores document focus. The channel is polled only while no text
  is available; an already shown excerpt is never overwritten by a disconnect
  or late error. Missing chapter/anchor or a failed load shows the dedicated
  `footnote.missing` text (not the generic `notice.anchor_missing`), so the
  popup remains stable.
- **Reader fonts (`src/epub/mod.rs`, `src/reader/fonts.rs`):**
  `EpubBook::font_paths()` returns sorted local `.ttf`/`.otf` manifest paths.
  `reader::fonts::book_font(&book) -> Option<SystemFont>` consumes at most 8
  files and 16 MiB total, validates faces via `fontfile::validate_face`,
  requires a regular face and matches bold/italic faces of the same family;
  missing faces reuse regular, missing italic sets `synthetic_italic`. An
  obfuscated/invalid font is skipped. `load_reading_font` precedence: chosen
  manual `system_font` → book embedded font (only when no manual font is
  chosen or the manual one fails to load, with `settings.font_missing`) →
  built-in serif. `EpubBook::resource` media type `image/svg+xml` is rendered
  through `reader::svg_png` on the chapter worker.
- **Reader images (`src/reader/image.rs`, `src/reader/view.rs`):**
  `svg_png(bytes) -> Result<Vec<u8>, ReaderError>` uses resvg/usvg with max
  2 MiB input, rejects non-UTF-8 and `<!doctype`, disables `image_href`
  string/data resolvers, limits tree depth to 64, checks side/pixels after
  sizing and returns PNG; decoded SVG obeys existing `MAX_IMAGE_SIDE = 4096`
  and `MAX_IMAGE_PIXELS = 8_000_000` limits. Local PNG/JPEG limits remain.
  At most `MAX_IMAGES_PER_CHAPTER = 24` images are loaded per chapter
  (`src/app.rs`). `ReaderView.zoom: Option<(TextureId, Vec2)>` opens on primary
  click on an image (cursor ZoomIn) and paints `show_image_zoom` on the
  foreground layer fit inside the window with 24 px padding. Esc or a primary
  click on the reading surface closes it (`close_image`); the click is detected
  only when its position is inside the reading rect and not covered by another
  layer (`pointer_over_reader_at`, layer id check) and is consumed before the
  content sees it, so no underlying link, footnote, image, page-edge turn,
  header button or sidebar control fires (no click-through). Clicks on other
  layers neither close the zoom nor pass through; while zoom is open
  `overlay_open`/`show_input=false`, the titlebar is non-interactive and wheel
  events over the reader are removed; in paged mode wheel/edge page turns
  additionally require the pointer over the reading surface. `ReaderTexts`
  still carries `image_unavailable`.
- **Reader layout/input (`src/reader/view.rs`):** `StartPosition::Fraction(f32)`
  (clamped 0..=1, 1.0 = chapter end), `seek_fraction`, and
  `PendingScroll::Fraction`; `ChapterLayout::page_starts(page_h)` breaks pages
  only at row/block edges (oversized row/image gets its own page);
  `reachable_max_scroll` depends on mode. `show_paged` renders one column or
  two columns (`DoublePage`, spread starts on even page, `step = 2`), clips
  each page; turn inputs are wheel, configured `PageUp/PageDown` and
  `LineUp/LineDown`, plain Left/Right arrows in paged modes, and primary click
  in the outer 12% band (clamped 36..96 px) of the reading area. Selection
  drag, links, footnotes and zoom take precedence. Turning past the last page
  or before the first sets `chapter_step`/`prev_clicked`/`next_clicked`;
  `take_chapter_step()` returns `Some(true)` (next, start) or `Some(false)`
  (previous, end); `step_chapter` uses `StartPosition::Fraction(1.0)` only for
  a previous-chapter boundary turn, while header/Alt+Left/Right chapter
  buttons still open chapter start. Auto-scroll runs only in `Scroll` mode at
  clamped `auto_scroll_speed`, requests the next chapter at the end; the app
  passes `reader_preferences` with `auto_scroll=false` while an overlay
  (zoom/footnote/Go-to), speech loading before its first sentence mark, or a
  chapter load/opening is pending, and the reader also pauses with
  `turn_pending`/no-next, zoom, footnote, marked reading sentence, drag/pointer
  down or focused text edit. `chapter_progress()` tracks
  scroll/mode fraction. `ReaderView` rebuilds layout on mode/typography/colour
  change and snaps to the page containing the first visible text position.
- **Typography/colors (`src/reader/view.rs`, `src/platform/palette.rs`):**
  `justify` sets `LayoutJob.justify`; `letter_spacing` maps to
  `TextFormat::extra_letter_spacing`; `paragraph_spacing` scales
  `space_before`/`space_after`; `hyphenation` uses `hyphen_points` heuristic
  (Latin vowel/consonant clusters, words ≥5 alphabetic chars, skips
  all-uppercase/acronyms/numbers), inserts synthetic hyphen + newline and keeps
  a plain↔layout character map (`BlockOffsets`) for positions/selection/links;
  emergency splits with at least 2 chars per side are allowed when a word does
  not fit an empty line. `Palette::sepia()` is the warm paper palette and uses
  light egui visuals. `Palette::with_reader_colors(bg, text)` overrides only
  reader-surface `bg`/`text`, keeps chrome palette (`panel`, `panel_alt`,
  `accent`, `on_accent`, `border`, status colors) and adjusts ink, muted, link
  and selection/sentence outline for contrast (4.5:1 text, 3:1 marks; auto ink
  targets 7:1; chosen background kept, chosen text corrected if unreadable).
  The settings Appearance tab shows the same derived preview plus default
  reset buttons and the Sepia swatch; Typography tab adds layout controls and
  reading-mode/auto-scroll controls.
- **New i18n keys (all four catalogs):** `nav.go`, `nav.back`, `nav.forward`,
  `nav.resume`, `nav.chapter`, `nav.percent`, `nav.listen`, `nav.read`,
  `settings.theme.sepia`, `settings.theme_default`,
  `settings.reader_colors`, `settings.reader_colors_hint`,
  `settings.reader_bg`, `settings.reader_text`, `settings.reader_bg_default`,
  `settings.reader_text_default`, `settings.text_layout`,
  `settings.justify`, `settings.hyphenation`, `settings.paragraph_spacing`,
  `settings.paragraph_spacing_value` (`{value}`), `settings.letter_spacing`,
  `settings.letter_spacing_value` (`{value}`), `settings.reading_mode`,
  `settings.mode.scroll`, `settings.mode.single`, `settings.mode.double`,
  `settings.auto_scroll`, `settings.auto_scroll_speed`,
  `settings.auto_scroll_speed_value` (`{value}`), `settings.profile_hint`,
  `progress.title`, `progress.chapter` (`{current}`, `{total}`),
  `progress.book`, `progress.percent` (`{value}`),
  `progress.remaining_reading` (`{time}`),
  `progress.remaining_listening` (`{time}`), `time.hours_minutes`
  (`{hours}`, `{minutes}`), `time.minutes` (`{minutes}`),
  `time.less_than_minute`, `footnote.title`, `footnote.missing`. UI code uses
  `nav.*`, `progress.*` (including `progress.book`), `time.*`, `footnote.*`,
  `settings.*` and `notice.anchor_missing`; the previously listed unused
  `image.*` keys are removed.
- **Packaging/docs:** release notes `docs/RELEASE-0.9.0.md` and
  `packaging/README-portable.md` describe the 0.9 behaviour in DE/EN/FR/ES;
  `docs/EINSCHRAENKUNGEN.md` documents the updated CSS/font/SVG/table limits.
  The ZIP still does not bundle speech models/tokenizers/voices.
- **Still open:** 0.9.0 roadmap check marks and acceptance are tracked
  separately; these interface notes do not claim tests or device acceptance.

## 0.10.0 notes

- **State (`src/settings/mod.rs`):** `FINISHED_PROGRESS = 0.995`,
  `LIBRARY_TEXT_MAX = 80`, `LIBRARY_TAG_MAX = 40`, `LIBRARY_TAG_COUNT_MAX = 40`.
  `ReadingStatus { Unread, Reading, Read }` derives from a record:
  `Read` if `finished > 0 || progress >= FINISHED_PROGRESS`, else `Reading` if
  `opened > 0 || progress > 0`, else `Unread`. `BookRecord` (serde default)
  holds `progress`, `opened`, `finished`, `favorite`, `genre`, `series`,
  `series_index`, `language`, `tags`, `collections`; `Organization` holds the
  editable subset; `apply_organization` keeps progress and dates.
  `ReadingStats { reading_seconds, words_read }` with `words_per_minute()`
  (`None` under 60 s, else `words*60/seconds` rounded, clamped to `u32`).
  `clean_library_text`/`clean_library_name` flatten control chars, trim, cap
  length (names drop empty/overlong, text truncates). `AppData` adds
  `library: BTreeMap<String, BookRecord>`, `collections: Vec<String>`,
  `stats: ReadingStats`; schema `version` remains 1, missing fields default,
  unknown fields are ignored. `sanitize()` clamps progress/dates/series index
  (≤9999), cleans text/names, dedupes names case-insensitively, caps 40 tags/
  collections per book, retains only known global collections, caps stats at
  `u64::MAX / 2`. `finished_books()` counts records with `finished > 0` or
  status `Read` once. Deleting a book removes its record and updates
  collections; global stats stay.
- **Library (`src/library.rs`):** optional table `book_language(id TEXT PK
  REFERENCES books(id) ON DELETE CASCADE, language TEXT)`. `import` stores
  trimmed lowercase `dc:language` (≤32 chars). `languages(db)` lazily creates/
  fills rows for pre-0.10 books once (reads `coalesce(current, original)`;
  unreadable/empty → empty marker), returns non-empty map. Manual non-empty
  `BookRecord.language` wins (applied on shelf refresh). Pre-0.10 migration
  also adopts a proven positive `books.last_read` as an already performed open
  when the record has no `opened` (`opened == 0` → `opened = last_read`),
  independently of language metadata/readability; such books derive status
  `Reading` ("In Bearbeitung"), while `last_read <= 0` stays `Unread`
  ("Ungelesen"). No progress, finish, time, words or WPM are estimated from
  earlier reading. Backups from 0.9 without the table are valid.
- **Backup (`src/app/backup.rs`):** managed files are exactly
  `library.sqlite3`, `state.json`, optional `pronunciation.json`. Limits:
  archive and DB 2 GiB, state and dictionary 16 MiB, max 3 entries. Backup:
  `VACUUM INTO` DB snapshot + state (+ optional dictionary) in temp
  `e-reader-backup-work-*` in the chosen folder, then ZIP
  `e-reader-backup-<pid>-<nanos>-<counter>.zip` (DB Stored, JSON Deflated),
  temp removed. Restore: pick `.zip`, confirmation message, extract to
  `e-reader-restore-*` next to profile dir, full validation (entry names,
  no encrypted/dir/link/duplicate entries, size limits, state version 1 and
  deserialization, dictionary loadable, SQLite integrity/foreign keys/schema;
  `book_language` optional; no views/triggers/orphans), then
  `install(dir, staged)` moves old managed files to
  `e-reader-previous-<pid>-<nanos>-<counter>` next to profile dir, swaps in new
  managed files only, leaves foreign entries; existing SQLite sidecars
  (`-journal`, `-wal`, `-shm`) abort before changes; failure rolls back. Only
  after a successful swap does `e-reader-previous-*` hold the complete previous
  profile. If the rollback remains incomplete, `install` returns an I/O error
  carrying the structured parameter `recovery_path` = path of that previous
  folder (not detected by message text; `protected_recovery_path` reads only
  `params["recovery_path"]`, non-empty). Zip entries other than the managed
  names are rejected. Profile folder must be writable; operations refuse while
  `library_busy`, `speech.saving`, pending speech command or `dialog_in_flight`.
- **App flow (`src/app.rs`, `src/app/collection.rs`,
  `src/app/statistics.rs`):** new `Command::Backup`, `Command::Restore`,
  `Command::Organize(id, Organization)`. `start_backup_operation` checks busy
  and read-only, refuses restore unless no book/opening/pending chapter/editor
  is open (`backup.restore_shelf_only`), flushes state via `persist_checked`,
  then runs `backup::choose`; backup shows `notice.backup_saved`, restore
  installs and calls `reload_after_restore` (clears wraps/seq/UI, reloads
  `AppData`, i18n, palette, dictionary, shelf; shows `notice.restore_done`).
  On `backup::install` failure with `recovery_path`, `finish_restore` sets
  `persist_locked = true`, stores `recovery_error`, clears `position_due` /
  `prefs_due` and calls `show_recovery_error()` (`library_error` from
  `backup.recovery_required` with `{path}`, pending speech command cleared);
  then `persist`, `persist_checked`, commands, shelf refresh/open, chapter
  editor, backup/restore and organize are blocked until restart, so the mixed
  profile is not overwritten automatically. Manual recovery first secures and
  inspects all affected folders (data dir, reported `e-reader-previous-*`, any
  `e-reader-restore-*`) and must not overwrite blindly.
  `organize_book` persists immediately, syncs named collections, sanitizes.
  Shelf refresh applies language metadata only where record language is empty
  and adopts positive SQLite `last_read` as `opened` where `opened == 0`
  (independent of language availability).
  `Tracker` (`src/app/statistics.rs`) sets `last_activity` on any raw input
  (including pointer motion). While `sample.active` is true and the previous
  update was effective-active (`was_active`), it credits seconds from
  `last_frame` to `min(now, last_activity + IDLE_LIMIT)` (120 s), keeping
  fractional ns in `remainder_ns`; a longer gap therefore still credits the
  active part up to the limit once. `paused_gap = now - last_activity >
  IDLE_LIMIT` is checked
  before the current input refreshes `last_activity`; on a paused gap no further
  time, words or progress are credited and the chapter view (anchor, progress,
  armed) is reset, so the return itself only sets a new starting point and
  counts no skipped words. `active` means window focused, book loaded, not
  opening/pending chapter, library idle, and no overlay (editor, settings,
  tools, nav dialog/note, zoom, library error, dialog in flight, any popup);
  inactive/overlay time counts neither time nor words and resets the chapter
  view. `playback_paused` is `speech.playback == Playback::Paused`;
  `effective_active = active && (!playback_paused || manual_reading)`.
  `manual_reading` is set while paused, active and `read_input` (key/button/
  wheel, not pointer motion); it persists through the pause and is cleared when
  playback is not paused or `active` is false. The triggering input clears the
  old anchor and counts nothing; following updates resume time and words.
  Words use `WordAnchor { block, char_offset, byte_offset }`: `words_between`
  counts whitespace-separated words only in the traversed forward text range
  (across blocks); identical/backward moves or > `MAX_READ_WORDS_STEP` (500)
  return `None` (0 words, no subtraction), while the new anchor is still
  adopted so later reading counts normally. Chapter start/change, open,
  inactivity and ineffective activity clear the anchor; the first active update
  only sets it, with no recount from chapter start (`word_position` is gone).
  Progress is accepted while effective active from weighted nav progress;
  immediate 1.0 of a short chapter without `read_input` or at chapter start is
  ignored; forward delta > `MAX_PROGRESS_STEP` (0.35) without `read_input`
  doesn't arm; any `read_input` arms; `chapter_armed`, anchor and progress reset
  on chapter change. `record.finished` set once to Unix seconds when progress ≥
  `FINISHED_PROGRESS`. Changes mark `prefs_due`. Deleting a book removes record/
  collections/positions/bookmarks/voices/speech positions/reading profiles;
  stats remain.
- **Shelf (`src/shelf.rs`):** header `⋯` menu (`more`) has `statistics`,
  `backup`, `restore` (disabled while busy). Search covers title/author/series/
  genre/tags/collections; filters `author` (exact ci), `language` (exact ci),
  `status`, `collection` (ci), `favorites_only` combine AND and are transient;
  sort adds `SortKey::Series` (series alphabetical, numbered volumes ascending,
  unnumbered after numbered, empty series last) and `LastRead`. Details dialog
  has `Organization` section (favorite checkbox, genre, series + volume
  DragValue 0..=9999, language, comma-separated tags, collection checkboxes +
  new collection/add, `save_organization` enabled only when dirty, day matches
  limits); details info adds status+percent, language, series·volume, genre.
  Card/cover show favorite star, progress bar, `"X % · date"` meta; accessible
  label includes status, percent, favorite, last-read. Statistics modal shows
  `stats_time` (`format_duration`: `X Std. Y Min.` / `X Min.` / `X s`),
  `stats_speed` (`N Wörter/Min.`, `—` under 60 s), `stats_completed` (count).
  UI labels are stored in the localized `T` tables inside `shelf.rs` (DE/EN/
  FR/ES), not in JSON catalogs. JSON catalogs add `notice.backup_saved`,
  `notice.restore_done`, `backup.confirm_restore`, `backup.busy`,
  `backup.restore_shelf_only`, `backup.recovery_required` (`{path}`);
  `error.limit_exceeded` now says "Die Datei …".
- **Packaging/docs:** `docs/RELEASE-0.10.0.md`,
  `packaging/README-portable.md` (DE/EN/FR/ES library/backup/update/return),
  and `docs/EINSCHRAENKUNGEN.md` describe 0.10 behaviour and limits. No
  workflow, code or roadmap changes are implied by these notes; 0.10 check
  marks and acceptance are tracked separately and no tests/GitHub results are
  claimed here.

## 1.0.0-rc.1 notes (current)

`1.0.0-rc.1` is a prerelease. `AppData.version` stays 1, `library.sqlite3` and the backup
format are unchanged from 0.10.0, and a 0.10.0 profile loads without migration.
The release ZIP excludes speech models and voices. See the
[RC test report](TESTPROTOKOLL-1.0.0-rc.1.md) for results and open checks.

- **Reading controls:** `Preferences.auto_chapter` defaults to `true` for
  older profiles. It controls page and scroll boundary turns and normal
  `Event::Finished` continuation. Explicit chapter navigation and continuing
  after a chapter-end pause remain available. The chapter header toggles
  `auto_scroll` in scroll mode. `chapter_slider` and volume shortcuts then
  adjust speed; `begin_speech` turns off auto-scroll for every playback
  source. `ReaderOutput.auto_scroll_finished` turns it off at the last
  reachable boundary. Neither preference belongs to `ReadingProfile`.
  `reflow_anchor` preserves a logical text position through repeated
  pagination changes until navigation moves the viewport. The new controls use
  `settings.auto_chapter`, `header.scroll_mode_only`, `header.scroll_faster`
  and `header.scroll_slower` in all four catalogs.
- **Shelf and settings:** the shelf has direct buttons for statistics, backup
  and restore, and a labelled gear at all widths. Author names use text search;
  the dedicated author filter and sort are gone. Appearance, typography and
  pronunciation rules use two columns when space permits. `panel_pair` aligns
  both frames to the taller content in the same pass, including wrapped
  shortcuts and the voice and preview panels. The reset button is centred in
  the settings bar.
- **Chapter-end sleep (`src/tts/mod.rs`, `src/app/speech.rs`,
  `src/ui/header.rs`, `src/ui/speech.rs`):** `SpeechUi.sleep_at_chapter_end:
  bool` is exclusive with `sleep_deadline`. `start_sleep_chapter()` clears the
  deadline and sets the flag; `start_sleep_timer(now, minutes)` clears the flag;
  `cancel_sleep_timer()` clears both. The header sleep-timer menu adds
  `header.sleep_chapter` ("Am Kapitelende stoppen") after the minute choices;
  active state is labelled `header.sleep_chapter_short` with tooltip
  `header.sleep_chapter_active` when space allows, and as a compact selected
  timer icon with the localized tooltip/AccessKit name
  `header.sleep_chapter_active` instead of the short label in narrow headers
  (available width < 388 px, including 360×420 during active playback). When
  `Event::Finished` arrives with chapter mode and a next chapter, the app calls
  `pause_at_chapter_end()`: playback pauses only before the automatic chapter
  change at the last sentence, `paused_at_chapter_end` is set, no chapter is
  loaded and late worker events are ignored; notice `header.sleep_chapter_done`.
  **Fortsetzen** starts the next readable chapter once via
  `continue_with_next_chapter(..)`, consuming the one-shot mode; afterwards
  normal automatic continuation applies. Selection/preview playback, the book
  end and manual chapter changes stop normally; stop, manual chapter change,
  jump and error clear the pause. Normal time timers keep their existing
  deadline behaviour. In the header, chapter navigation buttons are shown when
  `playback == Idle || available >= 450 px`; while playing in narrower windows
  (including 360×420) they are hidden and chapters are changed via
  Alt+Left/Right or Contents until the arrows return at sufficient width.
- **Speech fragments (`src/tts/sentence.rs`, `src/reader/view.rs`):**
  `is_speakable(text)` requires at least one alphanumeric character;
  `block_sentences` skips punctuation-only fragments (isolated `"`, `„...“`,
  ellipses, `" ...`), keeps neighbours' exact offsets and pauses and forces the
  last remaining sentence to `Pause::Paragraph`. Punctuation-only blocks give no
  sentences but count as a paragraph boundary for pauses (unlike decorative
  dividers). `selection_sentences` uses the same filter, so a selection clipped
  to punctuation only yields nothing while normal speech and Unicode stay
  intact. New i18n keys (all four catalogs): `header.sleep_chapter`,
  `header.sleep_chapter_short`, `header.sleep_chapter_active`,
  `header.sleep_chapter_done`.
- **Keyboard and Windows accessibility (`src/reader/view.rs`, `src/app.rs`,
  `src/shelf.rs`, `src/shelf/chapter.rs`, `src/ui/bookmarks.rs`,
  `src/ui/search.rs`, `src/ui/sidebar.rs`, `src/ui/widgets.rs`):**
  The reading document is reachable with Tab. `focus_document_pending`
  restores its keyboard focus after a chapter load. Links, footnotes and images are
  Tab-focusable with visible focus rings and activate on Enter; Esc closes image
  zoom. The accessible reading text exposes plain Unicode without synthetic
  hyphenation or duplicated spread paragraphs. `ReaderView` adds
  `select_all_text()`, `keyboard_selection_ready()`, `handle_selection_keys(ui)`
  and `visible_anchor_screen()`; Ctrl+A selects the current chapter's readable
  text, Ctrl+C copies; Shift+Left/Right moves by grapheme, Ctrl+Shift+Left/Right
  by word, Shift+Up/Down by line, Shift+Home/End per block, Ctrl+Shift+Home/End
  to chapter start/end. Shift+F10/Menu on the focused reading area or shelf card
  opens the same menu as right-click, focuses the first item and returns focus
  on Escape (`show_chapter_menu`, `context_menu_ui`); shelf cards open with
  Enter/Space, carry localized accessible labels and support keyboard sorting,
  filters, details/editor dialogs and focus return (`sync_popup_focus`,
  `clear_popup_focus`, `defer_focus`, `apply_deferred_focus`). Bookmark rows
  expose title + subtitle and focusable Rename/Delete `icon_button`s per row:
  Tab/Shift+Tab reaches the row and icons, Enter opens rename or delete
  confirmation, Enter confirms the name or deletion and Esc cancels (focus
  returns to the row/neighbour); the right-click menu remains. In search, Tab
  reaches the results toggle/list (Enter opens it) and hits are focusable with a
  focus ring and activate with Enter. Escape closes the topmost popup/menu first
  (for example a combo box or option list in Settings, restoring its trigger
  focus via `restore_popup_focus`), then closes Settings and returns to the
  document; dialogs/modals/fullscreen follow in that order. Alt+Shift+Left/Right
  history is unchanged.
- **Packaging/docs:** `docs/RELEASE-1.0.0-rc.1.md` is required by
  `packaging/package.ps1` (`RELEASE-$version.md`); `packaging/README-portable.md`
  (DE/EN/FR/ES) and `docs/EINSCHRAENKUNGEN.md` describe the prerelease
  behaviour. Backup, restore and update instructions from 0.5.0 remain and now
  cover 0.10.0/1.0.0-rc.1 with the previous version kept for return.

## Coordination rules during parallel work

- You may read every file at any time. Only write files you own.
- The skeleton compiles now; keep the crate compiling as you work. If another
  owner's module temporarily breaks your tests, don't fix their files; note it.
- Coordination messages: your final message is read by the coordinator. Report:
  changed files, implemented behaviour, tests executed (with result), open
  points, interface changes needed (with exact input/output example).
- Test data: fixtures appear in `tests/fixtures/`; if not there yet when you
  need them, write unit tests with in-memory/temp data and check again later.
- The coordinator runs final acceptance, package build and measurements.
