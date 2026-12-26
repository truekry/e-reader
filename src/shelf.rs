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
    Import,
    Open(String),
    Delete(String),
    /// Load the book into the editor; the host answers with [`Shelf::set_draft`].
    Edit(String),
    Save(Entry),
    /// Export a book; `bool` is `true` for the original EPUB, `false` for the edited one.
    Export(String, bool),
    Settings,
}

/// Shelf UI state. Kept by the host for the lifetime of the library screen.
pub struct Shelf {
    query: String,
    sort: SortKey,
    details: Option<String>,
    confirm_delete: bool,
    working: Option<Entry>,
    baseline: Option<Entry>,
    saving: bool,
    confirm_discard: bool,
    close_after_discard: bool,
    covers: CoverCache,
    order: Vec<usize>,
    cached: Option<(String, SortKey, usize)>,
}

impl Default for Shelf {
    fn default() -> Self {
        Self {
            query: String::new(),
            sort: SortKey::Title,
            details: None,
            confirm_delete: false,
            working: None,
            baseline: None,
            saving: false,
            confirm_discard: false,
            close_after_discard: false,
            covers: HashMap::new(),
            order: Vec::new(),
            cached: None,
        }
    }
}

impl Shelf {
    pub fn invalidate(&mut self) {
        self.cached = None;
        self.covers.clear();
    }

    /// Draw the whole library screen. `ui` must be the full root area; the shelf
    /// provides its own central panel and dialogs. `cover_width` is the cover
    /// width in logical pixels from the preferences (clamped to
    /// `COVER_WIDTH_MIN..=COVER_WIDTH_MAX` for display only).
    pub fn show(
        &mut self,
        ui: &mut Ui,
        entries: &[Entry],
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

            if !self
                .cached
                .as_ref()
                .is_some_and(|(q, s, n)| q == &self.query && *s == self.sort && *n == entries.len())
            {
                self.order = sorted_indices(entries, &self.query, self.sort);
                self.cached = Some((self.query.clone(), self.sort, entries.len()));
            }
            let visible = &self.order;
            if entries.is_empty() {
                self.covers.clear();
                empty_state(ui, t, busy, &mut cmd);
            } else if visible.is_empty() {
                no_match_state(ui, t, &mut self.query);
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
                                        .interact(
                                            cell,
                                            Id::unique(("shelf-card", entry.id.as_str())),
                                            Sense::click(),
                                        )
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .on_hover_text(t.card_hint);
                                    resp.widget_info(|| {
                                        WidgetInfo::labeled(
                                            egui::Role::Button,
                                            true,
                                            format!(
                                                "{} — {}",
                                                display_title(entry, t),
                                                display_author(entry, t)
                                            ),
                                        )
                                    });
                                    let hover = ctx.animate_bool_with_time(
                                        resp.id.with("hover"),
                                        resp.hovered() || resp.has_focus(),
                                        0.16,
                                    );
                                    let tex = cover_texture(ui.ctx(), covers, entry);
                                    paint_card(ui, cell, entry, t, tex, hover, resp.has_focus());
                                    #[cfg(test)]
                                    record_test_card(&entry.id, cell);
                                    if !busy {
                                        if resp.clicked() {
                                            cmd = Some(Command::Open(entry.id.clone()));
                                        }
                                        let mut action = None;
                                        resp.context_menu(|ui| {
                                            action = context_menu_ui(ui, entry, t);
                                        });
                                        if let Some(action) = action {
                                            apply_menu_action(
                                                action,
                                                &entry.id,
                                                &mut cmd,
                                                details,
                                                confirm_delete,
                                            );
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
                let width = (ctx.content_rect().width() - 56.0).clamp(300.0, 580.0);
                let covers = &mut self.covers;
                let confirm_delete = &mut self.confirm_delete;
                let mut close = false;
                let mut dcmd: Option<Command> = None;
                let modal = Modal::new(Id::unique("shelf-details")).show(&ctx, |ui| {
                    ui.set_width(width);
                    let (c, cc) = ScrollArea::vertical()
                        .id_salt("detail-body")
                        .max_height(ctx.content_rect().height() - 48.)
                        .show(ui, |ui| {
                            details_ui(ui, entry, t, lang, busy, covers, confirm_delete)
                        })
                        .inner;
                    close = c;
                    dcmd = cc;
                });
                if let Some(c) = dcmd {
                    cmd = Some(c);
                }
                if close || modal.should_close() {
                    self.details = None;
                    self.confirm_delete = false;
                }
            } else {
                self.details = None;
                self.confirm_delete = false;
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
                    if close_app {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                } else if keep || esc {
                    self.confirm_discard = false;
                    self.close_after_discard = false;
                }
            }
        }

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

// ---------------------------------------------------------------------------
// Layout constants and metrics

const GAP: f32 = 20.0;
const COVER_RATIO: f32 = 1.5;
/// Height below the cover: lift headroom, title (up to two rows) and author.
const TEXT_H: f32 = 78.0;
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
    Author,
    Words,
    Newest,
    Oldest,
    LastRead,
}

impl SortKey {
    const ALL: [Self; 6] = [
        Self::Title,
        Self::Author,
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

#[cfg(test)]
fn filtered_sorted<'a>(entries: &'a [Entry], query: &str, sort: SortKey) -> Vec<&'a Entry> {
    sorted_indices(entries, query, sort)
        .into_iter()
        .map(|i| &entries[i])
        .collect()
}

fn sorted_indices(entries: &[Entry], query: &str, sort: SortKey) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    let mut out: Vec<usize> = (0..entries.len())
        .filter(|&i| {
            let e = &entries[i];
            q.is_empty()
                || e.title.to_lowercase().contains(&q)
                || e.author.to_lowercase().contains(&q)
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
            SortKey::Author => author_key(a).cmp(&author_key(b)).then_with(tie),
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

/// Paint a cover into `rect`: the decoded thumbnail when available, otherwise a
/// deterministic typographic cover built from the egui visuals and fonts.
/// `hover` (0..=1) deepens the shadow and adds a restrained accent edge.
fn paint_cover(ui: &Ui, rect: Rect, entry: &Entry, tex: Option<&TextureHandle>, t: &T, hover: f32) {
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

fn paint_card(
    ui: &Ui,
    cell: Rect,
    entry: &Entry,
    t: &T,
    tex: Option<&TextureHandle>,
    hover: f32,
    focused: bool,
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
    paint_cover(ui, cover_rect, entry, tex, t, hover);

    let tp = ui.painter_at(cell);
    let title_size = (card_w * 0.084).clamp(12.5, 16.0);
    let author_size = (card_w * 0.068).clamp(11.0, 13.5);
    let title_color = v.strong_text_color();
    let author_color = v.weak_text_color();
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
    tp.galley(pos2(text_x, author_y), author, author_color);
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
    let narrow = ui.available_width() < 560.;
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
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
            let settings = if narrow {
                let resp = ui
                    .add(egui::Button::new("").min_size(vec2(32.0, 32.0)))
                    .on_hover_text(t.settings);
                resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, t.settings));
                paint_icon(ui.painter(), resp.rect, Icon::Gear, v.text_color());
                resp
            } else {
                ui.button(t.settings).on_hover_text(t.settings)
            };
            if settings.clicked() {
                *cmd = Some(Command::Settings);
            }
            if entries.is_empty() {
                return;
            }
            if busy {
                ui.label("…");
            }
            let _ = ui.add_enabled_ui(!busy, |ui| {
                if primary_button(ui, if narrow { "+" } else { t.import })
                    .on_hover_text(t.import)
                    .clicked()
                {
                    *cmd = Some(Command::Import);
                }
            });
        });
    });

    ui.add_space(16.0);
    if entries.is_empty() {
        return;
    }
    toolbar(ui, &mut shelf.query, &mut shelf.sort, t, &v);
}

