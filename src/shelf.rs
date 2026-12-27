//! Library shelf: a responsive, virtualized cover grid with search and sort,
//! a details/context-menu flow (read, edit, export,
//! delete with confirmation) and an editor dialog for metadata.
//! The editor tracks unsaved changes and asks before discarding
//! them, including on window close.

use std::collections::HashMap;
#[cfg(test)]
use std::collections::HashSet;
use std::sync::Arc;

use egui::{
    pos2, vec2, Align, Color32, CornerRadius, CursorIcon, FontId, Frame, Galley, Id, Label, Layout,
    Margin, Modal, Painter, Rect, Response, RichText, ScrollArea, Sense, Stroke, StrokeKind,
    TextEdit, TextureHandle, TextureOptions, Ui, ViewportCommand, WidgetInfo,
};

use crate::library::Entry;
pub(crate) mod chapter;
use crate::model::{Language, COVER_WIDTH_DEFAULT, COVER_WIDTH_MAX, COVER_WIDTH_MIN};
use crate::settings::{
    clean_library_name, clean_library_text, AppData, BookRecord, Organization, ReadingStatus,
    LIBRARY_TAG_COUNT_MAX,
};
use crate::ui::widgets::{paint_icon, Icon};

/// Actions offered by the shelf context menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuAction {
    Read,
    Details,
    Edit,
    ExportOriginal,
    ExportCurrent,
    Delete,
}

#[cfg(test)]
thread_local! {
    static TEST_CARDS: std::cell::RefCell<Vec<(String, Rect)>> = const { std::cell::RefCell::new(Vec::new()) };
    static TEST_MENU: std::cell::RefCell<Vec<(MenuAction, Rect)>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
fn reset_test_rects() {
    TEST_CARDS.with(|r| r.borrow_mut().clear());
    TEST_MENU.with(|r| r.borrow_mut().clear());
}

#[cfg(test)]
fn record_test_card(id: &str, rect: Rect) {
    TEST_CARDS.with(|r| r.borrow_mut().push((id.to_owned(), rect)));
}

#[cfg(test)]
fn record_test_menu(action: MenuAction, rect: Rect) {
    TEST_MENU.with(|r| r.borrow_mut().push((action, rect)));
}

#[cfg(test)]
fn test_card_rects() -> Vec<(String, Rect)> {
    TEST_CARDS.with(|r| r.borrow().clone())
}

#[cfg(test)]
fn test_menu_rects() -> Vec<(MenuAction, Rect)> {
    TEST_MENU.with(|r| r.borrow().clone())
}

/// User intent handed back to the host application.
#[derive(Clone)]
pub enum Command {
    Backup,
    Restore,
    Import,
    Open(String),
    Delete(String),
    /// Load the book into the editor; the host answers with [`Shelf::set_draft`].
    Edit(String),
    Save(Entry),
    /// Export a book; `bool` is `true` for the original EPUB, `false` for the edited one.
    Export(String, bool),
    /// Replace the personal organization data of a book.
    Organize(String, Organization),
    Settings,
}

/// Shelf UI state. Kept by the host for the lifetime of the library screen.
pub struct Shelf {
    query: String,
    sort: SortKey,
    filters: Filters,
    stats_open: bool,
    details: Option<String>,
    /// Editable organization draft while the details dialog is open.
    org: Option<OrgDraft>,
    confirm_delete: bool,
    working: Option<Entry>,
    baseline: Option<Entry>,
    saving: bool,
    confirm_discard: bool,
    close_after_discard: bool,
    covers: CoverCache,
    order: Vec<usize>,
    cached: Option<OrderCache>,
    options: Option<FilterOptions>,
    options_stamp: (usize, usize, usize),
}

/// Cache key for the visible order; data changes reset it via [`Shelf::invalidate`].
#[derive(Clone, Debug, PartialEq, Eq)]
struct OrderCache {
    query: String,
    sort: SortKey,
    filters: Filters,
    entries_len: usize,
    library_len: usize,
}

/// Sorted, deduplicated filter choices computed once per data change.
#[derive(Default)]
struct FilterOptions {
    languages: Vec<String>,
    collections: Vec<String>,
}

impl FilterOptions {
    fn build(entries: &[Entry], library: &AppData) -> Self {
        let mut languages: Vec<String> = entries
            .iter()
            .filter_map(|entry| record_of(library, &entry.id))
            .map(|record| record.language.trim().to_lowercase())
            .filter(|code| !code.is_empty())
            .collect();
        languages.sort();
        languages.dedup();

        let mut collections: Vec<String> = library
            .collections
            .iter()
            .chain(
                entries
                    .iter()
                    .filter_map(|entry| record_of(library, &entry.id))
                    .flat_map(|record| record.collections.iter()),
            )
            .map(|name| name.trim())
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();
        collections.sort_by_key(|name| name.to_lowercase());
        collections.dedup_by(|a, b| a.eq_ignore_ascii_case(b));

        Self {
            languages,
            collections,
        }
    }
}

/// Library filters chosen in the toolbar (transient UI state).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Filters {
    language: Option<String>,
    status: Option<ReadingStatus>,
    collection: Option<String>,
    favorites_only: bool,
}

impl Filters {
    fn active(&self) -> bool {
        self.language.is_some()
            || self.status.is_some()
            || self.collection.is_some()
            || self.favorites_only
    }
}

/// Editable organization fields shown in the details dialog.
struct OrgDraft {
    id: String,
    org: Organization,
    /// Comma-separated tag input, parsed when saving.
    tags_text: String,
    /// New collection name waiting to be added to the list.
    new_collection: String,
}

impl OrgDraft {
    fn new(id: &str, record: Option<&BookRecord>) -> Self {
        let org = record.map(BookRecord::organization).unwrap_or_default();
        Self {
            id: id.to_owned(),
            tags_text: org.tags.join(", "),
            org,
            new_collection: String::new(),
        }
    }

    fn organization(&self) -> Organization {
        let mut org = self.org.clone();
        org.genre = clean_library_text(&org.genre);
        org.series = clean_library_text(&org.series);
        org.language = clean_library_text(&org.language);
        org.tags = clean_names(self.tags_text.split(',').map(str::to_owned));
        org.collections = clean_names(self.org.collections.iter().cloned());
        org
    }
}

/// Keep valid, unique tag or collection names up to the stored limit.
fn clean_names<I: IntoIterator<Item = String>>(names: I) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        if out.len() >= LIBRARY_TAG_COUNT_MAX {
            break;
        }
        if let Some(clean) = clean_library_name(&name) {
            if !out
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&clean))
            {
                out.push(clean);
            }
        }
    }
    out
}

impl Default for Shelf {
    fn default() -> Self {
        Self {
            query: String::new(),
            sort: SortKey::Title,
            filters: Filters::default(),
            stats_open: false,
            details: None,
            org: None,
            confirm_delete: false,
            working: None,
            baseline: None,
            saving: false,
            confirm_discard: false,
            close_after_discard: false,
            covers: HashMap::new(),
            order: Vec::new(),
            cached: None,
            options: None,
            options_stamp: (0, 0, 0),
        }
    }
}

impl Shelf {
    pub fn invalidate(&mut self) {
        self.cached = None;
        self.options = None;
        self.covers.clear();
    }

    /// Recompute the visible order only when the view settings or host data changed.
    fn refresh_order(&mut self, entries: &[Entry], library: &AppData) {
        let valid = self.cached.as_ref().is_some_and(|cache| {
            cache.query == self.query
                && cache.sort == self.sort
                && cache.filters == self.filters
                && cache.entries_len == entries.len()
                && cache.library_len == library.library.len()
        });
        if !valid {
            self.order =
                sorted_indices_filtered(entries, library, &self.query, self.sort, &self.filters);
            self.cached = Some(OrderCache {
                query: self.query.clone(),
                sort: self.sort,
                filters: self.filters.clone(),
                entries_len: entries.len(),
                library_len: library.library.len(),
            });
        }
    }

    /// Recompute filter choices only when the host data invalidated them.
    fn refresh_options(&mut self, entries: &[Entry], library: &AppData) {
        let stamp = (
            entries.len(),
            library.library.len(),
            library.collections.len(),
        );
        if self.options.is_none() || self.options_stamp != stamp {
            self.options = Some(FilterOptions::build(entries, library));
            self.options_stamp = stamp;
        }
    }

    /// Draw the whole library screen. `ui` must be the full root area; the shelf
    /// provides its own central panel and dialogs. `cover_width` is the cover
    /// width in logical pixels from the preferences (clamped to
    /// `COVER_WIDTH_MIN..=COVER_WIDTH_MAX` for display only).
    pub fn show(
        &mut self,
        ui: &mut Ui,
        entries: &[Entry],
        library: &AppData,
        lang: Language,
        busy: bool,
        cover_width: f32,
    ) -> Option<Command> {
        let ctx = ui.ctx().clone();
        let t = strings(lang);

        let cover_width = if cover_width.is_finite() {
            cover_width.clamp(COVER_WIDTH_MIN, COVER_WIDTH_MAX)
        } else {
            COVER_WIDTH_DEFAULT
        };

        #[cfg(test)]
        reset_test_rects();

        self.refresh_options(entries, library);

        // Closing the window while editing must not lose edits: cancel the OS
        // close request and route it through the normal discard confirmation.
        if !busy && self.working.is_some() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.confirm_discard = true;
            self.close_after_discard = true;
        }

        // A save request that never made the host busy again may be retried.
        if self.saving && !busy {
            self.saving = false;
        }

        let mut cmd: Option<Command> = None;

        let narrow = ui.available_width() < 560.0;
        let pad = if narrow { 14 } else { 32 };
        let frame = Frame::new()
            .fill(ui.visuals().panel_fill)
            .inner_margin(Margin::symmetric(pad, if narrow { 16 } else { 22 }));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.spacing_mut().button_padding = vec2(14., 8.);
            header(ui, entries, self, lang, busy, &mut cmd);
            self.refresh_order(entries, library);
            let filters_active = self.filters.active();
            let visible = &self.order;
            if entries.is_empty() {
                self.covers.clear();
                empty_state(ui, t, busy, &mut cmd);
            } else if visible.is_empty() {
                no_match_state(ui, t, filters_active, &mut self.query, &mut self.filters);
            } else {
                let target = cover_width;
                let gutter = scrollbar_gutter(ui);
                let avail = (ui.available_width() - gutter - PLATE_X * 2.0).max(80.0);
                let (cols, card_w, cell_h) = grid_metrics(avail, target);
                let rows = visible.len().div_ceil(cols);
                let covers = &mut self.covers;
                if covers.len() > 128 {
                    covers.clear();
                }
                let details = &mut self.details;
                let confirm_delete = &mut self.confirm_delete;
                let row_w = cols as f32 * card_w + GAP * cols.saturating_sub(1) as f32;
                let offset = ((avail - row_w) * 0.5).max(0.0);

                ui.spacing_mut().item_spacing.y = GAP;
                ScrollArea::vertical()
                    .id_salt("shelf-grid")
                    .content_margin(Margin {
                        left: PLATE_X as i8,
                        right: PLATE_X as i8,
                        top: 6,
                        bottom: 6,
                    })
                    .auto_shrink([false, false])
                    .show_rows(ui, cell_h, rows, |ui, range| {
                        for row in range {
                            let start = row * cols;
                            let end = ((row + 1) * cols).min(visible.len());
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = GAP;
                                if offset > 0.5 {
                                    ui.add_space(offset);
                                }
                                for &index in &visible[start..end] {
                                    let entry = &entries[index];
                                    let (_, cell) = ui.allocate_space(vec2(card_w, cell_h));
                                    let resp = ui
                                        .interact(cell, card_widget_id(&entry.id), Sense::click())
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .on_hover_text(t.card_hint);
                                    let record = record_of(library, &entry.id);
                                    let accessible = card_accessible_label(entry, record, lang, t);
                                    resp.widget_info(|| {
                                        WidgetInfo::labeled(
                                            egui::Role::Button,
                                            true,
                                            accessible.clone(),
                                        )
                                    });
                                    let hover = ctx.animate_bool_with_time(
                                        resp.id.with("hover"),
                                        resp.hovered() || resp.has_focus(),
                                        0.16,
                                    );
                                    let tex = cover_texture(ui.ctx(), covers, entry);
                                    paint_card(
                                        ui,
                                        cell,
                                        entry,
                                        t,
                                        lang,
                                        tex,
                                        hover,
                                        resp.has_focus(),
                                        record,
                                    );
                                    #[cfg(test)]
                                    record_test_card(&entry.id, cell);
                                    if !busy {
                                        if resp.clicked() {
                                            cmd = Some(Command::Open(entry.id.clone()));
                                        }
                                        let menu_key = resp.id.with("card-menu");
                                        let was_keyboard = ui
                                            .data(|data| data.get_temp::<bool>(menu_key))
                                            .unwrap_or(false);
                                        let keyboard_now = !resp.clicked()
                                            && resp.has_focus()
                                            && ui.input_mut(|input| {
                                                input.consume_key(
                                                    egui::Modifiers::SHIFT,
                                                    egui::Key::F10,
                                                ) || input.consume_key(
                                                    egui::Modifiers::NONE,
                                                    egui::Key::Menu,
                                                )
                                            });
                                        if keyboard_now {
                                            ui.data_mut(|data| {
                                                data.insert_temp(menu_key, true);
                                            });
                                        }
                                        let keyboard_menu = was_keyboard || keyboard_now;
                                        let focus_first = keyboard_menu && resp.has_focus();
                                        let popup_id = resp.id.with("popup");
                                        let mut action = None;
                                        if keyboard_menu {
                                            egui::Popup::menu(&resp)
                                                .open_memory(if keyboard_now {
                                                    Some(egui::SetOpenCommand::Bool(true))
                                                } else {
                                                    None
                                                })
                                                .show(|ui| {
                                                    action =
                                                        context_menu_ui(ui, entry, t, focus_first);
                                                });
                                        } else {
                                            resp.context_menu(|ui| {
                                                action = context_menu_ui(ui, entry, t, false);
                                            });
                                        }
                                        if let Some(action) = action {
                                            apply_menu_action(
                                                action,
                                                &entry.id,
                                                &mut cmd,
                                                details,
                                                confirm_delete,
                                            );
                                            ui.data_mut(|data| {
                                                data.remove::<bool>(menu_key);
                                            });
                                            clear_popup_focus(ui.ctx(), resp.id);
                                        } else if keyboard_menu {
                                            if egui::Popup::is_id_open(ui.ctx(), popup_id) {
                                                sync_popup_focus(
                                                    ui.ctx(),
                                                    resp.id,
                                                    popup_id,
                                                    false,
                                                );
                                            } else {
                                                ui.data_mut(|data| {
                                                    data.remove::<bool>(menu_key);
                                                });
                                                sync_popup_focus(ui.ctx(), resp.id, popup_id, true);
                                            }
                                        }
                                    }
                                }
                            });
                        }
                    });
            }
        });

        if let Some(id) = self.details.clone() {
            if let Some(entry) = entries.iter().find(|e| e.id == id) {
                if self.org.as_ref().map(|draft| draft.id.as_str()) != Some(id.as_str()) {
                    self.org = Some(OrgDraft::new(&id, library.library.get(&id)));
                }
                let width = (ctx.content_rect().width() - 56.0).clamp(280.0, 580.0);
                let covers = &mut self.covers;
                let confirm_delete = &mut self.confirm_delete;
                let org = self.org.as_mut().expect("organization draft exists");
                let mut close = false;
                let mut dcmd: Option<Command> = None;
                let modal = Modal::new(Id::unique("shelf-details")).show(&ctx, |ui| {
                    ui.set_width(width);
                    let (c, cc) = ScrollArea::vertical()
                        .id_salt("detail-body")
                        .max_height(ctx.content_rect().height() - 48.)
                        .show(ui, |ui| {
                            details_ui(
                                ui,
                                entry,
                                library.library.get(&id),
                                t,
                                lang,
                                busy,
                                covers,
                                confirm_delete,
                                &library.collections,
                                org,
                            )
                        })
                        .inner;
                    close = c;
                    dcmd = cc;
                });
                let had_command = dcmd.is_some();
                if let Some(c) = dcmd {
                    cmd = Some(c);
                }
                if close || modal.should_close() {
                    let closed_id = self.details.take();
                    self.org = None;
                    self.confirm_delete = false;
                    if !had_command {
                        if let Some(id) = closed_id {
                            if entries.iter().any(|entry| entry.id == id) {
                                defer_focus(&ctx, card_widget_id(&id));
                            }
                        }
                    }
                }
            } else {
                self.details = None;
                self.org = None;
                self.confirm_delete = false;
            }
        }

        if self.stats_open {
            let width = (ctx.content_rect().width() - 56.0).clamp(280.0, 440.0);
            let mut close = false;
            let modal = Modal::new(Id::unique("shelf-stats")).show(&ctx, |ui| {
                ui.set_width(width);
                close = stats_ui(ui, library, lang, t);
            });
            if close || modal.should_close() {
                self.stats_open = false;
                let return_key = Id::unique("shelf-stats-return");
                if let Some(trigger) = ctx.data(|data| data.get_temp::<egui::Id>(return_key)) {
                    ctx.data_mut(|data| data.remove::<egui::Id>(return_key));
                    defer_focus(&ctx, trigger);
                }
            }
        }

        if self.working.is_some() {
            let dirty = match (&self.working, &self.baseline) {
                (Some(w), Some(b)) => draft_differs(w, b),
                _ => false,
            };
            let width = (ctx.content_rect().width() - 56.0).clamp(300.0, 700.0);
            let saving = self.saving;
            let working = &mut self.working;
            let editing_id = working.as_ref().map(|w| w.id.clone());
            let mut out = EditorOut::default();
            let modal = Modal::new(Id::unique("shelf-editor")).show(&ctx, |ui| {
                ui.set_width(width);
                if busy {
                    ui.disable();
                }
                if let Some(w) = working.as_mut() {
                    out = editor_ui(ui, w, t, busy, saving, dirty);
                }
            });
            // While the discard prompt is on top it owns Escape and backdrop closes.
            let modal_close = !self.confirm_discard && modal.should_close();

            if out.save && !busy && !self.saving {
                if let Some(w) = self.working.as_ref() {
                    cmd = Some(Command::Save(w.clone()));
                    self.saving = true;
                }
            } else if !busy && !self.confirm_discard && (out.close || modal_close) {
                if dirty {
                    self.confirm_discard = true;
                    self.close_after_discard = false;
                } else {
                    self.close_editor();
                    if let Some(id) = editing_id.as_deref() {
                        if entries.iter().any(|entry| entry.id == id) {
                            defer_focus(&ctx, card_widget_id(id));
                        }
                    }
                }
            }

            if self.confirm_discard {
                let cw = (ctx.content_rect().width() - 56.0).clamp(280.0, 400.0);
                let mut discard = false;
                let mut keep = false;
                let resp = Modal::new(Id::unique("shelf-discard")).show(&ctx, |ui| {
                    ui.set_width(cw);
                    let v = ui.visuals().clone();
                    ui.label(RichText::new(t.discard_title).size(17.0).strong());
                    ui.add_space(6.0);
                    ui.add(
                        Label::new(
                            RichText::new(t.discard_body)
                                .size(13.0)
                                .color(v.text_color()),
                        )
                        .wrap(),
                    );
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if danger_button(ui, t.discard).clicked() {
                            discard = true;
                        }
                        if ui.button(t.keep_editing).clicked() {
                            keep = true;
                        }
                    });
                });
                let esc = resp.should_close();
                if discard {
                    let close_app = self.close_after_discard;
                    self.close_editor();
                    if let Some(id) = editing_id.as_deref() {
                        if entries.iter().any(|entry| entry.id == id) {
                            defer_focus(&ctx, card_widget_id(id));
                        }
                    }
                    if close_app {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                } else if keep || esc {
                    self.confirm_discard = false;
                    self.close_after_discard = false;
                }
            }
        }

        apply_deferred_focus(&ctx);
        cmd
    }

    /// Load a draft into the editor. Call once when opening the editor; replaces
    /// any existing draft.
    pub fn set_draft(&mut self, draft: Entry) {
        self.working = Some(draft.clone());
        self.baseline = Some(draft);
        self.confirm_discard = false;
        self.close_after_discard = false;
        self.saving = false;
    }

    /// Close the editor after the host saved the draft successfully.
    pub fn saved(&mut self) {
        self.close_editor();
    }

    /// Whether the editor dialog is open.
    pub fn editing(&self) -> bool {
        self.working.is_some()
    }

    fn close_editor(&mut self) {
        self.working = None;
        self.baseline = None;
        self.confirm_discard = false;
        self.close_after_discard = false;
        self.saving = false;
    }
}

fn card_widget_id(id: &str) -> Id {
    Id::unique(("shelf-card", id))
}

/// Focus a widget after a modal closes: egui keeps the modal layer for one
/// extra frame, where background widgets are not allowed to keep focus.
fn defer_focus(ctx: &egui::Context, target: Id) {
    ctx.data_mut(|data| {
        data.insert_temp(Id::unique("shelf-deferred-focus"), target);
    });
    ctx.request_repaint();
}

fn apply_deferred_focus(ctx: &egui::Context) {
    let key = Id::unique("shelf-deferred-focus");
    if ctx.memory(|memory| memory.top_modal_layer()).is_some() {
        ctx.request_repaint();
        return;
    }
    if let Some(target) = ctx.data(|data| data.get_temp::<Id>(key)) {
        ctx.data_mut(|data| data.remove::<Id>(key));
        ctx.memory_mut(|memory| memory.request_focus(target));
        ctx.request_repaint();
    }
}

// ---------------------------------------------------------------------------
// Layout constants and metrics

const GAP: f32 = 20.0;
const COVER_RATIO: f32 = 1.5;
/// Height below the cover: lift headroom, title (up to two rows), author and
/// the progress / last-read line.
const TEXT_H: f32 = 94.0;
const LIFT: f32 = 4.0;
const COVER_RADIUS: u8 = 10;
const PLATE_RADIUS: f32 = 16.0;
const PLATE_X: f32 = 6.0;
const PLATE_Y: f32 = 4.0;
const BTN_H: f32 = 30.0;
const MENU_W: f32 = 216.0;

/// Columns and card size for a given usable width and requested cover width.
/// Cards are rendered at the requested width (shrinking only when a single
/// column is narrower than requested); `cell_h` excludes the row gap.
fn grid_metrics(avail: f32, cover_width: f32) -> (usize, f32, f32) {
    let avail = avail.max(80.0);
    let target = if cover_width.is_finite() {
        cover_width.clamp(COVER_WIDTH_MIN, COVER_WIDTH_MAX)
    } else {
        COVER_WIDTH_DEFAULT
    };
    let cols = (((avail + GAP) / (target + GAP)).floor() as usize).max(1);
    let raw = (avail - GAP * (cols - 1) as f32) / cols as f32;
    let card_w = raw.min(target);
    let cell_h = card_w * COVER_RATIO + TEXT_H;
    (cols, card_w, cell_h)
}

/// Horizontal space a vertical scroll bar takes from the content width.
fn scrollbar_gutter(ui: &Ui) -> f32 {
    let s = &ui.spacing().scroll;
    if s.floating {
        s.floating_allocated_width
    } else {
        s.bar_width + s.bar_inner_margin + s.bar_outer_margin
    }
}

// ---------------------------------------------------------------------------
// Sorting and filtering

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SortKey {
    Title,
    Series,
    Words,
    Newest,
    Oldest,
    LastRead,
}

impl SortKey {
    const ALL: [Self; 6] = [
        Self::Title,
        Self::Series,
        Self::Words,
        Self::Newest,
        Self::Oldest,
        Self::LastRead,
    ];
}

fn title_key(e: &Entry) -> String {
    e.title.trim().to_lowercase()
}

/// Lower-case author; blank authors sort after named ones.
fn author_key(e: &Entry) -> String {
    let a = e.author.trim();
    if a.is_empty() {
        "\u{10FFFF}".to_owned()
    } else {
        a.to_lowercase()
    }
}

/// Unread books (`last_read <= 0`) sort after every read book when descending.
fn last_read_key(e: &Entry) -> i64 {
    if e.last_read <= 0 {
        i64::MIN
    } else {
        e.last_read
    }
}

fn record_of<'a>(library: &'a AppData, id: &str) -> Option<&'a BookRecord> {
    library.library.get(id)
}

/// Series name (lower-case) and volume; empty series sort last, unnumbered
/// volumes after numbered ones.
fn series_sort_key(entry: &Entry, library: &AppData) -> (bool, String, u32) {
    let record = record_of(library, &entry.id);
    let series = record
        .map(|r| r.series.trim().to_lowercase())
        .unwrap_or_default();
    let index = record.map(|r| r.series_index).unwrap_or(0);
    (
        series.is_empty(),
        series,
        if index == 0 { u32::MAX } else { index },
    )
}

#[cfg(test)]
fn filtered_sorted<'a>(entries: &'a [Entry], query: &str, sort: SortKey) -> Vec<&'a Entry> {
    sorted_indices_filtered(
        entries,
        &AppData::default(),
        query,
        sort,
        &Filters::default(),
    )
    .into_iter()
    .map(|i| &entries[i])
    .collect()
}

