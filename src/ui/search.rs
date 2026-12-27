//! Full-text book search: small drop-down dialog under the header and a
//! background worker that scans chapters and streams hits in batches.
//!
//! Hits address text exactly like the reading position does: block index and
//! character offsets (Unicode scalar values) into the block's normalized plain
//! text, `end` exclusive.

use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    self, pos2, vec2, Align, CornerRadius, CursorIcon, Frame, Id, Key, Label, Layout, Margin, Rect,
    RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, UiBuilder, WidgetInfo,
};

use crate::epub::EpubBook;
use crate::model::BookIndex;
use crate::platform::{I18n, Palette};
use crate::reader::parse_chapter;

use super::widgets::{button_surface, icon_button, wrapped_label, Icon};
use super::{ChromeState, Phase};

/// Pause after the last keystroke before a background search starts.
const DEBOUNCE: f64 = 0.12;
/// Upper bound of stored hits per search to keep memory and list bounded.
const MAX_HITS: usize = 10_000;
/// Hits sent from the worker to the UI per channel message.
const BATCH_SIZE: usize = 64;
const EXCERPT_BEFORE: usize = 36;
const EXCERPT_AFTER: usize = 64;
const LIST_ROW_HEIGHT: f32 = 44.0;
const LIST_MAX_HEIGHT: f32 = 220.0;

const FIELD_ID: &str = "search-dialog-field";
const AREA_ID: &str = "search-dialog";

/// One search hit. `start` and `end` are character offsets (Unicode scalar
/// values) into the block's normalized plain text; `end` is exclusive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hit {
    pub chapter: usize,
    pub block: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    hit: Hit,
    excerpt: String,
}

/// Identity of the results currently loaded or scheduled. Any difference
/// cancels the worker and clears the hits.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SearchKey {
    book_id: String,
    query: String,
    case_sensitive: bool,
    whole_words: bool,
    /// `Some` when restricted to one spine chapter.
    chapter: Option<usize>,
}

enum Msg {
    Batch(Vec<Found>),
    Done,
}

/// Transient full-text search state (dialog open, query, options, hits).
pub(crate) struct Search {
    /// Screen rects of the visible highlighted hit lines (union), supplied by the reader.
    pub(crate) highlight: Option<Rect>,
    open: bool,
    query: String,
    case_sensitive: bool,
    whole_words: bool,
    current_chapter_only: bool,
    show_list: bool,
    focus_requested: bool,
    book_id: Option<String>,
    key: Option<SearchKey>,
    restart_at: Option<f64>,
    results: Vec<Found>,
    selected: Option<usize>,
    pending_jump: bool,
    rx: Option<Receiver<Msg>>,
    searching: bool,
    generation: u64,
    current_generation: Arc<AtomicU64>,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            highlight: None,
            open: false,
            query: String::new(),
            case_sensitive: false,
            whole_words: false,
            current_chapter_only: false,
            show_list: false,
            focus_requested: false,
            book_id: None,
            key: None,
            restart_at: None,
            results: Vec::new(),
            selected: None,
            pending_jump: false,
            rx: None,
            searching: false,
            generation: 0,
            current_generation: Arc::new(AtomicU64::new(0)),
        }
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.cancel_worker();
    }
}