fn toolbar(ui: &mut Ui, query: &mut String, sort: &mut SortKey, t: &T, v: &egui::Visuals) {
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

            if avail - reserve >= 180.0 {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let search_w = (avail - reserve).max(160.0);
                    search_field(ui, query, search_w, t, v);
                    if !query.is_empty() && clear_search_button(ui, t, v) {
                        query.clear();
                    }
                    sort_control(ui, sort, t, v, show_sort_label);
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
        });
    ui.add_space(18.0);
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
    let resp = ui.add(
        TextEdit::singleline(query)
            .frame(frame)
            .hint_text(t.search_hint)
            .text_color(v.text_color())
            .desired_width(width.max(48.0)),
    );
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
        egui::ComboBox::from_id_salt("shelf-sort")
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
    });
}

fn sort_label(key: SortKey, t: &T) -> &'static str {
    match key {
        SortKey::Title => t.sort_title,
        SortKey::Author => t.sort_author,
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

fn no_match_state(ui: &mut Ui, t: &T, query: &mut String) {
    let v = ui.visuals().clone();
    ui.add_space((ui.available_height() * 0.18).clamp(24.0, 140.0));
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new(t.no_match)
                .size(17.0)
                .strong()
                .color(v.strong_text_color()),
        );
        ui.add_space(10.0);
        if ui.button(t.clear_search).clicked() {
            query.clear();
        }
    });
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