fn sorted_indices_filtered(
    entries: &[Entry],
    library: &AppData,
    query: &str,
    sort: SortKey,
    filters: &Filters,
) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    let mut out: Vec<usize> = (0..entries.len())
        .filter(|&i| {
            let e = &entries[i];
            let record = record_of(library, &e.id);
            let status = record
                .map(BookRecord::status)
                .unwrap_or(ReadingStatus::Unread);
            let language = record
                .map(|r| r.language.trim().to_lowercase())
                .unwrap_or_default();
            if let Some(lang) = &filters.language {
                if language != lang.trim().to_lowercase() {
                    return false;
                }
            }
            if let Some(wanted) = filters.status {
                if status != wanted {
                    return false;
                }
            }
            if let Some(collection) = &filters.collection {
                if !record.is_some_and(|r| {
                    r.collections
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(collection))
                }) {
                    return false;
                }
            }
            if filters.favorites_only && !record.is_some_and(|r| r.favorite) {
                return false;
            }
            if q.is_empty() {
                return true;
            }
            e.title.to_lowercase().contains(&q)
                || e.author.to_lowercase().contains(&q)
                || record.is_some_and(|r| {
                    r.series.to_lowercase().contains(&q)
                        || r.genre.to_lowercase().contains(&q)
                        || r.tags.iter().any(|tag| tag.to_lowercase().contains(&q))
                        || r.collections
                            .iter()
                            .any(|name| name.to_lowercase().contains(&q))
                })
        })
        .collect();
    out.sort_by(|&i, &j| {
        let (a, b) = (&entries[i], &entries[j]);
        let tie = || {
            title_key(a)
                .cmp(&title_key(b))
                .then_with(|| author_key(a).cmp(&author_key(b)))
                .then_with(|| a.id.cmp(&b.id))
        };
        match sort {
            SortKey::Title => tie(),
            SortKey::Series => series_sort_key(a, library)
                .cmp(&series_sort_key(b, library))
                .then_with(tie),
            SortKey::Words => b.words.cmp(&a.words).then_with(tie),
            SortKey::Newest => b.added.cmp(&a.added),
            SortKey::Oldest => a.added.cmp(&b.added),
            SortKey::LastRead => last_read_key(b).cmp(&last_read_key(a)).then_with(tie),
        }
    });
    out
}

// ---------------------------------------------------------------------------
// Editor state helpers

fn draft_differs(a: &Entry, b: &Entry) -> bool {
    a.title != b.title || a.author != b.author || a.description != b.description
}

// ---------------------------------------------------------------------------
// Covers

type CoverCache = HashMap<String, Option<TextureHandle>>;

fn fnv1a(bytes: &[u8], mut h: u64) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

fn decode_cover(bytes: &[u8]) -> Option<egui::ColorImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(240);
    limits.max_image_height = Some(240);
    reader.limits(limits);
    let rgba = reader.decode().ok()?.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        rgba.as_raw(),
    ))
}

/// Decoded thumbnail for an entry, decoded at most once per cover content.
fn cover_texture<'a>(
    ctx: &egui::Context,
    covers: &'a mut CoverCache,
    entry: &Entry,
) -> Option<&'a TextureHandle> {
    let bytes = entry.cover.as_deref()?;
    covers
        .entry(entry.id.clone())
        .or_insert_with(|| {
            decode_cover(bytes).map(|img| {
                ctx.load_texture(
                    format!("shelf-cover-{}", entry.id),
                    img,
                    TextureOptions::LINEAR,
                )
            })
        })
        .as_ref()
}

fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

/// Five-point star used as the favorite marker on covers.
fn paint_star(painter: &Painter, center: egui::Pos2, radius: f32, color: Color32) {
    let mut points = [egui::Pos2::ZERO; 10];
    for (i, point) in points.iter_mut().enumerate() {
        let r = if i % 2 == 0 { radius } else { radius * 0.45 };
        let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        *point = pos2(center.x + angle.cos() * r, center.y + angle.sin() * r);
    }
    for i in 0..10 {
        painter.add(egui::Shape::convex_polygon(
            vec![center, points[i], points[(i + 1) % 10]],
            color,
            Stroke::NONE,
        ));
    }
}

/// Favorite badge and progress bar painted on top of a cover.
fn paint_cover_marks(ui: &Ui, rect: Rect, record: Option<&BookRecord>) {
    let Some(record) = record else {
        return;
    };
    let painter = ui.painter();
    if record.favorite {
        let center = pos2(rect.right() - 15.0, rect.top() + 15.0);
        painter.circle_filled(center, 10.0, Color32::from_black_alpha(150));
        paint_star(painter, center, 6.2, Color32::from_rgb(0xF4, 0xC0, 0x4B));
    }
    let progress = record.progress.clamp(0.0, 1.0);
    if progress > 0.0 {
        let bar = Rect::from_min_max(
            pos2(rect.left() + 8.0, rect.bottom() - 10.0),
            pos2(rect.right() - 8.0, rect.bottom() - 5.0),
        );
        painter.rect_filled(bar, 2.5, Color32::from_black_alpha(165));
        let fill_w = bar.width() * progress;
        if fill_w > 0.5 {
            painter.rect_filled(
                Rect::from_min_size(bar.min, vec2(fill_w, bar.height())),
                2.5,
                Color32::from_rgb(0xF5, 0xF7, 0xFA),
            );
        }
    }
}

/// Paint a cover into `rect`: the decoded thumbnail when available, otherwise a
/// deterministic typographic cover built from the egui visuals and fonts.
/// `hover` (0..=1) deepens the shadow and adds a restrained accent edge.
fn paint_cover(
    ui: &Ui,
    rect: Rect,
    entry: &Entry,
    tex: Option<&TextureHandle>,
    t: &T,
    hover: f32,
    record: Option<&BookRecord>,
) {
    let v = ui.visuals();
    let dark = v.dark_mode;
    let accent = v.widgets.active.bg_stroke.color;
    let base_alpha = if dark { 64.0 } else { 28.0 };
    let alpha = (base_alpha * (1.0 + 0.7 * hover)).round().clamp(0.0, 255.0) as u8;
    let spread = 1.0 + 2.0 * hover;
    let drop = 2.0 + 5.0 * hover;
    let shadow = rect.expand(spread).translate(vec2(0.0, drop));
    ui.painter().rect_filled(
        shadow,
        f32::from(COVER_RADIUS) + spread + 1.0,
        Color32::from_black_alpha(alpha),
    );
    if let Some(tex) = tex {
        let size = tex.resolution_vec2();
        let scale = (rect.width() / size.x).max(rect.height() / size.y);
        let uv = Rect::from_center_size(pos2(0.5, 0.5), rect.size() / (size * scale));
        egui::Image::new(tex)
            .uv(uv)
            .corner_radius(COVER_RADIUS)
            .paint_at(ui, rect);
        let edge = if dark { 90 } else { 30 };
        if rect.width() >= 120.0 {
            ui.painter().rect_stroke(
                rect,
                COVER_RADIUS,
                Stroke::new(1.0, Color32::from_black_alpha(edge)),
                StrokeKind::Inside,
            );
        }
    } else {
        paint_typographic_cover(ui, rect, entry, t);
    }
    if hover > 0.01 {
        ui.painter().rect_stroke(
            rect,
            COVER_RADIUS,
            Stroke::new(1.0, with_alpha(accent, (150.0 * hover).round() as u8)),
            StrokeKind::Inside,
        );
    }
    paint_cover_marks(ui, rect, record);
}

struct Palette {
    top: Color32,
    bottom: Color32,
    ink: Color32,
}

static PALETTES: [Palette; 10] = [
    Palette {
        top: Color32::from_rgb(30, 48, 72),
        bottom: Color32::from_rgb(12, 20, 34),
        ink: Color32::from_rgb(244, 238, 224),
    },
    Palette {
        top: Color32::from_rgb(20, 76, 84),
        bottom: Color32::from_rgb(8, 34, 40),
        ink: Color32::from_rgb(236, 246, 240),
    },
    Palette {
        top: Color32::from_rgb(52, 68, 92),
        bottom: Color32::from_rgb(24, 32, 46),
        ink: Color32::from_rgb(240, 240, 232),
    },
    Palette {
        top: Color32::from_rgb(46, 52, 104),
        bottom: Color32::from_rgb(20, 22, 54),
        ink: Color32::from_rgb(238, 238, 250),
    },
    Palette {
        top: Color32::from_rgb(18, 64, 78),
        bottom: Color32::from_rgb(6, 26, 36),
        ink: Color32::from_rgb(230, 244, 246),
    },
    Palette {
        top: Color32::from_rgb(56, 60, 66),
        bottom: Color32::from_rgb(24, 26, 30),
        ink: Color32::from_rgb(240, 238, 230),
    },
    Palette {
        top: Color32::from_rgb(30, 72, 88),
        bottom: Color32::from_rgb(12, 32, 42),
        ink: Color32::from_rgb(234, 242, 242),
    },
    Palette {
        top: Color32::from_rgb(66, 48, 84),
        bottom: Color32::from_rgb(28, 18, 40),
        ink: Color32::from_rgb(244, 236, 244),
    },
    Palette {
        top: Color32::from_rgb(34, 66, 58),
        bottom: Color32::from_rgb(12, 32, 26),
        ink: Color32::from_rgb(236, 244, 234),
    },
    Palette {
        top: Color32::from_rgb(94, 40, 48),
        bottom: Color32::from_rgb(42, 16, 22),
        ink: Color32::from_rgb(248, 236, 228),
    },
];

fn palette(id: &str, title: &str) -> &'static Palette {
    let mut h = fnv1a(id.as_bytes(), 0xcbf2_9ce4_8422_2325);
    h = fnv1a(b"|", h);
    h = fnv1a(title.as_bytes(), h);
    &PALETTES[(h % PALETTES.len() as u64) as usize]
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let lerp = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()))
}

fn display_title<'a>(entry: &'a Entry, t: &'a T) -> &'a str {
    let title = entry.title.trim();
    if title.is_empty() {
        t.untitled
    } else {
        title
    }
}

fn display_author<'a>(entry: &'a Entry, t: &'a T) -> &'a str {
    let author = entry.author.trim();
    if author.is_empty() {
        t.unknown_author
    } else {
        author
    }
}

fn text_galley(
    painter: &Painter,
    text: &str,
    size: f32,
    color: Color32,
    wrap_width: f32,
    max_rows: usize,
) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        FontId::proportional(size),
        color,
        wrap_width.max(1.0),
    );
    job.wrap.max_rows = max_rows;
    job.wrap.overflow_character = Some('…');
    painter.layout_job(job)
}

fn title_font_size(base: f32, title: &str) -> f32 {
    let n = title.chars().count();
    let f = if n > 120 {
        0.5
    } else if n > 72 {
        0.62
    } else if n > 40 {
        0.78
    } else {
        1.0
    };
    (base * f).max(10.0)
}

fn paint_typographic_cover(ui: &Ui, rect: Rect, entry: &Entry, t: &T) {
    let pal = palette(&entry.id, &entry.title);
    let p = ui.painter_at(rect);

    // Vertical gradient in bands; only the outer bands carry the rounded corners.
    const BANDS: usize = 18;
    p.rect_filled(rect, COVER_RADIUS, pal.bottom);
    for i in 0..BANDS {
        let t0 = i as f32 / BANDS as f32;
        let t1 = (i + 1) as f32 / BANDS as f32;
        let y0 = rect.top() + rect.height() * t0;
        let y1 = rect.top() + rect.height() * t1 + if i + 1 < BANDS { 0.5 } else { 0.0 };
        let r = |on: bool| if on { COVER_RADIUS } else { 0 };
        let corners = CornerRadius {
            nw: r(i == 0),
            ne: r(i == 0),
            sw: r(i + 1 == BANDS),
            se: r(i + 1 == BANDS),
        };
        p.rect_filled(
            Rect::from_min_max(pos2(rect.left(), y0), pos2(rect.right(), y1)),
            corners,
            mix(pal.top, pal.bottom, t0),
        );
    }

    // Spine strip with a hairline edge.
    let spine_w = (rect.width() * 0.055).clamp(4.0, 9.0);
    let spine = Rect::from_min_max(rect.min, pos2(rect.left() + spine_w, rect.bottom()));
    p.rect_filled(
        spine,
        CornerRadius {
            nw: COVER_RADIUS,
            sw: COVER_RADIUS,
            ne: 0,
            se: 0,
        },
        mix(pal.bottom, Color32::BLACK, 0.30),
    );
    p.line_segment(
        [
            pos2(spine.right(), rect.top()),
            pos2(spine.right(), rect.bottom()),
        ],
        Stroke::new(1.0, mix(pal.top, pal.ink, 0.22)),
    );

    let pad = (rect.width() * 0.10).clamp(10.0, 22.0);
    let left = rect.left() + spine_w + pad;
    let right = rect.right() - pad;
    let wrap_w = (right - left).max(24.0);

    // Inset hairline frame.
    let frame = Rect::from_min_max(
        pos2(left - pad * 0.45, rect.top() + pad * 0.65),
        pos2(right + pad * 0.45, rect.bottom() - pad * 0.65),
    );
    p.rect_stroke(
        frame,
        2.0,
        Stroke::new(1.0, mix(pal.ink, pal.top, 0.74)),
        StrokeKind::Inside,
    );

    // Accent bar above the title.
    let bar_y = rect.top() + rect.height() * 0.115;
    let bar = Rect::from_min_size(
        pos2(left, bar_y),
        vec2(
            (wrap_w * 0.28).max(16.0),
            (rect.height() * 0.009).clamp(2.0, 3.0),
        ),
    );
    p.rect_filled(bar, 1.0, pal.ink);

    // Title, sized to its length and clipped to the space above the author.
    let title = display_title(entry, t);
    let base = (rect.width() * 0.135).clamp(13.0, 30.0);
    let longest = title
        .split_whitespace()
        .map(|w| w.chars().count())
        .max()
        .unwrap_or(1);
    let size = title_font_size(base, title).min((wrap_w / (longest as f32 * 0.53)).max(14.));
    let title_top = rect.top() + rect.height() * 0.205;
    let budget = (rect.height() * 0.56).max(size * 1.3);
    let max_rows = ((budget / (size * 1.28)).floor() as usize).clamp(1, 4);
    let galley = text_galley(&p, title, size, pal.ink, wrap_w, max_rows);
    p.galley(pos2(left, title_top), galley, pal.ink);

    // Author line and rule, pinned to the bottom of the text block.
    let soft = mix(pal.ink, pal.bottom, 0.28);
    let author = display_author(entry, t).to_uppercase();
    let a_size = (rect.width() * 0.058).clamp(9.0, 13.0);
    let a_galley = text_galley(&p, &author, a_size, soft, wrap_w, 1);
    let a_pos = pos2(left, rect.bottom() - pad * 0.95 - a_galley.size().y);
    p.galley(a_pos, a_galley, soft);
    let rule_y = a_pos.y - (rect.height() * 0.035).clamp(6.0, 11.0);
    if rule_y > title_top + size {
        p.line_segment(
            [
                pos2(left, rule_y),
                pos2(left + (wrap_w * 0.30).max(18.0), rule_y),
            ],
            Stroke::new(1.0, mix(pal.ink, pal.top, 0.55)),
        );
    }
}

// ---------------------------------------------------------------------------
// Card

fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(size), Color32::WHITE)
        .size()
        .x
}

#[allow(clippy::too_many_arguments)]
fn paint_card(
    ui: &Ui,
    cell: Rect,
    entry: &Entry,
    t: &T,
    lang: Language,
    tex: Option<&TextureHandle>,
    hover: f32,
    focused: bool,
    record: Option<&BookRecord>,
) {
    let card_w = cell.width();
    let v = ui.visuals();
    let accent = v.widgets.active.bg_stroke.color;
    let p = ui.painter();
    let plate = cell.expand2(vec2(PLATE_X, PLATE_Y));
    let rest_fill = if v.dark_mode {
        Color32::from_white_alpha(6)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 140)
    };
    let rest_stroke = if v.dark_mode {
        Color32::from_white_alpha(12)
    } else {
        Color32::from_black_alpha(12)
    };
    p.rect_filled(plate, PLATE_RADIUS, rest_fill);
    p.rect_stroke(
        plate,
        PLATE_RADIUS,
        Stroke::new(1.0, rest_stroke),
        StrokeKind::Inside,
    );
    if hover > 0.01 {
        let fill_a = ((if v.dark_mode { 28.0 } else { 20.0 }) * hover).round() as u8;
        let stroke_a = ((if v.dark_mode { 130.0 } else { 105.0 }) * hover).round() as u8;
        p.rect_filled(plate, PLATE_RADIUS, with_alpha(accent, fill_a));
        p.rect_stroke(
            plate,
            PLATE_RADIUS,
            Stroke::new(1.0, with_alpha(accent, stroke_a)),
            StrokeKind::Inside,
        );
    }
    if focused {
        p.rect_stroke(
            plate.expand(1.5),
            PLATE_RADIUS + 1.5,
            Stroke::new(2.0, accent),
            StrokeKind::Outside,
        );
    }

    let cover_rect = Rect::from_min_size(
        pos2(cell.left(), cell.top() + LIFT - LIFT * hover),
        vec2(card_w, card_w * COVER_RATIO),
    );
    paint_cover(ui, cover_rect, entry, tex, t, hover, record);

    let tp = ui.painter_at(cell);
    let title_size = (card_w * 0.084).clamp(12.5, 16.0);
    let author_size = (card_w * 0.068).clamp(11.0, 13.5);
    let title_color = v.strong_text_color();
    let author_color = v.weak_text_color();
    let meta_color = v.text_color();
    let text_x = cell.left() + 1.0;
    let wrap_w = (card_w - 4.0).max(24.0);
    let title_y = cell.top() + LIFT + card_w * COVER_RATIO + 10.0;

    let title = text_galley(
        &tp,
        display_title(entry, t),
        title_size,
        title_color,
        wrap_w,
        2,
    );
    let author_y = title_y + title.size().y + 3.0;
    tp.galley(pos2(text_x, title_y), title, title_color);

    let author = text_galley(
        &tp,
        display_author(entry, t),
        author_size,
        author_color,
        wrap_w,
        1,
    );
    let author_h = author.size().y;
    tp.galley(pos2(text_x, author_y), author, author_color);

    // Progress and last-read date on the card ("recently read" at a glance).
    let progress = record.map(|r| r.progress.clamp(0.0, 1.0)).unwrap_or(0.0);
    if progress > 0.0 || entry.last_read > 0 {
        let percent = (progress * 100.0).round() as u32;
        let meta_text = if entry.last_read > 0 {
            format!("{} % · {}", percent, format_date(lang, entry.last_read))
        } else {
            format!("{} %", percent)
        };
        let meta_size = (card_w * 0.062).clamp(10.5, 12.0);
        let meta = text_galley(&tp, &meta_text, meta_size, meta_color, wrap_w, 1);
        tp.galley(pos2(text_x, author_y + author_h + 2.0), meta, meta_color);
    }
}

fn status_label(status: ReadingStatus, t: &T) -> &'static str {
    match status {
        ReadingStatus::Unread => t.status_unread,
        ReadingStatus::Reading => t.status_reading,
        ReadingStatus::Read => t.status_read,
    }
}

fn card_accessible_label(
    entry: &Entry,
    record: Option<&BookRecord>,
    lang: Language,
    t: &T,
) -> String {
    let mut label = format!("{} — {}", display_title(entry, t), display_author(entry, t));
    if let Some(record) = record {
        label.push_str(", ");
        label.push_str(status_label(record.status(), t));
        let progress = record.progress.clamp(0.0, 1.0);
        if progress > 0.0 {
            label.push_str(&format!(", {} %", (progress * 100.0).round() as u32));
        }
        if record.favorite {
            label.push_str(", ");
            label.push_str(t.favorite);
        }
    }
    if entry.last_read > 0 {
        label.push_str(&format!(
            ", {}: {}",
            t.last_read,
            format_date(lang, entry.last_read)
        ));
    }
    label
}

// ---------------------------------------------------------------------------
// Header, toolbar and empty states

fn header(
    ui: &mut Ui,
    entries: &[Entry],
    shelf: &mut Shelf,
    lang: Language,
    busy: bool,
    cmd: &mut Option<Command>,
) {
    let t = strings(lang);
    let v = ui.visuals().clone();
    let accent = v.widgets.active.bg_stroke.color;
    let narrow = ui.available_width() < 640.;
    let icons = ui.available_width() < 1040.;
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = if narrow { 4.0 } else { 10.0 };
        let mark_h = if narrow { 22.0 } else { 28.0 };
        let (mark, _) = ui.allocate_exact_size(vec2(4.0, mark_h), Sense::hover());
        ui.painter().rect_filled(mark, 2.0, accent);
        ui.label(
            RichText::new(t.library)
                .size(if narrow { 22.0 } else { 29.0 })
                .strong()
                .color(v.strong_text_color()),
        );
        if !narrow && !entries.is_empty() {
            let chip_fill = if v.dark_mode {
                Color32::from_white_alpha(10)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 150)
            };
            Frame::new()
                .fill(chip_fill)
                .stroke(Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color))
                .corner_radius(10.0)
                .inner_margin(Margin::symmetric(9, 3))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(count_label(lang, entries.len()))
                            .size(12.0)
                            .color(v.weak_text_color()),
                    );
                });
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let action = |ui: &mut Ui, label: &str, icon: Icon, enabled: bool| {
                let compact = icons || matches!(icon, Icon::Gear);
                let button =
                    egui::Button::new(if compact { "" } else { label }).min_size(vec2(32., 32.));
                let resp = ui.add_enabled(enabled, button).on_hover_text(label);
                if compact {
                    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, label));
                    paint_icon(
                        ui.painter(),
                        resp.rect,
                        icon,
                        ui.style().interact(&resp).fg_stroke.color,
                    );
                }
                resp
            };
            if action(ui, t.settings, Icon::Gear, true).clicked() {
                *cmd = Some(Command::Settings);
            }
            if action(ui, t.restore, Icon::Restore, !busy).clicked() {
                *cmd = Some(Command::Restore);
            }
            if action(ui, t.backup, Icon::Backup, !busy).clicked() {
                *cmd = Some(Command::Backup);
            }
            let stats = action(ui, t.statistics, Icon::Statistics, true);
            if stats.clicked() {
                shelf.stats_open = true;
                ui.ctx().data_mut(|data| {
                    data.insert_temp(Id::unique("shelf-stats-return"), stats.id);
                });
            }
            if entries.is_empty() {
                return;
            }
            if busy && !narrow {
                ui.label("…");
            }
            let _ = ui.add_enabled_ui(!busy, |ui| {
                let import =
                    primary_button(ui, if narrow { "+" } else { t.import }).on_hover_text(t.import);
                if narrow {
                    import.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, t.import));
                }
                if import.clicked() {
                    *cmd = Some(Command::Import);
                }
            });
        });
    });

    ui.add_space(16.0);
    if entries.is_empty() {
        return;
    }
    let options = shelf.options.as_ref().expect("filter options prepared");
    toolbar(
        ui,
        &mut shelf.query,
        &mut shelf.sort,
        &mut shelf.filters,
        options,
        t,
        &v,
    );
}

fn toolbar(
    ui: &mut Ui,
    query: &mut String,
    sort: &mut SortKey,
    filters: &mut Filters,
    options: &FilterOptions,
    t: &T,
    v: &egui::Visuals,
) {
    let border = v.widgets.noninteractive.bg_stroke.color;
    let fill = if v.dark_mode {
        Color32::from_white_alpha(10)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 150)
    };
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(16.0)
        .inner_margin(Margin::symmetric(
            if ui.available_width() < 480.0 { 10 } else { 14 },
            10,
        ))
        .show(ui, |ui| {
            let avail = ui.available_width();
            let clear_w = if query.is_empty() { 0.0 } else { 28.0 };
            let show_sort_label = avail >= 960.0;
            let sort_label_w = if show_sort_label {
                text_width(ui, t.sort_by, 12.0) + 6.0
            } else {
                0.0
            };
            let sort_w = 14.0 + 6.0 + sort_label_w + 150.0;
            let gaps = 10.0 * (if query.is_empty() { 1.0 } else { 2.0 });
            let reserve = clear_w + sort_w + gaps + 4.0;

            let inline_filters = avail - reserve >= 980.0;
            ui.spacing_mut().interact_size.y = 32.;
            if avail - reserve >= 180.0 {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let search_w = if inline_filters {
                        (avail - reserve - 800.0).min(440.0)
                    } else {
                        avail - reserve
                    };
                    search_field(ui, query, search_w, t, v);
                    if !query.is_empty() && clear_search_button(ui, t, v) {
                        query.clear();
                    }
                    sort_control(ui, sort, t, v, show_sort_label);
                    if inline_filters {
                        filter_bar(ui, filters, options, t, v);
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let search_w =
                        (ui.available_width() - clear_w - if clear_w > 0.0 { 8.0 } else { 0.0 })
                            .max(120.0);
                    search_field(ui, query, search_w, t, v);
                    if !query.is_empty() && clear_search_button(ui, t, v) {
                        query.clear();
                    }
                });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.spacing_mut().item_spacing.y = 6.0;
                    sort_control(ui, sort, t, v, avail >= 560.0);
                });
            }
            if !inline_filters {
                ui.add_space(8.0);
                filter_bar(ui, filters, options, t, v);
            }
        });
    ui.add_space(18.0);
}