impl Search {
    /// Open the dialog and put keyboard focus into the search field. Calling
    /// this while already open re-activates the field and keeps the query and
    /// hits.
    pub(crate) fn open(&mut self) {
        self.open = true;
        self.focus_requested = true;
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// True while a debounce, worker or unread batches may still add hits.
    pub(crate) fn is_busy(&self) -> bool {
        self.searching || self.restart_at.is_some() || self.rx.is_some()
    }

    /// Close the dialog and remove the active hit (highlight). The query and
    /// hits are kept for the next open; the reading position is untouched.
    pub(crate) fn close(&mut self) {
        self.highlight = None;
        self.open = false;
        self.focus_requested = false;
        self.pending_jump = false;
    }

    /// Move to the next/previous hit, wrapping at both ends. Without an active
    /// hit the first (forward) or last (backward) hit is chosen. Does nothing
    /// while the dialog is closed or there are no hits. The jump is delivered
    /// by the next [`Search::show`] call.
    pub(crate) fn step(&mut self, forward: bool) {
        if !self.open || self.results.is_empty() {
            return;
        }
        let len = self.results.len();
        let next = match self.selected {
            None if forward => 0,
            None => len - 1,
            Some(index) if forward => (index + 1) % len,
            Some(index) => (index + len - 1) % len,
        };
        self.selected = Some(next);
        self.pending_jump = true;
    }

    /// Active hit for highlighting while the dialog is open.
    pub(crate) fn active(&self) -> Option<Hit> {
        if !self.open {
            return None;
        }
        self.selected
            .and_then(|index| self.results.get(index))
            .map(|found| found.hit.clone())
    }

    /// Draw the dialog over the top of the area below the header and poll the
    /// background worker. Returns `Some` only when a jump was requested
    /// (navigation key/button, list click, or first hit of a new search).
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        state: &ChromeState<'_>,
        book: &EpubBook,
    ) -> Option<Hit> {
        let ctx = ui.ctx().clone();
        let i18n = state.i18n;
        let palette = state.palette;
        let now = ctx.input(|input| input.time);
        let field_id = Id::unique(FIELD_ID);

        let reading = match &state.phase {
            Phase::Reading { index, chapter } => Some((*index, *chapter)),
            _ => None,
        };
        let Some((index, chapter)) = reading else {
            if self.open || self.book_id.is_some() {
                self.reset_for_book(None);
                self.open = false;
            }
            return None;
        };
        if self.book_id.as_deref() != Some(index.id.as_str()) {
            // Book switch: drop every hit of the previous book.
            self.reset_for_book(Some(index.id.clone()));
        }
        if !self.open {
            return None;
        }

        self.poll();

        // F3 / Shift+F3 are handled by the coordinator through `step()`.
        // Plain Left/Right are taken here before the widgets are drawn, and
        // only when the text field does not own the keyboard, so the arrow
        // keys keep moving the cursor inside the field.
        let field_focused = self.focus_requested || ctx.memory(|m| m.has_focus(field_id));
        let mut step_direction: Option<bool> = None;
        if !field_focused {
            step_direction = take_plain_arrow(&ctx);
        }

        let mut prev_clicked = false;
        let mut next_clicked = false;
        let mut close_clicked = false;
        let mut row_clicked: Option<usize> = None;
        let mut query_changed = false;

        let can_navigate = !self.results.is_empty();
        let total = self.results.len();
        let current = self
            .selected
            .filter(|&index| index < total)
            .map_or(0, |index| index + 1);
        let counter = i18n.tr_args(
            "search.count",
            &[
                ("current", current.to_string().as_str()),
                (
                    "total",
                    if total >= MAX_HITS {
                        format!("{total}+")
                    } else {
                        total.to_string()
                    }
                    .as_str(),
                ),
            ],
        );

        let rest = ui.available_rect_before_wrap();
        let width = (rest.width() - 16.0).clamp(280.0, 620.0);
        let left = rest.center().x - width * 0.5;
        let hit_id = Id::unique(AREA_ID);
        let height = ctx
            .memory(|m| m.area_rect(hit_id))
            .map_or(0., |r| r.height());
        let top = dialog_top(rest, left, width, height, self.highlight);

        let dialog = egui::Area::new(hit_id)
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(left, top))
            .constrain(false)
            .show(&ctx, |ui| {
                Frame::new()
                    .fill(palette.panel)
                    .stroke(Stroke::new(1.0, palette.border))
                    .corner_radius(CornerRadius {
                        nw: 0,
                        ne: 0,
                        sw: 10,
                        se: 10,
                    })
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(width - 24.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let close_label = i18n.tr("search.close");
                                let close = icon_button(
                                    ui,
                                    palette,
                                    Icon::Close,
                                    &close_label,
                                    &close_label,
                                    true,
                                    vec2(28.0, 28.0),
                                );
                                if close.clicked() {
                                    close_clicked = true;
                                }
                                let next_label = i18n.tr("search.next");
                                let next = icon_button(
                                    ui,
                                    palette,
                                    Icon::ChevronRight,
                                    &next_label,
                                    &next_label,
                                    can_navigate,
                                    vec2(28.0, 28.0),
                                );
                                if next.clicked() {
                                    next_clicked = true;
                                }
                                let prev_label = i18n.tr("search.prev");
                                let prev = icon_button(
                                    ui,
                                    palette,
                                    Icon::ChevronLeft,
                                    &prev_label,
                                    &prev_label,
                                    can_navigate,
                                    vec2(28.0, 28.0),
                                );
                                if prev.clicked() {
                                    prev_clicked = true;
                                }
                                ui.add_sized(
                                    vec2(96.0, 24.0),
                                    Label::new(
                                        RichText::new(&counter).size(13.0).color(palette.muted),
                                    )
                                    .halign(Align::RIGHT)
                                    .truncate()
                                    .selectable(false),
                                );
                                let field_width = ui.available_width().max(60.0);
                                let placeholder = i18n.tr("search.placeholder");
                                let field = ui.add_sized(
                                    vec2(field_width, 28.0),
                                    TextEdit::singleline(&mut self.query)
                                        .id(field_id)
                                        .hint_text(placeholder)
                                        .desired_width(field_width),
                                );
                                if self.focus_requested {
                                    field.request_focus();
                                    self.focus_requested = false;
                                }
                                if field.changed() {
                                    query_changed = true;
                                }
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(12.0, 4.0);
                            ui.checkbox(
                                &mut self.current_chapter_only,
                                i18n.tr("search.current_chapter"),
                            );
                            ui.checkbox(&mut self.whole_words, i18n.tr("search.whole_words"));
                            ui.checkbox(&mut self.case_sensitive, i18n.tr("search.case_sensitive"));
                            if ui
                                .selectable_label(self.show_list, i18n.tr("search.results"))
                                .clicked()
                            {
                                self.show_list = !self.show_list;
                            }
                        });
                        if self.show_list {
                            let room = (rest.height() * 0.5 - (ui.cursor().top() - top) - 36.)
                                .max(LIST_ROW_HEIGHT);
                            result_list(
                                ui,
                                room,
                                &self.results,
                                self.selected,
                                self.searching || self.restart_at.is_some(),
                                self.query.trim().is_empty(),
                                index,
                                i18n,
                                palette,
                                &mut row_clicked,
                            );
                        }
                    });
            });

        if dialog.response.rect.height() != height {
            ctx.request_repaint();
        }
        // The result list consumes its own wheel input first; anything left
        // over the dialog must not scroll the chapter underneath.
        let pointer = ctx.input(|input| input.pointer.hover_pos());
        if pointer.is_some_and(|pos| dialog.response.rect.contains(pos)) {
            ctx.input_mut(|input| input.smooth_scroll_delta = egui::Vec2::ZERO);
        }

        if close_clicked {
            ctx.memory_mut(|memory| memory.surrender_focus(field_id));
            self.close();
            return None;
        }
        if step_direction.is_none() {
            if next_clicked {
                step_direction = Some(true);
            } else if prev_clicked {
                step_direction = Some(false);
            }
        }
        if let Some(forward) = step_direction {
            self.step(forward);
        }
        if let Some(index) = row_clicked {
            if index < self.results.len() {
                self.selected = Some(index);
                self.pending_jump = true;
            }
        }

        let desired = if self.query.trim().is_empty() {
            None
        } else {
            Some(SearchKey {
                book_id: index.id.clone(),
                query: self.query.clone(),
                case_sensitive: self.case_sensitive,
                whole_words: self.whole_words,
                chapter: self.current_chapter_only.then_some(chapter),
            })
        };
        if desired != self.key {
            self.key = desired;
            self.cancel_worker();
            self.results.clear();
            self.selected = None;
            self.pending_jump = false;
            self.restart_at =
                self.key
                    .as_ref()
                    .map(|_| if query_changed { now + DEBOUNCE } else { now });
        }
        if let Some(at) = self.restart_at {
            if now >= at {
                self.restart_at = None;
                if let Some(key) = self.key.clone() {
                    self.start_search(book, index, key);
                }
            }
        }
        if self.is_busy() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }

        if self.pending_jump {
            self.pending_jump = false;
            return self.active();
        }
        None
    }

    fn reset_for_book(&mut self, book_id: Option<String>) {
        self.cancel_worker();
        self.highlight = None;
        self.book_id = book_id;
        self.query.clear();
        self.results.clear();
        self.key = None;
        self.selected = None;
        self.pending_jump = false;
        self.restart_at = None;
        self.show_list = false;
    }

    fn cancel_worker(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.current_generation
            .store(self.generation, Ordering::Relaxed);
        self.rx = None;
        self.searching = false;
    }

    fn poll(&mut self) {
        let Some(rx) = self.rx.take() else {
            return;
        };
        let mut done = false;
        loop {
            match rx.try_recv() {
                Ok(Msg::Batch(found)) => {
                    let was_empty = self.results.is_empty();
                    self.results.extend(found);
                    if was_empty && self.selected.is_none() && !self.results.is_empty() {
                        self.selected = Some(0);
                        self.pending_jump = true;
                    }
                }
                Ok(Msg::Done) => {
                    done = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    done = true;
                    break;
                }
            }
        }
        if done {
            self.searching = false;
        } else {
            self.rx = Some(rx);
        }
    }

    fn start_search(&mut self, book: &EpubBook, index: &BookIndex, key: SearchKey) {
        self.cancel_worker();
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.current_generation.store(generation, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.searching = true;
        let paths: Vec<String> = index.chapters.iter().map(|c| c.path.clone()).collect();
        let range = match key.chapter {
            Some(chapter) => chapter..chapter.saturating_add(1).min(paths.len()),
            None => 0..paths.len(),
        };
        let book = book.clone();
        let current = Arc::clone(&self.current_generation);
        let spawned = std::thread::Builder::new()
            .name("full-text-search".to_owned())
            .spawn(move || worker(book, paths, range, key, generation, current, tx));
        if spawned.is_err() {
            self.rx = None;
            self.searching = false;
        }
    }
}

/// Top edge of the floating dialog: under the header unless that would cover
/// the active hit and the bottom edge is free.
fn dialog_top(rest: Rect, left: f32, width: f32, height: f32, highlight: Option<Rect>) -> f32 {
    let height = height.clamp(0.0, rest.height().max(0.0));
    let bottom_top = rest.bottom() - height;
    let upper = Rect::from_min_size(pos2(left, rest.top()), vec2(width, height));
    let lower = Rect::from_min_size(pos2(left, bottom_top), vec2(width, height));
    let covers_hit = highlight.is_some_and(|hit| hit.intersects(upper));
    let bottom_free = highlight.is_none_or(|hit| !hit.intersects(lower));
    if covers_hit && bottom_free {
        bottom_top
    } else {
        rest.top()
    }
}

/// Consume a plain Left/Right arrow press (no modifiers). Returns `Some(true)`
/// for Right and `Some(false)` for Left.
fn take_plain_arrow(ctx: &egui::Context) -> Option<bool> {
    ctx.input_mut(|input| {
        let mut direction = None;
        input.events.retain(|event| {
            if direction.is_some() {
                return true;
            }
            if let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            {
                if !modifiers.alt && !modifiers.ctrl && !modifiers.command && !modifiers.shift {
                    match key {
                        Key::ArrowRight => {
                            direction = Some(true);
                            return false;
                        }
                        Key::ArrowLeft => {
                            direction = Some(false);
                            return false;
                        }
                        _ => {}
                    }
                }
            }
            true
        });
        direction
    })
}