fn context_menu_ui(ui: &mut Ui, entry: &Entry, t: &T) -> Option<MenuAction> {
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
    if menu_button(ui, t.read, MenuAction::Read, &v, true, false).clicked() {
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

fn details_ui(
    ui: &mut Ui,
    entry: &Entry,
    t: &T,
    lang: Language,
    busy: bool,
    covers: &mut CoverCache,
    confirm_delete: &mut bool,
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
            if ui.button("×").on_hover_text(t.close).clicked() {
                close = true;
            }
        });
    });
    ui.add_space(10.0);

    ui.horizontal(|ui| {
        let (crect, _) = ui.allocate_exact_size(vec2(132.0, 198.0), Sense::hover());
        let tex = cover_texture(ui.ctx(), covers, entry);
        paint_cover(ui, crect, entry, tex, t, 0.0);
        ui.add_space(8.0);
        let info_w = (ui.available_width() - 2.0).max(120.0);
        ui.vertical(|ui| {
            ui.set_max_width(info_w);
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
            egui::Grid::new("shelf-details-meta")
                .num_columns(2)
                .spacing([14.0, 5.0])
                .show(ui, |ui| {
                    meta_row(ui, &v, t.format, &entry.format.to_uppercase());
                    meta_row(ui, &v, t.words, &format_words(lang, entry.words));
                    meta_row(ui, &v, t.added, &format_date(lang, entry.added));
                    let last = if entry.last_read <= 0 {
                        t.never_read.to_owned()
                    } else {
                        format_date(lang, entry.last_read)
                    };
                    meta_row(ui, &v, t.last_read, &last);
                });
        });
    });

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

// ---------------------------------------------------------------------------
// Editor dialog

#[derive(Default)]
struct EditorOut {
    close: bool,
    save: bool,
}

fn field_label(ui: &mut Ui, v: &egui::Visuals, text: &str) {
    ui.label(
        RichText::new(text)
            .size(12.0)
            .strong()
            .color(v.weak_text_color()),
    );
    ui.add_space(2.0);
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
            if ui.button("×").on_hover_text(t.close).clicked() {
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
            field_label(ui, &v, t.field_title);
            ui.add(
                TextEdit::singleline(&mut w.title)
                    .desired_width(f32::INFINITY)
                    .hint_text(t.field_title),
            );
            ui.add_space(10.0);

            field_label(ui, &v, t.field_author);
            ui.add(
                TextEdit::singleline(&mut w.author)
                    .desired_width(f32::INFINITY)
                    .hint_text(t.field_author),
            );
            ui.add_space(10.0);

            field_label(ui, &v, t.field_description);
            ui.add(
                TextEdit::multiline(&mut w.description)
                    .desired_width(f32::INFINITY)
                    .desired_rows(6)
                    .hint_text(t.no_description),
            );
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
    sort_author: &'static str,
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
    card_hint: "Click to read · Right-click for more",
    sort_title: "Title",
    sort_author: "Author",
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
};

static DE: T = T {
    library: "Bibliothek",
    import: "Buch importieren",
    settings: "Einstellungen",
    search_hint: "Titel oder Autor suchen…",
    sort_by: "Sortieren nach",
    card_hint: "Klicken zum Lesen · Rechtsklick für mehr",
    sort_title: "Titel",
    sort_author: "Autor",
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
};

static FR: T = T {
    library: "Bibliothèque",
    import: "Importer un livre",
    settings: "Paramètres",
    search_hint: "Rechercher un titre ou un auteur…",
    sort_by: "Trier par",
    card_hint: "Cliquer pour lire · Clic droit pour plus d'options",
    sort_title: "Titre",
    sort_author: "Auteur",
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
};

static ES: T = T {
    library: "Biblioteca",
    import: "Importar libro",
    settings: "Ajustes",
    search_hint: "Buscar título o autor…",
    sort_by: "Ordenar por",
    card_hint: "Clic para leer · Clic derecho para más opciones",
    sort_title: "Título",
    sort_author: "Autor",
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
};

// ---------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;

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

        let by_author = filtered_sorted(&entries, "", SortKey::Author);
        assert_eq!(ids(&by_author), ["a", "b", "c"], "blank author sorts last");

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
                t.sort_author,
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

    fn run_shelf(
        ctx: &egui::Context,
        shelf: &mut Shelf,
        entries: &[Entry],
        lang: Language,
        busy: bool,
        cover: &mut f32,
        events: Vec<egui::Event>,
    ) -> Option<Command> {
        let mut out = None;
        ctx.run_ui(raw_input(events), |ui| {
            out = shelf.show(ui, entries, lang, busy, *cover);
        })
        .drop_without_applying_deltas();
        out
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
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 800.0))),
            events,
            ..Default::default()
        };
        let mut out = None;
        let output = ctx.run_ui(input, |ui| {
            out = shelf.show(ui, entries, lang, false, *cover);
        });
        let update = output.platform_output.accesskit_update.clone();
        output.drop_without_applying_deltas();
        (out, update)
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

        // Wide shelf keeps its visible text label.
        let (cmd, update) = run_shelf_frame(
            &ctx,
            &mut shelf,
            &entries,
            Language::En,
            &mut cover,
            800.0,
            vec![],
        );
        assert!(cmd.is_none());
        let rect = button_rect(&update, "Settings");
        assert!(rect.width() > 60.0, "wide shelf uses the text button");
    }
}