fn filter_bar(
    ui: &mut Ui,
    filters: &mut Filters,
    options: &FilterOptions,
    t: &T,
    v: &egui::Visuals,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.spacing_mut().item_spacing.y = 6.0;

        option_combo(
            ui,
            "shelf-filter-language",
            t.filter_language,
            &mut filters.language,
            &options.languages,
            t,
            v,
            true,
        );

        let current_status = filters
            .status
            .map(|status| status_label(status, t))
            .unwrap_or(t.all);
        let selected_status = format!("{}: {}", t.filter_status, current_status);
        let previous_status = filters.status;
        let combo = egui::ComboBox::from_id_salt("shelf-filter-status")
            .selected_text(
                RichText::new(&selected_status)
                    .size(13.0)
                    .color(v.text_color()),
            )
            .width(170.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut filters.status, None, t.all);
                ui.selectable_value(
                    &mut filters.status,
                    Some(ReadingStatus::Unread),
                    t.status_unread,
                );
                ui.selectable_value(
                    &mut filters.status,
                    Some(ReadingStatus::Reading),
                    t.status_reading,
                );
                ui.selectable_value(
                    &mut filters.status,
                    Some(ReadingStatus::Read),
                    t.status_read,
                );
            });
        let popup_id = combo.response.id.with("popup");
        if filters.status != previous_status {
            egui::Popup::close_id(ui.ctx(), popup_id);
        }
        let accessible_label = t.filter_status.to_owned();
        let accessible_value = filters
            .status
            .map(|status| status_label(status, t))
            .unwrap_or(t.all)
            .to_owned();
        combo.response.widget_info(|| {
            let mut info = WidgetInfo::new(egui::Role::ComboBox);
            info.enabled = true;
            info.label = Some(accessible_label.clone());
            info.current_text_value = Some(accessible_value.clone());
            info
        });
        sync_popup_focus(ui.ctx(), combo.response.id, popup_id, true);

        option_combo(
            ui,
            "shelf-filter-collection",
            t.filter_collection,
            &mut filters.collection,
            &options.collections,
            t,
            v,
            false,
        );
        ui.checkbox(&mut filters.favorites_only, t.favorites);
        if filters.active() && ui.button(t.clear_filters).clicked() {
            *filters = Filters::default();
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn option_combo(
    ui: &mut Ui,
    id: &str,
    label: &str,
    value: &mut Option<String>,
    options: &[String],
    t: &T,
    v: &egui::Visuals,
    upper: bool,
) {
    let current_raw = value.as_deref().unwrap_or(t.all);
    let previous = value.clone();
    let current = if upper {
        current_raw.to_uppercase()
    } else {
        current_raw.to_owned()
    };
    let selected = format!("{label}: {current}");
    let combo = egui::ComboBox::from_id_salt(id)
        .selected_text(RichText::new(selected).size(13.0).color(v.text_color()))
        .width(150.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, t.all);
            for option in options {
                let shown = if upper {
                    option.to_uppercase()
                } else {
                    option.clone()
                };
                ui.selectable_value(value, Some(option.clone()), shown);
            }
        });
    let popup_id = combo.response.id.with("popup");
    if *value != previous {
        egui::Popup::close_id(ui.ctx(), popup_id);
    }
    let accessible_label = label.to_owned();
    let accessible_value = current.clone();
    combo.response.widget_info(|| {
        let mut info = WidgetInfo::new(egui::Role::ComboBox);
        info.enabled = true;
        info.label = Some(accessible_label.clone());
        info.current_text_value = Some(accessible_value.clone());
        info
    });
    sync_popup_focus(ui.ctx(), combo.response.id, popup_id, true);
}

fn search_field(ui: &mut Ui, query: &mut String, width: f32, t: &T, v: &egui::Visuals) -> Response {
    let accent = v.widgets.active.bg_stroke.color;
    let border = v.widgets.noninteractive.bg_stroke.color;
    let frame = Frame::new()
        .fill(v.panel_fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(10.0)
        .inner_margin(Margin {
            left: 32,
            right: 12,
            top: 7,
            bottom: 7,
        });
    let resp = ui
        .add(
            TextEdit::singleline(query)
                .frame(frame)
                .hint_text(t.search_hint)
                .text_color(v.text_color())
                .desired_width(width.max(48.0)),
        )
        .accessible_name(t.search_hint);
    let rect = resp.rect;
    if resp.has_focus() {
        ui.painter()
            .rect_stroke(rect, 10.0, Stroke::new(1.5, accent), StrokeKind::Inside);
    } else if resp.hovered() {
        ui.painter().rect_stroke(
            rect,
            10.0,
            Stroke::new(1.0, with_alpha(accent, 150)),
            StrokeKind::Inside,
        );
    }
    let p = ui.painter();
    let col = if resp.has_focus() {
        accent
    } else {
        v.weak_text_color()
    };
    let c = pos2(rect.left() + 17.0, rect.center().y - 0.5);
    p.circle_stroke(c, 4.3, Stroke::new(1.5, col));
    p.line_segment(
        [pos2(c.x + 3.3, c.y + 3.3), pos2(c.x + 6.8, c.y + 6.8)],
        Stroke::new(1.6, col),
    );
    resp
}

/// Returns true when the clear button was clicked.
fn clear_search_button(ui: &mut Ui, t: &T, v: &egui::Visuals) -> bool {
    let accent = v.widgets.active.bg_stroke.color;
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, BTN_H), Sense::click());
    let resp = resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(t.clear_search);
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, t.clear_search));
    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            8.0,
            with_alpha(accent, if v.dark_mode { 30 } else { 22 }),
        );
    }
    let col = if resp.hovered() {
        accent
    } else {
        v.weak_text_color()
    };
    let p = ui.painter();
    let c = rect.center();
    let d = 4.0;
    p.line_segment([c + vec2(-d, -d), c + vec2(d, d)], Stroke::new(1.6, col));
    p.line_segment([c + vec2(d, -d), c + vec2(-d, d)], Stroke::new(1.6, col));
    resp.clicked()
}

fn sort_control(ui: &mut Ui, sort: &mut SortKey, t: &T, v: &egui::Visuals, show_label: bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (icon, _) = ui.allocate_exact_size(vec2(14.0, BTN_H), Sense::hover());
        let col = v.weak_text_color();
        let p = ui.painter();
        let c = icon.center();
        p.line_segment(
            [pos2(c.x - 5.5, c.y - 4.0), pos2(c.x + 5.5, c.y - 4.0)],
            Stroke::new(1.5, col),
        );
        p.line_segment(
            [pos2(c.x - 5.5, c.y), pos2(c.x + 2.5, c.y)],
            Stroke::new(1.5, col),
        );
        p.line_segment(
            [pos2(c.x - 5.5, c.y + 4.0), pos2(c.x - 0.5, c.y + 4.0)],
            Stroke::new(1.5, col),
        );
        if show_label {
            ui.label(RichText::new(t.sort_by).size(12.0).color(col));
        }
        let previous_sort = *sort;
        let combo = egui::ComboBox::from_id_salt("shelf-sort")
            .selected_text(
                RichText::new(sort_label(*sort, t))
                    .size(13.0)
                    .color(v.text_color()),
            )
            .width(150.0)
            .show_ui(ui, |ui| {
                for key in SortKey::ALL {
                    ui.selectable_value(sort, key, sort_label(key, t));
                }
            });
        let popup_id = combo.response.id.with("popup");
        if *sort != previous_sort {
            egui::Popup::close_id(ui.ctx(), popup_id);
        }
        let accessible_label = t.sort_by.to_owned();
        let accessible_value = sort_label(*sort, t).to_owned();
        combo.response.widget_info(|| {
            let mut info = WidgetInfo::new(egui::Role::ComboBox);
            info.enabled = true;
            info.label = Some(accessible_label.clone());
            info.current_text_value = Some(accessible_value.clone());
            info
        });
        sync_popup_focus(ui.ctx(), combo.response.id, popup_id, true);
    });
}

fn sort_label(key: SortKey, t: &T) -> &'static str {
    match key {
        SortKey::Title => t.sort_title,
        SortKey::Series => t.sort_series,
        SortKey::Words => t.sort_words,
        SortKey::Newest => t.sort_newest,
        SortKey::Oldest => t.sort_oldest,
        SortKey::LastRead => t.sort_last_read,
    }
}

fn empty_state(ui: &mut Ui, t: &T, busy: bool, cmd: &mut Option<Command>) {
    let v = ui.visuals().clone();
    let accent = v.widgets.active.bg_stroke.color;
    let compact = ui.available_width() < 480.0 || ui.available_height() < 390.;
    let short = ui.available_height() < 345.;
    ui.add_space(((ui.available_height() - if compact { 360.0 } else { 420.0 }) * 0.36).max(4.0));
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(
            vec2(
                if short {
                    156.
                } else if compact {
                    220.0
                } else {
                    300.0
                },
                if short {
                    90.
                } else if compact {
                    140.0
                } else {
                    172.0
                },
            ),
            Sense::hover(),
        );
        paint_empty_illustration(ui, rect, &v);
        ui.add_space(if compact { 14.0 } else { 20.0 });
        ui.label(
            RichText::new(t.empty_title)
                .size(if compact { 22.0 } else { 26.0 })
                .strong()
                .color(v.strong_text_color()),
        );
        ui.add_space(8.0);
        ui.add(
            Label::new(
                RichText::new(t.empty_body)
                    .size(14.0)
                    .color(v.weak_text_color()),
            )
            .wrap()
            .halign(Align::Center),
        );
        ui.add_space(10.0);
        ui.add(
            Label::new(
                RichText::new("EPUB  ·  PDF  ·  DOCX  ·  ODT  ·  TXT  ·  Markdown  ·  HTML")
                    .size(if compact { 11.0 } else { 12.0 })
                    .color(v.weak_text_color()),
            )
            .wrap()
            .halign(Align::Center),
        );
        ui.add_space(if compact { 16.0 } else { 22.0 });
        if busy {
            ui.add(egui::Spinner::new().size(18.0).color(accent));
            ui.add_space(6.0);
            ui.label(
                RichText::new(t.loading)
                    .size(12.5)
                    .color(v.weak_text_color()),
            );
        } else if primary_button(ui, t.import).clicked() {
            *cmd = Some(Command::Import);
        }
    });
}

fn paint_empty_illustration(ui: &Ui, rect: Rect, v: &egui::Visuals) {
    let p = ui.painter();
    let accent = v.widgets.active.bg_stroke.color;
    let ink = v.strong_text_color();
    let muted = v.weak_text_color();
    let border = v.widgets.noninteractive.bg_stroke.color;
    let dark = v.dark_mode;
    let panel = v.panel_fill;
    let white = Color32::WHITE;

    let card = Rect::from_center_size(
        rect.center(),
        vec2(rect.width() * 0.88, rect.height() * 0.86),
    );
    let w = card.width();
    let h = card.height();
    p.rect_filled(
        card.translate(vec2(0.0, 4.0)).expand(1.0),
        20.0,
        Color32::from_black_alpha(if dark { 36 } else { 14 }),
    );
    let card_fill = if dark {
        mix(panel, white, 0.06)
    } else {
        mix(panel, white, 0.55)
    };
    p.rect_filled(card, 18.0, card_fill);
    p.rect_stroke(card, 18.0, Stroke::new(1.0, border), StrokeKind::Inside);

    let wash_c = pos2(card.right() - w * 0.22, card.top() + h * 0.27);
    p.circle_filled(
        wash_c,
        h * 0.22,
        with_alpha(accent, if dark { 20 } else { 16 }),
    );

    let base_y = card.bottom() - h * 0.21;
    let board_h = (h * 0.045).clamp(5.0, 8.0);
    let board = Rect::from_min_max(
        pos2(card.left() + w * 0.10, base_y),
        pos2(card.right() - w * 0.10, base_y + board_h),
    );
    p.rect_filled(
        board.translate(vec2(0.0, 3.0)),
        3.0,
        Color32::from_black_alpha(if dark { 50 } else { 18 }),
    );
    p.rect_filled(board, 3.0, mix(border, ink, 0.22));
    p.line_segment(
        [
            pos2(board.left() + 6.0, board.top() + 1.0),
            pos2(board.right() - 6.0, board.top() + 1.0),
        ],
        Stroke::new(1.0, mix(card_fill, white, if dark { 0.12 } else { 0.65 })),
    );

    let max_h = h * 0.45;
    let unit_w = w * 0.095;
    let gap = w * 0.026;
    let mut x = card.left() + w * 0.205;
    let specs: [(f32, f32, Color32); 4] = [
        (1.0, 0.74, mix(ink, card_fill, 0.48)),
        (0.72, 0.94, accent),
        (1.12, 0.64, mix(accent, ink, 0.55)),
        (0.80, 0.84, mix(muted, card_fill, 0.30)),
    ];
    for (i, (w_factor, h_factor, col)) in specs.into_iter().enumerate() {
        let bw = unit_w * w_factor;
        let bh = max_h * h_factor;
        let b = Rect::from_min_max(pos2(x, base_y - bh), pos2(x + bw, base_y));
        p.rect_filled(
            b,
            CornerRadius {
                nw: 3,
                ne: 3,
                sw: 2,
                se: 2,
            },
            col,
        );
        p.line_segment(
            [
                pos2(b.left() + 3.0, b.top() + 4.0),
                pos2(b.left() + 3.0, b.bottom() - 4.0),
            ],
            Stroke::new(1.0, with_alpha(white, if dark { 46 } else { 90 })),
        );
        let band = Rect::from_min_size(
            pos2(b.left() + bw * 0.28, b.top() + bh * 0.22),
            vec2(bw * 0.44, (bh * 0.055).clamp(2.0, 3.0)),
        );
        p.rect_filled(
            band,
            1.0,
            mix(col, card_fill, if dark { 0.45 } else { 0.55 }),
        );
        if bh > max_h * 0.7 {
            let band2 = Rect::from_min_size(
                pos2(b.left() + bw * 0.28, b.top() + bh * 0.34),
                vec2(bw * 0.30, 1.5),
            );
            p.rect_filled(band2, 0.75, mix(col, card_fill, 0.50));
        }
        if i == 1 {
            let ribbon_col = on_accent(accent);
            let rx = b.center().x - (bw * 0.12).max(2.0);
            let ribbon = Rect::from_min_size(
                pos2(rx, b.top() + 1.0),
                vec2((bw * 0.24).clamp(4.0, 7.0), bh * 0.30),
            );
            p.rect_filled(ribbon, 1.0, ribbon_col);
        }
        x += bw + gap;
    }

    let stack_x = x + gap * 0.35;
    let stack_w = w * 0.165;
    let b1 = Rect::from_min_max(
        pos2(stack_x, base_y - h * 0.072),
        pos2(stack_x + stack_w, base_y),
    );
    let b2 = Rect::from_min_max(
        pos2(stack_x + stack_w * 0.12, b1.top() - h * 0.064),
        pos2(stack_x + stack_w * 0.94, b1.top()),
    );
    p.rect_filled(b1, 3.0, mix(accent, ink, 0.50));
    p.rect_filled(b2, 3.0, mix(muted, card_fill, 0.35));
    let page_col = with_alpha(white, if dark { 70 } else { 150 });
    for b in [b1, b2] {
        let pages = Rect::from_min_max(
            pos2(b.right() - 3.5, b.top() + 2.0),
            pos2(b.right() - 2.0, b.bottom() - 2.0),
        );
        p.rect_filled(pages, 0.75, page_col);
    }
}

fn no_match_state(
    ui: &mut Ui,
    t: &T,
    filters_active: bool,
    query: &mut String,
    filters: &mut Filters,
) {
    let v = ui.visuals().clone();
    ui.add_space((ui.available_height() * 0.18).clamp(24.0, 140.0));
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new(if filters_active {
                t.no_match_filtered
            } else {
                t.no_match
            })
            .size(17.0)
            .strong()
            .color(v.strong_text_color()),
        );
        ui.add_space(10.0);
        if ui
            .button(if filters_active {
                t.clear_filters
            } else {
                t.clear_search
            })
            .clicked()
        {
            query.clear();
            *filters = Filters::default();
        }
    });
}

fn close_button(ui: &mut Ui, t: &T) -> bool {
    let resp = ui.button("×").on_hover_text(t.close);
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, t.close));
    resp.clicked()
}

fn primary_button(ui: &mut Ui, text: &str) -> Response {
    if !ui.is_enabled() {
        return ui.add(egui::Button::new(text));
    }
    let v = ui.visuals().clone();
    let accent = v.widgets.active.bg_stroke.color;
    let on = on_accent(accent);
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for state in [&mut w.inactive, &mut w.hovered, &mut w.active] {
            state.bg_fill = accent;
            state.weak_bg_fill = accent;
            state.fg_stroke = Stroke::new(1.0, on);
        }
        w.inactive.bg_stroke = Stroke::new(1.0, accent);
        w.hovered.bg_stroke = Stroke::new(1.5, on.gamma_multiply(0.7));
        w.active.bg_stroke = Stroke::new(2.0, on);
        ui.add(egui::Button::new(RichText::new(text).color(on).strong()).min_size(vec2(0.0, BTN_H)))
    })
    .inner
}

fn danger_button(ui: &mut Ui, text: &str) -> Response {
    if !ui.is_enabled() {
        return ui.add(egui::Button::new(text));
    }
    let err = ui.visuals().error_fg_color;
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for state in [&mut w.inactive, &mut w.hovered, &mut w.active] {
            state.fg_stroke = Stroke::new(1.0, err);
        }
        w.inactive.bg_stroke = Stroke::new(1.0, err.gamma_multiply(0.75));
        w.hovered.bg_stroke = Stroke::new(1.5, err);
        w.active.bg_stroke = Stroke::new(2.0, err);
        ui.add(egui::Button::new(RichText::new(text).color(err)).min_size(vec2(0.0, BTN_H)))
    })
    .inner
}

/// Black or white, whichever reads better on `fill`.
fn on_accent(fill: Color32) -> Color32 {
    let l =
        0.2126 * f32::from(fill.r()) + 0.7152 * f32::from(fill.g()) + 0.0722 * f32::from(fill.b());
    if l > 140.0 {
        Color32::from_rgb(16, 18, 22)
    } else {
        Color32::from_rgb(250, 250, 250)
    }
}

// ---------------------------------------------------------------------------
// Context menu

/// Keep focus inside a popup or, once it closes, give it back to its trigger
/// when nothing else took it (for example after Escape).
fn sync_popup_focus(ctx: &egui::Context, trigger: egui::Id, popup: egui::Id, restore: bool) {
    let key = trigger.with("popup-focus-return");
    let previous = ctx.data(|data| data.get_temp::<Option<egui::Id>>(key));
    if egui::Popup::is_id_open(ctx, popup) {
        let focused = ctx.memory(|memory| memory.focused());
        ctx.data_mut(|data| data.insert_temp(key, focused));
    } else if let Some(previous) = previous {
        let now = ctx.memory(|memory| memory.focused());
        let keyboard_dismiss = !ctx.input(|input| input.pointer.any_click());
        if restore && (now.is_none() || now == previous || keyboard_dismiss) {
            ctx.memory_mut(|memory| memory.request_focus(trigger));
        }
        ctx.data_mut(|data| data.remove::<Option<egui::Id>>(key));
    }
}

fn clear_popup_focus(ctx: &egui::Context, trigger: egui::Id) {
    let key = trigger.with("popup-focus-return");
    ctx.data_mut(|data| data.remove::<Option<egui::Id>>(key));
}

fn apply_menu_action(
    action: MenuAction,
    id: &str,
    cmd: &mut Option<Command>,
    details: &mut Option<String>,
    confirm_delete: &mut bool,
) {
    match action {
        MenuAction::Read => *cmd = Some(Command::Open(id.to_owned())),
        MenuAction::Details => {
            *details = Some(id.to_owned());
            *confirm_delete = false;
        }
        MenuAction::Edit => *cmd = Some(Command::Edit(id.to_owned())),
        MenuAction::ExportOriginal => *cmd = Some(Command::Export(id.to_owned(), true)),
        MenuAction::ExportCurrent => *cmd = Some(Command::Export(id.to_owned(), false)),
        // Deleting always goes through the existing confirmation in the details dialog.
        MenuAction::Delete => {
            *details = Some(id.to_owned());
            *confirm_delete = true;
        }
    }
}

fn menu_button(
    ui: &mut Ui,
    label: &str,
    action: MenuAction,
    v: &egui::Visuals,
    primary: bool,
    danger: bool,
) -> Response {
    // egui removes button strokes in popup menus; retain the palette accent.
    let accent = v.text_cursor.stroke.color;
    let resp = if primary {
        let on = on_accent(accent);
        ui.scope(|ui| {
            let w = &mut ui.visuals_mut().widgets;
            for state in [&mut w.inactive, &mut w.hovered, &mut w.active] {
                state.bg_fill = accent;
                state.weak_bg_fill = accent;
                state.fg_stroke = Stroke::new(1.0, on);
            }
            w.inactive.bg_stroke = Stroke::new(1.0, accent);
            w.hovered.bg_stroke = Stroke::new(1.5, on.gamma_multiply(0.7));
            w.active.bg_stroke = Stroke::new(2.0, on);
            ui.add(
                egui::Button::new(RichText::new(label).size(13.5).strong().color(on))
                    .corner_radius(8.0)
                    .min_size(vec2(MENU_W, 32.0)),
            )
        })
        .inner
    } else {
        let fg = if danger {
            v.error_fg_color
        } else {
            v.text_color()
        };
        let tint = if danger {
            with_alpha(fg, if v.dark_mode { 36 } else { 24 })
        } else {
            with_alpha(accent, if v.dark_mode { 34 } else { 22 })
        };
        let hover_stroke = if danger {
            Stroke::new(1.0, fg)
        } else {
            Stroke::new(1.0, with_alpha(accent, if v.dark_mode { 130 } else { 100 }))
        };
        let active_stroke = Stroke::new(2.0, if danger { fg } else { accent });
        ui.scope(|ui| {
            let vis = ui.visuals_mut();
            vis.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            vis.widgets.inactive.bg_fill = Color32::TRANSPARENT;
            vis.widgets.inactive.bg_stroke = Stroke::new(0.0, Color32::TRANSPARENT);
            vis.widgets.hovered.weak_bg_fill = tint;
            vis.widgets.hovered.bg_fill = tint;
            vis.widgets.hovered.bg_stroke = hover_stroke;
            vis.widgets.active.weak_bg_fill = tint;
            vis.widgets.active.bg_fill = tint;
            vis.widgets.active.bg_stroke = active_stroke;
            ui.add(
                egui::Button::new(RichText::new(label).size(13.5).color(fg))
                    .corner_radius(8.0)
                    .min_size(vec2(MENU_W, 30.0)),
            )
        })
        .inner
    };
    #[cfg(test)]
    record_test_menu(action, resp.rect);
    let _ = action;
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn menu_separator(ui: &mut Ui, v: &egui::Visuals) {
    ui.add_space(3.0);
    let border = v.widgets.noninteractive.bg_stroke.color;
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width().max(1.0), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.5, border);
    ui.add_space(3.0);
}

fn context_menu_ui(ui: &mut Ui, entry: &Entry, t: &T, focus_first: bool) -> Option<MenuAction> {
    let v = ui.visuals().clone();
    let accent = v.text_cursor.stroke.color;
    let border = v.widgets.noninteractive.bg_stroke.color;
    ui.set_min_width(MENU_W);
    ui.set_max_width(MENU_W);
    ui.spacing_mut().button_padding = vec2(10.0, 6.0);
    ui.spacing_mut().item_spacing = vec2(4.0, 3.0);

    ui.horizontal(|ui| {
        let (bar, _) = ui.allocate_exact_size(vec2(3.0, 32.0), Sense::hover());
        ui.painter().rect_filled(bar, 1.5, accent);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.add(
                Label::new(
                    RichText::new(truncate_chars(display_title(entry, t), 30))
                        .size(13.0)
                        .strong()
                        .color(v.strong_text_color()),
                )
                .wrap(),
            );
            ui.label(
                RichText::new(truncate_chars(display_author(entry, t), 34))
                    .size(11.5)
                    .color(v.weak_text_color()),
            );
        });
    });
    ui.add_space(4.0);
    let (line, _) = ui.allocate_exact_size(vec2(MENU_W, 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0.5, border);
    ui.add_space(4.0);

    let mut out = None;
    let read = menu_button(ui, t.read, MenuAction::Read, &v, true, false);
    if focus_first && !read.clicked() {
        ui.memory_mut(|memory| memory.request_focus(read.id));
    }
    if read.clicked() {
        out = Some(MenuAction::Read);
    }
    if menu_button(ui, t.details, MenuAction::Details, &v, false, false).clicked() {
        out = Some(MenuAction::Details);
    }
    if menu_button(ui, t.edit, MenuAction::Edit, &v, false, false).clicked() {
        out = Some(MenuAction::Edit);
    }
    menu_separator(ui, &v);
    if menu_button(
        ui,
        t.export_original,
        MenuAction::ExportOriginal,
        &v,
        false,
        false,
    )
    .clicked()
    {
        out = Some(MenuAction::ExportOriginal);
    }
    if menu_button(
        ui,
        t.export_edited,
        MenuAction::ExportCurrent,
        &v,
        false,
        false,
    )
    .clicked()
    {
        out = Some(MenuAction::ExportCurrent);
    }
    menu_separator(ui, &v);
    if menu_button(ui, t.delete, MenuAction::Delete, &v, false, true).clicked() {
        out = Some(MenuAction::Delete);
    }
    if out.is_some() {
        ui.close();
    }
    out
}

// ---------------------------------------------------------------------------
// Details dialog

fn meta_row(ui: &mut Ui, v: &egui::Visuals, label: &str, value: &str) {
    ui.label(RichText::new(label).size(12.0).color(v.weak_text_color()));
    ui.label(RichText::new(value).size(12.5).color(v.text_color()));
    ui.end_row();
}

fn section_label(ui: &mut Ui, v: &egui::Visuals, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (bar, _) = ui.allocate_exact_size(vec2(3.0, 12.0), Sense::hover());
        ui.painter()
            .rect_filled(bar, 1.5, v.widgets.active.bg_stroke.color);
        ui.label(
            RichText::new(text)
                .size(12.0)
                .strong()
                .color(v.weak_text_color()),
        );
    });
    ui.add_space(3.0);
}