#[allow(clippy::too_many_arguments)]
fn result_list(
    ui: &mut Ui,
    room: f32,
    results: &[Found],
    selected: Option<usize>,
    searching: bool,
    query_empty: bool,
    index: &BookIndex,
    i18n: &I18n,
    palette: &Palette,
    row_clicked: &mut Option<usize>,
) {
    ui.add_space(6.0);
    let separator_y = ui.cursor().top();
    let x_range = ui.available_rect_before_wrap().x_range();
    ui.painter()
        .hline(x_range, separator_y, Stroke::new(1.0, palette.border));
    ui.add_space(6.0);
    if results.is_empty() {
        let text = if query_empty {
            None
        } else if searching {
            Some(i18n.tr("search.searching"))
        } else {
            Some(i18n.tr("search.no_results"))
        };
        if let Some(text) = text {
            wrapped_label(ui, &text, palette.muted, false);
        }
        return;
    }
    let rows = results.len();
    let height = (rows as f32 * LIST_ROW_HEIGHT)
        .min(LIST_MAX_HEIGHT)
        .min(room);
    // Reserve the list rect in the dialog first: the auto-sized Area starts
    // with the previous frame's height, which would otherwise squeeze the
    // scroll area on the first passes.
    let (list_rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(list_rect)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.set_min_size(list_rect.size());
            ui.spacing_mut().item_spacing.y = 0.0;
            ScrollArea::vertical()
                .id_salt("search-result-list")
                .max_height(height)
                .auto_shrink([false, false])
                .show_rows(ui, LIST_ROW_HEIGHT, rows, |ui, range| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for row in range {
                        if result_row(
                            ui,
                            row,
                            results,
                            selected == Some(row),
                            index,
                            i18n,
                            palette,
                        ) {
                            *row_clicked = Some(row);
                        }
                    }
                });
        },
    );
}

fn result_row(
    ui: &mut Ui,
    row: usize,
    results: &[Found],
    active: bool,
    index: &BookIndex,
    i18n: &I18n,
    palette: &Palette,
) -> bool {
    let Some(found) = results.get(row) else {
        return false;
    };
    let width = ui.available_width().max(48.0);
    let (_id, rect) = ui.allocate_space(vec2(width, LIST_ROW_HEIGHT));
    let id = ui.make_persistent_id(("search-result", row));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let chapter_title = index
        .chapters
        .get(found.hit.chapter)
        .and_then(|chapter| chapter.title.as_deref())
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            i18n.tr_args(
                "search.chapter_number",
                &[("number", (found.hit.chapter + 1).to_string().as_str())],
            )
        });
    let accessible = format!("{chapter_title}: {}", found.excerpt);
    response
        .widget_info(|| WidgetInfo::selected(egui::Role::Button, true, active, accessible.clone()));
    let row_rect = rect.shrink2(vec2(0.0, 1.0));
    button_surface(ui, palette, row_rect, &response, active);
    let inner = Rect::from_min_max(
        pos2(rect.left() + 10.0, rect.top() + 3.0),
        pos2(rect.right() - 8.0, rect.bottom() - 3.0),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.set_min_size(inner.size());
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add(
                Label::new(
                    RichText::new(&chapter_title)
                        .size(11.5)
                        .color(palette.muted),
                )
                .truncate()
                .selectable(false),
            );
            ui.add(
                Label::new(RichText::new(&found.excerpt).size(13.0).color(palette.text))
                    .truncate()
                    .selectable(false),
            );
        },
    );
    response.clicked()
}

// ---------------------------------------------------------------------------
// Background worker and matching
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn worker(
    book: EpubBook,
    paths: Vec<String>,
    range: Range<usize>,
    key: SearchKey,
    generation: u64,
    current: Arc<AtomicU64>,
    tx: Sender<Msg>,
) {
    let cancelled = || current.load(Ordering::Relaxed) != generation;
    let Ok(mut archive) = book.archive() else {
        let _ = tx.send(Msg::Done);
        return;
    };
    let mut total = 0usize;
    for chapter in range {
        if cancelled() {
            return;
        }
        let Some(path) = paths.get(chapter) else {
            continue;
        };
        // Unreadable chapters are skipped; the rest of the book stays searchable.
        let Ok(source) = archive.chapter(path) else {
            continue;
        };
        let parsed = parse_chapter(&source);
        let mut batch: Vec<Found> = Vec::new();
        'blocks: for (block, parsed_block) in parsed.blocks.iter().enumerate() {
            if cancelled() {
                return;
            }
            if parsed_block.plain_text.is_empty() {
                continue;
            }
            let chars: Vec<_> = parsed_block.plain_text.chars().collect();
            for (start, end) in match_offsets(
                &chars,
                &key.query,
                key.case_sensitive,
                key.whole_words,
                MAX_HITS - total,
            ) {
                batch.push(Found {
                    hit: Hit {
                        chapter,
                        block,
                        start,
                        end,
                    },
                    excerpt: make_excerpt(&chars, start, end),
                });
                total += 1;
                if total >= MAX_HITS {
                    break 'blocks;
                }
            }
            if batch.len() >= BATCH_SIZE && tx.send(Msg::Batch(std::mem::take(&mut batch))).is_err()
            {
                return;
            }
        }
        if !batch.is_empty() && tx.send(Msg::Batch(batch)).is_err() {
            return;
        }
        if total >= MAX_HITS {
            break;
        }
    }
    let _ = tx.send(Msg::Done);
}

/// Fold one character for case-insensitive matching. `ß`/`ẞ` fold to `ss` so
/// "Straße" and "STRASSE" match each other.
fn push_folded(ch: char, out: &mut Vec<char>, origin: Option<usize>, map: &mut Vec<usize>) {
    if matches!(ch, 'ß' | 'ẞ') {
        for _ in 0..2 {
            out.push('s');
            if let Some(index) = origin {
                map.push(index);
            }
        }
        return;
    }
    for lower in ch.to_lowercase() {
        out.push(lower);
        if let Some(index) = origin {
            map.push(index);
        }
    }
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn word_bounded(hay: &[char], start: usize, end: usize) -> bool {
    let before = start > 0 && is_word_char(hay[start - 1]);
    let after = end < hay.len() && is_word_char(hay[end]);
    !before && !after
}

#[cfg(test)]
fn find_matches(
    text: &str,
    query: &str,
    case_sensitive: bool,
    whole_words: bool,
) -> Vec<(usize, usize)> {
    match_offsets(
        &text.chars().collect::<Vec<_>>(),
        query,
        case_sensitive,
        whole_words,
        MAX_HITS,
    )
}

/// Non-overlapping match ranges `(start, end)` in character offsets.
fn match_offsets(
    hay: &[char],
    query: &str,
    case_sensitive: bool,
    whole_words: bool,
    limit: usize,
) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if query.is_empty() {
        return out;
    }
    if case_sensitive {
        let needle: Vec<char> = query.chars().collect();
        let mut index = 0;
        while index + needle.len() <= hay.len() {
            if hay[index..index + needle.len()] == needle[..]
                && (!whole_words || word_bounded(hay, index, index + needle.len()))
            {
                out.push((index, index + needle.len()));
                if out.len() == limit {
                    break;
                }
                index += needle.len();
            } else {
                index += 1;
            }
        }
        return out;
    }

    let mut folded: Vec<char> = Vec::with_capacity(hay.len());
    let mut origin: Vec<usize> = Vec::with_capacity(hay.len());
    for (index, &ch) in hay.iter().enumerate() {
        push_folded(ch, &mut folded, Some(index), &mut origin);
    }
    let mut needle: Vec<char> = Vec::with_capacity(query.len());
    for ch in query.chars() {
        push_folded(ch, &mut needle, None, &mut Vec::new());
    }
    if needle.is_empty() {
        return out;
    }
    let mut index = 0;
    let mut last_end = 0;
    while index + needle.len() <= folded.len() {
        if folded[index..index + needle.len()] == needle[..] {
            let start = origin[index];
            let end = origin[index + needle.len() - 1] + 1;
            if start >= last_end && (!whole_words || word_bounded(hay, start, end)) {
                out.push((start, end));
                if out.len() == limit {
                    break;
                }
                last_end = end;
                index += needle.len();
                continue;
            }
        }
        index += 1;
    }
    out
}