#[allow(clippy::too_many_arguments)]
fn details_ui(
    ui: &mut Ui,
    entry: &Entry,
    record: Option<&BookRecord>,
    t: &T,
    lang: Language,
    busy: bool,
    covers: &mut CoverCache,
    confirm_delete: &mut bool,
    known_collections: &[String],
    org: &mut OrgDraft,
) -> (bool, Option<Command>) {
    let v = ui.visuals().clone();
    let mut close = false;
    let mut command = None;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (mark, _) = ui.allocate_exact_size(vec2(4.0, 20.0), Sense::hover());
        ui.painter()
            .rect_filled(mark, 2.0, v.widgets.active.bg_stroke.color);
        ui.label(
            RichText::new(t.details)
                .size(20.0)
                .strong()
                .color(v.strong_text_color()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if busy {
                ui.label("…");
            }
            if close_button(ui, t) {
                close = true;
            }
        });
    });
    ui.add_space(10.0);

    if ui.available_width() < 360.0 {
        ui.horizontal(|ui| {
            let offset = ((ui.available_width() - 132.0) * 0.5).max(0.0);
            ui.add_space(offset);
            let (crect, _) = ui.allocate_exact_size(vec2(132.0, 198.0), Sense::hover());
            let tex = cover_texture(ui.ctx(), covers, entry);
            paint_cover(ui, crect, entry, tex, t, 0.0, record);
        });
        ui.add_space(8.0);
        details_info_ui(ui, entry, record, t, lang, &v);
    } else {
        ui.horizontal(|ui| {
            let (crect, _) = ui.allocate_exact_size(vec2(132.0, 198.0), Sense::hover());
            let tex = cover_texture(ui.ctx(), covers, entry);
            paint_cover(ui, crect, entry, tex, t, 0.0, record);
            ui.add_space(8.0);
            let info_w = (ui.available_width() - 2.0).max(120.0);
            ui.vertical(|ui| {
                ui.set_max_width(info_w);
                details_info_ui(ui, entry, record, t, lang, &v);
            });
        });
    }

    ui.add_space(12.0);
    section_label(ui, &v, t.description);
    let desc = entry.description.trim();
    if desc.is_empty() {
        ui.label(
            RichText::new(t.no_description)
                .size(13.0)
                .italics()
                .color(v.weak_text_color()),
        );
    } else {
        ScrollArea::vertical()
            .id_salt("shelf-details-desc")
            .max_height(110.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.add(Label::new(RichText::new(desc).size(13.0).color(v.text_color())).wrap());
            });
    }
    ui.add_space(12.0);
    organization_ui(
        ui,
        entry,
        record,
        org,
        known_collections,
        t,
        &v,
        busy,
        &mut command,
    );
    ui.add_space(12.0);

    let _ = ui.add_enabled_ui(!busy, |ui| {
        if *confirm_delete {
            let err = v.error_fg_color;
            let tint = Color32::from_rgba_unmultiplied(
                err.r(),
                err.g(),
                err.b(),
                if v.dark_mode { 30 } else { 18 },
            );
            Frame::new()
                .fill(tint)
                .stroke(Stroke::new(1.0, err.gamma_multiply(0.6)))
                .corner_radius(8.0)
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.label(RichText::new(t.delete_confirm_title).strong().color(err));
                    ui.add_space(2.0);
                    ui.add(
                        Label::new(
                            RichText::new(t.delete_confirm_body)
                                .size(12.5)
                                .color(v.text_color()),
                        )
                        .wrap(),
                    );
                    ui.add_space(10.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if danger_button(ui, t.delete_confirm).clicked() {
                            command = Some(Command::Delete(entry.id.clone()));
                            close = true;
                        }
                        if ui.button(t.cancel).clicked() {
                            *confirm_delete = false;
                        }
                    });
                });
        } else {
            ui.horizontal_wrapped(|ui| {
                if primary_button(ui, t.read).clicked() {
                    command = Some(Command::Open(entry.id.clone()));
                    close = true;
                }
                if ui.button(t.edit).clicked() {
                    command = Some(Command::Edit(entry.id.clone()));
                    close = true;
                }
            });
            ui.add_space(10.0);
            section_label(ui, &v, t.export);
            ui.horizontal_wrapped(|ui| {
                if ui.button(t.export_original).clicked() {
                    command = Some(Command::Export(entry.id.clone(), true));
                }
                if ui.button(t.export_edited).clicked() {
                    command = Some(Command::Export(entry.id.clone(), false));
                }
            });
            ui.add_space(10.0);
            if danger_button(ui, t.delete).clicked() {
                *confirm_delete = true;
            }
        }
    });

    (close, command)
}

fn details_info_ui(
    ui: &mut Ui,
    entry: &Entry,
    record: Option<&BookRecord>,
    t: &T,
    lang: Language,
    v: &egui::Visuals,
) {
    ui.add(
        Label::new(
            RichText::new(display_title(entry, t))
                .size(19.0)
                .strong()
                .color(v.strong_text_color()),
        )
        .wrap(),
    );
    ui.add_space(2.0);
    ui.add(
        Label::new(
            RichText::new(display_author(entry, t))
                .size(13.5)
                .color(v.weak_text_color()),
        )
        .wrap(),
    );
    ui.add_space(10.0);
    let status = record
        .map(BookRecord::status)
        .unwrap_or(ReadingStatus::Unread);
    let progress = record.map(|r| r.progress.clamp(0.0, 1.0)).unwrap_or(0.0);
    let last = if entry.last_read <= 0 {
        t.never_read.to_owned()
    } else {
        format_date(lang, entry.last_read)
    };
    let language = record
        .map(|r| r.language.trim())
        .filter(|code| !code.is_empty())
        .map(str::to_uppercase)
        .unwrap_or_else(|| "—".to_owned());
    let mut rows: Vec<(&'static str, String)> = vec![
        (t.format, entry.format.to_uppercase()),
        (t.words, format_words(lang, entry.words)),
        (t.added, format_date(lang, entry.added)),
        (t.last_read, last),
        (
            t.status,
            format!(
                "{} · {} %",
                status_label(status, t),
                (progress * 100.0).round() as u32
            ),
        ),
        (t.language, language),
    ];
    if let Some(record) = record {
        let series = record.series.trim();
        if !series.is_empty() {
            let value = if record.series_index > 0 {
                format!("{} · {} {}", series, t.volume, record.series_index)
            } else {
                series.to_owned()
            };
            rows.push((t.series, value));
        }
        let genre = record.genre.trim();
        if !genre.is_empty() {
            rows.push((t.genre, genre.to_owned()));
        }
    }
    meta_block(ui, "shelf-details-meta", v, &rows);
}

fn meta_block(ui: &mut Ui, id: &str, v: &egui::Visuals, rows: &[(&str, String)]) {
    if ui.available_width() < 320.0 {
        for (label, value) in rows {
            ui.label(RichText::new(*label).size(12.0).color(v.weak_text_color()));
            ui.add(Label::new(RichText::new(value).size(12.5).color(v.text_color())).wrap());
            ui.add_space(3.0);
        }
    } else {
        egui::Grid::new(id)
            .num_columns(2)
            .spacing([14.0, 5.0])
            .show(ui, |ui| {
                for (label, value) in rows {
                    let shown = if value.chars().count() > 42 {
                        truncate_chars(value, 42)
                    } else {
                        value.clone()
                    };
                    meta_row(ui, v, label, &shown);
                }
            });
    }
}

#[allow(clippy::too_many_arguments)]
fn organization_ui(
    ui: &mut Ui,
    entry: &Entry,
    record: Option<&BookRecord>,
    org: &mut OrgDraft,
    known_collections: &[String],
    t: &T,
    v: &egui::Visuals,
    busy: bool,
    command: &mut Option<Command>,
) {
    section_label(ui, v, t.organization);
    ui.checkbox(&mut org.org.favorite, t.favorite);
    ui.add_space(6.0);

    let genre_label = field_label_id(ui, v, t.genre);
    ui.add(
        TextEdit::singleline(&mut org.org.genre)
            .desired_width(f32::INFINITY)
            .hint_text(t.genre),
    )
    .labelled_by(genre_label);
    ui.add_space(8.0);

    let series_field = |ui: &mut Ui, org: &mut OrgDraft| {
        let label = field_label_id(ui, v, t.series);
        ui.add(
            TextEdit::singleline(&mut org.org.series)
                .desired_width(f32::INFINITY)
                .hint_text(t.series),
        )
        .labelled_by(label);
    };
    let volume_field = |ui: &mut Ui, org: &mut OrgDraft| {
        let label = field_label_id(ui, v, t.volume);
        ui.add(
            egui::DragValue::new(&mut org.org.series_index)
                .range(0..=9999)
                .speed(0.2),
        )
        .on_hover_text(t.volume)
        .labelled_by(label);
    };
    if ui.available_width() >= 300.0 {
        ui.columns(2, |columns| {
            series_field(&mut columns[0], org);
            volume_field(&mut columns[1], org);
        });
    } else {
        series_field(ui, org);
        ui.add_space(8.0);
        volume_field(ui, org);
    }
    ui.add_space(8.0);

    let language_label = field_label_id(ui, v, t.language);
    ui.add(
        TextEdit::singleline(&mut org.org.language)
            .desired_width(f32::INFINITY)
            .hint_text("de"),
    )
    .labelled_by(language_label);
    ui.add_space(8.0);

    let tags_label = field_label_id(ui, v, t.tags_hint);
    ui.add(
        TextEdit::singleline(&mut org.tags_text)
            .desired_width(f32::INFINITY)
            .hint_text(t.tags_hint),
    )
    .labelled_by(tags_label);
    ui.add_space(8.0);

    let collections_label = field_label_id(ui, v, t.collections);
    let mut names: Vec<String> = Vec::new();
    for name in known_collections.iter().chain(org.org.collections.iter()) {
        let trimmed = name.trim();
        if trimmed.is_empty()
            || names
                .iter()
                .any(|known: &String| known.eq_ignore_ascii_case(trimmed))
        {
            continue;
        }
        names.push(trimmed.to_owned());
    }
    if names.is_empty() {
        ui.label(
            RichText::new(t.no_collections)
                .size(12.5)
                .italics()
                .color(v.weak_text_color()),
        );
    } else {
        ui.horizontal_wrapped(|ui| {
            for name in names {
                let mut checked = org
                    .org
                    .collections
                    .iter()
                    .any(|selected| selected.eq_ignore_ascii_case(&name));
                let at_max = org.org.collections.len() >= LIBRARY_TAG_COUNT_MAX;
                let resp = ui
                    .add_enabled_ui(!at_max || checked, |ui| ui.checkbox(&mut checked, &name))
                    .inner;
                if resp.changed() {
                    if checked {
                        if !at_max
                            && !org
                                .org
                                .collections
                                .iter()
                                .any(|selected| selected.eq_ignore_ascii_case(&name))
                        {
                            if let Some(clean) = clean_library_name(&name) {
                                org.org.collections.push(clean);
                            }
                        }
                    } else {
                        org.org
                            .collections
                            .retain(|selected| !selected.eq_ignore_ascii_case(&name));
                    }
                }
            }
        });
    }
    let add_label = t.add;
    let button_w = text_width(ui, add_label, 14.0) + 28.0;
    let field_w = (ui.available_width() - button_w - 8.0).clamp(90.0, 180.0);
    let mut add_collection = false;
    ui.horizontal_wrapped(|ui| {
        let resp = ui
            .add(
                TextEdit::singleline(&mut org.new_collection)
                    .desired_width(field_w)
                    .hint_text(t.new_collection),
            )
            .labelled_by(collections_label);
        let enter = resp.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let has_name = !org.new_collection.trim().is_empty();
        let add_resp = ui.add_enabled(has_name, egui::Button::new(add_label));
        if add_resp.clicked() || (enter && has_name) {
            add_collection = true;
        }
    });
    if add_collection {
        if let Some(clean) = clean_library_name(&org.new_collection) {
            if org.org.collections.len() < LIBRARY_TAG_COUNT_MAX
                && !org
                    .org
                    .collections
                    .iter()
                    .any(|selected| selected.eq_ignore_ascii_case(&clean))
            {
                org.org.collections.push(clean);
            }
            org.new_collection.clear();
        }
    }
    ui.add_space(10.0);

    let draft = org.organization();
    let saved = record.map(BookRecord::organization).unwrap_or_default();
    let dirty = draft != saved;
    ui.horizontal_wrapped(|ui| {
        ui.add_enabled_ui(!busy && dirty, |ui| {
            if primary_button(ui, t.save_organization).clicked() {
                *command = Some(Command::Organize(entry.id.clone(), draft.clone()));
            }
        });
        if !busy && dirty {
            ui.label(
                RichText::new(t.unsaved)
                    .size(12.0)
                    .color(v.weak_text_color()),
            );
        }
    });
}

fn stats_ui(ui: &mut Ui, library: &AppData, lang: Language, t: &T) -> bool {
    let v = ui.visuals().clone();
    let mut close = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (mark, _) = ui.allocate_exact_size(vec2(4.0, 20.0), Sense::hover());
        ui.painter()
            .rect_filled(mark, 2.0, v.widgets.active.bg_stroke.color);
        ui.label(
            RichText::new(t.statistics)
                .size(20.0)
                .strong()
                .color(v.strong_text_color()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if close_button(ui, t) {
                close = true;
            }
        });
    });
    ui.add_space(10.0);
    let speed = library
        .stats
        .words_per_minute()
        .map(|wpm| format!("{} {}", format_words(lang, wpm as usize), t.wpm))
        .unwrap_or_else(|| "—".to_owned());
    let completed = library.finished_books();
    let rows = [
        (
            t.stats_time,
            format_duration(lang, library.stats.reading_seconds),
        ),
        (t.stats_speed, speed),
        (t.stats_completed, format_words(lang, completed)),
    ];
    meta_block(ui, "shelf-stats-grid", &v, &rows);
    close
}

/// Human readable reading time, e.g. `1 h 30 min`, `12 min` or `45 s`.
fn format_duration(lang: Language, secs: u64) -> String {
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    let seconds = secs % 60;
    let hour_unit = match lang {
        Language::De => "Std.",
        Language::En | Language::Fr | Language::Es => "h",
    };
    let minute_unit = match lang {
        Language::De => "Min.",
        Language::En | Language::Fr | Language::Es => "min",
    };
    if hours > 0 {
        format!("{hours} {hour_unit} {minutes} {minute_unit}")
    } else if minutes > 0 {
        format!("{minutes} {minute_unit}")
    } else {
        format!("{seconds} s")
    }
}

// ---------------------------------------------------------------------------
// Editor dialog

#[derive(Default)]
struct EditorOut {
    close: bool,
    save: bool,
}

fn field_label_id(ui: &mut Ui, v: &egui::Visuals, text: &str) -> Id {
    let resp = ui.label(
        RichText::new(text)
            .size(12.0)
            .strong()
            .color(v.weak_text_color()),
    );
    ui.add_space(2.0);
    resp.id
}

fn truncate_chars(s: &str, max: usize) -> String {
    let mut out: String = s.chars().take(max).collect();
    if s.chars().count() > max {
        out.push('…');
    }
    out
}

fn editor_ui(
    ui: &mut Ui,
    w: &mut Entry,
    t: &T,
    busy: bool,
    saving: bool,
    dirty: bool,
) -> EditorOut {
    let v = ui.visuals().clone();
    let mut out = EditorOut::default();

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(t.edit_title)
                .size(20.0)
                .strong()
                .color(v.strong_text_color()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if close_button(ui, t) {
                out.close = true;
            }
        });
    });
    ui.add_space(10.0);

    let body_max = (ui.ctx().content_rect().height() - 230.0).clamp(160.0, 560.0);
    ScrollArea::vertical()
        .id_salt("shelf-editor-body")
        .max_height(body_max)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let title_label = field_label_id(ui, &v, t.field_title);
            ui.add(
                TextEdit::singleline(&mut w.title)
                    .desired_width(f32::INFINITY)
                    .hint_text(t.field_title),
            )
            .labelled_by(title_label);
            ui.add_space(10.0);

            let author_label = field_label_id(ui, &v, t.field_author);
            ui.add(
                TextEdit::singleline(&mut w.author)
                    .desired_width(f32::INFINITY)
                    .hint_text(t.field_author),
            )
            .labelled_by(author_label);
            ui.add_space(10.0);

            let description_label = field_label_id(ui, &v, t.field_description);
            ui.add(
                TextEdit::multiline(&mut w.description)
                    .desired_width(f32::INFINITY)
                    .desired_rows(6)
                    .hint_text(t.no_description),
            )
            .labelled_by(description_label);
        });

    ui.add_space(8.0);
    let pending = busy || saving;
    let status = if pending {
        t.saving
    } else if dirty {
        t.unsaved
    } else {
        t.saved
    };
    ui.horizontal(|ui| {
        let color = if dirty && !pending {
            v.text_color()
        } else {
            v.weak_text_color()
        };
        ui.label(RichText::new(status).size(12.0).color(color));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let can_save = dirty && !pending && !w.title.trim().is_empty();
            let _ = ui.add_enabled_ui(can_save, |ui| {
                if primary_button(ui, t.save).clicked() {
                    out.save = true;
                }
            });
            if ui.button(t.cancel).clicked() {
                out.close = true;
            }
        });
    });

    out
}

// ---------------------------------------------------------------------------
// Formatting helpers

/// Civil date from days since 1970-01-01 (proleptic Gregorian, Howard Hinnant).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    if m <= 2 {
        y += 1;
    }
    (y, m, d)
}

const MONTHS_EN: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Local date for a unix timestamp in seconds.
fn format_date(lang: Language, secs: i64) -> String {
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let month = (m as usize).saturating_sub(1).min(11);
    match lang {
        Language::En => format!("{} {}, {}", MONTHS_EN[month], d, y),
        Language::De => format!("{:02}.{:02}.{}", d, m, y),
        Language::Fr | Language::Es => format!("{:02}/{:02}/{}", d, m, y),
    }
}

/// Word count with locale thousands separators.
fn format_words(lang: Language, n: usize) -> String {
    let sep = match lang {
        Language::En => ',',
        Language::De | Language::Es => '.',
        Language::Fr => ' ',
    };
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

fn count_label(lang: Language, n: usize) -> String {
    match (lang, n == 1) {
        (Language::En, true) => "1 book".to_owned(),
        (Language::En, false) => format!("{n} books"),
        (Language::De, true) => "1 Buch".to_owned(),
        (Language::De, false) => format!("{n} Bücher"),
        (Language::Fr, true) => "1 livre".to_owned(),
        (Language::Fr, false) => format!("{n} livres"),
        (Language::Es, true) => "1 libro".to_owned(),
        (Language::Es, false) => format!("{n} libros"),
    }
}

// ---------------------------------------------------------------------------
// Localized strings (de / en / fr / es)

struct T {
    library: &'static str,
    import: &'static str,
    settings: &'static str,
    search_hint: &'static str,
    sort_by: &'static str,
    card_hint: &'static str,
    sort_title: &'static str,
    sort_words: &'static str,
    sort_newest: &'static str,
    sort_oldest: &'static str,
    sort_last_read: &'static str,
    loading: &'static str,
    empty_title: &'static str,
    empty_body: &'static str,
    no_match: &'static str,
    clear_search: &'static str,
    details: &'static str,
    close: &'static str,
    read: &'static str,
    edit: &'static str,
    edit_title: &'static str,
    delete: &'static str,
    export: &'static str,
    export_original: &'static str,
    export_edited: &'static str,
    description: &'static str,
    no_description: &'static str,
    format: &'static str,
    words: &'static str,
    added: &'static str,
    last_read: &'static str,
    never_read: &'static str,
    delete_confirm_title: &'static str,
    delete_confirm_body: &'static str,
    delete_confirm: &'static str,
    cancel: &'static str,
    field_title: &'static str,
    field_author: &'static str,
    field_description: &'static str,
    edit_chapter: &'static str,
    chapter: &'static str,
    chapter_title: &'static str,
    chapter_text: &'static str,
    chapter_empty: &'static str,
    unsaved: &'static str,
    saved: &'static str,
    saving: &'static str,
    save: &'static str,
    discard_title: &'static str,
    discard_body: &'static str,
    keep_editing: &'static str,
    discard: &'static str,
    untitled: &'static str,
    unknown_author: &'static str,
    sort_series: &'static str,
    filter_language: &'static str,
    filter_status: &'static str,
    filter_collection: &'static str,
    all: &'static str,
    favorites: &'static str,
    clear_filters: &'static str,
    status: &'static str,
    status_unread: &'static str,
    status_reading: &'static str,
    status_read: &'static str,
    no_match_filtered: &'static str,
    organization: &'static str,
    favorite: &'static str,
    genre: &'static str,
    series: &'static str,
    volume: &'static str,
    language: &'static str,
    tags_hint: &'static str,
    collections: &'static str,
    no_collections: &'static str,
    new_collection: &'static str,
    add: &'static str,
    save_organization: &'static str,
    statistics: &'static str,
    stats_time: &'static str,
    stats_speed: &'static str,
    stats_completed: &'static str,
    wpm: &'static str,
    backup: &'static str,
    restore: &'static str,
}

fn strings(lang: Language) -> &'static T {
    match lang {
        Language::En => &EN,
        Language::De => &DE,
        Language::Fr => &FR,
        Language::Es => &ES,
    }
}

static EN: T = T {
    library: "Library",
    import: "Import book",
    settings: "Settings",
    search_hint: "Search title or author…",
    sort_by: "Sort by",
    card_hint: "Click to read · Right-click or Shift+F10 for more",
    sort_title: "Title",
    sort_series: "Series",
    sort_words: "Word count",
    sort_newest: "Newest",
    sort_oldest: "Oldest",
    sort_last_read: "Last read",
    loading: "Loading…",
    empty_title: "Your library is empty",
    empty_body: "Drop books here or choose files to import.",
    no_match: "No books match your search.",
    clear_search: "Clear search",
    details: "Book details",
    close: "Close",
    read: "Read",
    edit: "Edit book",
    edit_title: "Edit book",
    delete: "Delete",
    export: "Export",
    export_original: "Export original",
    export_edited: "Current EPUB",
    description: "Description",
    no_description: "No description.",
    format: "Format",
    words: "Words",
    added: "Added",
    last_read: "Last read",
    never_read: "Not read yet",
    delete_confirm_title: "Delete this book?",
    delete_confirm_body:
        "The book and any edits are removed from your library. This cannot be undone.",
    delete_confirm: "Delete permanently",
    cancel: "Cancel",
    field_title: "Title",
    field_author: "Author",
    field_description: "Description",
    edit_chapter: "Edit chapter",
    chapter: "Chapter",
    chapter_title: "Chapter title",
    chapter_text: "Chapter text · Existing headings and inline formatting are kept where possible. New paragraphs are plain text.",
    chapter_empty: "Chapter text…",
    unsaved: "Unsaved changes",
    saved: "All changes saved",
    saving: "Saving…",
    save: "Save",
    discard_title: "Discard unsaved changes?",
    discard_body: "Your edits will be lost if you close without saving.",
    keep_editing: "Keep editing",
    discard: "Discard",
    untitled: "Untitled",
    unknown_author: "Unknown author",
    filter_language: "Language",
    filter_status: "Status",
    filter_collection: "Collection",
    all: "All",
    favorites: "Favorites",
    clear_filters: "Clear filters",
    status: "Status",
    status_unread: "Unread",
    status_reading: "In progress",
    status_read: "Read",
    no_match_filtered: "No books match the active filters.",
    organization: "Organization",
    favorite: "Favorite",
    genre: "Genre",
    series: "Series",
    volume: "Volume",
    language: "Language",
    tags_hint: "Tags (comma separated)",
    collections: "Collections",
    no_collections: "No collections yet.",
    new_collection: "New collection",
    add: "Add",
    save_organization: "Save organization",
    statistics: "Statistics",
    stats_time: "Reading time",
    stats_speed: "Reading speed",
    stats_completed: "Finished books",
    wpm: "words/min",
    backup: "Back up library",
    restore: "Restore backup",
};

static DE: T = T {
    library: "Bibliothek",
    import: "Buch importieren",
    settings: "Einstellungen",
    search_hint: "Titel oder Autor suchen…",
    sort_by: "Sortieren nach",
    card_hint: "Klicken zum Lesen · Rechtsklick oder Umschalt+F10 für mehr",
    sort_title: "Titel",
    sort_series: "Buchreihe",
    sort_words: "Wortzahl",
    sort_newest: "Neueste",
    sort_oldest: "Älteste",
    sort_last_read: "Zuletzt gelesen",
    loading: "Wird geladen…",
    empty_title: "Deine Bibliothek ist leer",
    empty_body: "Ziehe Bücher hierher oder wähle Dateien zum Importieren aus.",
    no_match: "Keine Bücher passen zur Suche.",
    clear_search: "Suche zurücksetzen",
    details: "Buchdetails",
    close: "Schließen",
    read: "Lesen",
    edit: "Buch bearbeiten",
    edit_title: "Buch bearbeiten",
    delete: "Löschen",
    export: "Exportieren",
    export_original: "Original exportieren",
    export_edited: "Aktuelle Fassung als EPUB",
    description: "Beschreibung",
    no_description: "Keine Beschreibung.",
    format: "Format",
    words: "Wörter",
    added: "Hinzugefügt",
    last_read: "Zuletzt gelesen",
    never_read: "Noch nicht gelesen",
    delete_confirm_title: "Buch löschen?",
    delete_confirm_body: "Das Buch und alle Bearbeitungen werden aus der Bibliothek entfernt. Das lässt sich nicht rückgängig machen.",
    delete_confirm: "Endgültig löschen",
    cancel: "Abbrechen",
    field_title: "Titel",
    field_author: "Autor",
    field_description: "Beschreibung",
    edit_chapter: "Kapitel bearbeiten",
    chapter: "Kapitel",
    chapter_title: "Kapitelüberschrift",
    chapter_text: "Kapiteltext · Vorhandene Überschriften und Auszeichnungen bleiben möglichst erhalten. Neue Absätze sind Klartext.",
    chapter_empty: "Kapiteltext…",
    unsaved: "Ungespeicherte Änderungen",
    saved: "Alle Änderungen gespeichert",
    saving: "Wird gespeichert…",
    save: "Speichern",
    discard_title: "Ungespeicherte Änderungen verwerfen?",
    discard_body: "Deine Änderungen gehen verloren, wenn du ohne Speichern schließt.",
    keep_editing: "Weiter bearbeiten",
    discard: "Verwerfen",
    untitled: "Ohne Titel",
    unknown_author: "Unbekannter Autor",
    filter_language: "Sprache",
    filter_status: "Status",
    filter_collection: "Sammlung",
    all: "Alle",
    favorites: "Favoriten",
    clear_filters: "Filter zurücksetzen",
    status: "Status",
    status_unread: "Ungelesen",
    status_reading: "In Bearbeitung",
    status_read: "Gelesen",
    no_match_filtered: "Keine Bücher passen zu den aktiven Filtern.",
    organization: "Organisation",
    favorite: "Favorit",
    genre: "Genre",
    series: "Buchreihe",
    volume: "Band",
    language: "Sprache",
    tags_hint: "Schlagwörter (durch Komma getrennt)",
    collections: "Sammlungen",
    no_collections: "Noch keine Sammlungen.",
    new_collection: "Neue Sammlung",
    add: "Hinzufügen",
    save_organization: "Organisation speichern",
    statistics: "Statistik",
    stats_time: "Lesezeit",
    stats_speed: "Lesegeschwindigkeit",
    stats_completed: "Abgeschlossene Bücher",
    wpm: "Wörter/Min.",
    backup: "Bibliothek sichern",
    restore: "Sicherung wiederherstellen",
};

static FR: T = T {
    library: "Bibliothèque",
    import: "Importer un livre",
    settings: "Paramètres",
    search_hint: "Rechercher un titre ou un auteur…",
    sort_by: "Trier par",
    card_hint: "Cliquer pour lire · Clic droit ou Maj+F10 pour plus d'options",
    sort_title: "Titre",
    sort_series: "Série",
    sort_words: "Nombre de mots",
    sort_newest: "Plus récent",
    sort_oldest: "Plus ancien",
    sort_last_read: "Dernière lecture",
    loading: "Chargement…",
    empty_title: "Votre bibliothèque est vide",
    empty_body: "Déposez des livres ici ou sélectionnez les fichiers à importer.",
    no_match: "Aucun livre ne correspond à votre recherche.",
    clear_search: "Effacer la recherche",
    details: "Détails du livre",
    close: "Fermer",
    read: "Lire",
    edit: "Modifier le livre",
    edit_title: "Modifier le livre",
    delete: "Supprimer",
    export: "Exporter",
    export_original: "Exporter l'original",
    export_edited: "Version actuelle en EPUB",
    description: "Description",
    no_description: "Aucune description.",
    format: "Format",
    words: "Mots",
    added: "Ajouté le",
    last_read: "Dernière lecture",
    never_read: "Pas encore lu",
    delete_confirm_title: "Supprimer ce livre ?",
    delete_confirm_body: "Le livre et toutes ses modifications seront retirés de votre bibliothèque. Cette action est irréversible.",
    delete_confirm: "Supprimer définitivement",
    cancel: "Annuler",
    field_title: "Titre",
    field_author: "Auteur",
    field_description: "Description",
    edit_chapter: "Modifier le chapitre",
    chapter: "Chapitre",
    chapter_title: "Titre du chapitre",
    chapter_text: "Texte du chapitre · Les titres et la mise en forme existants sont conservés autant que possible. Les nouveaux paragraphes sont en texte brut.",
    chapter_empty: "Texte du chapitre…",
    unsaved: "Modifications non enregistrées",
    saved: "Toutes les modifications sont enregistrées",
    saving: "Enregistrement…",
    save: "Enregistrer",
    discard_title: "Abandonner les modifications ?",
    discard_body: "Vos modifications seront perdues si vous fermez sans enregistrer.",
    keep_editing: "Continuer la modification",
    discard: "Abandonner",
    untitled: "Sans titre",
    unknown_author: "Auteur inconnu",
    filter_language: "Langue",
    filter_status: "Statut",
    filter_collection: "Collection",
    all: "Tous",
    favorites: "Favoris",
    clear_filters: "Effacer les filtres",
    status: "Statut",
    status_unread: "Non lu",
    status_reading: "En cours",
    status_read: "Lu",
    no_match_filtered: "Aucun livre ne correspond aux filtres actifs.",
    organization: "Organisation",
    favorite: "Favori",
    genre: "Genre",
    series: "Série",
    volume: "Tome",
    language: "Langue",
    tags_hint: "Mots-clés (séparés par des virgules)",
    collections: "Collections",
    no_collections: "Aucune collection pour l'instant.",
    new_collection: "Nouvelle collection",
    add: "Ajouter",
    save_organization: "Enregistrer l'organisation",
    statistics: "Statistiques",
    stats_time: "Temps de lecture",
    stats_speed: "Vitesse de lecture",
    stats_completed: "Livres terminés",
    wpm: "mots/min",
    backup: "Sauvegarder la bibliothèque",
    restore: "Restaurer une sauvegarde",
};

static ES: T = T {
    library: "Biblioteca",
    import: "Importar libro",
    settings: "Ajustes",
    search_hint: "Buscar título o autor…",
    sort_by: "Ordenar por",
    card_hint: "Clic para leer · Clic derecho o Mayús+F10 para más opciones",
    sort_title: "Título",
    sort_series: "Serie",
    sort_words: "Número de palabras",
    sort_newest: "Más reciente",
    sort_oldest: "Más antiguo",
    sort_last_read: "Última lectura",
    loading: "Cargando…",
    empty_title: "Tu biblioteca está vacía",
    empty_body: "Arrastra libros aquí o elige los archivos que quieras importar.",
    no_match: "Ningún libro coincide con la búsqueda.",
    clear_search: "Borrar búsqueda",
    details: "Detalles del libro",
    close: "Cerrar",
    read: "Leer",
    edit: "Editar libro",
    edit_title: "Editar libro",
    delete: "Eliminar",
    export: "Exportar",
    export_original: "Exportar original",
    export_edited: "Versión actual en EPUB",
    description: "Descripción",
    no_description: "Sin descripción.",
    format: "Formato",
    words: "Palabras",
    added: "Añadido",
    last_read: "Última lectura",
    never_read: "Sin leer todavía",
    delete_confirm_title: "¿Eliminar este libro?",
    delete_confirm_body:
        "El libro y sus ediciones se quitarán de tu biblioteca. No se puede deshacer.",
    delete_confirm: "Eliminar definitivamente",
    cancel: "Cancelar",
    field_title: "Título",
    field_author: "Autor",
    field_description: "Descripción",
    edit_chapter: "Editar capítulo",
    chapter: "Capítulo",
    chapter_title: "Título del capítulo",
    chapter_text: "Texto del capítulo · Los títulos y formatos existentes se conservan siempre que sea posible. Los párrafos nuevos son texto sin formato.",
    chapter_empty: "Texto del capítulo…",
    unsaved: "Cambios sin guardar",
    saved: "Todos los cambios guardados",
    saving: "Guardando…",
    save: "Guardar",
    discard_title: "¿Descartar los cambios sin guardar?",
    discard_body: "Los cambios se perderán si cierras sin guardar.",
    keep_editing: "Seguir editando",
    discard: "Descartar",
    untitled: "Sin título",
    unknown_author: "Autor desconocido",
    filter_language: "Idioma",
    filter_status: "Estado",
    filter_collection: "Colección",
    all: "Todos",
    favorites: "Favoritos",
    clear_filters: "Borrar filtros",
    status: "Estado",
    status_unread: "Sin leer",
    status_reading: "En curso",
    status_read: "Leído",
    no_match_filtered: "Ningún libro coincide con los filtros activos.",
    organization: "Organización",
    favorite: "Favorito",
    genre: "Género",
    series: "Serie",
    volume: "Tomo",
    language: "Idioma",
    tags_hint: "Etiquetas (separadas por comas)",
    collections: "Colecciones",
    no_collections: "Aún no hay colecciones.",
    new_collection: "Nueva colección",
    add: "Añadir",
    save_organization: "Guardar organización",
    statistics: "Estadísticas",
    stats_time: "Tiempo de lectura",
    stats_speed: "Velocidad de lectura",
    stats_completed: "Libros terminados",
    wpm: "palabras/min",
    backup: "Crear copia de seguridad",
    restore: "Restaurar copia de seguridad",
};