fn make_excerpt(chars: &[char], start: usize, end: usize) -> String {
    let from = start.saturating_sub(EXCERPT_BEFORE);
    let to = end
        .saturating_add(EXCERPT_AFTER)
        .min(chars.len())
        .min(from + 240);
    let mut excerpt = String::new();
    if from > 0 {
        excerpt.push('…');
    }
    excerpt.extend(&chars[from.min(chars.len())..to]);
    if to < chars.len() {
        excerpt.push('…');
    }
    excerpt
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Language, LanguagePref, Preferences, ThemeMode};
    use eframe::egui::accesskit;
    use eframe::egui::{
        Event, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, RawInput, Shape,
        TouchPhase,
    };
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    const WINDOW_WIDTH: f32 = 900.0;
    const WINDOW_HEIGHT: f32 = 700.0;
    const HEADER: f32 = 48.0;

    fn test_book(chapters: &[(&str, &str)]) -> EpubBook {
        let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
        entries.push(("mimetype".into(), b"application/epub+zip".to_vec()));
        entries.push((
            "META-INF/container.xml".into(),
            br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_vec(),
        ));
        let mut manifest = String::new();
        let mut spine = String::new();
        for index in 0..chapters.len() {
            manifest.push_str(&format!(
                r#"<item id="c{index}" href="ch{index}.xhtml" media-type="application/xhtml+xml"/>"#
            ));
            spine.push_str(&format!(r#"<itemref idref="c{index}"/>"#));
        }
        let opf = format!(
            r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">urn:test</dc:identifier><dc:title>Test Book</dc:title><dc:language>en</dc:language></metadata><manifest>{manifest}</manifest><spine>{spine}</spine></package>"#
        );
        entries.push(("OEBPS/content.opf".into(), opf.into_bytes()));
        for (index, (_, body)) in chapters.iter().enumerate() {
            let xhtml = format!(
                r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>Chapter {}</title></head><body>{body}</body></html>"#,
                index + 1
            );
            entries.push((format!("OEBPS/ch{index}.xhtml"), xhtml.into_bytes()));
        }
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = ZipWriter::new(&mut cursor);
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            for (name, data) in &entries {
                writer
                    .start_file(name.as_str(), options)
                    .expect("start file");
                writer.write_all(data).expect("write file");
            }
            writer.finish().expect("finish zip");
        }
        EpubBook::open_bytes(cursor.into_inner()).expect("test epub opens")
    }

    fn sample_book() -> EpubBook {
        test_book(&[
            (
                "ch0",
                r#"<h1>Kapitel Eins</h1><p>Über die Straße geht der Fuchs. Der Fuchs und die Äpfel.</p><p>the theme the</p>"#,
            ),
            (
                "ch1",
                r#"<h1>Kapitel Zwei</h1><p>Noch ein Fuchs über der Straße.</p><p>STRASSE und ÄPFEL.</p>"#,
            ),
        ])
    }

    fn key_event(key: Key, modifiers: Modifiers) -> Vec<Event> {
        vec![
            Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            },
            Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers,
            },
        ]
    }

    fn wheel_event(pos: Pos2, delta: egui::Vec2) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos),
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta,
                phase: TouchPhase::Move,
                source: MouseWheelSource::Unknown,
                modifiers: Modifiers::NONE,
            },
        ]
    }

    #[derive(Clone, Debug)]
    struct Node {
        label: Option<String>,
        role: accesskit::Role,
        rect: Option<Rect>,
        disabled: bool,
        focused: bool,
    }

    struct Rig {
        ctx: egui::Context,
        search: Search,
        book: EpubBook,
        prefs: Preferences,
        i18n: I18n,
        palette: Palette,
        chapter: usize,
        time: f64,
        shapes: Vec<egui::epaint::ClippedShape>,
        ak: Option<accesskit::TreeUpdate>,
        ppp: f32,
        reserved_top: f32,
        backdrop: bool,
        backdrop_clicks: usize,
        scroll_leftover: egui::Vec2,
    }

    impl Rig {
        fn new(book: EpubBook) -> Self {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let prefs = Preferences::default();
            let palette = Palette::for_mode(ThemeMode::Light);
            palette.apply(&ctx);
            Self {
                ctx,
                search: Search::default(),
                book,
                prefs,
                i18n: I18n::load(LanguagePref::En, Language::En),
                palette,
                chapter: 0,
                time: 0.0,
                shapes: Vec::new(),
                ak: None,
                ppp: 1.0,
                reserved_top: HEADER,
                backdrop: false,
                backdrop_clicks: 0,
                scroll_leftover: egui::Vec2::ZERO,
            }
        }

        fn frame_dt(&mut self, events: Vec<Event>, dt: f64) -> Option<Hit> {
            self.time += dt;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    vec2(WINDOW_WIDTH, WINDOW_HEIGHT),
                )),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let Self {
                ctx,
                search,
                book,
                prefs,
                i18n,
                palette,
                chapter,
                time: _,
                shapes,
                ak,
                ppp,
                reserved_top,
                backdrop,
                backdrop_clicks,
                scroll_leftover,
            } = self;
            let index = book.index();
            let mut hit = None;
            let mut output = ctx.run_ui(raw, |ui| {
                let state = ChromeState {
                    prefs,
                    i18n,
                    palette,
                    phase: Phase::Reading {
                        index,
                        chapter: *chapter,
                    },
                    busy: false,
                    notice: None,
                    active_toc: None,
                };
                let rest = Rect::from_min_max(pos2(0.0, HEADER), pos2(WINDOW_WIDTH, WINDOW_HEIGHT));
                ui.scope_builder(UiBuilder::new().max_rect(rest), |ui| {
                    if *backdrop {
                        let response =
                            ui.interact(rest, Id::unique("search-test-backdrop"), Sense::click());
                        if response.clicked() {
                            *backdrop_clicks += 1;
                        }
                    }
                    hit = search.show(ui, &state, book);
                    *reserved_top = ui.available_rect_before_wrap().top();
                    *scroll_leftover = ctx.input(|input| input.smooth_scroll_delta);
                });
            });
            *shapes = std::mem::take(&mut output.shapes);
            *ak = output.platform_output.accesskit_update.clone();
            *ppp = ctx.pixels_per_point();
            output.textures_delta.clear();
            hit
        }

        fn frame(&mut self, events: Vec<Event>) -> Option<Hit> {
            self.frame_dt(events, 0.016)
        }

        fn open(&mut self) {
            self.search.open();
            let _ = self.frame(Vec::new());
        }

        fn open_and_type(&mut self, text: &str) {
            self.open();
            let _ = self.frame(vec![Event::Text(text.to_owned())]);
        }

        /// Run frames until the worker is done; returns every jump requested.
        fn wait_idle(&mut self) -> Vec<Hit> {
            let mut jumps = Vec::new();
            for _ in 0..400 {
                if let Some(hit) = self.frame_dt(Vec::new(), 0.03) {
                    jumps.push(hit);
                }
                if !self.search.searching
                    && self.search.restart_at.is_none()
                    && self.search.rx.is_none()
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(
                self.search.rx.is_none() && !self.search.searching,
                "search worker did not finish"
            );
            jumps
        }

        fn nodes(&self) -> Vec<Node> {
            let Some(update) = &self.ak else {
                return Vec::new();
            };
            let ppp = self.ppp as f64;
            update
                .nodes
                .iter()
                .map(|(id, node)| Node {
                    label: node.label().map(str::to_owned),
                    role: node.role(),
                    rect: node.bounds().map(|bounds| {
                        Rect::from_min_max(
                            pos2((bounds.x0 / ppp) as f32, (bounds.y0 / ppp) as f32),
                            pos2((bounds.x1 / ppp) as f32, (bounds.y1 / ppp) as f32),
                        )
                    }),
                    disabled: node.is_disabled(),
                    focused: update.focus == *id,
                })
                .collect()
        }

        fn button(&self, label: &str) -> Node {
            let found: Vec<Node> = self
                .nodes()
                .into_iter()
                .filter(|node| {
                    node.label.as_deref() == Some(label) && node.role == accesskit::Role::Button
                })
                .collect();
            assert_eq!(found.len(), 1, "button {label:?} unique");
            found.into_iter().next().expect("button present")
        }

        fn checkbox(&self, label: &str) -> Node {
            let found: Vec<Node> = self
                .nodes()
                .into_iter()
                .filter(|node| {
                    node.label.as_deref() == Some(label) && node.role == accesskit::Role::CheckBox
                })
                .collect();
            assert_eq!(found.len(), 1, "checkbox {label:?} unique");
            found.into_iter().next().expect("checkbox present")
        }

        fn click(&mut self, pos: Pos2) -> Option<Hit> {
            let _ = self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ]);
            self.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }])
        }

        fn click_button(&mut self, label: &str) -> Option<Hit> {
            let node = self.button(label);
            let pos = node.rect.expect("button bounds").center();
            self.click(pos)
        }

        fn click_checkbox(&mut self, label: &str) {
            let node = self.checkbox(label);
            let pos = node.rect.expect("checkbox bounds").center();
            let _ = self.click(pos);
        }

        fn texts(&self) -> Vec<String> {
            fn walk(shape: &Shape, out: &mut Vec<String>) {
                match shape {
                    Shape::Text(text) => out.push(text.galley.job.text.clone()),
                    Shape::Vec(inner) => {
                        for shape in inner {
                            walk(shape, out);
                        }
                    }
                    _ => {}
                }
            }
            let mut out = Vec::new();
            for primitive in &self.shapes {
                walk(&primitive.shape, &mut out);
            }
            out
        }

        fn has_text(&self, needle: &str) -> bool {
            self.texts().iter().any(|text| text.contains(needle))
        }

        fn field_focused(&self) -> bool {
            self.ctx.memory(|m| m.has_focus(Id::unique(FIELD_ID)))
        }

        fn dialog_rect(&self) -> Rect {
            self.ctx
                .memory(|m| m.area_rect(Id::unique(AREA_ID)))
                .expect("dialog area rect")
        }
    }

    fn slice_of(book: &EpubBook, hit: &Hit) -> String {
        let index = book.index();
        let source = book
            .chapter(&index.chapters[hit.chapter].path)
            .expect("chapter");
        let parsed = parse_chapter(&source);
        let chars: Vec<char> = parsed.blocks[hit.block].plain_text.chars().collect();
        chars[hit.start..hit.end].iter().collect()
    }

    #[test]
    fn matching_handles_case_umlauts_sharp_s_and_whole_words() {
        let text = "Über Äpfel und über Äpfel. Straße, STRASSE, Straße.";
        let chars: Vec<char> = text.chars().collect();
        let collect = |ranges: &[(usize, usize)]| -> Vec<String> {
            ranges
                .iter()
                .map(|&(start, end)| chars[start..end].iter().collect())
                .collect()
        };

        let insensitive = find_matches(text, "über", false, false);
        assert_eq!(collect(&insensitive), vec!["Über", "über"]);
        let sensitive = find_matches(text, "über", true, false);
        assert_eq!(collect(&sensitive), vec!["über"]);
        assert!(find_matches(text, "Über", true, false).len() == 1);
        assert!(find_matches(text, "ÜBER", true, false).is_empty());

        // Whole words: "über" still matches both (bounded by spaces/punctuation).
        assert_eq!(find_matches(text, "über", false, true).len(), 2);
        // Partial word is rejected with whole_words only.
        let partial = find_matches("the theme the", "the", false, false);
        assert_eq!(partial.len(), 3);
        let whole = find_matches("the theme the", "the", false, true);
        assert_eq!(whole, vec![(0, 3), (10, 13)]);

        // Sharp s folds like "ss" in both directions.
        let strasse = find_matches(text, "STRASSE", false, false);
        assert_eq!(collect(&strasse), vec!["Straße", "STRASSE", "Straße"]);
        let strasse_lower = find_matches(text, "straße", false, false);
        assert_eq!(collect(&strasse_lower), vec!["Straße", "STRASSE", "Straße"]);
        let upper = find_matches("STRASSE", "straße", false, false);
        assert_eq!(upper, vec![(0, 7)]);

        // Non-overlapping repeated matches and empty queries.
        assert_eq!(
            find_matches("aaaa", "aa", false, false),
            vec![(0, 2), (2, 4)]
        );
        assert_eq!(
            find_matches("aaaa", "aa", true, false),
            vec![(0, 2), (2, 4)]
        );
        assert!(find_matches(text, "", false, false).is_empty());

        // Character offsets, not byte offsets, with multibyte text before the hit.
        let umlaut = "ÄÖÜ äöü Fuchs";
        let hit = find_matches(umlaut, "fuchs", false, false);
        let chars: Vec<char> = umlaut.chars().collect();
        assert_eq!(hit, vec![(8, 13)]);
        assert_eq!(
            chars[hit[0].0..hit[0].1].iter().collect::<String>(),
            "Fuchs"
        );
    }

    #[test]
    #[ignore = "release performance check with a synthetic 1,000,000-word book"]
    fn million_word_search_and_chapter_load() {
        let body = format!("<p>{} Ende</p>", "Äpfel und Birnen ".repeat(3333));
        let book = test_book(&vec![("chapter", body.as_str()); 100]);
        let start = std::time::Instant::now();
        let paths: Vec<_> = book
            .index()
            .chapters
            .iter()
            .map(|c| c.path.clone())
            .collect();
        let (tx, rx) = mpsc::channel();
        let key = SearchKey {
            book_id: book.index().id.clone(),
            query: "ende".into(),
            case_sensitive: false,
            whole_words: true,
            chapter: None,
        };
        worker(
            book.clone(),
            paths,
            0..100,
            key,
            0,
            Arc::new(AtomicU64::new(0)),
            tx,
        );
        let hits: usize = rx
            .into_iter()
            .map(|msg| match msg {
                Msg::Batch(items) => items.len(),
                Msg::Done => 0,
            })
            .sum();
        assert_eq!(hits, 100);
        let elapsed = start.elapsed();
        let start = std::time::Instant::now();
        for chapter in &book.index().chapters {
            let parsed = parse_chapter(&book.chapter(&chapter.path).unwrap());
            assert_eq!(parsed.blocks.len(), 1);
        }
        eprintln!(
            "1M words, 100 chapters: search {elapsed:?}; single chapter read + parse mean {:?}",
            start.elapsed() / 100
        );
    }

    #[test]
    fn background_search_finds_hits_across_chapters_in_order() {
        let book = sample_book();
        let mut rig = Rig::new(book.clone());
        rig.open();
        assert!(rig.field_focused(), "focus starts in the search field");
        rig.frame(vec![Event::Text("fuchs".to_owned())]);
        let jumps = rig.wait_idle();

        // Hits in reading order: chapter 0 (two) before chapter 1 (one).
        let found: Vec<Hit> = rig.search.results.iter().map(|f| f.hit.clone()).collect();
        assert_eq!(found.len(), 3);
        assert!(found.windows(2).all(|pair| {
            (pair[0].chapter, pair[0].block, pair[0].start)
                <= (pair[1].chapter, pair[1].block, pair[1].start)
        }));
        assert_eq!(found.iter().filter(|hit| hit.chapter == 0).count(), 2);
        assert_eq!(found.iter().filter(|hit| hit.chapter == 1).count(), 1);
        for hit in &found {
            assert_eq!(slice_of(&book, hit), "Fuchs");
        }
        // Only the first hit jumps automatically; the active one is reported.
        assert_eq!(jumps, vec![found[0].clone()]);
        assert_eq!(rig.search.active(), Some(found[0].clone()));
        // Counter and list content are rendered.
        assert!(rig.has_text("1 of 3"), "counter text: {:?}", rig.texts());
        assert!(!rig.search.show_list);
        assert!(!rig.has_text("Noch ein Fuchs"));
    }

    #[test]
    fn step_wraps_and_navigation_buttons_report_jumps() {
        let book = sample_book();
        let mut rig = Rig::new(book.clone());
        rig.open_and_type("fuchs");
        let jumps = rig.wait_idle();
        assert_eq!(jumps.len(), 1);
        let found: Vec<Hit> = rig.search.results.iter().map(|f| f.hit.clone()).collect();
        assert_eq!(rig.search.active(), Some(found[0].clone()));

        // Forward (F3 is triggered by the coordinator through step()), wrapping
        // back to the first hit.
        rig.search.step(true);
        assert_eq!(rig.frame(Vec::new()), Some(found[1].clone()));
        rig.search.step(true);
        assert_eq!(rig.frame(Vec::new()), Some(found[2].clone()));
        assert!(rig.has_text("3 of 3"));
        rig.search.step(true);
        assert_eq!(rig.frame(Vec::new()), Some(found[0].clone()));
        assert!(rig.has_text("1 of 3"));

        // Backward (Shift+F3), wrapping to the last hit.
        rig.search.step(false);
        assert_eq!(rig.frame(Vec::new()), Some(found[2].clone()));
        rig.search.step(false);
        assert_eq!(rig.frame(Vec::new()), Some(found[1].clone()));

        // F3 key presses are not handled inside the dialog; the coordinator
        // alone decides via step().
        let _ = rig.frame(key_event(Key::F3, Modifiers::NONE));
        assert_eq!(rig.search.active(), Some(found[1].clone()));

        // Arrow buttons in the dialog do the same and are enabled.
        let next_button = rig.button("Next match");
        assert!(!next_button.disabled);
        let clicked = rig.click_button("Next match");
        assert_eq!(clicked, Some(found[2].clone()));
        let clicked = rig.click_button("Previous match");
        assert_eq!(clicked, Some(found[1].clone()));

        // step() directly wraps both ways and is delivered by show().
        rig.search.step(true);
        assert_eq!(rig.frame(Vec::new()), Some(found[2].clone()));
        rig.search.step(true);
        assert_eq!(rig.frame(Vec::new()), Some(found[0].clone()));
        rig.search.step(false);
        assert_eq!(rig.frame(Vec::new()), Some(found[2].clone()));
    }

    #[test]
    fn arrows_move_cursor_in_field_and_navigate_when_field_is_not_focused() {
        let book = sample_book();
        let mut rig = Rig::new(book.clone());
        rig.open_and_type("fuchs");
        rig.wait_idle();
        assert!(rig.field_focused());
        let active_before = rig.search.active();
        // Field owns the keyboard: Left/Right stay available for the cursor.
        let hit = rig.frame(key_event(Key::ArrowRight, Modifiers::NONE));
        assert_eq!(hit, None);
        assert_eq!(rig.search.active(), active_before);
        let hit = rig.frame(key_event(Key::ArrowLeft, Modifiers::NONE));
        assert_eq!(hit, None);
        assert_eq!(rig.search.active(), active_before);

        // Move focus to a checkbox: plain arrows now navigate hits.
        rig.click_checkbox("Whole words");
        rig.wait_idle();
        assert!(!rig.field_focused());
        let found: Vec<Hit> = rig.search.results.iter().map(|f| f.hit.clone()).collect();
        assert_eq!(found.len(), 3, "fuchs stays a whole word everywhere");
        let hit = rig.frame(key_event(Key::ArrowRight, Modifiers::NONE));
        assert_eq!(hit, Some(found[1].clone()));
        let hit = rig.frame(key_event(Key::ArrowLeft, Modifiers::NONE));
        assert_eq!(hit, Some(found[0].clone()));
    }

    #[test]
    fn scope_options_and_case_narrow_the_results() {
        let book = sample_book();
        let mut rig = Rig::new(book.clone());
        rig.open_and_type("über");
        let jumps = rig.wait_idle();
        // Case-insensitive: "Über" (ch0) and "über" (ch1).
        assert_eq!(rig.search.results.len(), 2);
        assert_eq!(jumps.len(), 1);

        // Restrict to the current chapter (chapter 0).
        rig.click_checkbox("Current chapter only");
        let jumps = rig.wait_idle();
        assert_eq!(rig.search.results.len(), 1);
        assert!(rig.search.results.iter().all(|f| f.hit.chapter == 0));
        assert_eq!(jumps.len(), 1);
        assert!(rig.has_text("1 of 1"));

        // Switching the current chapter while restricted re-runs the search.
        rig.chapter = 1;
        let jumps = rig.wait_idle();
        assert_eq!(rig.search.results.len(), 1);
        assert!(rig.search.results.iter().all(|f| f.hit.chapter == 1));
        assert_eq!(jumps.len(), 1);

        // Match case with a lower-case query only finds the lower-case hit.
        rig.click_checkbox("Match case");
        rig.wait_idle();
        assert_eq!(rig.search.results.len(), 1);
        assert_eq!(slice_of(&book, &rig.search.results[0].hit), "über");
        // Back to case-insensitive in the whole book: both hits again.
        rig.click_checkbox("Current chapter only");
        rig.click_checkbox("Match case");
        rig.wait_idle();
        assert_eq!(rig.search.results.len(), 2);
    }

    #[test]
    fn whole_words_option_rejects_partial_words() {
        let book = sample_book();
        let mut rig = Rig::new(book);
        rig.open_and_type("Fuch");
        let jumps = rig.wait_idle();
        assert_eq!(
            rig.search.results.len(),
            3,
            "partial word hits without the option"
        );
        assert_eq!(jumps.len(), 1);
        rig.click_checkbox("Whole words");
        let jumps = rig.wait_idle();
        assert!(rig.search.results.is_empty(), "Fuch is not a whole word");
        assert!(jumps.is_empty());
        assert!(rig.search.active().is_none());

        let mut rig = Rig::new(sample_book());
        rig.open_and_type("Fuchs");
        rig.wait_idle();
        rig.click_checkbox("Whole words");
        let jumps = rig.wait_idle();
        assert_eq!(rig.search.results.len(), 3);
        assert_eq!(jumps.len(), 1, "new option re-jumps to the first hit");
        assert!(!rig.search.results.is_empty());
    }

    #[test]
    fn results_list_expands_and_row_click_jumps_to_that_hit() {
        let book = sample_book();
        let mut rig = Rig::new(book.clone());
        rig.open_and_type("fuchs");
        rig.wait_idle();
        assert!(!rig.has_text("No matches"));

        let _ = rig.click_button("Results");
        assert!(rig.search.show_list);
        for _ in 0..4 {
            assert_eq!(rig.frame(Vec::new()), None);
        }
        let texts = rig.texts();
        assert!(
            texts
                .iter()
                .any(|text| text.contains("Der Fuchs und die Äpfel")),
            "excerpt shown: {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("Noch ein Fuchs")),
            "{texts:?}"
        );

        // Result rows are the buttons whose label carries an excerpt with "Fuchs".
        let rows: Vec<Node> = rig
            .nodes()
            .into_iter()
            .filter(|node| {
                node.role == accesskit::Role::Button
                    && node
                        .label
                        .as_deref()
                        .is_some_and(|label| label.contains("Fuchs"))
            })
            .collect();
        assert_eq!(rows.len(), 3, "three result rows with accessible labels");
        let third = rows
            .iter()
            .find(|node| {
                node.label
                    .as_deref()
                    .is_some_and(|label| label.contains("Noch ein Fuchs"))
            })
            .expect("chapter 2 row");
        let pos = third.rect.expect("row bounds").center();
        let hit = rig.click(pos);
        assert_eq!(hit, Some(rig.search.results[2].hit.clone()));
        assert_eq!(rig.search.active(), Some(rig.search.results[2].hit.clone()));
        assert_eq!(rig.frame(Vec::new()), None, "jump is delivered only once");
        assert!(rig.has_text("3 of 3"));
    }

    #[test]
    fn close_button_removes_highlight_and_returns_focus() {
        let book = sample_book();
        let mut rig = Rig::new(book.clone());
        rig.open_and_type("fuchs");
        rig.wait_idle();
        assert!(rig.search.active().is_some());
        let hit = rig.click_button("Close search");
        assert_eq!(hit, None);
        assert!(!rig.search.is_open());
        assert_eq!(rig.search.active(), None);
        let _ = rig.frame(Vec::new());
        assert!(!rig.field_focused(), "focus is released after closing");
        assert!(!rig.has_text("1 of 3"));

        // Reopening keeps query and hits and activates the field again.
        rig.open();
        assert!(rig.search.is_open());
        assert_eq!(rig.search.query, "fuchs");
        assert_eq!(rig.search.results.len(), 3);
        assert!(rig.field_focused());
        assert!(rig.has_text("1 of 3"));
        assert_eq!(rig.search.active(), Some(rig.search.results[0].hit.clone()));

        // Esc is handled by the coordinator via close(): no active hit after.
        rig.search.close();
        let _ = rig.frame(Vec::new());
        assert_eq!(rig.search.active(), None);
        assert!(!rig.has_text("1 of 3"));
    }

    #[test]
    fn empty_query_missing_hits_and_navigation_disabled_keep_position() {
        let book = sample_book();
        let mut rig = Rig::new(book.clone());
        rig.open();
        let _ = rig.frame(Vec::new());
        assert!(rig.field_focused());
        assert!(rig.button("Next match").disabled);
        assert!(rig.button("Previous match").disabled);
        rig.search.step(true);
        assert_eq!(rig.frame(Vec::new()), None);
        assert_eq!(rig.search.active(), None);
        rig.search.step(false);
        assert_eq!(rig.frame(Vec::new()), None);
        assert!(rig.has_text("0 of 0"));

        // Query without hits: no jump, navigation disabled, "No matches".
        let _ = rig.frame(vec![Event::Text("xyzzy".to_owned())]);
        let jumps = rig.wait_idle();
        assert!(jumps.is_empty());
        assert!(rig.search.results.is_empty());
        assert!(rig.search.active().is_none());
        assert!(rig.button("Next match").disabled);
        assert!(rig.button("Previous match").disabled);
        rig.click_button("Results");
        assert!(rig.has_text("No matches"));
        rig.search.step(true);
        assert_eq!(rig.frame(Vec::new()), None);
        rig.search.step(false);
        assert_eq!(rig.frame(Vec::new()), None);
    }

    #[test]
    fn search_and_results_overlay_leave_the_reading_area_unchanged() {
        let mut rig = Rig::new(sample_book());
        assert_eq!(rig.reserved_top, HEADER);
        rig.open_and_type("fuchs");
        rig.wait_idle();
        assert_eq!(rig.reserved_top, HEADER);
        let initial = rig.dialog_rect();
        assert_eq!(initial.top(), HEADER);
        let _ = rig.click_button("Results");
        let _ = rig.frame(Vec::new());
        let expanded = rig.dialog_rect();
        assert!(expanded.height() > initial.height());
        assert_eq!(
            expanded.top(),
            HEADER,
            "expanding keeps the dialog under the header"
        );
        assert_eq!(
            rig.reserved_top, HEADER,
            "expanding reserves no reader space"
        );

        // An active hit under the top dialog moves it to the bottom, where the
        // hit stays visible and the dialog stays put on later frames.
        let hit = Rect::from_min_size(
            pos2(initial.center().x - 40.0, HEADER + 8.0),
            vec2(80.0, 16.0),
        );
        rig.search.highlight = Some(hit);
        let _ = rig.frame(Vec::new());
        let bottom = rig.dialog_rect();
        assert!(
            !bottom.intersects(hit),
            "active hit is covered: {bottom:?} {hit:?}"
        );
        assert!(
            (bottom.bottom() - WINDOW_HEIGHT).abs() <= 1.0,
            "dialog sits at the bottom: {bottom:?}"
        );
        for _ in 0..4 {
            let _ = rig.frame(Vec::new());
            assert_eq!(rig.dialog_rect(), bottom, "dialog position stays stable");
        }
        assert_eq!(rig.reserved_top, HEADER);

        // A hit far from the top dialog brings it back under the header.
        rig.search.highlight = Some(Rect::from_min_size(
            pos2(initial.center().x - 40.0, WINDOW_HEIGHT - 30.0),
            vec2(80.0, 16.0),
        ));
        let _ = rig.frame(Vec::new());
        assert_eq!(rig.dialog_rect().top(), HEADER);

        rig.search.close();
        let _ = rig.frame(Vec::new());
        assert_eq!(rig.reserved_top, HEADER, "nothing reserved after close");
    }

    #[test]
    fn dialog_position_prefers_the_header_and_bottoms_only_when_free() {
        let rest = Rect::from_min_max(pos2(0.0, HEADER), pos2(WINDOW_WIDTH, WINDOW_HEIGHT));
        let left = 140.0;
        let width = 620.0;
        let height = 200.0;
        let hit = |y: f32| Some(Rect::from_min_size(pos2(300.0, y), vec2(80.0, 20.0)));
        // Nothing to avoid: pinned below the header.
        assert_eq!(dialog_top(rest, left, width, height, None), HEADER);
        // Hit beside the dialog horizontally does not push it down.
        let beside = Some(Rect::from_min_size(
            pos2(10.0, HEADER + 10.0),
            vec2(80.0, 20.0),
        ));
        assert_eq!(dialog_top(rest, left, width, height, beside), HEADER);
        // Hit under the top dialog and clear of the bottom one: move down.
        assert_eq!(
            dialog_top(rest, left, width, height, hit(HEADER + 8.0)),
            500.0
        );
        // Hit near the bottom edge: top dialog hides nothing.
        assert_eq!(dialog_top(rest, left, width, height, hit(640.0)), HEADER);
        // Hit overlapping both possible places: stay under the header.
        assert_eq!(
            dialog_top(
                rest,
                left,
                width,
                height,
                Some(Rect::from_min_size(
                    pos2(300.0, HEADER + 8.0),
                    vec2(80.0, 600.0)
                ))
            ),
            HEADER
        );
        // First sizing pass has no height yet; tall dialogs clamp inside rest.
        assert_eq!(
            dialog_top(rest, left, width, 0.0, hit(HEADER + 8.0)),
            HEADER
        );
        assert_eq!(
            dialog_top(rest, left, width, 900.0, hit(HEADER + 8.0)),
            HEADER
        );
    }

    #[test]
    fn clicks_on_the_dialog_do_not_reach_the_reader_behind_it() {
        let mut rig = Rig::new(sample_book());
        rig.backdrop = true;
        rig.open_and_type("fuchs");
        rig.wait_idle();
        let dialog = rig.dialog_rect();
        let outside = pos2(dialog.left() - 20.0, HEADER + 20.0);
        let _ = rig.click(outside);
        assert_eq!(
            rig.backdrop_clicks, 1,
            "backdrop receives clicks outside the dialog"
        );
        let inside = pos2(dialog.left() + 4.0, dialog.center().y);
        let _ = rig.click(inside);
        assert_eq!(
            rig.backdrop_clicks, 1,
            "click must not pass through the dialog"
        );
        let _ = rig.frame(Vec::new());
        assert_eq!(
            rig.backdrop_clicks, 1,
            "click must not pass through the dialog"
        );
    }

    #[test]
    fn result_list_scrolls_instead_of_the_chapter_and_dialog_swallows_wheel() {
        let body = format!("<p>{}</p>", "Fuchs und Äpfel. ".repeat(40));
        let mut rig = Rig::new(test_book(&[("many", body.as_str())]));
        rig.open_and_type("fuchs");
        let jumps = rig.wait_idle();
        assert_eq!(jumps.len(), 1);
        assert_eq!(rig.search.results.len(), 40);
        let _ = rig.click_button("Results");
        for _ in 0..3 {
            let _ = rig.frame(Vec::new());
        }
        let dialog = rig.dialog_rect();
        let row_tops = |rig: &Rig| -> Vec<f32> {
            rig.nodes()
                .into_iter()
                .filter(|node| {
                    node.role == accesskit::Role::Button
                        && node
                            .label
                            .as_deref()
                            .is_some_and(|label| label.contains("Fuchs"))
                })
                .filter_map(|node| node.rect.map(|rect| rect.top()))
                .collect()
        };
        let before = row_tops(&rig);
        assert!(!before.is_empty(), "visible result rows");
        let list_pos = pos2(dialog.center().x, dialog.bottom() - 100.0);
        let mut moved = false;
        for _ in 0..12 {
            let _ = rig.frame(wheel_event(list_pos, vec2(0.0, -40.0)));
            assert_eq!(
                rig.scroll_leftover,
                egui::Vec2::ZERO,
                "wheel over the list leaked to the chapter"
            );
            if row_tops(&rig) != before {
                moved = true;
            }
        }
        assert!(moved, "wheel over the result list scrolls its rows");
        assert_eq!(
            rig.dialog_rect(),
            dialog,
            "scrolling the list keeps the dialog in place"
        );
        assert_eq!(rig.reserved_top, HEADER);

        // Wheel over the dialog controls is also swallowed instead of scrolling
        // the chapter behind it.
        for _ in 0..20 {
            let _ = rig.frame_dt(Vec::new(), 0.05);
        }
        let header_pos = pos2(dialog.left() + 6.0, dialog.top() + 6.0);
        let _ = rig.frame(wheel_event(header_pos, vec2(0.0, -40.0)));
        assert_eq!(rig.scroll_leftover, egui::Vec2::ZERO);
    }

    #[test]
    fn fast_typing_only_jumps_to_the_latest_query() {
        let book = sample_book();
        let mut rig = Rig::new(book.clone());
        rig.open();
        // Three quick edits within the debounce window.
        for text in ["f", "u", "c"] {
            let _ = rig.frame_dt(vec![Event::Text(text.to_owned())], 0.01);
        }
        assert_eq!(rig.search.query, "fuc");
        assert!(rig.search.results.is_empty());
        let jumps = rig.wait_idle();
        assert_eq!(rig.search.results.len(), 3);
        assert_eq!(jumps.len(), 1, "only the final query jumps");
        for hit in rig.search.results.iter().map(|f| &f.hit) {
            assert_eq!(slice_of(&book, hit), "Fuc", "case-insensitive prefix match");
        }
        // Late results of older queries never leak in.
        for _ in 0..5 {
            let _ = rig.frame_dt(Vec::new(), 0.03);
        }
        assert_eq!(rig.search.results.len(), 3);
    }

    #[test]
    fn book_switch_discards_stale_hits_and_jumps() {
        let book = sample_book();
        let mut rig = Rig::new(book);
        rig.open_and_type("fuchs");
        rig.wait_idle();
        assert_eq!(rig.search.results.len(), 3);

        // Switch to another book (different id): old hits must disappear.
        rig.book = test_book(&[("only", "<p>Ein ganz anderes Buch mit Fuchs.</p>")]);
        let hit = rig.frame(Vec::new());
        assert_eq!(hit, None);
        assert_eq!(rig.search.active(), None);
        assert!(rig.search.results.is_empty());
        assert_eq!(rig.search.query, "");
        assert!(rig.search.is_open());
        // Search in the new book finds only its own hit.
        let _ = rig.frame(vec![Event::Text("fuchs".to_owned())]);
        let jumps = rig.wait_idle();
        assert_eq!(rig.search.results.len(), 1);
        assert_eq!(rig.search.results[0].hit.chapter, 0);
        assert_eq!(jumps.len(), 1);
        assert_eq!(slice_of(&rig.book, &jumps[0]), "Fuchs");
    }

    #[test]
    fn closing_while_debouncing_still_searches_after_reopen() {
        let book = sample_book();
        let mut rig = Rig::new(book);
        rig.open();
        let _ = rig.frame(vec![Event::Text("fuchs".to_owned())]);
        // Close before the debounce elapsed.
        rig.search.close();
        let _ = rig.frame_dt(Vec::new(), 0.03);
        assert!(rig.search.results.is_empty());
        rig.open();
        let jumps = rig.wait_idle();
        assert_eq!(rig.search.results.len(), 3);
        assert_eq!(jumps.len(), 1);
    }

    #[test]
    fn search_catalog_keys_exist_in_all_languages() {
        let keys = [
            "search.open",
            "search.placeholder",
            "search.count",
            "search.prev",
            "search.next",
            "search.close",
            "search.current_chapter",
            "search.whole_words",
            "search.case_sensitive",
            "search.results",
            "search.chapter_number",
            "search.no_results",
            "search.searching",
        ];
        for language in [Language::En, Language::De, Language::Fr, Language::Es] {
            let i18n = I18n::load(LanguagePref::System, language);
            for key in keys {
                let text = i18n.tr(key);
                assert_ne!(text, key, "{}: missing {key}", language.code());
            }
        }
        let de = I18n::load(LanguagePref::De, Language::En);
        assert_eq!(de.tr("search.open"), "Suche");
        assert_eq!(
            de.tr_args("search.count", &[("current", "3"), ("total", "17")]),
            "3 von 17"
        );
    }

    fn has_focus_ring(
        shapes: &[egui::epaint::ClippedShape],
        row: Rect,
        accent: egui::Color32,
    ) -> bool {
        fn walk(shape: &Shape, row: Rect, accent: egui::Color32, found: &mut bool) {
            match shape {
                Shape::Rect(rect) => {
                    if rect.stroke.width >= 1.5
                        && rect.stroke.color == accent
                        && rect.rect.intersects(row)
                        && rect.rect.width() >= row.width() - 6.0
                    {
                        *found = true;
                    }
                }
                Shape::Vec(inner) => {
                    for shape in inner {
                        walk(shape, row, accent, found);
                    }
                }
                _ => {}
            }
        }
        let mut found = false;
        for clipped in shapes {
            walk(&clipped.shape, row, accent, &mut found);
        }
        found
    }

    #[test]
    fn search_results_are_keyboard_reachable_focused_and_activate_with_enter() {
        let book = sample_book();
        let mut rig = Rig::new(book);
        rig.open_and_type("fuchs");
        rig.wait_idle();

        // Keyboard only: Tab to the Results toggle and expand the list.
        let mut reached_toggle = false;
        for _ in 0..12 {
            let _ = rig.frame(key_event(Key::Tab, Modifiers::NONE));
            if rig
                .nodes()
                .iter()
                .any(|n| n.focused && n.label.as_deref() == Some("Results"))
            {
                reached_toggle = true;
                break;
            }
        }
        assert!(reached_toggle, "Tab reaches the Results toggle");
        let _ = rig.frame(key_event(Key::Enter, Modifiers::NONE));
        assert!(rig.search.show_list, "Enter expands the result list");
        for _ in 0..4 {
            let _ = rig.frame(Vec::new());
        }

        // Tab into the result rows; the focused row draws an accent ring.
        let mut focused_row = None;
        for _ in 0..10 {
            let _ = rig.frame(key_event(Key::Tab, Modifiers::NONE));
            let nodes = rig.nodes();
            if let Some(node) = nodes.iter().find(|n| {
                n.focused
                    && n.role == accesskit::Role::Button
                    && n.label
                        .as_deref()
                        .is_some_and(|label| label.contains("Noch ein Fuchs"))
            }) {
                focused_row = node.rect;
                break;
            }
        }
        let row = focused_row.expect("Tab reaches the third result row");
        assert!(
            has_focus_ring(&rig.shapes, row, rig.palette.accent),
            "focused result row paints an accent focus ring"
        );

        let expected = rig.search.results[2].hit.clone();
        let hit = rig.frame(key_event(Key::Enter, Modifiers::NONE));
        assert_eq!(hit, Some(expected.clone()), "Enter selects the result");
        assert_eq!(rig.search.active(), Some(expected));
    }
}