// ---------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::FINISHED_PROGRESS;

    /// 1x1 blue PNG.
    const PNG_1X1: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x01, 0x73, 0x52, 0x47, 0x42, 0x00, 0xAE, 0xCE, 0x1C,
        0xE9, 0x00, 0x00, 0x00, 0x04, 0x67, 0x41, 0x4D, 0x41, 0x00, 0x00, 0xB1, 0x8F, 0x0B, 0xFC,
        0x61, 0x05, 0x00, 0x00, 0x00, 0x09, 0x70, 0x48, 0x59, 0x73, 0x00, 0x00, 0x0E, 0xC3, 0x00,
        0x00, 0x0E, 0xC3, 0x01, 0xC7, 0x6F, 0xA8, 0x64, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41,
        0x54, 0x18, 0x57, 0x63, 0xD0, 0x88, 0x5A, 0xF0, 0x1F, 0x00, 0x03, 0xF2, 0x02, 0x22, 0xBE,
        0x01, 0x1B, 0x46, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    fn entry(
        id: &str,
        title: &str,
        author: &str,
        words: usize,
        added: i64,
        last_read: i64,
    ) -> Entry {
        Entry {
            id: id.to_owned(),
            title: title.to_owned(),
            author: author.to_owned(),
            description: String::new(),
            format: "epub".to_owned(),
            words,
            added,
            last_read,
            cover: None,
        }
    }

    fn ids<'a>(list: &[&'a Entry]) -> Vec<&'a str> {
        list.iter().map(|e| e.id.as_str()).collect()
    }

    #[test]
    fn search_and_every_sort_order() {
        let entries = vec![
            entry("a", "Zebra Tales", "alice", 300, 100, 0),
            entry("b", "apple story", "Bob", 100, 300, 50),
            entry("c", "Mango", "", 200, 200, 500),
        ];

        let all = filtered_sorted(&entries, "  ", SortKey::Title);
        assert_eq!(ids(&all), ["b", "c", "a"]);

        let by_words = filtered_sorted(&entries, "", SortKey::Words);
        assert_eq!(ids(&by_words), ["a", "c", "b"], "longest first");

        let newest = filtered_sorted(&entries, "", SortKey::Newest);
        assert_eq!(ids(&newest), ["b", "c", "a"]);

        let oldest = filtered_sorted(&entries, "", SortKey::Oldest);
        assert_eq!(ids(&oldest), ["a", "c", "b"]);

        let last_read = filtered_sorted(&entries, "", SortKey::LastRead);
        assert_eq!(ids(&last_read), ["c", "b", "a"], "unread book sorts last");

        assert_eq!(ids(&filtered_sorted(&entries, "AP", SortKey::Title)), ["b"]);
        assert_eq!(
            ids(&filtered_sorted(&entries, " bob ", SortKey::Title)),
            ["b"]
        );
        assert_eq!(
            ids(&filtered_sorted(&entries, "mango", SortKey::Title)),
            ["c"]
        );
        assert!(filtered_sorted(&entries, "nothing", SortKey::Title).is_empty());
    }

    #[test]
    fn draft_detects_every_edit_against_baseline() {
        let base = entry("a", "Title", "Author", 10, 1, 0);
        assert!(!draft_differs(&base, &base));

        let mut d = base.clone();
        d.title.push('!');
        assert!(draft_differs(&base, &d));

        let mut d = base.clone();
        d.author.push('!');
        assert!(draft_differs(&base, &d));

        let mut d = base.clone();
        d.description.push_str("desc");
        assert!(draft_differs(&base, &d));
    }

    #[test]
    fn shelf_editor_lifecycle() {
        let mut shelf = Shelf::default();
        assert!(!shelf.editing());
        let draft = entry("a", "Title", "Author", 10, 1, 0);
        shelf.set_draft(draft.clone());
        assert!(shelf.editing());
        assert!(shelf.working.is_some() && shelf.baseline.is_some());
        shelf.confirm_discard = true;
        shelf.close_after_discard = true;
        shelf.saved();
        assert!(!shelf.editing());
        assert!(!shelf.confirm_discard && !shelf.close_after_discard);
        assert!(shelf.working.is_none() && shelf.baseline.is_none());
    }

    #[test]
    fn dates_follow_the_calendar_and_language() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));

        let ts = 19_782 * 86_400;
        assert_eq!(format_date(Language::En, ts), "Feb 29, 2024");
        assert_eq!(format_date(Language::De, ts), "29.02.2024");
        assert_eq!(format_date(Language::Fr, ts), "29/02/2024");
        assert_eq!(format_date(Language::Es, ts), "29/02/2024");
        assert_eq!(format_date(Language::De, -1), "31.12.1969");
    }

    #[test]
    fn word_counts_use_locale_separators() {
        assert_eq!(format_words(Language::En, 0), "0");
        assert_eq!(format_words(Language::En, 999), "999");
        assert_eq!(format_words(Language::En, 1_234_567), "1,234,567");
        assert_eq!(format_words(Language::De, 1_234_567), "1.234.567");
        assert_eq!(format_words(Language::Es, 1_234_567), "1.234.567");
        assert_eq!(format_words(Language::Fr, 1_234_567), "1 234 567");
    }

    #[test]
    fn grid_metrics_fit_the_available_width() {
        for target in [
            COVER_WIDTH_MIN,
            130.0,
            COVER_WIDTH_DEFAULT,
            200.0,
            COVER_WIDTH_MAX,
        ] {
            for avail in [80.0_f32, 180.0, 320.0, 480.0, 800.0, 1280.0, 2400.0] {
                let (cols, card_w, cell_h) = grid_metrics(avail, target);
                assert!(cols >= 1);
                assert!(card_w >= 40.0);
                assert!(
                    card_w <= target + 0.01,
                    "target {target}, avail {avail}: card {card_w} exceeded target"
                );
                assert!(card_w <= avail + 0.01);
                let used = cols as f32 * card_w + GAP * (cols.saturating_sub(1)) as f32;
                assert!(used <= avail + 0.01, "avail {avail}: used {used}");
                assert!((cell_h - (card_w * COVER_RATIO + TEXT_H)).abs() < 0.01);
            }
        }
    }

    fn luminance(c: Color32) -> f32 {
        let ch = |v: u8| {
            let s = f32::from(v) / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn typographic_palettes_are_stable_and_readable() {
        assert!(std::ptr::eq(palette("a", "Title"), palette("a", "Title")));
        let mut seen: HashSet<usize> = HashSet::new();
        for i in 0..40 {
            let id = format!("book-{i}");
            let p = palette(&id, "Some title");
            seen.insert(std::ptr::from_ref(p) as usize);
            for bg in [p.top, p.bottom] {
                assert!(
                    contrast(p.ink, bg) >= 4.5,
                    "ink on background contrast too low: {}",
                    contrast(p.ink, bg)
                );
            }
        }
        assert!(seen.len() >= 2, "palette choice should vary across books");
        for p in &PALETTES {
            assert!(contrast(p.ink, p.top) >= 4.5);
            assert!(contrast(p.ink, p.bottom) >= 4.5);
        }
    }

    #[test]
    fn strings_exist_in_all_four_languages() {
        let mut libraries = HashSet::new();
        for lang in [Language::En, Language::De, Language::Fr, Language::Es] {
            let t = strings(lang);
            let all = [
                t.library,
                t.import,
                t.settings,
                t.search_hint,
                t.sort_by,
                t.card_hint,
                t.sort_title,
                t.sort_words,
                t.sort_newest,
                t.sort_oldest,
                t.sort_last_read,
                t.loading,
                t.empty_title,
                t.empty_body,
                t.no_match,
                t.clear_search,
                t.details,
                t.close,
                t.read,
                t.edit,
                t.edit_title,
                t.delete,
                t.export,
                t.export_original,
                t.export_edited,
                t.description,
                t.no_description,
                t.format,
                t.words,
                t.added,
                t.last_read,
                t.never_read,
                t.delete_confirm_title,
                t.delete_confirm_body,
                t.delete_confirm,
                t.cancel,
                t.field_title,
                t.field_author,
                t.field_description,
                t.edit_chapter,
                t.chapter,
                t.chapter_title,
                t.chapter_text,
                t.chapter_empty,
                t.unsaved,
                t.saved,
                t.saving,
                t.save,
                t.discard_title,
                t.discard_body,
                t.keep_editing,
                t.discard,
                t.untitled,
                t.unknown_author,
                t.sort_series,
                t.filter_language,
                t.filter_status,
                t.filter_collection,
                t.all,
                t.favorites,
                t.clear_filters,
                t.status,
                t.status_unread,
                t.status_reading,
                t.status_read,
                t.no_match_filtered,
                t.organization,
                t.favorite,
                t.genre,
                t.series,
                t.volume,
                t.language,
                t.tags_hint,
                t.collections,
                t.no_collections,
                t.new_collection,
                t.add,
                t.save_organization,
                t.statistics,
                t.stats_time,
                t.stats_speed,
                t.stats_completed,
                t.wpm,
                t.backup,
                t.restore,
            ];
            assert!(
                all.iter().all(|s| !s.trim().is_empty()),
                "{lang:?} has an empty string"
            );
            for key in SortKey::ALL {
                assert!(!sort_label(key, t).is_empty());
            }
            assert!(!count_label(lang, 0).is_empty());
            assert!(!count_label(lang, 1).is_empty());
            libraries.insert(t.library);
        }
        assert_eq!(libraries.len(), 4, "each language has its own heading");
    }

    #[test]
    fn text_fits_typographic_cover_rules() {
        let t = strings(Language::En);
        let long = entry("x", &"Very long title ".repeat(20), "", 0, 0, 0);
        assert_eq!(display_title(&long, t), long.title.trim());
        assert_eq!(display_author(&long, t), "Unknown author");
        let empty = entry("y", "  ", "  ", 0, 0, 0);
        assert_eq!(display_title(&empty, t), "Untitled");
        assert!(title_font_size(30.0, "Short") > title_font_size(30.0, &"Long ".repeat(30)));
        assert!(title_font_size(30.0, &"Long ".repeat(30)) >= 10.0);
    }

    fn raw_input(events: Vec<egui::Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1200.0, 800.0))),
            events,
            ..Default::default()
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_shelf_with(
        ctx: &egui::Context,
        shelf: &mut Shelf,
        entries: &[Entry],
        library: &AppData,
        lang: Language,
        busy: bool,
        cover: &mut f32,
        events: Vec<egui::Event>,
    ) -> Option<Command> {
        let mut out = None;
        ctx.run_ui(raw_input(events), |ui| {
            out = shelf.show(ui, entries, library, lang, busy, *cover);
        })
        .drop_without_applying_deltas();
        out
    }

    fn run_shelf(
        ctx: &egui::Context,
        shelf: &mut Shelf,
        entries: &[Entry],
        lang: Language,
        busy: bool,
        cover: &mut f32,
        events: Vec<egui::Event>,
    ) -> Option<Command> {
        run_shelf_with(
            ctx,
            shelf,
            entries,
            &AppData::default(),
            lang,
            busy,
            cover,
            events,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn run_shelf_frame_sized(
        ctx: &egui::Context,
        shelf: &mut Shelf,
        entries: &[Entry],
        library: &AppData,
        lang: Language,
        busy: bool,
        cover: &mut f32,
        width: f32,
        height: f32,
        events: Vec<egui::Event>,
    ) -> (Option<Command>, Option<egui::accesskit::TreeUpdate>) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, height))),
            events,
            ..Default::default()
        };
        let mut out = None;
        let output = ctx.run_ui(input, |ui| {
            out = shelf.show(ui, entries, library, lang, busy, *cover);
        });
        let update = output.platform_output.accesskit_update.clone();
        output.drop_without_applying_deltas();
        (out, update)
    }

    #[allow(clippy::too_many_arguments)]
    fn run_shelf_frame_with(
        ctx: &egui::Context,
        shelf: &mut Shelf,
        entries: &[Entry],
        library: &AppData,
        lang: Language,
        busy: bool,
        cover: &mut f32,
        width: f32,
        events: Vec<egui::Event>,
    ) -> (Option<Command>, Option<egui::accesskit::TreeUpdate>) {
        run_shelf_frame_sized(
            ctx, shelf, entries, library, lang, busy, cover, width, 800.0, events,
        )
    }

    fn run_shelf_frame(
        ctx: &egui::Context,
        shelf: &mut Shelf,
        entries: &[Entry],
        lang: Language,
        cover: &mut f32,
        width: f32,
        events: Vec<egui::Event>,
    ) -> (Option<Command>, Option<egui::accesskit::TreeUpdate>) {
        run_shelf_frame_with(
            ctx,
            shelf,
            entries,
            &AppData::default(),
            lang,
            false,
            cover,
            width,
            events,
        )
    }

    fn press_events(
        pos: egui::Pos2,
        button: egui::PointerButton,
        pressed: bool,
    ) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    /// Press in one frame and release in the next, like a real pointer click.
    fn click_at(
        ctx: &egui::Context,
        shelf: &mut Shelf,
        entries: &[Entry],
        lang: Language,
        cover: &mut f32,
        pos: egui::Pos2,
        button: egui::PointerButton,
    ) -> Option<Command> {
        let pressed = run_shelf(
            ctx,
            shelf,
            entries,
            lang,
            false,
            cover,
            press_events(pos, button, true),
        );
        assert!(pressed.is_none(), "press frame fired a command");
        run_shelf(
            ctx,
            shelf,
            entries,
            lang,
            false,
            cover,
            press_events(pos, button, false),
        )
    }

    fn card_rect(id: &str) -> Rect {
        test_card_rects()
            .into_iter()
            .find(|(cid, _)| cid == id)
            .map(|(_, rect)| rect)
            .unwrap_or_else(|| panic!("card {id} was not rendered"))
    }

    fn menu_rect(action: MenuAction) -> Rect {
        test_menu_rects()
            .into_iter()
            .find(|(a, _)| *a == action)
            .map(|(_, rect)| rect)
            .unwrap_or_else(|| panic!("context menu item {action:?} was not rendered"))
    }

    /// Right-click the card for `id`, let the menu settle, then click `action`.
    fn context_action(
        ctx: &egui::Context,
        shelf: &mut Shelf,
        entries: &[Entry],
        cover: &mut f32,
        id: &str,
        action: MenuAction,
    ) -> Option<Command> {
        // Let the previous popup or modal release its hit-test area.
        for _ in 0..2 {
            run_shelf(ctx, shelf, entries, Language::En, false, cover, vec![]);
        }
        let card = card_rect(id).center();
        let opened = click_at(
            ctx,
            shelf,
            entries,
            Language::En,
            cover,
            card,
            egui::PointerButton::Secondary,
        );
        assert!(opened.is_none(), "opening the context menu fired a command");
        let settled = run_shelf(
            ctx,
            shelf,
            entries,
            Language::En,
            false,
            cover,
            vec![egui::Event::PointerMoved(card)],
        );
        assert!(settled.is_none(), "context menu frame fired a command");
        let rect = menu_rect(action);
        click_at(
            ctx,
            shelf,
            entries,
            Language::En,
            cover,
            rect.center(),
            egui::PointerButton::Primary,
        )
    }

    #[test]
    fn shelf_primary_and_secondary_actions_target_the_right_book() {
        let ctx = egui::Context::default();
        let mut shelf = Shelf::default();
        let mut cover = COVER_WIDTH_DEFAULT;
        let entries = vec![
            entry("a", "Zebra Tales", "Alice", 300, 100, 0),
            entry("b", "Apple Story", "Bob", 100, 300, 50),
        ];
        assert!(run_shelf(
            &ctx,
            &mut shelf,
            &entries,
            Language::En,
            false,
            &mut cover,
            vec![]
        )
        .is_none());
        // Sorted by title: Apple Story (b) comes before Zebra Tales (a).
        assert!(card_rect("b").left() < card_rect("a").left());

        // Primary click on the second sorted card opens that book directly.
        let pos = card_rect("a").center();
        let cmd = click_at(
            &ctx,
            &mut shelf,
            &entries,
            Language::En,
            &mut cover,
            pos,
            egui::PointerButton::Primary,
        );
        assert!(matches!(cmd, Some(Command::Open(ref id)) if id.as_str() == "a"));
        assert!(
            shelf.details.is_none(),
            "primary click must not open details"
        );

        // Secondary Read on the same (sorted second) card targets that card.
        let cmd = context_action(
            &ctx,
            &mut shelf,
            &entries,
            &mut cover,
            "a",
            MenuAction::Read,
        );
        assert!(matches!(cmd, Some(Command::Open(ref id)) if id.as_str() == "a"));
        assert!(shelf.details.is_none());

        // Details opens the details dialog for that card.
        let cmd = context_action(
            &ctx,
            &mut shelf,
            &entries,
            &mut cover,
            "a",
            MenuAction::Details,
        );
        assert!(cmd.is_none());
        assert_eq!(shelf.details.as_deref(), Some("a"));
        assert!(!shelf.confirm_delete);
        shelf.details = None;
        shelf.confirm_delete = false;

        // Edit targets the right book.
        let cmd = context_action(
            &ctx,
            &mut shelf,
            &entries,
            &mut cover,
            "a",
            MenuAction::Edit,
        );
        assert!(matches!(cmd, Some(Command::Edit(ref id)) if id.as_str() == "a"));

        // Both export variants target the right book.
        let cmd = context_action(
            &ctx,
            &mut shelf,
            &entries,
            &mut cover,
            "a",
            MenuAction::ExportOriginal,
        );
        assert!(matches!(cmd, Some(Command::Export(ref id, true)) if id.as_str() == "a"));
        let cmd = context_action(
            &ctx,
            &mut shelf,
            &entries,
            &mut cover,
            "a",
            MenuAction::ExportCurrent,
        );
        assert!(matches!(cmd, Some(Command::Export(ref id, false)) if id.as_str() == "a"));

        // Delete goes through the existing confirmation instead of deleting at once.
        let cmd = context_action(
            &ctx,
            &mut shelf,
            &entries,
            &mut cover,
            "a",
            MenuAction::Delete,
        );
        assert!(cmd.is_none());
        assert_eq!(shelf.details.as_deref(), Some("a"));
        assert!(shelf.confirm_delete);
        assert!(run_shelf(
            &ctx,
            &mut shelf,
            &entries,
            Language::De,
            false,
            &mut cover,
            vec![]
        )
        .is_none());
        assert!(shelf.confirm_delete, "confirmation stays until answered");
        shelf.details = None;
        shelf.confirm_delete = false;
    }

    #[test]
    fn cover_width_is_clamped_and_resizes_cards() {
        let ctx = egui::Context::default();
        let mut shelf = Shelf::default();
        let entries = vec![
            entry("a", "Starlight", "Ada", 1200, 100, 0),
            entry("b", "Second Book", "Bob", 50, 200, 42),
        ];

        let mut cover = f32::NAN;
        assert!(run_shelf(
            &ctx,
            &mut shelf,
            &entries,
            Language::En,
            false,
            &mut cover,
            vec![]
        )
        .is_none());
        let default_w = card_rect("a").width();
        assert!(
            (default_w - COVER_WIDTH_DEFAULT).abs() < 0.1,
            "got {default_w}"
        );

        cover = 999.0;
        assert!(run_shelf(
            &ctx,
            &mut shelf,
            &entries,
            Language::En,
            false,
            &mut cover,
            vec![]
        )
        .is_none());
        let max_w = card_rect("a").width();
        assert!((max_w - COVER_WIDTH_MAX).abs() < 0.1, "got {max_w}");
        assert!(max_w > default_w);

        cover = 1.0;
        assert!(run_shelf(
            &ctx,
            &mut shelf,
            &entries,
            Language::En,
            false,
            &mut cover,
            vec![]
        )
        .is_none());
        let min_w = card_rect("a").width();
        assert!((min_w - COVER_WIDTH_MIN).abs() < 0.1, "got {min_w}");
        assert!(min_w < default_w);
    }

    #[test]
    fn headless_frames_render_grid_details_editor_and_empty_library() {
        let ctx = egui::Context::default();
        let mut cover = COVER_WIDTH_DEFAULT;

        let mut with_cover = entry("a", "Starlight", "Ada", 1200, 1_709_164_800, 0);
        with_cover.cover = Some(PNG_1X1.to_vec());
        with_cover.description = "A short description.".to_owned();
        let entries = vec![with_cover, entry("b", "Second Book", "Bob", 50, 100, 42)];

        // Grid, cover decoding once, and cache reuse on the second frame.
        let mut shelf = Shelf::default();
        for _ in 0..2 {
            assert!(run_shelf(
                &ctx,
                &mut shelf,
                &entries,
                Language::De,
                false,
                &mut cover,
                vec![]
            )
            .is_none());
        }
        assert_eq!(shelf.covers.len(), 1);
        assert!(shelf.covers.get("a").is_some_and(Option::is_some));

        // Filter with no hits, then clear the query.
        shelf.query = "zzzz".to_owned();
        assert!(run_shelf(
            &ctx,
            &mut shelf,
            &entries,
            Language::En,
            false,
            &mut cover,
            vec![]
        )
        .is_none());
        shelf.query.clear();
        assert!(run_shelf(
            &ctx,
            &mut shelf,
            &entries,
            Language::De,
            false,
            &mut cover,
            vec![]
        )
        .is_none());

        // A primary click on a cover opens the matching book directly.
        let pos = card_rect("b").center();
        let cmd = click_at(
            &ctx,
            &mut shelf,
            &entries,
            Language::De,
            &mut cover,
            pos,
            egui::PointerButton::Primary,
        );
        assert!(matches!(cmd, Some(Command::Open(ref id)) if id.as_str() == "b"));
        assert!(shelf.details.is_none());

        // Details dialog with the delete confirmation rendered in another language.
        shelf.details = Some("b".to_owned());
        shelf.confirm_delete = true;
        assert!(run_shelf(
            &ctx,
            &mut shelf,
            &entries,
            Language::Fr,
            false,
            &mut cover,
            vec![]
        )
        .is_none());
        shelf.details = None;
        shelf.confirm_delete = false;

        // Editor with a cover-less book in every language, plus the discard prompt.
        let draft = entries[1].clone();
        let mut editor = Shelf::default();
        editor.set_draft(draft);
        editor.confirm_discard = true;
        for lang in [Language::En, Language::De, Language::Fr, Language::Es] {
            assert!(
                run_shelf(&ctx, &mut editor, &entries, lang, false, &mut cover, vec![]).is_none()
            );
        }
        editor.saved();
        assert!(!editor.editing());

        // Empty library while busy, then prune the cached cover.
        let empty: Vec<Entry> = Vec::new();
        assert!(run_shelf(
            &ctx,
            &mut shelf,
            &empty,
            Language::Es,
            true,
            &mut cover,
            vec![]
        )
        .is_none());
        assert!(shelf.covers.is_empty());
    }

    #[test]
    fn compact_shelf_settings_button_is_accessible_in_every_language() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut shelf = Shelf::default();
        let mut cover = COVER_WIDTH_DEFAULT;
        let entries = vec![entry("a", "Starlight", "Ada", 1200, 100, 0)];
        let ppp = ctx.pixels_per_point() as f64;
        let button_rect = |update: &Option<egui::accesskit::TreeUpdate>, label: &str| -> Rect {
            let update = update.as_ref().expect("accesskit update");
            let found: Vec<_> = update
                .nodes
                .iter()
                .filter(|(_, node)| {
                    node.role() == egui::accesskit::Role::Button && node.label() == Some(label)
                })
                .collect();
            assert_eq!(found.len(), 1, "settings button {label:?}");
            let bounds = found[0].1.bounds().expect("settings button bounds");
            Rect::from_min_max(
                egui::pos2((bounds.x0 / ppp) as f32, (bounds.y0 / ppp) as f32),
                egui::pos2((bounds.x1 / ppp) as f32, (bounds.y1 / ppp) as f32),
            )
        };
        for (lang, label) in [
            (Language::En, "Settings"),
            (Language::De, "Einstellungen"),
            (Language::Fr, "Paramètres"),
            (Language::Es, "Ajustes"),
        ] {
            let (cmd, update) =
                run_shelf_frame(&ctx, &mut shelf, &entries, lang, &mut cover, 480.0, vec![]);
            assert!(cmd.is_none());
            let rect = button_rect(&update, label);
            assert!((rect.width() - 32.0).abs() < 0.5);
            assert!((rect.height() - 32.0).abs() < 0.5);

            let (pressed, _) = run_shelf_frame(
                &ctx,
                &mut shelf,
                &entries,
                lang,
                &mut cover,
                480.0,
                press_events(rect.center(), egui::PointerButton::Primary, true),
            );
            assert!(pressed.is_none());
            let (released, _) = run_shelf_frame(
                &ctx,
                &mut shelf,
                &entries,
                lang,
                &mut cover,
                480.0,
                press_events(rect.center(), egui::PointerButton::Primary, false),
            );
            assert!(
                matches!(released, Some(Command::Settings)),
                "{lang:?}: compact shelf gear opens settings"
            );
        }

        // The wide shelf uses the same labelled gear.
        let (cmd, update) = run_shelf_frame(
            &ctx,
            &mut shelf,
            &entries,
            Language::En,
            &mut cover,
            1600.0,
            vec![],
        );
        assert!(cmd.is_none());
        let rect = button_rect(&update, "Settings");
        assert_eq!(rect.width(), 32.);
    }

    fn accessible_role_rect(
        update: &Option<egui::accesskit::TreeUpdate>,
        role: egui::accesskit::Role,
        label: &str,
        ppp: f64,
    ) -> Rect {
        let update = update.as_ref().expect("accesskit update");
        let found: Vec<_> = update
            .nodes
            .iter()
            .filter(|(_, node)| node.role() == role && node.label() == Some(label))
            .collect();
        assert_eq!(found.len(), 1, "{role:?} {label:?}");
        rect_from_bounds(found[0].1.bounds().expect("node bounds"), ppp)
    }

    fn rect_from_bounds(bounds: egui::accesskit::Rect, ppp: f64) -> Rect {
        Rect::from_min_max(
            pos2((bounds.x0 / ppp) as f32, (bounds.y0 / ppp) as f32),
            pos2((bounds.x1 / ppp) as f32, (bounds.y1 / ppp) as f32),
        )
    }

    fn accessible_button_rect(
        update: &Option<egui::accesskit::TreeUpdate>,
        label: &str,
        ppp: f64,
    ) -> Rect {
        accessible_role_rect(update, egui::accesskit::Role::Button, label, ppp)
    }

    fn accessible_text_rect(
        update: &Option<egui::accesskit::TreeUpdate>,
        text: &str,
        ppp: f64,
    ) -> Rect {
        let update = update.as_ref().expect("accesskit update");
        let found: Option<_> = update
            .nodes
            .iter()
            .filter(|(_, node)| node.label() == Some(text))
            .find(|(_, node)| node.bounds().is_some());
        rect_from_bounds(
            found
                .unwrap_or_else(|| panic!("text node {text:?} was not rendered"))
                .1
                .bounds()
                .expect("text bounds"),
            ppp,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn run_shelf_frame_scaled(
        ctx: &egui::Context,
        shelf: &mut Shelf,
        entries: &[Entry],
        library: &AppData,
        lang: Language,
        busy: bool,
        cover: &mut f32,
        width: f32,
        height: f32,
        scale: f32,
        events: Vec<egui::Event>,
    ) -> (Option<Command>, Option<egui::accesskit::TreeUpdate>) {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, height))),
            events,
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .expect("root viewport")
            .native_pixels_per_point = Some(scale);
        let mut out = None;
        let output = ctx.run_ui(input, |ui| {
            out = shelf.show(ui, entries, library, lang, busy, *cover);
        });
        let update = output.platform_output.accesskit_update.clone();
        output.drop_without_applying_deltas();
        (out, update)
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

    fn ak_node_name(
        update: &egui::accesskit::TreeUpdate,
        node: &egui::accesskit::Node,
    ) -> Option<String> {
        if let Some(label) = node.label() {
            return Some(label.to_owned());
        }
        if node.role() == egui::accesskit::Role::Label {
            if let Some(value) = node.value() {
                return Some(value.to_owned());
            }
        }
        let id = node.labelled_by().first().copied()?;
        let (_, label) = update.nodes.iter().find(|(node_id, _)| *node_id == id)?;
        label
            .value()
            .map(str::to_owned)
            .or_else(|| label.label().map(str::to_owned))
    }

    fn ak_focus(update: &egui::accesskit::TreeUpdate) -> Option<&egui::accesskit::Node> {
        update
            .nodes
            .iter()
            .find(|(id, _)| *id == update.focus)
            .map(|(_, node)| node)
            .filter(|node| node.role() != egui::accesskit::Role::Window)
    }

    fn ak_focus_name(update: &egui::accesskit::TreeUpdate) -> Option<String> {
        ak_focus(update).and_then(|node| ak_node_name(update, node))
    }

    fn ak_find<'a>(
        update: &'a egui::accesskit::TreeUpdate,
        role: egui::accesskit::Role,
        name: &str,
    ) -> &'a egui::accesskit::Node {
        let found: Vec<_> = update
            .nodes
            .iter()
            .filter(|(_, node)| {
                node.role() == role && ak_node_name(update, node).as_deref() == Some(name)
            })
            .collect();
        assert_eq!(
            found.len(),
            1,
            "expected one {role:?} named {name:?}, found {:?}",
            found
                .iter()
                .map(|(_, node)| ak_node_name(update, node))
                .collect::<Vec<_>>()
        );
        &found[0].1
    }

    fn make_record(fields: impl FnOnce(&mut BookRecord)) -> BookRecord {
        let mut record = BookRecord::default();
        fields(&mut record);
        record
    }

    fn ordered_ids(
        entries: &[Entry],
        library: &AppData,
        query: &str,
        sort: SortKey,
        filters: &Filters,
    ) -> Vec<String> {
        sorted_indices_filtered(entries, library, query, sort, filters)
            .into_iter()
            .map(|i| entries[i].id.clone())
            .collect()
    }

    fn matching_ids(
        entries: &[Entry],
        library: &AppData,
        query: &str,
        filters: &Filters,
    ) -> Vec<String> {
        let mut out = ordered_ids(entries, library, query, SortKey::Title, filters);
        out.sort();
        out
    }

    #[test]
    fn shelf_search_sort_and_filters_share_one_row_at_1600() {
        use egui::accesskit::Role;
        let entries = [entry("a", "Moon", "Ada", 10, 0, 0)];
        for lang in [Language::En, Language::De, Language::Fr, Language::Es] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut shelf = Shelf::default();
            let mut cover = COVER_WIDTH_DEFAULT;
            let t = strings(lang);
            for active in [false, true] {
                if active {
                    shelf.query = "ada".into();
                    shelf.filters.favorites_only = true;
                }
                let (_, update) =
                    run_shelf_frame(&ctx, &mut shelf, &entries, lang, &mut cover, 1600., vec![]);
                let bounds = |role, label| {
                    accessible_role_rect(&update, role, label, ctx.pixels_per_point() as f64)
                };
                let search = bounds(Role::TextInput, t.search_hint);
                assert!(search.width() < 500.);
                let mut last = search;
                for (role, label) in [
                    (Role::ComboBox, t.sort_by),
                    (Role::ComboBox, t.filter_language),
                    (Role::ComboBox, t.filter_status),
                    (Role::ComboBox, t.filter_collection),
                    (Role::CheckBox, t.favorites),
                ] {
                    let rect = bounds(role, label);
                    assert!(
                        rect.left() > last.right()
                            && (rect.center().y - search.center().y).abs() < 4.,
                        "{lang:?}: {label} {rect:?}, search {search:?}, previous {last:?}"
                    );
                    last = rect;
                }
            }
        }
    }

    #[test]
    fn series_sort_orders_volumes_numerically() {
        let entries = vec![
            entry("v10", "Volume Ten", "Author", 100, 10, 0),
            entry("v2", "Volume Two", "Author", 100, 11, 0),
            entry("v1", "Volume One", "Author", 100, 12, 0),
            entry("unnumbered", "Companion", "Author", 100, 13, 0),
            entry("other", "Other Two", "Author", 100, 14, 0),
            entry("plain", "Standalone", "Author", 100, 15, 0),
        ];
        let mut library = AppData::default();
        for (id, series, index) in [
            ("v10", "Saga", 10),
            ("v2", "Saga", 2),
            ("v1", "Saga", 1),
            ("unnumbered", "Saga", 0),
            ("other", "Another", 2),
            ("plain", "", 0),
        ] {
            library.library.insert(
                id.to_owned(),
                make_record(|record| {
                    record.series = series.to_owned();
                    record.series_index = index;
                }),
            );
        }
        let order = ordered_ids(&entries, &library, "", SortKey::Series, &Filters::default());
        assert_eq!(
            order,
            ["other", "v1", "v2", "v10", "unnumbered", "plain"],
            "series group alphabetically, volumes numerically, unnumbered and absent series last"
        );
    }

    #[test]
    fn combined_filters_and_search_cover_personal_data() {
        let entries = vec![
            entry("a", "Alpha", "Ada Lovelace", 500, 100, 300),
            entry("b", "Beta", "Ada Lovelace", 400, 110, 200),
            entry("c", "Gamma", "Bob", 300, 120, 0),
            entry("d", "Delta", "Bob", 200, 130, 0),
            entry("e", "Epsilon", "Ada Lovelace", 100, 140, 50),
        ];
        let mut library = AppData::default();
        library.library.insert(
            "a".to_owned(),
            make_record(|r| {
                r.progress = 0.4;
                r.opened = 300;
                r.favorite = true;
                r.genre = "Science Fiction".to_owned();
                r.series = "Saga".to_owned();
                r.series_index = 2;
                r.language = "en".to_owned();
                r.tags = vec!["space".to_owned(), "classic".to_owned()];
                r.collections = vec!["SciFi".to_owned()];
            }),
        );
        library.library.insert(
            "b".to_owned(),
            make_record(|r| {
                r.progress = FINISHED_PROGRESS;
                r.opened = 200;
                r.finished = 200;
                r.favorite = true;
                r.genre = "Fantasy".to_owned();
                r.series = "Saga".to_owned();
                r.series_index = 10;
                r.language = "de".to_owned();
                r.tags = vec!["space".to_owned()];
                r.collections = vec!["SciFi".to_owned(), "Classics".to_owned()];
            }),
        );
        library.library.insert(
            "c".to_owned(),
            make_record(|r| {
                r.genre = "Science Fiction".to_owned();
                r.language = "en".to_owned();
                r.collections = vec!["Classics".to_owned()];
            }),
        );
        library.library.insert(
            "e".to_owned(),
            make_record(|r| {
                r.progress = 0.2;
                r.opened = 50;
                r.favorite = true;
                r.genre = "History".to_owned();
                r.language = "en".to_owned();
                r.tags = vec!["war".to_owned()];
                r.collections = vec!["SciFi".to_owned()];
            }),
        );
        assert_eq!(record_of(&library, "d"), None);

        let combined = Filters {
            language: Some("EN".to_owned()),
            status: Some(ReadingStatus::Reading),
            collection: Some("scifi".to_owned()),
            favorites_only: true,
        };
        assert_eq!(matching_ids(&entries, &library, "", &combined), ["a", "e"]);
        assert_eq!(matching_ids(&entries, &library, "space", &combined), ["a"]);

        assert_eq!(
            matching_ids(&entries, &library, "ADA LOVELACE", &Filters::default()),
            ["a", "b", "e"]
        );

        let german = Filters {
            language: Some("de".to_owned()),
            ..Filters::default()
        };
        assert_eq!(matching_ids(&entries, &library, "", &german), ["b"]);

        let reading = Filters {
            status: Some(ReadingStatus::Reading),
            ..Filters::default()
        };
        assert_eq!(matching_ids(&entries, &library, "", &reading), ["a", "e"]);
        let unread = Filters {
            status: Some(ReadingStatus::Unread),
            ..Filters::default()
        };
        assert_eq!(matching_ids(&entries, &library, "", &unread), ["c", "d"]);
        let read = Filters {
            status: Some(ReadingStatus::Read),
            ..Filters::default()
        };
        assert_eq!(matching_ids(&entries, &library, "", &read), ["b"]);
        let favorites = Filters {
            favorites_only: true,
            ..Filters::default()
        };
        assert_eq!(
            matching_ids(&entries, &library, "", &favorites),
            ["a", "b", "e"]
        );

        let classics = Filters {
            collection: Some("classics".to_owned()),
            ..Filters::default()
        };
        assert_eq!(matching_ids(&entries, &library, "", &classics), ["b", "c"]);
        let scifi_reading = Filters {
            collection: Some("SciFi".to_owned()),
            status: Some(ReadingStatus::Reading),
            ..Filters::default()
        };
        assert_eq!(
            matching_ids(&entries, &library, "", &scifi_reading),
            ["a", "e"]
        );

        // Search reaches genre, tags, collections and series in addition to title/author.
        assert_eq!(
            matching_ids(&entries, &library, "science", &Filters::default()),
            ["a", "c"]
        );
        assert_eq!(
            matching_ids(&entries, &library, "classic", &Filters::default()),
            ["a", "b", "c"]
        );
        assert_eq!(
            matching_ids(&entries, &library, "classics", &Filters::default()),
            ["b", "c"]
        );
        assert_eq!(
            matching_ids(&entries, &library, "saga", &Filters::default()),
            ["a", "b"]
        );
        assert!(matching_ids(&entries, &library, "missing", &Filters::default()).is_empty());

        // View setting changes recompute the cached order without invalidating the shelf.
        let mut shelf = Shelf::default();
        shelf.refresh_order(&entries, &library);
        assert_eq!(shelf.order.len(), 5);
        shelf.query = "saga".to_owned();
        shelf.refresh_order(&entries, &library);
        assert_eq!(
            shelf
                .order
                .iter()
                .map(|&i| entries[i].id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"]
        );
        shelf.query.clear();
        shelf.filters = combined.clone();
        shelf.refresh_order(&entries, &library);
        assert_eq!(
            shelf
                .order
                .iter()
                .map(|&i| entries[i].id.as_str())
                .collect::<Vec<_>>(),
            ["a", "e"]
        );
    }

    #[test]
    fn shelf_cache_refreshes_after_organize_favorite_language_and_delete() {
        let entries = vec![
            entry("a", "Alpha", "Ada", 100, 1, 0),
            entry("b", "Beta", "Bob", 100, 2, 0),
        ];
        let mut library = AppData::default();
        library.library.insert(
            "a".to_owned(),
            make_record(|r| r.language = "en".to_owned()),
        );
        library.library.insert(
            "b".to_owned(),
            make_record(|r| r.language = "de".to_owned()),
        );
        let mut shelf = Shelf::default();
        shelf.refresh_options(&entries, &library);
        shelf.refresh_order(&entries, &library);
        let options = shelf.options.as_ref().expect("filter options");
        assert_eq!(options.languages, ["de", "en"]);
        assert_eq!(
            shelf
                .order
                .iter()
                .map(|&i| entries[i].id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"]
        );

        // Favorite + new collection through the host Organize path.
        shelf.filters.favorites_only = true;
        shelf.refresh_order(&entries, &library);
        assert!(shelf.order.is_empty());
        let mut organized = library.clone();
        let record = organized.library.get_mut("a").expect("record a");
        record.favorite = true;
        record.collections.push("SciFi".to_owned());
        organized.collections.push("SciFi".to_owned());
        shelf.refresh_order(&entries, &organized);
        assert!(shelf.order.is_empty(), "cached order waits for invalidate");
        shelf.invalidate();
        shelf.refresh_order(&entries, &organized);
        shelf.refresh_options(&entries, &organized);
        assert_eq!(
            shelf
                .order
                .iter()
                .map(|&i| entries[i].id.as_str())
                .collect::<Vec<_>>(),
            ["a"]
        );
        assert_eq!(
            shelf.options.as_ref().expect("options").collections,
            ["SciFi"]
        );

        // Language filter follows a language change after invalidate.
        shelf.filters = Filters {
            language: Some("en".to_owned()),
            ..Filters::default()
        };
        shelf.invalidate();
        shelf.refresh_order(&entries, &organized);
        assert_eq!(shelf.order.len(), 1);
        let mut translated = organized.clone();
        translated.library.get_mut("a").expect("record a").language = "fr".to_owned();
        shelf.invalidate();
        shelf.refresh_order(&entries, &translated);
        shelf.refresh_options(&entries, &translated);
        assert!(shelf.order.is_empty());
        assert_eq!(
            shelf.options.as_ref().expect("options").languages,
            ["de", "fr"]
        );

        // Deletion removes the book and its option entries.
        let remaining: Vec<Entry> = entries
            .iter()
            .filter(|entry| entry.id != "b")
            .cloned()
            .collect();
        let mut deleted = translated.clone();
        deleted.library.remove("b");
        shelf.filters = Filters::default();
        shelf.invalidate();
        shelf.refresh_order(&remaining, &deleted);
        shelf.refresh_options(&remaining, &deleted);
        assert_eq!(
            shelf
                .order
                .iter()
                .map(|&i| remaining[i].id.as_str())
                .collect::<Vec<_>>(),
            ["a"]
        );
        assert_eq!(shelf.options.as_ref().expect("options").languages, ["fr"]);
    }

    #[test]
    fn organization_draft_cleans_fields_and_detects_changes() {
        let record = make_record(|r| {
            r.genre = "Science".to_owned();
            r.series = "Saga".to_owned();
            r.series_index = 2;
            r.language = "en".to_owned();
            r.tags = vec!["space".to_owned(), "classic".to_owned()];
            r.collections = vec!["SciFi".to_owned()];
        });
        let draft = OrgDraft::new("a", Some(&record));
        assert_eq!(draft.tags_text, "space, classic");
        assert_eq!(draft.organization(), record.organization());
        assert_eq!(
            OrgDraft::new("missing", None).organization(),
            Organization::default()
        );

        let mut draft = OrgDraft::new("a", Some(&record));
        draft.org.favorite = true;
        draft.org.genre = "  Adventure  ".to_owned();
        draft.org.series = "  Saga  ".to_owned();
        draft.org.series_index = 10;
        draft.org.language = " de ".to_owned();
        draft.tags_text = " space, , classic, Space, ".to_owned();
        draft.org.collections = vec![
            " SciFi ".to_owned(),
            "scifi".to_owned(),
            "Classics".to_owned(),
        ];
        let clean = draft.organization();
        assert!(clean.favorite);
        assert_eq!(clean.genre, "Adventure");
        assert_eq!(clean.series, "Saga");
        assert_eq!(clean.series_index, 10);
        assert_eq!(clean.language, "de");
        assert_eq!(clean.tags, ["space", "classic"]);
        assert_eq!(clean.collections, ["SciFi", "Classics"]);
        assert_ne!(clean, record.organization());
    }

    #[allow(clippy::too_many_arguments)]
    fn run_organization_ui(
        ctx: &egui::Context,
        entry: &Entry,
        record: Option<&BookRecord>,
        draft: &mut OrgDraft,
        known: &[String],
        lang: Language,
        events: Vec<egui::Event>,
    ) -> (Option<Command>, Option<egui::accesskit::TreeUpdate>) {
        let t = strings(lang);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(500.0, 900.0))),
            events,
            ..Default::default()
        };
        let mut out = None;
        let output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.set_width(480.0);
                let v = ui.visuals().clone();
                organization_ui(ui, entry, record, draft, known, t, &v, false, &mut out);
            });
        });
        let update = output.platform_output.accesskit_update.clone();
        output.drop_without_applying_deltas();
        (out, update)
    }

    #[test]
    fn organization_ui_adds_collection_and_emits_organize_command() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let ppp = ctx.pixels_per_point() as f64;
        let lang = Language::De;
        let t = strings(lang);
        let entry = entry("a", "Saga Band 2", "Ada", 1000, 100, 0);
        let record = make_record(|r| {
            r.series = "Saga".to_owned();
            r.series_index = 2;
        });
        let mut draft = OrgDraft::new("a", Some(&record));
        draft.new_collection = "  New Shelf  ".to_owned();
        let known = vec!["Classics".to_owned()];

        let (cmd, update) = run_organization_ui(
            &ctx,
            &entry,
            Some(&record),
            &mut draft,
            &known,
            lang,
            vec![],
        );
        assert!(cmd.is_none());
        let add = accessible_button_rect(&update, t.add, ppp);
        assert!(run_organization_ui(
            &ctx,
            &entry,
            Some(&record),
            &mut draft,
            &known,
            lang,
            press_events(add.center(), egui::PointerButton::Primary, true),
        )
        .0
        .is_none());
        assert!(run_organization_ui(
            &ctx,
            &entry,
            Some(&record),
            &mut draft,
            &known,
            lang,
            press_events(add.center(), egui::PointerButton::Primary, false),
        )
        .0
        .is_none());
        assert_eq!(draft.org.collections, ["New Shelf"]);
        assert!(draft.new_collection.is_empty());

        draft.org.favorite = true;
        draft.org.genre = "  Science Fiction  ".to_owned();
        draft.org.series = "  Saga  ".to_owned();
        draft.org.series_index = 10;
        draft.org.language = " de ".to_owned();
        draft.tags_text = " space, , classic, Space ".to_owned();

        let (cmd, update) = run_organization_ui(
            &ctx,
            &entry,
            Some(&record),
            &mut draft,
            &known,
            lang,
            vec![],
        );
        assert!(cmd.is_none());
        let save = accessible_button_rect(&update, t.save_organization, ppp);
        assert!(run_organization_ui(
            &ctx,
            &entry,
            Some(&record),
            &mut draft,
            &known,
            lang,
            press_events(save.center(), egui::PointerButton::Primary, true),
        )
        .0
        .is_none());
        let (cmd, _) = run_organization_ui(
            &ctx,
            &entry,
            Some(&record),
            &mut draft,
            &known,
            lang,
            press_events(save.center(), egui::PointerButton::Primary, false),
        );
        match cmd {
            Some(Command::Organize(id, org)) => {
                assert_eq!(id, "a");
                assert!(org.favorite);
                assert_eq!(org.genre, "Science Fiction");
                assert_eq!(org.series, "Saga");
                assert_eq!(org.series_index, 10);
                assert_eq!(org.language, "de");
                assert_eq!(org.tags, ["space", "classic"]);
                assert_eq!(org.collections, ["New Shelf"]);
            }
            other => panic!(
                "expected Organize command, got {other:?}",
                other = other.is_some()
            ),
        }
    }

    #[test]
    fn statistics_show_active_time_speed_and_finished_books() {
        assert_eq!(format_duration(Language::En, 5400), "1 h 30 min");
        assert_eq!(format_duration(Language::De, 5400), "1 Std. 30 Min.");
        assert_eq!(format_duration(Language::Fr, 90), "1 min");
        assert_eq!(format_duration(Language::Es, 45), "45 s");

        let mut library = AppData::default();
        library.stats.reading_seconds = 5400;
        library.stats.words_read = 18_000;
        assert_eq!(library.stats.words_per_minute(), Some(200));
        library.library.insert(
            "done-1".to_owned(),
            make_record(|r| {
                r.progress = 1.0;
                r.finished = 100;
            }),
        );
        library.library.insert(
            "done-2".to_owned(),
            make_record(|r| {
                r.progress = FINISHED_PROGRESS;
                r.finished = 200;
            }),
        );
        // Older profiles can be complete by high progress without a finish stamp.
        library.library.insert(
            "done-3".to_owned(),
            make_record(|r| {
                r.progress = 1.0;
                r.finished = 0;
            }),
        );
        library.library.insert(
            "open".to_owned(),
            make_record(|r| {
                r.progress = 0.5;
                r.opened = 300;
            }),
        );

        for (lang, time, speed) in [
            (Language::En, "1 h 30 min", "200 words/min"),
            (Language::De, "1 Std. 30 Min.", "200 Wörter/Min."),
            (Language::Fr, "1 h 30 min", "200 mots/min"),
            (Language::Es, "1 h 30 min", "200 palabras/min"),
        ] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let t = strings(lang);
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(320.0, 420.0))),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        ui.set_width(280.0);
                        assert!(!stats_ui(ui, &library, lang, t));
                    });
                },
            );
            let update = output
                .platform_output
                .accesskit_update
                .clone()
                .expect("accesskit update");
            output.drop_without_applying_deltas();
            let labels: Vec<&str> = update
                .nodes
                .iter()
                .flat_map(|(_, node)| [node.label(), node.value()])
                .flatten()
                .collect();
            assert!(
                labels.contains(&time),
                "{lang:?}: missing reading time {time:?} in {labels:?}"
            );
            assert!(
                labels.contains(&speed),
                "{lang:?}: missing reading speed {speed:?} in {labels:?}"
            );
            assert!(
                labels.contains(&"3"),
                "{lang:?}: missing finished book count in {labels:?}"
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn click_header_action(
        ctx: &egui::Context,
        shelf: &mut Shelf,
        entries: &[Entry],
        library: &AppData,
        lang: Language,
        busy: bool,
        cover: &mut f32,
        width: f32,
        item_label: &str,
    ) -> Option<Command> {
        let ppp = ctx.pixels_per_point() as f64;
        let (cmd, update) = run_shelf_frame_with(
            ctx,
            shelf,
            entries,
            library,
            lang,
            busy,
            cover,
            width,
            vec![],
        );
        assert!(cmd.is_none());
        let item = accessible_button_rect(&update, item_label, ppp);
        let (pressed, _) = run_shelf_frame_with(
            ctx,
            shelf,
            entries,
            library,
            lang,
            busy,
            cover,
            width,
            press_events(item.center(), egui::PointerButton::Primary, true),
        );
        assert!(pressed.is_none());
        run_shelf_frame_with(
            ctx,
            shelf,
            entries,
            library,
            lang,
            busy,
            cover,
            width,
            press_events(item.center(), egui::PointerButton::Primary, false),
        )
        .0
    }

    #[test]
    fn backup_restore_and_statistics_are_reachable_from_the_header() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut shelf = Shelf::default();
        let mut cover = COVER_WIDTH_DEFAULT;
        let entries = vec![entry("a", "Starlight", "Ada", 1200, 100, 0)];
        let library = AppData::default();
        let lang = Language::En;
        let t = strings(lang);

        let cmd = click_header_action(
            &ctx, &mut shelf, &entries, &library, lang, false, &mut cover, 360.0, t.backup,
        );
        assert!(matches!(cmd, Some(Command::Backup)));

        let cmd = click_header_action(
            &ctx, &mut shelf, &entries, &library, lang, false, &mut cover, 360.0, t.restore,
        );
        assert!(matches!(cmd, Some(Command::Restore)));

        let cmd = click_header_action(
            &ctx, &mut shelf, &entries, &library, lang, true, &mut cover, 360.0, t.backup,
        );
        assert!(cmd.is_none(), "backup is disabled while busy");

        let cmd = click_header_action(
            &ctx,
            &mut shelf,
            &entries,
            &library,
            lang,
            false,
            &mut cover,
            360.0,
            t.statistics,
        );
        assert!(cmd.is_none());
        assert!(shelf.stats_open, "statistics dialog opens");
        let (cmd, _) = run_shelf_frame_with(
            &ctx,
            &mut shelf,
            &entries,
            &library,
            lang,
            false,
            &mut cover,
            360.0,
            vec![],
        );
        assert!(cmd.is_none());
    }

    #[test]
    fn narrow_shelf_fits_and_keeps_controls_accessible_in_all_languages() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let ppp = ctx.pixels_per_point() as f64;
        let entries = vec![
            entry(
                "a",
                "A Very Long Book Title That Wraps Nicely",
                "Ada Lovelace",
                12_000,
                1_700_000_000,
                1_700_100_000,
            ),
            entry("b", "Band 10", "Ada Lovelace", 8_000, 1_700_000_100, 0),
            entry("c", "Band 2", "Bob", 9_000, 1_700_000_200, 1_700_200_000),
        ];
        let mut library = AppData::default();
        library.library.insert(
            "a".to_owned(),
            make_record(|r| {
                r.progress = 0.63;
                r.opened = 1_700_100_000;
                r.favorite = true;
                r.genre = "Science Fiction".to_owned();
                r.series = "Saga".to_owned();
                r.series_index = 2;
                r.language = "de".to_owned();
                r.tags = vec!["space".to_owned()];
                r.collections = vec!["SciFi".to_owned()];
            }),
        );
        library.library.insert(
            "b".to_owned(),
            make_record(|r| {
                r.progress = 1.0;
                r.opened = 1_700_000_100;
                r.finished = 1_700_300_000;
                r.series = "Saga".to_owned();
                r.series_index = 10;
                r.language = "en".to_owned();
                r.collections = vec!["Classics".to_owned()];
            }),
        );
        library.library.insert(
            "c".to_owned(),
            make_record(|r| {
                r.series = "Saga".to_owned();
                r.series_index = 2;
                r.language = "fr".to_owned();
            }),
        );
        library.collections = vec!["Classics".to_owned(), "SciFi".to_owned()];
        library.stats.reading_seconds = 5400;
        library.stats.words_read = 18_000;

        let width = 360.0;
        for lang in [Language::En, Language::De, Language::Fr, Language::Es] {
            let t = strings(lang);
            let mut shelf = Shelf::default();
            let mut cover = COVER_WIDTH_DEFAULT;
            let (cmd, update) = run_shelf_frame_with(
                &ctx,
                &mut shelf,
                &entries,
                &library,
                lang,
                false,
                &mut cover,
                width,
                vec![],
            );
            assert!(cmd.is_none());
            let update = update.expect("accesskit update");
            for (_, node) in &update.nodes {
                if let Some(bounds) = node.bounds() {
                    assert!(
                        bounds.x0 / ppp >= -1.0,
                        "{lang:?}: node {label:?} starts left of the shelf: {bounds:?}",
                        label = node.label()
                    );
                    assert!(
                        bounds.x1 / ppp <= f64::from(width) + 1.0,
                        "{lang:?}: node {label:?} overflows narrow shelf: {bounds:?}",
                        label = node.label()
                    );
                }
            }
            for (id, rect) in test_card_rects() {
                assert!(
                    rect.left() >= -0.1 && rect.right() <= width + 0.1,
                    "{lang:?}: card {id} outside narrow shelf: {rect:?}"
                );
            }
            let update = Some(update);
            let settings = accessible_button_rect(&update, t.settings, ppp);
            assert!(settings.width() <= 40.0);
            for label in [t.statistics, t.backup, t.restore] {
                assert!(accessible_button_rect(&update, label, ppp).width() <= 40.0);
            }
            for label in [t.filter_language, t.filter_status, t.filter_collection] {
                let combos = update
                    .as_ref()
                    .expect("update")
                    .nodes
                    .iter()
                    .filter(|(_, node)| {
                        node.role() == egui::accesskit::Role::ComboBox
                            && node.label() == Some(label)
                    })
                    .count();
                assert_eq!(combos, 1, "{lang:?}: filter combo {label:?}");
            }
            let card_label = update
                .as_ref()
                .expect("update")
                .nodes
                .iter()
                .filter_map(|(_, node)| node.label())
                .find(|label| label.contains("A Very Long Book Title That Wraps Nicely"))
                .expect("card accessible label");
            assert!(card_label.contains("63 %"), "{lang:?}: {card_label:?}");
            assert!(card_label.contains(t.favorite), "{lang:?}: {card_label:?}");
            assert!(
                card_label.contains(&format_date(lang, 1_700_100_000)),
                "{lang:?}: {card_label:?}"
            );

            let (pressed, _) = run_shelf_frame_with(
                &ctx,
                &mut shelf,
                &entries,
                &library,
                lang,
                false,
                &mut cover,
                width,
                press_events(settings.center(), egui::PointerButton::Primary, true),
            );
            assert!(pressed.is_none());
            let (released, _) = run_shelf_frame_with(
                &ctx,
                &mut shelf,
                &entries,
                &library,
                lang,
                false,
                &mut cover,
                width,
                press_events(settings.center(), egui::PointerButton::Primary, false),
            );
            assert!(
                matches!(released, Some(Command::Settings)),
                "{lang:?}: narrow gear opens settings"
            );
        }
    }

    fn escape_events() -> Vec<egui::Event> {
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]
    }

    #[test]
    fn minimum_window_keeps_a_row_reachable_and_statistics_close_is_accessible() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let ppp = ctx.pixels_per_point() as f64;
        let entries = vec![
            entry("a", "Alpha", "Ada", 100, 1, 0),
            entry("b", "Beta", "Bob", 100, 2, 0),
        ];
        let mut library = AppData::default();
        library.library.insert(
            "a".to_owned(),
            make_record(|r| {
                r.progress = 0.5;
                r.opened = 10;
                r.language = "de".to_owned();
                r.collections = vec!["SciFi".to_owned()];
            }),
        );
        library.collections = vec!["SciFi".to_owned()];
        let mut shelf = Shelf::default();
        let mut cover = COVER_WIDTH_DEFAULT;
        let (cmd, update) = run_shelf_frame_sized(
            &ctx,
            &mut shelf,
            &entries,
            &library,
            Language::De,
            false,
            &mut cover,
            360.0,
            420.0,
            vec![],
        );
        assert!(cmd.is_none());
        assert!(update.is_some());
        let card = card_rect("a");
        assert!(
            card.top() >= 0.0 && card.top() < 400.0,
            "first row must start inside the 360x420 viewport: {card:?}"
        );
        assert!(card.left() >= 0.0 && card.right() <= 360.0);
        let visible = pos2(card.center().x, card.top() + 20.0);
        assert!(visible.y < 420.0 && card.contains(visible));
        let (pressed, _) = run_shelf_frame_sized(
            &ctx,
            &mut shelf,
            &entries,
            &library,
            Language::De,
            false,
            &mut cover,
            360.0,
            420.0,
            press_events(visible, egui::PointerButton::Primary, true),
        );
        assert!(pressed.is_none());
        let (released, _) = run_shelf_frame_sized(
            &ctx,
            &mut shelf,
            &entries,
            &library,
            Language::De,
            false,
            &mut cover,
            360.0,
            420.0,
            press_events(visible, egui::PointerButton::Primary, false),
        );
        assert!(
            matches!(released, Some(Command::Open(ref id)) if id.as_str() == "a"),
            "visible part of the first row stays clickable"
        );

        for lang in [Language::En, Language::De, Language::Fr, Language::Es] {
            let t = strings(lang);
            let mut shelf = Shelf::default();
            let mut cover = COVER_WIDTH_DEFAULT;
            shelf.stats_open = true;
            let (cmd, _) = run_shelf_frame_sized(
                &ctx,
                &mut shelf,
                &entries,
                &library,
                lang,
                false,
                &mut cover,
                360.0,
                420.0,
                vec![],
            );
            assert!(cmd.is_none());
            let (cmd, update) = run_shelf_frame_sized(
                &ctx,
                &mut shelf,
                &entries,
                &library,
                lang,
                false,
                &mut cover,
                360.0,
                420.0,
                vec![],
            );
            assert!(cmd.is_none());
            let close = accessible_button_rect(&update, t.close, ppp);
            assert!(
                close.left() >= 0.0
                    && close.right() <= 360.0
                    && close.top() >= 0.0
                    && close.bottom() <= 420.0,
                "{lang:?}: statistics close outside 360x420: {close:?}"
            );
            let (pressed, _) = run_shelf_frame_sized(
                &ctx,
                &mut shelf,
                &entries,
                &library,
                lang,
                false,
                &mut cover,
                360.0,
                420.0,
                press_events(close.center(), egui::PointerButton::Primary, true),
            );
            assert!(pressed.is_none());
            let (released, _) = run_shelf_frame_sized(
                &ctx,
                &mut shelf,
                &entries,
                &library,
                lang,
                false,
                &mut cover,
                360.0,
                420.0,
                press_events(close.center(), egui::PointerButton::Primary, false),
            );
            assert!(released.is_none());
            assert!(!shelf.stats_open, "{lang:?}: statistics close button works");

            shelf.stats_open = true;
            let _ = run_shelf_frame_sized(
                &ctx,
                &mut shelf,
                &entries,
                &library,
                lang,
                false,
                &mut cover,
                360.0,
                420.0,
                vec![],
            );
            let (cmd, _) = run_shelf_frame_sized(
                &ctx,
                &mut shelf,
                &entries,
                &library,
                lang,
                false,
                &mut cover,
                360.0,
                420.0,
                escape_events(),
            );
            assert!(cmd.is_none());
            assert!(!shelf.stats_open, "{lang:?}: statistics closes on Escape");
        }
    }

    #[test]
    fn filter_choices_close_on_selection_and_escape_at_minimum_size() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let ppp = ctx.pixels_per_point() as f64;
        let lang = Language::De;
        let t = strings(lang);
        let entries = vec![
            entry("a", "Alpha", "Ada", 100, 1, 0),
            entry("b", "Beta", "Bob", 100, 2, 0),
        ];
        let mut library = AppData::default();
        library.library.insert(
            "a".to_owned(),
            make_record(|r| {
                r.language = "de".to_owned();
                r.collections = vec!["SciFi".to_owned()];
            }),
        );
        library.library.insert(
            "b".to_owned(),
            make_record(|r| {
                r.language = "en".to_owned();
                r.collections = vec!["Classics".to_owned()];
            }),
        );
        library.collections = vec!["SciFi".to_owned(), "Classics".to_owned()];
        let mut shelf = Shelf::default();
        let mut cover = COVER_WIDTH_DEFAULT;
        let frame = |shelf: &mut Shelf, cover: &mut f32, events: Vec<egui::Event>| {
            run_shelf_frame_sized(
                &ctx, shelf, &entries, &library, lang, false, cover, 360.0, 420.0, events,
            )
        };

        let (cmd, update) = frame(&mut shelf, &mut cover, vec![]);
        assert!(cmd.is_none());
        let status = accessible_role_rect(
            &update,
            egui::accesskit::Role::ComboBox,
            t.filter_status,
            ppp,
        );
        let click = |shelf: &mut Shelf, cover: &mut f32, pos: egui::Pos2| {
            let (pressed, _) = frame(
                shelf,
                cover,
                press_events(pos, egui::PointerButton::Primary, true),
            );
            assert!(pressed.is_none());
            let (released, _) = frame(
                shelf,
                cover,
                press_events(pos, egui::PointerButton::Primary, false),
            );
            assert!(released.is_none());
        };
        click(&mut shelf, &mut cover, status.center());
        let (_, update) = frame(&mut shelf, &mut cover, vec![]);
        let read = accessible_text_rect(&update, t.status_read, ppp);
        click(&mut shelf, &mut cover, read.center());
        assert_eq!(shelf.filters.status, Some(ReadingStatus::Read));
        let (_, update) = frame(&mut shelf, &mut cover, vec![]);
        assert!(
            update
                .as_ref()
                .expect("update")
                .nodes
                .iter()
                .all(|(_, node)| node.label() != Some(t.status_unread)),
            "status list closes after choosing an entry"
        );

        let collection = accessible_role_rect(
            &update,
            egui::accesskit::Role::ComboBox,
            t.filter_collection,
            ppp,
        );
        click(&mut shelf, &mut cover, collection.center());
        let (_, update) = frame(&mut shelf, &mut cover, vec![]);
        let _ = accessible_text_rect(&update, "Classics", ppp);
        let (cmd, _) = frame(&mut shelf, &mut cover, escape_events());
        assert!(cmd.is_none());
        assert_eq!(shelf.filters.collection, None);
        let (_, update) = frame(&mut shelf, &mut cover, vec![]);
        assert!(
            update
                .as_ref()
                .expect("update")
                .nodes
                .iter()
                .all(|(_, node)| node.label() != Some("Classics")),
            "collection list closes on Escape"
        );
    }

    #[test]
    fn shelf_names_card_keys_and_context_menu_work_for_all_languages_and_scales() {
        let entries = vec![
            entry("a", "Alpha Story", "Ada", 100, 1, 0),
            entry("b", "Beta Story", "Bob", 100, 2, 0),
        ];
        let mut library = AppData::default();
        library.library.insert(
            "a".to_owned(),
            make_record(|r| {
                r.progress = 0.5;
                r.favorite = true;
            }),
        );
        for (lang, t) in [
            (Language::En, strings(Language::En)),
            (Language::De, strings(Language::De)),
            (Language::Fr, strings(Language::Fr)),
            (Language::Es, strings(Language::Es)),
        ] {
            let card_label = card_accessible_label(&entries[0], library.library.get("a"), lang, t);
            for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
                let ctx = egui::Context::default();
                ctx.enable_accesskit();
                let mut shelf = Shelf::default();
                let mut cover = COVER_WIDTH_DEFAULT;
                let frame = |shelf: &mut Shelf, cover: &mut f32, events| {
                    run_shelf_frame_scaled(
                        &ctx, shelf, &entries, &library, lang, false, cover, 360.0, 420.0, scale,
                        events,
                    )
                };
                let (cmd, update) = frame(&mut shelf, &mut cover, vec![]);
                assert!(cmd.is_none(), "{lang:?} {scale}: initial frame fired");
                let update = update.expect("accesskit update");
                let ppp = ctx.pixels_per_point() as f64;
                assert!(
                    (ppp - f64::from(scale)).abs() < 0.01,
                    "{lang:?} {scale}: ppp {ppp}"
                );

                let search = ak_find(&update, egui::accesskit::Role::TextInput, t.search_hint);
                assert_eq!(search.placeholder(), Some(t.search_hint));
                let sort = ak_find(&update, egui::accesskit::Role::ComboBox, t.sort_by);
                assert_eq!(sort.value(), Some(t.sort_title));
                for (label, value) in [
                    (t.filter_language, t.all.to_uppercase().as_str()),
                    (t.filter_status, t.all),
                    (t.filter_collection, t.all),
                ] {
                    let node = ak_find(&update, egui::accesskit::Role::ComboBox, label);
                    assert_eq!(
                        node.value(),
                        Some(value),
                        "{lang:?} {scale}: {label:?} value"
                    );
                }
                ak_find(&update, egui::accesskit::Role::CheckBox, t.favorites);
                for label in [t.settings, t.restore, t.backup, t.statistics, t.import] {
                    let node = ak_find(&update, egui::accesskit::Role::Button, label);
                    let rect = rect_from_bounds(node.bounds().expect("button bounds"), 1.0);
                    assert!(
                        rect.left() >= -1.0 && rect.right() <= 361.0,
                        "{lang:?} {scale}: {label:?} horizontal bounds {rect:?}"
                    );
                }
                ak_find(&update, egui::accesskit::Role::Button, &card_label);

                // Real Tab sequence reaches the card with localized focus names.
                let mut names = Vec::new();
                for _ in 0..14 {
                    let mut focused = None;
                    for pressed in [true, false] {
                        let (cmd, next) = frame(
                            &mut shelf,
                            &mut cover,
                            vec![key_event(egui::Key::Tab, egui::Modifiers::NONE, pressed)],
                        );
                        assert!(cmd.is_none(), "{lang:?} {scale}: Tab fired");
                        focused = next;
                    }
                    let name = focused
                        .as_ref()
                        .and_then(ak_focus_name)
                        .expect("focused widget has an accessible name");
                    names.push(name.clone());
                    if name == card_label {
                        break;
                    }
                }
                assert_eq!(
                    names,
                    vec![
                        t.settings.to_owned(),
                        t.restore.to_owned(),
                        t.backup.to_owned(),
                        t.statistics.to_owned(),
                        t.import.to_owned(),
                        t.search_hint.to_owned(),
                        t.sort_by.to_owned(),
                        t.filter_language.to_owned(),
                        t.filter_status.to_owned(),
                        t.filter_collection.to_owned(),
                        t.favorites.to_owned(),
                        card_label.clone(),
                    ],
                    "{lang:?} {scale}: focus order"
                );

                // Enter and Space each open the focused card exactly once.
                for (key, label) in [(egui::Key::Enter, "Enter"), (egui::Key::Space, "Space")] {
                    let mut commands = Vec::new();
                    let mut final_update = None;
                    for pressed in [true, false] {
                        let (cmd, next) = frame(
                            &mut shelf,
                            &mut cover,
                            vec![key_event(key, egui::Modifiers::NONE, pressed)],
                        );
                        if cmd.is_some() {
                            commands.push(cmd);
                        }
                        final_update = next;
                    }
                    assert_eq!(
                        commands.len(),
                        1,
                        "{lang:?} {scale}: {label} must open once"
                    );
                    assert!(
                        matches!(
                            commands[0],
                            Some(Command::Open(ref id)) if id.as_str() == "a"
                        ),
                        "{lang:?} {scale}: {label} opened wrong book"
                    );
                    assert_eq!(
                        final_update.as_ref().and_then(ak_focus_name).as_deref(),
                        Some(card_label.as_str()),
                        "{lang:?} {scale}: {label} keeps card focus"
                    );
                }

                // Shift+F10 opens the same menu next to the book, not at the
                // stale pointer, focuses its first item and Escape returns focus.
                let pointer = egui::pos2(350.0, 410.0);
                let (_, _) = frame(
                    &mut shelf,
                    &mut cover,
                    vec![egui::Event::PointerMoved(pointer)],
                );
                for pressed in [true, false] {
                    let (cmd, _) = frame(
                        &mut shelf,
                        &mut cover,
                        vec![key_event(egui::Key::F10, egui::Modifiers::SHIFT, pressed)],
                    );
                    assert!(cmd.is_none(), "{lang:?} {scale}: Shift+F10 opened book");
                }
                let (_, update) = frame(&mut shelf, &mut cover, vec![]);
                let update = update.expect("menu update");
                let mut menu_rect: Option<Rect> = None;
                for label in [
                    t.read,
                    t.details,
                    t.edit,
                    t.export_original,
                    t.export_edited,
                    t.delete,
                ] {
                    let node = ak_find(&update, egui::accesskit::Role::Button, label);
                    let rect = rect_from_bounds(node.bounds().expect("menu item bounds"), 1.0);
                    menu_rect = Some(match menu_rect {
                        Some(existing) => existing.union(rect),
                        None => rect,
                    });
                }
                let menu_rect = menu_rect.expect("menu bounds");
                let card = card_rect("a");
                assert!(
                    !menu_rect.intersects(card),
                    "{lang:?} {scale}: menu overlaps card: {menu_rect:?} {card:?}"
                );
                let gap = if menu_rect.bottom() <= card.top() {
                    card.top() - menu_rect.bottom()
                } else if menu_rect.top() >= card.bottom() {
                    menu_rect.top() - card.bottom()
                } else {
                    f32::MAX
                };
                assert!(
                    gap <= 120.0,
                    "{lang:?} {scale}: menu not at card: gap {gap} {menu_rect:?} {card:?}"
                );
                assert!(
                    menu_rect.left() < card.right() && menu_rect.right() > card.left(),
                    "{lang:?} {scale}: menu not aligned with card horizontally: {menu_rect:?} {card:?}"
                );
                assert!(
                    !menu_rect.contains(pointer),
                    "{lang:?} {scale}: menu follows pointer {pointer:?}: {menu_rect:?}"
                );
                assert_eq!(
                    ak_focus_name(&update).as_deref(),
                    Some(t.read),
                    "{lang:?} {scale}: menu first item focused"
                );

                for pressed in [true, false] {
                    let (cmd, _) = frame(
                        &mut shelf,
                        &mut cover,
                        vec![key_event(egui::Key::Escape, egui::Modifiers::NONE, pressed)],
                    );
                    assert!(cmd.is_none(), "{lang:?} {scale}: Escape fired command");
                }
                let (_, update) = frame(&mut shelf, &mut cover, vec![]);
                let update = update.expect("closed menu update");
                assert_eq!(
                    ak_focus_name(&update).as_deref(),
                    Some(card_label.as_str()),
                    "{lang:?} {scale}: Escape returns card focus"
                );
                for label in [t.read, t.details, t.edit, t.delete] {
                    assert!(
                        !update.nodes.iter().any(|(_, node)| {
                            node.role() == egui::accesskit::Role::Button
                                && ak_node_name(&update, node).as_deref() == Some(label)
                        }),
                        "{lang:?} {scale}: menu item {label:?} still shown"
                    );
                }

                if lang == Language::En && scale == 1.0 {
                    // The Menu key opens the same card menu.
                    for pressed in [true, false] {
                        let (cmd, _) = frame(
                            &mut shelf,
                            &mut cover,
                            vec![key_event(egui::Key::Menu, egui::Modifiers::NONE, pressed)],
                        );
                        assert!(cmd.is_none());
                    }
                    let (_, update) = frame(&mut shelf, &mut cover, vec![]);
                    assert_eq!(
                        ak_focus_name(update.as_ref().expect("Menu key menu")).as_deref(),
                        Some(t.read)
                    );
                    // Simulate the host consuming Escape and closing popups before
                    // the shelf draws, as the application does.
                    let input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(360.0, 420.0),
                        )),
                        events: vec![key_event(egui::Key::Escape, egui::Modifiers::NONE, true)],
                        ..Default::default()
                    };
                    let mut app_cmd = None;
                    let output = ctx.run_ui(input, |ui| {
                        if egui::Popup::is_any_open(&ctx) {
                            egui::Popup::close_all(&ctx);
                            ctx.input_mut(|input| {
                                input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                            });
                        }
                        app_cmd = shelf.show(ui, &entries, &library, lang, false, cover);
                    });
                    assert!(app_cmd.is_none());
                    output.drop_without_applying_deltas();
                    let (_, update) = frame(&mut shelf, &mut cover, vec![]);
                    assert_eq!(
                        ak_focus_name(update.as_ref().expect("host Escape closed menu")).as_deref(),
                        Some(card_label.as_str()),
                        "host Escape returns card focus"
                    );
                }
            }
        }
    }

    #[test]
    fn shelf_keyboard_reaches_details_organize_edit_export_and_delete_for_all_languages() {
        let entries = vec![
            entry("a", "Alpha Story", "Ada", 100, 1, 0),
            entry("b", "Beta Story", "Bob", 100, 2, 0),
        ];
        let mut library = AppData::default();
        library.library.insert(
            "a".to_owned(),
            make_record(|r| {
                r.language = "de".to_owned();
            }),
        );
        for (lang, t) in [
            (Language::En, strings(Language::En)),
            (Language::De, strings(Language::De)),
            (Language::Fr, strings(Language::Fr)),
            (Language::Es, strings(Language::Es)),
        ] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut shelf = Shelf::default();
            let mut cover = COVER_WIDTH_DEFAULT;
            let card_label = card_accessible_label(&entries[0], library.library.get("a"), lang, t);
            let frame = |shelf: &mut Shelf, cover: &mut f32, events| {
                run_shelf_frame_scaled(
                    &ctx, shelf, &entries, &library, lang, false, cover, 360.0, 420.0, 1.0, events,
                )
            };
            let tap = |shelf: &mut Shelf,
                       cover: &mut f32,
                       key: egui::Key,
                       modifiers: egui::Modifiers|
             -> Vec<Option<Command>> {
                let mut commands = Vec::new();
                for pressed in [true, false] {
                    let (cmd, _) = run_shelf_frame_scaled(
                        &ctx,
                        shelf,
                        &entries,
                        &library,
                        lang,
                        false,
                        cover,
                        360.0,
                        420.0,
                        1.0,
                        vec![key_event(key, modifiers, pressed)],
                    );
                    commands.push(cmd);
                }
                commands
            };
            let tab_to =
                |shelf: &mut Shelf, cover: &mut f32, target: &str| -> egui::accesskit::TreeUpdate {
                    let mut last = None;
                    for _ in 0..40 {
                        let mut update = None;
                        for pressed in [true, false] {
                            let (cmd, next) = run_shelf_frame_scaled(
                                &ctx,
                                shelf,
                                &entries,
                                &library,
                                lang,
                                false,
                                cover,
                                360.0,
                                420.0,
                                1.0,
                                vec![key_event(egui::Key::Tab, egui::Modifiers::NONE, pressed)],
                            );
                            assert!(cmd.is_none(), "{lang:?}: Tab fired a command");
                            update = next;
                        }
                        last = update;
                        if last.as_ref().and_then(ak_focus_name).as_deref() == Some(target) {
                            return last.expect("update");
                        }
                    }
                    panic!(
                        "{lang:?}: Tab never focused {target:?}; last {:?}",
                        last.as_ref().and_then(ak_focus_name)
                    );
                };
            let (_, _) = frame(&mut shelf, &mut cover, vec![]);
            let _ = tab_to(&mut shelf, &mut cover, &card_label);

            // Open the context menu on the focused card and choose Details.
            assert!(tap(
                &mut shelf,
                &mut cover,
                egui::Key::F10,
                egui::Modifiers::SHIFT
            )
            .iter()
            .all(Option::is_none));
            let (_, update) = frame(&mut shelf, &mut cover, vec![]);
            assert_eq!(
                ak_focus_name(update.as_ref().expect("menu update")).as_deref(),
                Some(t.read)
            );
            for _ in 0..1 {
                assert!(tap(
                    &mut shelf,
                    &mut cover,
                    egui::Key::ArrowDown,
                    egui::Modifiers::NONE
                )
                .iter()
                .all(Option::is_none));
            }
            let (_, update) = frame(&mut shelf, &mut cover, vec![]);
            assert_eq!(
                ak_focus_name(update.as_ref().expect("details focus")).as_deref(),
                Some(t.details)
            );
            let cmds = tap(
                &mut shelf,
                &mut cover,
                egui::Key::Enter,
                egui::Modifiers::NONE,
            );
            assert!(cmds.iter().all(Option::is_none));
            assert_eq!(shelf.details.as_deref(), Some("a"));
            assert!(!shelf.confirm_delete);
            let (_, update) = frame(&mut shelf, &mut cover, vec![]);
            let details = update.expect("details dialog");
            for label in [
                t.close,
                t.read,
                t.edit,
                t.export_original,
                t.export_edited,
                t.delete,
                t.save_organization,
                t.add,
            ] {
                ak_find(&details, egui::accesskit::Role::Button, label);
            }
            ak_find(&details, egui::accesskit::Role::CheckBox, t.favorite);
            for label in [t.genre, t.series, t.language, t.tags_hint, t.collections] {
                ak_find(&details, egui::accesskit::Role::TextInput, label);
            }
            ak_find(&details, egui::accesskit::Role::SpinButton, t.volume);

            // Type into Genre with the keyboard and save the organization.
            let focused = tab_to(&mut shelf, &mut cover, t.genre);
            assert_eq!(
                ak_focus(&focused).map(|node| node.role()),
                Some(egui::accesskit::Role::TextInput)
            );
            let (cmd, _) = frame(
                &mut shelf,
                &mut cover,
                vec![egui::Event::Text("SciFi".to_owned())],
            );
            assert!(cmd.is_none());
            assert_eq!(
                shelf.org.as_ref().expect("organization draft").org.genre,
                "SciFi"
            );
            let _ = tab_to(&mut shelf, &mut cover, t.save_organization);
            let cmds = tap(
                &mut shelf,
                &mut cover,
                egui::Key::Enter,
                egui::Modifiers::NONE,
            );
            let organize: Vec<_> = cmds
                .into_iter()
                .flatten()
                .filter_map(|cmd| match cmd {
                    Command::Organize(id, org) => Some((id, org)),
                    _ => None,
                })
                .collect();
            assert_eq!(organize.len(), 1, "{lang:?}: save organization once");
            assert_eq!(organize[0].0, "a");
            assert_eq!(organize[0].1.genre, "SciFi");

            // Escape closes the details dialog and returns card focus.
            let _ = tap(
                &mut shelf,
                &mut cover,
                egui::Key::Escape,
                egui::Modifiers::NONE,
            );
            assert!(shelf.details.is_none(), "{lang:?}: details closed");
            let mut closed_focus = None;
            for _ in 0..5 {
                let (_, update) = frame(&mut shelf, &mut cover, vec![]);
                closed_focus = update.as_ref().and_then(ak_focus_name);
                if closed_focus.as_deref() == Some(card_label.as_str()) {
                    break;
                }
            }
            assert_eq!(
                closed_focus.as_deref(),
                Some(card_label.as_str()),
                "{lang:?}: details Escape returns card focus"
            );

            // Edit, original export and edited export each emit one command.
            for (downs, expected) in [(2, "edit"), (3, "export_original"), (4, "export_edited")] {
                let _ = tab_to(&mut shelf, &mut cover, &card_label);
                assert!(tap(
                    &mut shelf,
                    &mut cover,
                    egui::Key::F10,
                    egui::Modifiers::SHIFT
                )
                .iter()
                .all(Option::is_none));
                let (_, _) = frame(&mut shelf, &mut cover, vec![]);
                for _ in 0..downs {
                    let _ = tap(
                        &mut shelf,
                        &mut cover,
                        egui::Key::ArrowDown,
                        egui::Modifiers::NONE,
                    );
                }
                let (_, update) = frame(&mut shelf, &mut cover, vec![]);
                let label = match expected {
                    "edit" => t.edit,
                    "export_original" => t.export_original,
                    _ => t.export_edited,
                };
                assert_eq!(
                    ak_focus_name(update.as_ref().expect("action focus")).as_deref(),
                    Some(label),
                    "{lang:?}: focused {expected}"
                );
                let cmds = tap(
                    &mut shelf,
                    &mut cover,
                    egui::Key::Enter,
                    egui::Modifiers::NONE,
                );
                let fired: Vec<_> = cmds.into_iter().flatten().collect();
                assert_eq!(fired.len(), 1, "{lang:?}: {expected} fires once");
                match (expected, &fired[0]) {
                    ("edit", Command::Edit(id)) => assert_eq!(id, "a"),
                    ("export_original", Command::Export(id, true)) => assert_eq!(id, "a"),
                    ("export_edited", Command::Export(id, false)) => assert_eq!(id, "a"),
                    _ => panic!("{lang:?}: unexpected command for {expected}"),
                }
                // Close any residual popup state by a settle frame.
                let _ = frame(&mut shelf, &mut cover, vec![]);
            }

            // Delete opens the existing confirmation; the confirm button is
            // reachable and keyboard-reachable for every language.
            let _ = tab_to(&mut shelf, &mut cover, &card_label);
            assert!(tap(
                &mut shelf,
                &mut cover,
                egui::Key::F10,
                egui::Modifiers::SHIFT
            )
            .iter()
            .all(Option::is_none));
            let (_, _) = frame(&mut shelf, &mut cover, vec![]);
            for _ in 0..5 {
                let _ = tap(
                    &mut shelf,
                    &mut cover,
                    egui::Key::ArrowDown,
                    egui::Modifiers::NONE,
                );
            }
            let (_, update) = frame(&mut shelf, &mut cover, vec![]);
            assert_eq!(
                ak_focus_name(update.as_ref().expect("delete focus")).as_deref(),
                Some(t.delete),
                "{lang:?}: menu reaches delete"
            );
            let cmds = tap(
                &mut shelf,
                &mut cover,
                egui::Key::Enter,
                egui::Modifiers::NONE,
            );
            assert!(cmds.iter().all(Option::is_none));
            assert_eq!(shelf.details.as_deref(), Some("a"));
            assert!(shelf.confirm_delete);
            let (_, update) = frame(&mut shelf, &mut cover, vec![]);
            let confirm = update.expect("delete confirmation");
            ak_find(&confirm, egui::accesskit::Role::Button, t.delete_confirm);
            ak_find(&confirm, egui::accesskit::Role::Button, t.cancel);
            let _ = tab_to(&mut shelf, &mut cover, t.delete_confirm);
            let cmds = tap(
                &mut shelf,
                &mut cover,
                egui::Key::Enter,
                egui::Modifiers::NONE,
            );
            let fired: Vec<_> = cmds.into_iter().flatten().collect();
            assert_eq!(fired.len(), 1, "{lang:?}: delete fires once");
            assert!(matches!(&fired[0], Command::Delete(id) if id == "a"));
            assert!(shelf.details.is_none());
            assert!(!shelf.confirm_delete);
        }
    }

    #[test]
    fn shelf_keyboard_search_sort_filter_statistics_backup_restore_all_languages() {
        let entries = vec![
            entry("a", "Alpha Story", "Ada", 100, 1, 0),
            entry("b", "Beta Story", "Bob", 100, 2, 0),
        ];
        let mut library = AppData::default();
        library.library.insert(
            "a".to_owned(),
            make_record(|r| {
                r.progress = 0.5;
                r.language = "de".to_owned();
            }),
        );
        library.stats.reading_seconds = 5400;
        library.stats.words_read = 18_000;
        for (lang, t) in [
            (Language::En, strings(Language::En)),
            (Language::De, strings(Language::De)),
            (Language::Fr, strings(Language::Fr)),
            (Language::Es, strings(Language::Es)),
        ] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut shelf = Shelf::default();
            let mut cover = COVER_WIDTH_DEFAULT;
            let frame = |shelf: &mut Shelf, cover: &mut f32, events| {
                run_shelf_frame_scaled(
                    &ctx, shelf, &entries, &library, lang, false, cover, 360.0, 420.0, 1.0, events,
                )
            };
            let tap = |shelf: &mut Shelf,
                       cover: &mut f32,
                       key: egui::Key,
                       modifiers: egui::Modifiers|
             -> (Vec<Option<Command>>, Option<egui::accesskit::TreeUpdate>) {
                let mut commands = Vec::new();
                let mut update = None;
                for pressed in [true, false] {
                    let (cmd, next) = run_shelf_frame_scaled(
                        &ctx,
                        shelf,
                        &entries,
                        &library,
                        lang,
                        false,
                        cover,
                        360.0,
                        420.0,
                        1.0,
                        vec![key_event(key, modifiers, pressed)],
                    );
                    if cmd.is_some() {
                        commands.push(cmd);
                    }
                    update = next;
                }
                (commands, update)
            };
            let tab_to =
                |shelf: &mut Shelf, cover: &mut f32, target: &str| -> egui::accesskit::TreeUpdate {
                    let mut last = None;
                    for _ in 0..40 {
                        let mut update = None;
                        for pressed in [true, false] {
                            let (cmd, next) = run_shelf_frame_scaled(
                                &ctx,
                                shelf,
                                &entries,
                                &library,
                                lang,
                                false,
                                cover,
                                360.0,
                                420.0,
                                1.0,
                                vec![key_event(egui::Key::Tab, egui::Modifiers::NONE, pressed)],
                            );
                            assert!(cmd.is_none(), "{lang:?}: Tab fired a command");
                            update = next;
                        }
                        last = update;
                        if last.as_ref().and_then(ak_focus_name).as_deref() == Some(target) {
                            return last.expect("update");
                        }
                    }
                    panic!(
                        "{lang:?}: Tab never focused {target:?}; last {:?}",
                        last.as_ref().and_then(ak_focus_name)
                    );
                };
            let (_, _) = frame(&mut shelf, &mut cover, vec![]);

            // Search: accessible name, typing, localized clear button.
            let search = tab_to(&mut shelf, &mut cover, t.search_hint);
            assert_eq!(
                ak_focus(&search).map(|node| node.role()),
                Some(egui::accesskit::Role::TextInput)
            );
            assert_eq!(
                ak_focus(&search).and_then(|node| node.placeholder()),
                Some(t.search_hint)
            );
            let (cmd, _) = frame(
                &mut shelf,
                &mut cover,
                vec![egui::Event::Text("alp".to_owned())],
            );
            assert!(cmd.is_none());
            assert_eq!(shelf.query, "alp");
            let (_, update) = frame(&mut shelf, &mut cover, vec![]);
            let update = update.expect("search clear");
            ak_find(&update, egui::accesskit::Role::Button, t.clear_search);
            let cleared = tab_to(&mut shelf, &mut cover, t.clear_search);
            assert_eq!(
                ak_focus(&cleared).map(|node| node.role()),
                Some(egui::accesskit::Role::Button)
            );
            let (cmds, _) = tap(
                &mut shelf,
                &mut cover,
                egui::Key::Enter,
                egui::Modifiers::NONE,
            );
            assert!(cmds.is_empty());
            assert!(shelf.query.is_empty(), "{lang:?}: clear search");

            // Sort: open, navigate options, choose series, focus returns.
            let _ = tab_to(&mut shelf, &mut cover, t.sort_by);
            let (cmds, update) = tap(
                &mut shelf,
                &mut cover,
                egui::Key::Enter,
                egui::Modifiers::NONE,
            );
            assert!(cmds.is_empty());
            let update = update.expect("open sort");
            for label in [
                t.sort_title,
                t.sort_series,
                t.sort_words,
                t.sort_newest,
                t.sort_oldest,
                t.sort_last_read,
            ] {
                ak_find(&update, egui::accesskit::Role::Button, label);
            }
            let (_, _) = tap(
                &mut shelf,
                &mut cover,
                egui::Key::ArrowDown,
                egui::Modifiers::NONE,
            );
            let (_, update) = tap(
                &mut shelf,
                &mut cover,
                egui::Key::ArrowDown,
                egui::Modifiers::NONE,
            );
            let update = update.expect("sort focus");
            assert_eq!(
                ak_focus_name(&update).as_deref(),
                Some(t.sort_series),
                "{lang:?}: sort option second"
            );
            let (cmds, _) = tap(
                &mut shelf,
                &mut cover,
                egui::Key::Enter,
                egui::Modifiers::NONE,
            );
            assert!(cmds.is_empty());
            assert_eq!(shelf.sort, SortKey::Series, "{lang:?}: sort chosen");
            let (_, update) = frame(&mut shelf, &mut cover, vec![]);
            let update = update.expect("sort closed");
            assert_eq!(ak_focus_name(&update).as_deref(), Some(t.sort_by));
            let sort = ak_find(&update, egui::accesskit::Role::ComboBox, t.sort_by);
            assert_eq!(sort.value(), Some(t.sort_series));

            // Status filter: open, choose Unread, focus returns.
            let _ = tab_to(&mut shelf, &mut cover, t.filter_status);
            let (_, update) = tap(
                &mut shelf,
                &mut cover,
                egui::Key::Enter,
                egui::Modifiers::NONE,
            );
            let update = update.expect("open status");
            for label in [t.all, t.status_unread, t.status_reading, t.status_read] {
                ak_find(&update, egui::accesskit::Role::Button, label);
            }
            let _ = tap(
                &mut shelf,
                &mut cover,
                egui::Key::ArrowDown,
                egui::Modifiers::NONE,
            );
            let (_, update) = tap(
                &mut shelf,
                &mut cover,
                egui::Key::ArrowDown,
                egui::Modifiers::NONE,
            );
            let update = update.expect("status focus");
            assert_eq!(
                ak_focus_name(&update).as_deref(),
                Some(t.status_unread),
                "{lang:?}: status second option"
            );
            let (_, _) = tap(
                &mut shelf,
                &mut cover,
                egui::Key::Enter,
                egui::Modifiers::NONE,
            );
            assert_eq!(
                shelf.filters.status,
                Some(ReadingStatus::Unread),
                "{lang:?}: status filter chosen"
            );
            let (_, update) = frame(&mut shelf, &mut cover, vec![]);
            let update = update.expect("status closed");
            assert_eq!(ak_focus_name(&update).as_deref(), Some(t.filter_status));
            let status = ak_find(&update, egui::accesskit::Role::ComboBox, t.filter_status);
            assert_eq!(status.value(), Some(t.status_unread));

            let _ = tab_to(&mut shelf, &mut cover, t.backup);
            let (cmds, _) = tap(
                &mut shelf,
                &mut cover,
                egui::Key::Enter,
                egui::Modifiers::NONE,
            );
            assert_eq!(cmds.len(), 1);
            assert!(matches!(cmds[0], Some(Command::Backup)));
            let (_, update) = frame(&mut shelf, &mut cover, vec![]);
            assert_eq!(
                ak_focus_name(update.as_ref().expect("backup closed")).as_deref(),
                Some(t.backup)
            );

            let _ = tab_to(&mut shelf, &mut cover, t.restore);
            let (cmds, _) = tap(
                &mut shelf,
                &mut cover,
                egui::Key::Enter,
                egui::Modifiers::NONE,
            );
            assert_eq!(cmds.len(), 1);
            assert!(matches!(cmds[0], Some(Command::Restore)));
            let (_, update) = frame(&mut shelf, &mut cover, vec![]);
            assert_eq!(
                ak_focus_name(update.as_ref().expect("restore closed")).as_deref(),
                Some(t.restore)
            );

            let _ = tab_to(&mut shelf, &mut cover, t.statistics);
            let (cmds, _) = tap(
                &mut shelf,
                &mut cover,
                egui::Key::Enter,
                egui::Modifiers::NONE,
            );
            assert!(cmds.is_empty());
            assert!(shelf.stats_open, "{lang:?}: statistics opens");
            let (_, update) = frame(&mut shelf, &mut cover, vec![]);
            let update = update.expect("statistics dialog");
            ak_find(&update, egui::accesskit::Role::Button, t.close);
            for label in [t.stats_time, t.stats_speed, t.stats_completed] {
                ak_find(&update, egui::accesskit::Role::Label, label);
            }
            let _ = tab_to(&mut shelf, &mut cover, t.close);
            let (cmds, _) = tap(
                &mut shelf,
                &mut cover,
                egui::Key::Escape,
                egui::Modifiers::NONE,
            );
            assert!(cmds.is_empty());
            assert!(!shelf.stats_open, "{lang:?}: statistics Escape closes");
            let mut restored = None;
            for _ in 0..8 {
                let (_, update) = frame(&mut shelf, &mut cover, vec![]);
                restored = update.as_ref().and_then(ak_focus_name);
                if restored.as_deref() == Some(t.statistics) {
                    break;
                }
            }
            assert_eq!(
                restored.as_deref(),
                Some(t.statistics),
                "{lang:?}: statistics Escape returns focus to its button"
            );
        }
    }

    #[test]
    fn shelf_editor_fields_have_localized_names_and_escape_returns_card_focus() {
        let entries = vec![
            entry("a", "Alpha Story", "Ada", 100, 1, 0),
            entry("b", "Beta Story", "Bob", 100, 2, 0),
        ];
        let library = AppData::default();
        for (lang, t) in [
            (Language::En, strings(Language::En)),
            (Language::De, strings(Language::De)),
            (Language::Fr, strings(Language::Fr)),
            (Language::Es, strings(Language::Es)),
        ] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut shelf = Shelf::default();
            shelf.set_draft(entries[0].clone());
            let mut cover = COVER_WIDTH_DEFAULT;
            let card_label = card_accessible_label(&entries[0], None, lang, t);
            let (_, update) = run_shelf_frame_scaled(
                &ctx,
                &mut shelf,
                &entries,
                &library,
                lang,
                false,
                &mut cover,
                360.0,
                420.0,
                1.0,
                vec![],
            );
            let (_, update) = if update.as_ref().is_some_and(|update| {
                update.nodes.iter().any(|(_, node)| {
                    node.role() == egui::accesskit::Role::Button
                        && ak_node_name(update, node).as_deref() == Some(t.close)
                })
            }) {
                (None, update)
            } else {
                run_shelf_frame_scaled(
                    &ctx,
                    &mut shelf,
                    &entries,
                    &library,
                    lang,
                    false,
                    &mut cover,
                    360.0,
                    420.0,
                    1.0,
                    vec![],
                )
            };
            let update = update.expect("editor update");
            for label in [t.field_title, t.field_author] {
                ak_find(&update, egui::accesskit::Role::TextInput, label);
            }
            ak_find(
                &update,
                egui::accesskit::Role::MultilineTextInput,
                t.field_description,
            );
            for label in [t.close, t.cancel, t.save] {
                ak_find(&update, egui::accesskit::Role::Button, label);
            }
            // Tab to the title field, then Escape closes the clean editor and
            // returns focus to the edited book card.
            let mut focused_title = false;
            for _ in 0..12 {
                let mut last = None;
                for pressed in [true, false] {
                    let (cmd, next) = run_shelf_frame_scaled(
                        &ctx,
                        &mut shelf,
                        &entries,
                        &library,
                        lang,
                        false,
                        &mut cover,
                        360.0,
                        420.0,
                        1.0,
                        vec![key_event(egui::Key::Tab, egui::Modifiers::NONE, pressed)],
                    );
                    assert!(cmd.is_none());
                    last = next;
                }
                if last.as_ref().and_then(ak_focus_name).as_deref() == Some(t.field_title) {
                    focused_title = true;
                    break;
                }
            }
            assert!(focused_title, "{lang:?}: editor title reachable by Tab");
            for pressed in [true, false] {
                let (cmd, _) = run_shelf_frame_scaled(
                    &ctx,
                    &mut shelf,
                    &entries,
                    &library,
                    lang,
                    false,
                    &mut cover,
                    360.0,
                    420.0,
                    1.0,
                    vec![key_event(egui::Key::Escape, egui::Modifiers::NONE, pressed)],
                );
                assert!(cmd.is_none());
            }
            assert!(!shelf.editing(), "{lang:?}: Escape closes clean editor");
            let mut restored = None;
            for _ in 0..8 {
                let (_, update) = run_shelf_frame_scaled(
                    &ctx,
                    &mut shelf,
                    &entries,
                    &library,
                    lang,
                    false,
                    &mut cover,
                    360.0,
                    420.0,
                    1.0,
                    vec![],
                );
                restored = update.as_ref().and_then(ak_focus_name);
                if restored.as_deref() == Some(card_label.as_str()) {
                    break;
                }
            }
            assert_eq!(
                restored.as_deref(),
                Some(card_label.as_str()),
                "{lang:?}: editor Escape returns card focus"
            );
        }
    }
}
