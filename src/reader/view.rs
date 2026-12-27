//! Reading surface: block layout, virtualization, images, links and anchoring.
//!
//! Layout is computed for a given typography/column key and cached. Only blocks
//! intersecting the viewport (plus overscan) are painted and interacted with.
//! Before a layout change the first visible text position is captured and the
//! reflowed layout is scrolled so that the line containing that offset is at
//! the top of the viewport.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::epaint::text::VariationCoords;
use eframe::egui::text::LayoutJob;
use eframe::egui::{
    self, Color32, CursorIcon, FontId, Galley, Pos2, Rect, Sense, Stroke, TextFormat,
    TextureHandle, TextureOptions, Ui, Vec2,
};

use crate::model::{
    LanguagePref, Preferences, ReaderError, ReadingMode, ReadingPosition, ShortcutCommand, Target,
    ThemeMode,
};
use crate::platform::{shortcuts, Palette};
use crate::tts::sentence::{
    block_sentences, is_speakable, sentence_index_at, sentence_ranges, Pause, Sentence,
};

use super::fonts;
use super::image::decode_image_limited;
use super::parse::{normalize_runs, NormalizedRun, NormalizedText};
use super::{Anchor, Block, BlockKind, LinkTarget, ParsedChapter};

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

pub type ImagePayload = HashMap<String, Result<Vec<u8>, ReaderError>>;

/// Where a freshly loaded chapter should start.
#[derive(Clone, Debug, PartialEq)]
pub enum StartPosition {
    ChapterStart,
    /// Chapter fraction `0.0..=1.0` (1.0 = chapter end).
    Fraction(f32),
    Saved {
        block: usize,
        char_offset: usize,
    },
    Target {
        fragment: Option<String>,
    },
}

/// Which boundary a chapter turn crosses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChapterStep {
    /// Previous chapter, landed at its end (`StartPosition::Fraction(1.0)`).
    Previous,
    /// Next chapter, landed at its start (`StartPosition::ChapterStart`).
    Next,
}

#[derive(Clone, Debug, Default)]
pub struct ReaderOutput {
    pub link_clicked: Option<Target>,
    pub prev_clicked: bool,
    pub next_clicked: bool,
    pub auto_scroll_finished: bool,
    /// True for one frame when a requested fragment was not found.
    pub anchor_missing: bool,
    /// True for one frame when a saved position was invalid.
    pub position_reset: bool,
}

/// Localized labels the reader needs for its chapter-end controls.
#[derive(Clone, Debug)]
pub struct ReaderTexts {
    pub next_chapter: String,
    pub prev_chapter: String,
    pub end_of_book: String,
    pub image_unavailable: String,
}

// ---------------------------------------------------------------------------
// Layout data
// ---------------------------------------------------------------------------

#[derive(Clone, PartialEq, Eq)]
struct LayoutKey {
    /// Generation of the installed reading font (system font / embedded fallback).
    font_generation: u64,
    font_size: u32,
    line_height: u32,
    col_width: u32,
    img_max_h: u32,
    theme: ThemeMode,
    language: LanguagePref,
    reading_mode: ReadingMode,
    justify: bool,
    hyphenation: bool,
    paragraph_spacing: u32,
    letter_spacing: u32,
    reader_bg: [u8; 3],
    reader_text: [u8; 3],
    reader_link: [u8; 3],
    reader_muted: [u8; 3],
}

impl LayoutKey {
    fn new(prefs: &Preferences, geom: &Geometry, palette: &Palette) -> Self {
        Self {
            font_generation: fonts::generation(),
            font_size: prefs.font_size.clamp(1.0, 200.0).to_bits(),
            line_height: prefs.line_height.clamp(0.5, 4.0).to_bits(),
            col_width: geom.col_width.to_bits(),
            img_max_h: geom.img_max_h.round().max(1.0) as u32,
            theme: palette.mode,
            language: prefs.language,
            reading_mode: prefs.reading_mode,
            justify: prefs.justify,
            hyphenation: prefs.hyphenation,
            paragraph_spacing: prefs.paragraph_spacing.clamp(0.5, 2.5).to_bits(),
            letter_spacing: prefs.letter_spacing.clamp(0.0, 4.0).to_bits(),
            reader_bg: [palette.bg.r(), palette.bg.g(), palette.bg.b()],
            reader_text: [palette.text.r(), palette.text.g(), palette.text.b()],
            reader_link: [palette.link.r(), palette.link.g(), palette.link.b()],
            reader_muted: [palette.muted.r(), palette.muted.g(), palette.muted.b()],
        }
    }
}

/// Column geometry derived from the available reading area.
struct Geometry {
    col_width: f32,
    img_max_h: f32,
}

impl Geometry {
    fn compute(prefs: &Preferences, reading_width: f32, reading_height: f32) -> Self {
        let reading_width = reading_width.max(1.0);
        let reading_height = reading_height.max(1.0);
        // Reduce the inner margin on narrow windows (never negative).
        let margin = prefs
            .margin
            .clamp(0.0, 512.0)
            .min(((reading_width - 300.0).max(4.0)) / 2.0)
            .max(0.0);
        let col_width = prefs
            .max_column_width
            .clamp(1.0, 10_000.0)
            .min((reading_width - 2.0 * margin).max(1.0))
            .max(1.0);
        Self {
            col_width,
            img_max_h: (reading_height * 0.8).max(1.0),
        }
    }
}

enum ImageSlot {
    Ready {
        texture: TextureHandle,
        width: u32,
        height: u32,
    },
    Failed,
}

struct LinkSpan {
    target: LinkTarget,
    /// Character range in the block's layout text (1:1 with `plain_text`).
    start: usize,
    end: usize,
}

struct LaidImage {
    texture_id: egui::TextureId,
    /// Display rect relative to (column left, block top).
    rect: Rect,
}

struct LaidBlock {
    /// Top of the block box in content coordinates (0 = top of the article).
    y: f32,
    height: f32,
    /// Box left and width relative to the column left.
    x: f32,
    width: f32,
    /// Galley origin relative to (column left, block top).
    text_x: f32,
    text_y: f32,
    galley: Option<Arc<Galley>>,
    /// Character count of the block's plain text; 0 for image blocks (their
    /// fallback galley is not part of `plain_text`).
    text_len: usize,
    /// Plain block text without synthetic hyphenation; used for accessibility.
    text: String,
    image: Option<LaidImage>,
    /// Accessible label (alt text or localized fallback) of an image block.
    alt: Option<String>,
    marker: Option<(Arc<Galley>, Vec2)>,
    links: Vec<LinkSpan>,
    quote: bool,
    /// Plain-text to layout-text mapping when hyphenation added characters.
    offsets: Option<BlockOffsets>,
}

impl LaidBlock {
    fn end_y(&self) -> f32 {
        self.y + self.height
    }

    /// Plain-text character offset of a layout-text offset.
    fn plain_offset(&self, layout: usize) -> usize {
        match &self.offsets {
            Some(offsets) => offsets.plain_at(layout),
            None => layout.min(self.text_len),
        }
    }

    /// Layout-text range for a plain-text range.
    fn layout_range(&self, start: usize, end: usize) -> (usize, usize) {
        match &self.offsets {
            Some(offsets) => (offsets.layout_start(start), offsets.layout_start(end)),
            None => (start, end),
        }
    }

    /// Plain link text for a layout-text span, without synthetic hyphens.
    fn link_label(&self, span: &LinkSpan) -> String {
        let (start, end) = match &self.offsets {
            Some(offsets) if span.start < span.end => match (
                offsets.layout_to_plain.get(span.start),
                offsets.layout_to_plain.get(span.end - 1),
            ) {
                (Some(&lo), Some(&hi)) => (lo, hi + 1),
                _ => (span.start, span.end),
            },
            _ => (span.start, span.end),
        };
        self.text
            .chars()
            .skip(start)
            .take(end.saturating_sub(start))
            .collect::<String>()
            .trim()
            .to_owned()
    }
}

struct LinkHit {
    /// Rect relative to (column left, content top).
    rect: Rect,
    target: LinkTarget,
    span_index: usize,
    row_index: usize,
}

struct ChapterLayout {
    blocks: Vec<LaidBlock>,
    col_width: f32,
    total_height: f32,
}

fn first_text_offset(row: &egui::epaint::text::Row, row_start: usize) -> usize {
    match row.glyphs.iter().position(|g| !g.chr.is_whitespace()) {
        Some(i) => row_start + i,
        None => row_start,
    }
}

fn row_char_count(row: &egui::epaint::text::PlacedRow) -> usize {
    row.glyphs.len() + usize::from(row.ends_with_newline)
}

impl ChapterLayout {
    /// First visible text location `(block, char_offset)` for a viewport with
    /// its top at `scroll`. Falls back to the last text row above (or the
    /// first one below) when no text line intersects the viewport.
    fn position_at(&self, scroll: f32, viewport_h: f32) -> Option<(usize, usize)> {
        let eps = 0.5;
        let view_top = scroll;
        let view_bottom = scroll + viewport_h.max(1.0);
        let mut last_above: Option<(usize, usize)> = None;
        let start_idx = self
            .blocks
            .partition_point(|b| b.end_y() <= view_top - 1.0)
            .saturating_sub(1);

        'blocks: for (bi, block) in self.blocks.iter().enumerate().skip(start_idx) {
            if block.y >= view_bottom {
                break;
            }
            if block.text_len == 0 {
                continue;
            }
            let Some(galley) = &block.galley else {
                continue;
            };
            let mut row_start = 0usize;
            for row in &galley.rows {
                let count = row_char_count(row);
                let row_top = block.y + block.text_y + row.pos.y;
                let row_bottom = row_top + row.size.y;
                let offset = block.plain_offset(first_text_offset(row, row_start));
                if row_bottom <= view_top + eps {
                    last_above = Some((bi, offset));
                    row_start += count;
                    continue;
                }
                if row_top >= view_bottom - eps {
                    break 'blocks;
                }
                return Some((bi, offset));
            }
        }

        if let Some(pos) = last_above {
            return Some(pos);
        }
        if let Some(pos) = self.first_row_from(start_idx) {
            return Some(pos);
        }
        self.last_row_position()
    }

    fn first_row_from(&self, from: usize) -> Option<(usize, usize)> {
        for (bi, block) in self.blocks.iter().enumerate().skip(from) {
            if block.text_len == 0 {
                continue;
            }
            if let Some(galley) = &block.galley {
                if let Some(row) = galley.rows.first() {
                    return Some((bi, block.plain_offset(first_text_offset(row, 0))));
                }
            }
        }
        None
    }

    fn last_row_position(&self) -> Option<(usize, usize)> {
        for (bi, block) in self.blocks.iter().enumerate().rev() {
            if block.text_len == 0 {
                continue;
            }
            if let Some(galley) = &block.galley {
                if let Some((ri, row)) = galley.rows.iter().enumerate().next_back() {
                    let mut start = 0usize;
                    for prev in galley.rows.iter().take(ri) {
                        start += row_char_count(prev);
                    }
                    return Some((bi, block.plain_offset(first_text_offset(row, start))));
                }
            }
        }
        None
    }

    /// Vertical extent `(top, bottom)` of the rows covering the text character
    /// range `[start, end)` of `block`, in content coordinates.
    fn range_y(&self, block: usize, start: usize, end: usize) -> Option<(f32, f32)> {
        let b = self.blocks.get(block)?;
        if b.text_len == 0 || start >= end {
            return None;
        }
        let (start, end) = b.layout_range(start, end);
        let galley = b.galley.as_ref()?;
        let mut row_start = 0usize;
        let mut top: Option<f32> = None;
        let mut bottom = 0.0f32;
        for row in &galley.rows {
            let glyph_len = row.glyphs.len();
            let count = glyph_len + usize::from(row.ends_with_newline);
            let lo = start.max(row_start);
            let hi = end.min(row_start + glyph_len);
            if lo < hi {
                let row_top = b.y + b.text_y + row.pos.y;
                if top.is_none() {
                    top = Some(row_top);
                }
                bottom = row_top + row.size.y;
            }
            row_start += count;
        }
        top.map(|top| (top, bottom))
    }

    /// Content y so that the line containing `(block, char_offset)` is at the
    /// top of the viewport.
    fn scroll_for_offset(&self, block: usize, char_offset: usize) -> f32 {
        let Some(b) = self.blocks.get(block) else {
            return 0.0;
        };
        if b.text_len == 0 {
            return b.y;
        }
        let Some(galley) = &b.galley else {
            return b.y;
        };
        let char_offset = match &b.offsets {
            Some(offsets) => offsets.layout_start(char_offset),
            None => char_offset,
        };
        let mut start = 0usize;
        let mut last_top = b.y + b.text_y;
        for row in &galley.rows {
            let count = row_char_count(row);
            let top = b.y + b.text_y + row.pos.y;
            last_top = top;
            if char_offset < start + count {
                return top;
            }
            start += count;
        }
        last_top
    }

    fn scroll_for_block_top(&self, block: usize) -> f32 {
        self.blocks.get(block).map(|b| b.y).unwrap_or(0.0)
    }

    /// Content y offsets where pages start for a page height. Breaks only at
    /// row boundaries (or block edges for images), so no line is cut in half.
    fn page_starts(&self, page_h: f32) -> Vec<f32> {
        fn place(
            top: f32,
            bottom: f32,
            starts: &mut Vec<f32>,
            page_start: &mut f32,
            has_content: &mut bool,
            page_h: f32,
        ) {
            // Only start a new page when the current one already holds content;
            // a single oversized row or image gets a page of its own without a
            // blank page before it.
            if *has_content && bottom - *page_start > page_h && top > *page_start + 0.5 {
                starts.push(top);
                *page_start = top;
            }
            *has_content = true;
        }
        let page_h = page_h.max(1.0);
        let mut starts = vec![0.0_f32];
        let mut page_start = 0.0_f32;
        let mut has_content = false;
        for block in &self.blocks {
            let mut used_rows = false;
            if block.text_len > 0 {
                if let Some(galley) = &block.galley {
                    if !galley.rows.is_empty() {
                        used_rows = true;
                        for row in &galley.rows {
                            let top = block.y + block.text_y + row.pos.y;
                            let bottom = top + row.size.y;
                            place(
                                top,
                                bottom,
                                &mut starts,
                                &mut page_start,
                                &mut has_content,
                                page_h,
                            );
                        }
                    }
                }
            }
            if !used_rows {
                place(
                    block.y,
                    block.end_y(),
                    &mut starts,
                    &mut page_start,
                    &mut has_content,
                    page_h,
                );
            }
        }
        starts
    }
}

/// Start of the page containing the content coordinate `y`.
fn page_snap(starts: &[f32], y: f32) -> f32 {
    if starts.is_empty() {
        return 0.0;
    }
    let idx = starts
        .partition_point(|&start| start <= y + 0.5)
        .saturating_sub(1);
    starts[idx]
}

fn paint_focus_ring(painter: &egui::Painter, rect: Rect, palette: &Palette) {
    if rect.width() > 0.5 && rect.height() > 0.5 {
        painter.rect_stroke(
            rect,
            2.0,
            Stroke::new(2.0, palette.accent),
            egui::StrokeKind::Inside,
        );
    }
}

/// Activate a focused link or image via keyboard without acting behind popups.
fn focus_activate(ui: &Ui, response: &egui::Response) -> bool {
    if !response.has_focus() || egui::Popup::is_any_open(ui.ctx()) {
        return false;
    }
    ui.input_mut(|i| {
        i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
            || i.consume_key(egui::Modifiers::NONE, egui::Key::Space)
    })
}

fn consume_plain_key(ui: &Ui, key: egui::Key) -> bool {
    ui.input_mut(|input| {
        let mut pressed = false;
        input.events.retain(|event| match event {
            egui::Event::Key {
                key: event_key,
                pressed: true,
                modifiers,
                ..
            } if *event_key == key
                && !modifiers.shift
                && !modifiers.alt
                && !modifiers.ctrl
                && !modifiers.command
                && !modifiers.mac_cmd =>
            {
                pressed = true;
                false
            }
            _ => true,
        });
        pressed
    })
}

fn emit_link(target: &LinkTarget, out: &mut ReaderOutput, footnote_click: &mut Option<Target>) {
    if out.link_clicked.is_some() || footnote_click.is_some() {
        return;
    }
    match target {
        LinkTarget::Footnote(target) => *footnote_click = Some(target.clone()),
        LinkTarget::Internal(target) => out.link_clicked = Some(target.clone()),
        LinkTarget::External(_) => {}
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectionKeyAction {
    Left { word: bool },
    Right { word: bool },
    Up,
    Down,
    BlockStart,
    BlockEnd,
    DocumentStart,
    DocumentEnd,
}

fn selection_key_action(key: egui::Key, modifiers: egui::Modifiers) -> Option<SelectionKeyAction> {
    if modifiers.alt || !modifiers.shift {
        return None;
    }
    let ctrl = modifiers.ctrl || modifiers.command;
    match (key, ctrl) {
        (egui::Key::ArrowLeft, false) => Some(SelectionKeyAction::Left { word: false }),
        (egui::Key::ArrowRight, false) => Some(SelectionKeyAction::Right { word: false }),
        (egui::Key::ArrowLeft, true) => Some(SelectionKeyAction::Left { word: true }),
        (egui::Key::ArrowRight, true) => Some(SelectionKeyAction::Right { word: true }),
        (egui::Key::ArrowUp, false) => Some(SelectionKeyAction::Up),
        (egui::Key::ArrowDown, false) => Some(SelectionKeyAction::Down),
        (egui::Key::Home, false) => Some(SelectionKeyAction::BlockStart),
        (egui::Key::End, false) => Some(SelectionKeyAction::BlockEnd),
        (egui::Key::Home, true) => Some(SelectionKeyAction::DocumentStart),
        (egui::Key::End, true) => Some(SelectionKeyAction::DocumentEnd),
        _ => None,
    }
}

fn grapheme_boundaries(text: &str) -> Vec<usize> {
    use unicode_segmentation::UnicodeSegmentation;
    let mut out = vec![0usize];
    let mut chars = 0usize;
    for grapheme in text.graphemes(true) {
        chars += grapheme.chars().count();
        out.push(chars);
    }
    out
}

fn grapheme_prev(text: &str, offset: usize) -> usize {
    let boundaries = grapheme_boundaries(text);
    let idx = boundaries.partition_point(|&boundary| boundary < offset);
    if idx == 0 {
        0
    } else {
        boundaries[idx - 1]
    }
}

fn grapheme_next(text: &str, offset: usize) -> usize {
    let boundaries = grapheme_boundaries(text);
    let idx = boundaries.partition_point(|&boundary| boundary <= offset);
    boundaries
        .get(idx)
        .copied()
        .unwrap_or_else(|| boundaries.last().copied().unwrap_or(0))
}

struct WordSegment {
    start: usize,
    end: usize,
    alnum: bool,
}

fn word_segments(text: &str) -> Vec<WordSegment> {
    use unicode_segmentation::UnicodeSegmentation;
    let mut pos = 0usize;
    text.split_word_bounds()
        .map(|segment| {
            let start = pos;
            pos += segment.chars().count();
            WordSegment {
                start,
                end: pos,
                alnum: segment.chars().any(char::is_alphanumeric),
            }
        })
        .collect()
}

fn next_word_offset(text: &str, offset: usize) -> usize {
    let segments = word_segments(text);
    let len = text.chars().count();
    if offset >= len {
        return len;
    }
    let Some(idx) = segments
        .iter()
        .position(|segment| segment.start <= offset && offset < segment.end)
    else {
        return len;
    };
    segments[idx + 1..]
        .iter()
        .find(|segment| segment.alnum)
        .map_or(len, |segment| segment.start)
}

fn prev_word_offset(text: &str, offset: usize) -> usize {
    let len = text.chars().count();
    let offset = offset.min(len);
    if offset == 0 {
        return 0;
    }
    let segments = word_segments(text);
    let pos = offset - 1;
    let Some(idx) = segments
        .iter()
        .position(|segment| segment.start <= pos && pos < segment.end)
    else {
        return 0;
    };
    if segments[idx].alnum && offset > segments[idx].start && offset <= segments[idx].end {
        return segments[idx].start;
    }
    segments[..idx]
        .iter()
        .rev()
        .find(|segment| segment.alnum)
        .map_or(0, |segment| segment.start)
}

/// Row index, row y, row height and x offset (all in galley space) for a cursor.
fn block_row_at(block: &LaidBlock, char_offset: usize) -> Option<(usize, f32, f32, f32)> {
    let galley = block.galley.as_ref()?;
    if galley.rows.is_empty() {
        return None;
    }
    let layout_offset = match &block.offsets {
        Some(offsets) => offsets.layout_start(char_offset),
        None => char_offset.min(block.text_len),
    };
    let mut row_start = 0usize;
    for (ri, row) in galley.rows.iter().enumerate() {
        let glyphs = row.glyphs.len();
        let count = row_char_count(row);
        let at_row_end = layout_offset == row_start + glyphs
            && (row.ends_with_newline || ri + 1 == galley.rows.len());
        if layout_offset < row_start + glyphs || at_row_end {
            let idx = layout_offset.saturating_sub(row_start).min(glyphs);
            let x = if idx < glyphs {
                let glyph = &row.glyphs[idx];
                row.pos.x + glyph.pos.x
            } else if glyphs > 0 {
                let glyph = &row.glyphs[glyphs - 1];
                row.pos.x + glyph.pos.x + glyph.advance_width
            } else {
                row.pos.x
            };
            return Some((ri, row.pos.y, row.size.y, x));
        }
        row_start += count;
    }
    let row = galley.rows.last()?;
    let x = row.glyphs.last().map_or(row.pos.x, |glyph| {
        row.pos.x + glyph.pos.x + glyph.advance_width
    });
    Some((galley.rows.len() - 1, row.pos.y, row.size.y, x))
}

fn block_row_span(block: &LaidBlock, char_offset: usize) -> Option<(f32, f32)> {
    let (_, row_y, row_h, _) = block_row_at(block, char_offset)?;
    let top = block.y + block.text_y + row_y;
    Some((top, top + row_h))
}

/// Link hit rectangles of one block for rows intersecting the viewport.
fn block_link_rects(block: &LaidBlock, view_top: f32, view_bottom: f32) -> Vec<LinkHit> {
    let mut out = Vec::new();
    let Some(galley) = &block.galley else {
        return out;
    };
    if block.links.is_empty() {
        return out;
    }
    let mut row_start = 0usize;
    for (ri, row) in galley.rows.iter().enumerate() {
        let glyph_len = row.glyphs.len();
        let count = glyph_len + usize::from(row.ends_with_newline);
        let row_top = block.y + block.text_y + row.pos.y;
        let row_bottom = row_top + row.size.y;
        if row_bottom >= view_top && row_top <= view_bottom {
            for (si, span) in block.links.iter().enumerate() {
                let lo = span.start.max(row_start);
                let hi = span.end.min(row_start + glyph_len);
                if lo < hi {
                    let g0 = &row.glyphs[lo - row_start];
                    let g1 = &row.glyphs[hi - 1 - row_start];
                    let x0 = block.text_x + row.pos.x + g0.pos.x;
                    let x1 = block.text_x + row.pos.x + g1.pos.x + g1.advance_width;
                    let rect = Rect::from_min_max(
                        Pos2::new(x0, row_top),
                        Pos2::new(x1.max(x0 + 1.0), row_bottom),
                    );
                    out.push(LinkHit {
                        rect,
                        target: span.target.clone(),
                        span_index: si,
                        row_index: ri,
                    });
                }
            }
        }
        row_start += count;
    }
    out
}

/// One rectangle per layout row intersecting the text range `[start, end)` of
/// a block, relative to (column left, content top).
fn block_sentence_rects(
    block: &LaidBlock,
    start: usize,
    end: usize,
    view_top: f32,
    view_bottom: f32,
) -> Vec<Rect> {
    let mut out = Vec::new();
    if block.text_len == 0 || start >= end {
        return out;
    }
    let (start, end) = block.layout_range(start, end);
    let Some(galley) = &block.galley else {
        return out;
    };
    let mut row_start = 0usize;
    for row in &galley.rows {
        let glyph_len = row.glyphs.len();
        let count = glyph_len + usize::from(row.ends_with_newline);
        let row_top = block.y + block.text_y + row.pos.y;
        let row_bottom = row_top + row.size.y;
        if row_bottom >= view_top && row_top <= view_bottom {
            let lo = start.max(row_start);
            let hi = end.min(row_start + glyph_len);
            if lo < hi {
                let g0 = &row.glyphs[lo - row_start];
                let g1 = &row.glyphs[hi - 1 - row_start];
                let x0 = block.text_x + row.pos.x + g0.pos.x;
                let x1 = block.text_x + row.pos.x + g1.pos.x + g1.advance_width;
                out.push(Rect::from_min_max(
                    Pos2::new(x0, row_top),
                    Pos2::new(x1.max(x0 + 1.0), row_bottom),
                ));
            }
        }
        row_start += count;
    }
    out
}

// ---------------------------------------------------------------------------
// Layout helpers
// ---------------------------------------------------------------------------

struct TextSpec {
    size: f32,
    line_height: f32,
    force_bold: bool,
    justify: bool,
    letter_spacing: f32,
    hyphenation: bool,
}

/// Character-offset mapping for a block whose layout text contains synthetic
/// hyphens (and the line breaks that follow them). Without hyphenation the
/// layout text has exactly the plain text's character count and no map exists.
#[derive(Clone, Debug)]
struct BlockOffsets {
    /// `plain_to_layout[i]` = layout char index where plain char `i` starts.
    plain_to_layout: Vec<usize>,
    /// `layout_to_plain[j]` = plain char index (or boundary for synthetic chars).
    layout_to_plain: Vec<usize>,
}

impl BlockOffsets {
    fn layout_start(&self, plain: usize) -> usize {
        let last = self.plain_to_layout.len().saturating_sub(1);
        self.plain_to_layout
            .get(plain.min(last))
            .copied()
            .unwrap_or(0)
    }

    fn plain_at(&self, layout: usize) -> usize {
        let last = self.layout_to_plain.len().saturating_sub(1);
        self.layout_to_plain
            .get(layout.min(last))
            .copied()
            .unwrap_or(0)
    }
}

fn heading_scale(level: u8) -> f32 {
    match level {
        1 => 1.6,
        2 => 1.35,
        3 => 1.15,
        4 => 1.05,
        5 => 1.0,
        _ => 0.95,
    }
}

fn space_before(kind: BlockKind, body: f32) -> f32 {
    match kind {
        BlockKind::Heading(1) => body * 0.9,
        BlockKind::Heading(_) => body * 0.6,
        BlockKind::ListItem { depth, .. } if depth <= 1 => body * 0.15,
        BlockKind::Quote => body * 0.25,
        _ => 0.0,
    }
}

fn space_after(kind: BlockKind, body: f32) -> f32 {
    match kind {
        BlockKind::Heading(1) => body * 0.9,
        BlockKind::Heading(_) => body * 0.65,
        BlockKind::Paragraph => body * 0.8,
        BlockKind::ListItem { .. } => body * 0.35,
        BlockKind::Quote => body * 0.85,
        BlockKind::Image => body * 0.85,
    }
}

fn run_format(run: &NormalizedRun, spec: &TextSpec, palette: &Palette) -> TextFormat {
    let bold = run.bold || spec.force_bold;
    let family = fonts::reading_family(bold, run.italic);
    let (color, underline) = if run.link.is_some() {
        (palette.link, Stroke::new(1.5, palette.link))
    } else {
        (palette.text, Stroke::NONE)
    };
    let mut format = TextFormat {
        font_id: FontId::new(spec.size, family),
        color,
        line_height: Some(spec.size * spec.line_height),
        underline,
        extra_letter_spacing: spec.letter_spacing,
        // Fonts without an italic face get egui's synthetic slant instead.
        italics: run.italic && fonts::italic_synthetic(),
        ..Default::default()
    };
    if bold {
        // Variable system fonts without a separate bold face use their weight axis.
        format.coords = VariationCoords::new([(b"wght", 700.0)]);
    }
    format
}

fn layout_text(
    ctx: &egui::Context,
    block: &Block,
    palette: &Palette,
    spec: &TextSpec,
    wrap_width: f32,
) -> (Arc<Galley>, Vec<LinkSpan>, Option<BlockOffsets>) {
    let norm = normalize_runs(&block.runs);
    if spec.hyphenation {
        return layout_text_hyphenated(ctx, &norm, palette, spec, wrap_width);
    }
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width.max(1.0);
    job.break_on_newline = true;
    job.justify = spec.justify;
    let mut links: Vec<LinkSpan> = Vec::new();
    let mut char_pos = 0usize;

    for run in &norm.runs {
        let format = run_format(run, spec, palette);
        let count = run.text.chars().count();
        job.append(&run.text, 0.0, format);
        if let Some(target) = &run.link {
            if let Some(last) = links.last_mut() {
                if last.target == *target && last.end == char_pos {
                    last.end += count;
                    char_pos += count;
                    continue;
                }
            }
            links.push(LinkSpan {
                target: target.clone(),
                start: char_pos,
                end: char_pos + count,
            });
        }
        char_pos += count;
    }

    let galley = ctx.fonts_mut(|f| f.layout_job(job));
    (galley, links, None)
}

/// Layout text character with its run and plain-text offset.
#[derive(Clone, Copy)]
struct HyphenChar {
    ch: char,
    run: usize,
    plain: usize,
    /// Synthetic hyphen/line break inserted by hyphenation.
    synthetic: bool,
}

fn is_vowel(c: char) -> bool {
    matches!(
        c.to_lowercase().next(),
        Some(
            'a' | 'e'
                | 'i'
                | 'o'
                | 'u'
                | 'y'
                | 'ä'
                | 'ö'
                | 'ü'
                | 'é'
                | 'è'
                | 'ê'
                | 'à'
                | 'â'
                | 'î'
                | 'ô'
                | 'û'
                | 'á'
                | 'í'
                | 'ó'
                | 'ú'
                | 'ñ'
        )
    )
}

/// Conservative syllable-break positions (prefix lengths) for a word. This is
/// a heuristic for Latin scripts without language-specific hyphenation
/// dictionaries: it only splits between vowel and consonant groups of words
/// with at least five letters and never inside acronyms or numbers.
fn hyphen_points(word: &[HyphenChar]) -> Vec<usize> {
    let len = word.len();
    if len < 5 {
        return Vec::new();
    }
    let letters: Vec<char> = word.iter().map(|c| c.ch).collect();
    if !letters.iter().all(|c| c.is_alphabetic()) {
        return Vec::new();
    }
    if letters.iter().all(|c| c.is_uppercase()) {
        return Vec::new();
    }
    let mut points = Vec::new();
    let mut i = 0;
    while i < len {
        if !is_vowel(letters[i]) {
            i += 1;
            continue;
        }
        while i < len && is_vowel(letters[i]) {
            i += 1;
        }
        let cluster_start = i;
        while i < len && !is_vowel(letters[i]) {
            i += 1;
        }
        let cluster_end = i;
        if cluster_start == cluster_end || cluster_end >= len {
            continue;
        }
        let consonants = cluster_end - cluster_start;
        let pos = match consonants {
            // A single consonant starts the next syllable (le-sen).
            1 => cluster_start,
            // Two consonants split in the middle (Sil-ben, tren-nen).
            2 => cluster_end - 1,
            // Longer clusters start their last two consonants on the new line
            // (Silben-trennung).
            _ => cluster_end - 2,
        };
        if pos >= 2 && pos + 2 <= len {
            points.push(pos);
        }
    }
    points.sort_unstable();
    points.dedup();
    points
}

fn append_hyphen_chars(
    job: &mut LayoutJob,
    piece: &[HyphenChar],
    runs: &[NormalizedRun],
    palette: &Palette,
    spec: &TextSpec,
) {
    let mut i = 0;
    while i < piece.len() {
        let run_idx = piece[i].run;
        let mut text = String::new();
        while i < piece.len() && piece[i].run == run_idx {
            text.push(piece[i].ch);
            i += 1;
        }
        job.append(&text, 0.0, run_format(&runs[run_idx], spec, palette));
    }
}

fn measure_hyphen_chars(
    ctx: &egui::Context,
    piece: &[HyphenChar],
    runs: &[NormalizedRun],
    palette: &Palette,
    spec: &TextSpec,
    hyphen: bool,
    cache: &mut HashMap<(usize, String), f32>,
) -> f32 {
    if piece.is_empty() && !hyphen {
        return 0.0;
    }
    let uniform = !piece.is_empty() && piece.iter().all(|c| c.run == piece[0].run);
    if uniform {
        let mut text: String = piece.iter().map(|c| c.ch).collect();
        if hyphen {
            text.push('-');
        }
        let key = (piece[0].run, text);
        if let Some(&width) = cache.get(&key) {
            return width;
        }
        let width = measure_hyphen_job(ctx, piece, runs, palette, spec, hyphen);
        cache.insert(key, width);
        width
    } else {
        measure_hyphen_job(ctx, piece, runs, palette, spec, hyphen)
    }
}

fn measure_hyphen_job(
    ctx: &egui::Context,
    piece: &[HyphenChar],
    runs: &[NormalizedRun],
    palette: &Palette,
    spec: &TextSpec,
    hyphen: bool,
) -> f32 {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.break_on_newline = false;
    append_hyphen_chars(&mut job, piece, runs, palette, spec);
    if hyphen {
        let run_idx = piece.last().map_or(0, |c| c.run);
        job.append("-", 0.0, run_format(&runs[run_idx], spec, palette));
    }
    ctx.fonts_mut(|f| f.layout_job(job)).size().x
}

/// Find a hyphenated prefix of `piece` that fits in `avail`. Heuristic break
/// points are tried first; with `emergency` any position that leaves at least
/// two characters on both sides may be used.
#[allow(clippy::too_many_arguments)]
fn hyphen_fit(
    ctx: &egui::Context,
    piece: &[HyphenChar],
    runs: &[NormalizedRun],
    palette: &Palette,
    spec: &TextSpec,
    avail: f32,
    emergency: bool,
    cache: &mut HashMap<(usize, String), f32>,
) -> Option<(usize, f32)> {
    let points = hyphen_points(piece);
    for &b in points.iter().rev() {
        let width = measure_hyphen_chars(ctx, &piece[..b], runs, palette, spec, true, cache);
        if width <= avail {
            return Some((b, width));
        }
    }
    if emergency && piece.len() >= 4 {
        for b in (2..=piece.len() - 2).rev() {
            if points.contains(&b) {
                continue;
            }
            let width = measure_hyphen_chars(ctx, &piece[..b], runs, palette, spec, true, cache);
            if width <= avail {
                return Some((b, width));
            }
        }
    }
    None
}

/// Greedy line layout with hyphenation. Lines broken at spaces still let epaint
/// wrap naturally so full justification keeps working; only hyphenated breaks
/// insert a synthetic hyphen and a hard line break.
fn layout_text_hyphenated(
    ctx: &egui::Context,
    norm: &NormalizedText,
    palette: &Palette,
    spec: &TextSpec,
    wrap_width: f32,
) -> (Arc<Galley>, Vec<LinkSpan>, Option<BlockOffsets>) {
    let wrap = wrap_width.max(1.0);
    let eps = 0.5;
    let runs = &norm.runs;
    let mut source: Vec<HyphenChar> = Vec::new();
    for (run_idx, run) in runs.iter().enumerate() {
        for ch in run.text.chars() {
            let plain = source.len();
            source.push(HyphenChar {
                ch,
                run: run_idx,
                plain,
                synthetic: false,
            });
        }
    }
    let mut cache: HashMap<(usize, String), f32> = HashMap::new();
    let mut lines: Vec<Vec<HyphenChar>> = Vec::new();
    let mut current: Vec<HyphenChar> = Vec::new();
    let mut current_w = 0.0_f32;
    let mut pending_space: Option<HyphenChar> = None;
    let mut i = 0usize;

    while i < source.len() {
        let item = source[i];
        if item.ch == '\n' {
            current.push(item);
            lines.push(std::mem::take(&mut current));
            current_w = 0.0;
            pending_space = None;
            i += 1;
            continue;
        }
        if item.ch.is_whitespace() {
            pending_space = Some(item);
            i += 1;
            continue;
        }
        let start = i;
        while i < source.len() && !source[i].ch.is_whitespace() && source[i].ch != '\n' {
            i += 1;
        }
        let word = &source[start..i];
        let mut offset = 0usize;
        loop {
            let piece = &word[offset..];
            let space_w = if current.is_empty() {
                0.0
            } else {
                pending_space.map_or(0.0, |space| {
                    measure_hyphen_chars(ctx, &[space], runs, palette, spec, false, &mut cache)
                })
            };
            let avail = wrap - current_w - space_w - eps;
            let piece_w = measure_hyphen_chars(ctx, piece, runs, palette, spec, false, &mut cache);
            if piece_w <= avail {
                if let Some(space) = pending_space.take() {
                    if !current.is_empty() {
                        current.push(space);
                        current_w += space_w;
                    }
                }
                current.extend_from_slice(piece);
                current_w += piece_w;
                break;
            }
            let emergency = current.is_empty();
            if let Some((b, _prefix_w)) = hyphen_fit(
                ctx, piece, runs, palette, spec, avail, emergency, &mut cache,
            ) {
                if let Some(space) = pending_space.take() {
                    if !current.is_empty() {
                        current.push(space);
                    }
                }
                current.extend_from_slice(&piece[..b]);
                let next_plain = piece[b].plain;
                let run = piece[b - 1].run;
                current.push(HyphenChar {
                    ch: '-',
                    run,
                    plain: next_plain,
                    synthetic: true,
                });
                current.push(HyphenChar {
                    ch: '\n',
                    run,
                    plain: next_plain,
                    synthetic: true,
                });
                lines.push(std::mem::take(&mut current));
                current_w = 0.0;
                offset += b;
                continue;
            }
            if current.is_empty() {
                // Unbreakable word wider than the column: keep it whole.
                pending_space = None;
                current.extend_from_slice(piece);
                current_w = piece_w;
                break;
            }
            // Ordinary wrap at the pending space: keep the space so epaint
            // breaks and justifies the row itself.
            if let Some(space) = pending_space.take() {
                current.push(space);
            }
            lines.push(std::mem::take(&mut current));
            current_w = 0.0;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }

    let plain_len = source.len();
    let mut plain_to_layout = vec![0usize; plain_len + 1];
    let mut layout_to_plain: Vec<usize> = Vec::new();
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    job.break_on_newline = true;
    job.justify = spec.justify;
    let mut links: Vec<LinkSpan> = Vec::new();
    let mut layout_pos = 0usize;
    for line in &lines {
        let mut idx = 0;
        while idx < line.len() {
            let run_idx = line[idx].run;
            let mut text = String::new();
            while idx < line.len() && line[idx].run == run_idx {
                let hc = line[idx];
                if !hc.synthetic && hc.plain < plain_len {
                    plain_to_layout[hc.plain] = layout_pos;
                }
                layout_to_plain.push(hc.plain);
                if !hc.synthetic {
                    if let Some(target) = &runs[run_idx].link {
                        let merge = links
                            .last()
                            .is_some_and(|last| last.target == *target && last.end == layout_pos);
                        if merge {
                            if let Some(last) = links.last_mut() {
                                last.end += 1;
                            }
                        } else {
                            links.push(LinkSpan {
                                target: target.clone(),
                                start: layout_pos,
                                end: layout_pos + 1,
                            });
                        }
                    }
                }
                text.push(hc.ch);
                layout_pos += 1;
                idx += 1;
            }
            job.append(&text, 0.0, run_format(&runs[run_idx], spec, palette));
        }
    }
    plain_to_layout[plain_len] = layout_pos;
    let galley = ctx.fonts_mut(|f| f.layout_job(job));
    let offsets = if layout_pos != plain_len {
        Some(BlockOffsets {
            plain_to_layout,
            layout_to_plain,
        })
    } else {
        None
    };
    (galley, links, offsets)
}

fn layout_marker(
    ctx: &egui::Context,
    text: &str,
    palette: &Palette,
    body: f32,
    line_height: f32,
) -> Arc<Galley> {
    let format = TextFormat {
        font_id: FontId::new(body, fonts::reading_family(false, false)),
        color: palette.muted,
        line_height: Some(body * line_height),
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.append(text, 0.0, format);
    ctx.fonts_mut(|f| f.layout_job(job))
}

fn layout_fallback_text(
    ctx: &egui::Context,
    text: &str,
    palette: &Palette,
    body: f32,
    line_height: f32,
    wrap_width: f32,
) -> Arc<Galley> {
    let size = body * 0.9;
    let format = TextFormat {
        font_id: FontId::new(size, fonts::reading_family(false, true)),
        color: palette.muted,
        line_height: Some(size * line_height),
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width.max(40.0);
    job.append(text, 0.0, format);
    ctx.fonts_mut(|f| f.layout_job(job))
}

// ---------------------------------------------------------------------------
// ReaderView
// ---------------------------------------------------------------------------

enum PendingScroll {
    Top,
    Fraction(f32),
    Saved { block: usize, char_offset: usize },
    Anchor { block: usize, char_offset: usize },
}

/// Short ease-out animation for keyboard line/page scrolling.
struct SmoothScroll {
    start: f32,
    target: f32,
    elapsed: f32,
}

const SCROLL_ANIM_SECS: f32 = 0.12;
/// Ease frames are paced at ~30 Hz rather than the display refresh rate to keep
/// keyboard scrolling smooth without multiplying power draw.
const SCROLL_FRAME_DELAY: Duration = Duration::from_millis(28);
/// Start following earlier: scroll once the highlighted sentence reaches 60 %
/// of the viewport height instead of waiting until it nearly disappears.
const SPEECH_FOLLOW_TRIGGER: f32 = 0.60;
/// Place the highlighted sentence around the vertical 45 % mark after scrolling.
const SPEECH_FOLLOW_ANCHOR: f32 = 0.45;

impl SmoothScroll {
    fn new(start: f32, target: f32) -> Self {
        Self {
            start,
            target,
            elapsed: 0.0,
        }
    }

    /// Advance by `dt` seconds; returns the new position and whether it is done.
    fn advance(&mut self, dt: f32) -> (f32, bool) {
        self.elapsed += dt.max(0.0);
        let t = (self.elapsed / SCROLL_ANIM_SECS).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        (self.start + (self.target - self.start) * eased, t >= 1.0)
    }
}

/// Stateful reading surface.
pub struct ReaderView {
    /// Enlarged image overlay: texture and its painted (pre-zoom) size.
    pub(crate) zoom: Option<(egui::TextureId, Vec2)>,
    /// Footnote target clicked in the chapter, waiting for `take_footnote`.
    pub(crate) footnote: Option<Target>,
    /// Chapter boundary turn waiting for the coordinator.
    chapter_step: Option<ChapterStep>,
    /// Selected text range as `((first_block, start), (last_block, end))` in
    /// plain-text character offsets.
    pub(crate) selection: Option<((usize, usize), (usize, usize))>,
    /// Fixed anchor and moving end of a keyboard selection in plain-text offsets.
    keyboard_anchor: Option<(usize, usize)>,
    keyboard_active: Option<(usize, usize)>,
    /// Text anchor captured while a primary drag is held, so scrolling during
    /// the drag keeps the selection start on the original text.
    drag_anchor: Option<(usize, usize)>,
    /// Active search hit as `(block, start, end)` in plain-text character
    /// offsets; highlighted in addition to the spoken sentence.
    pub(crate) search_hit: Option<(usize, usize, usize)>,
    /// Screen rect of the visible highlighted search hit lines this frame.
    pub(crate) search_rect: Option<Rect>,
    /// Screen origin of the reading column used to map pointer positions.
    article_origin: Pos2,
    /// Screen rect and content origin of each visible page column (paged modes).
    paged_origins: Vec<(Rect, Pos2)>,
    loaded: bool,
    book_id: String,
    chapter_path: String,
    parsed: ParsedChapter,
    image_payloads: ImagePayload,
    images: HashMap<String, ImageSlot>,
    layout: Option<ChapterLayout>,
    layout_key: Option<LayoutKey>,
    scroll: f32,
    /// Keep the text target across reflows; a snapped page start loses the exact line.
    reflow_anchor: Option<(usize, usize)>,
    viewport_h: f32,
    /// Furthest reachable scroll offset of the current layout/mode.
    max_scroll: f32,
    scroll_anim: Option<SmoothScroll>,
    needs_start: bool,
    pending_start: PendingScroll,
    pending_anchor_missing: bool,
    pending_position_reset: bool,
    marked: Option<Sentence>,
    /// Follow the marked sentence until the user scrolls or playback stops.
    follow_speech: bool,
    /// Bring the marked sentence into view on the next rendered frame.
    reveal_marked: bool,
    /// A chapter turn was requested at a page/scroll end and is being loaded.
    turn_pending: bool,
}

/// Block text as spoken: explicit `<br>` breaks stay newlines.
fn speech_block_text(block: &Block) -> String {
    if block.runs.iter().any(|run| run.text.contains('\n')) {
        normalize_runs(&block.runs)
            .runs
            .into_iter()
            .map(|run| run.text)
            .collect()
    } else {
        block.plain_text.clone()
    }
}

impl Default for ReaderView {
    fn default() -> Self {
        Self::new()
    }
}

impl ReaderView {
    pub fn new() -> Self {
        Self {
            zoom: None,
            footnote: None,
            chapter_step: None,
            selection: None,
            keyboard_anchor: None,
            keyboard_active: None,
            drag_anchor: None,
            search_hit: None,
            search_rect: None,
            article_origin: Pos2::ZERO,
            paged_origins: Vec::new(),
            loaded: false,
            book_id: String::new(),
            chapter_path: String::new(),
            parsed: ParsedChapter::default(),
            image_payloads: HashMap::new(),
            images: HashMap::new(),
            layout: None,
            layout_key: None,
            scroll: 0.0,
            reflow_anchor: None,
            viewport_h: 0.0,
            max_scroll: 0.0,
            scroll_anim: None,
            needs_start: false,
            pending_start: PendingScroll::Top,
            pending_anchor_missing: false,
            pending_position_reset: false,
            marked: None,
            follow_speech: true,
            reveal_marked: false,
            turn_pending: false,
        }
    }

    pub(crate) fn parsed(&self) -> &ParsedChapter {
        &self.parsed
    }

    pub(crate) fn cursor_at(&self, pos: Pos2) -> Option<(usize, usize)> {
        let p = if let Some((_, origin)) = self
            .paged_origins
            .iter()
            .find(|(rect, _)| rect.contains(pos))
        {
            pos - *origin
        } else {
            pos - self.article_origin
        };
        let blocks = &self.layout.as_ref()?.blocks;
        let idx = blocks.partition_point(|b| b.end_y() < p.y);
        let i = (idx..blocks.len())
            .find(|&i| blocks[i].text_len > 0)
            .or_else(|| blocks.iter().rposition(|b| b.text_len > 0))?;
        let b = &blocks[i];
        let cursor = b
            .galley
            .as_ref()?
            .cursor_from_pos(p - egui::vec2(b.text_x, b.y + b.text_y));
        Some((i, b.plain_offset(cursor.index.0)))
    }

    pub(crate) fn select(&mut self, response: &egui::Response) {
        use unicode_segmentation::UnicodeSegmentation;
        if !response.ctx.input(|i| i.pointer.primary_down()) {
            self.drag_anchor = None;
        }
        let Some(pos) = response.interact_pointer_pos() else {
            return;
        };
        let Some((i, offset)) = self.cursor_at(pos) else {
            return;
        };
        if self.drag_anchor.is_none() && response.is_pointer_button_down_on() {
            self.drag_anchor = Some((i, offset));
        }
        let text = &self.parsed.blocks[i].plain_text;
        if response.triple_clicked() {
            self.selection = Some(((i, 0), (i, text.chars().count())));
            self.keyboard_anchor = None;
            self.keyboard_active = None;
            self.drag_anchor = None;
        } else if response.double_clicked() {
            let mut start = 0;
            for word in text.split_word_bounds() {
                let end = start + word.chars().count();
                if offset < end || (offset == end && word.chars().any(char::is_alphanumeric)) {
                    self.selection = Some(((i, start), (i, end)));
                    break;
                }
                start = end;
            }
            self.keyboard_anchor = None;
            self.keyboard_active = None;
            self.drag_anchor = None;
        } else if response.dragged_by(egui::PointerButton::Primary) {
            let from = self.drag_anchor.unwrap_or_else(|| {
                response
                    .ctx
                    .input(|i| i.pointer.press_origin())
                    .and_then(|p| self.cursor_at(p))
                    .unwrap_or((i, offset))
            });
            let to = (i, offset);
            self.selection = (from != to).then_some((from.min(to), from.max(to)));
            self.keyboard_anchor = None;
            self.keyboard_active = None;
        } else if response.clicked() {
            self.selection = None;
            self.keyboard_anchor = None;
            self.keyboard_active = None;
            self.drag_anchor = None;
        }
    }

    pub(crate) fn selected_text(&self) -> Option<String> {
        let ((first, start), (last, end)) = self.selection?;
        let mut parts = Vec::new();
        for i in first..=last {
            let text = &self.parsed.blocks.get(i)?.plain_text;
            let lo = if i == first { start } else { 0 };
            let hi = if i == last { end } else { usize::MAX };
            let part: String = text.chars().skip(lo).take(hi.saturating_sub(lo)).collect();
            if !part.is_empty() {
                parts.push(part);
            }
        }
        (!parts.is_empty()).then(|| parts.join("\n\n"))
    }

    /// Select the whole readable text of the current chapter (keyboard select all).
    pub(crate) fn select_all_text(&mut self) {
        let Some(first) = self
            .parsed
            .blocks
            .iter()
            .position(|b| b.kind != BlockKind::Image && !b.plain_text.is_empty())
        else {
            return;
        };
        let Some(last) = self
            .parsed
            .blocks
            .iter()
            .rposition(|b| b.kind != BlockKind::Image && !b.plain_text.is_empty())
        else {
            return;
        };
        let end = self.parsed.blocks[last].plain_text.chars().count();
        self.selection = Some(((first, 0), (last, end)));
        self.keyboard_anchor = Some((first, 0));
        self.keyboard_active = Some((last, end));
        self.drag_anchor = None;
    }

    fn readable_block(&self, index: usize) -> bool {
        self.parsed
            .blocks
            .get(index)
            .is_some_and(|block| block.kind != BlockKind::Image && !block.plain_text.is_empty())
    }

    fn next_readable_block(&self, start: usize) -> Option<usize> {
        (start..self.parsed.blocks.len()).find(|&index| self.readable_block(index))
    }

    fn prev_readable_block(&self, before: usize) -> Option<usize> {
        (0..before.min(self.parsed.blocks.len()))
            .rev()
            .find(|&index| self.readable_block(index))
    }

    fn last_readable_block(&self) -> Option<usize> {
        (0..self.parsed.blocks.len())
            .rev()
            .find(|&index| self.readable_block(index))
    }

    fn readable_position_valid(&self, (block, offset): (usize, usize)) -> bool {
        self.readable_block(block) && offset <= self.parsed.blocks[block].plain_text.chars().count()
    }

    pub(crate) fn keyboard_selection_ready(&self) -> bool {
        self.loaded && self.layout.is_some()
    }

    fn keyboard_endpoints(&self) -> Option<((usize, usize), (usize, usize))> {
        if let (Some(anchor), Some(active)) = (self.keyboard_anchor, self.keyboard_active) {
            let ordered = if anchor <= active {
                (anchor, active)
            } else {
                (active, anchor)
            };
            let expected_selection = (ordered.0 != ordered.1).then_some((ordered.0, ordered.1));
            if self.selection == expected_selection
                && self.readable_position_valid(anchor)
                && self.readable_position_valid(active)
            {
                return Some((anchor, active));
            }
        }
        if let Some((first, last)) = self.selection {
            if self.readable_position_valid(first) && self.readable_position_valid(last) {
                return Some((first, last));
            }
        }
        let pos = self.current_text()?;
        self.readable_position_valid(pos).then_some((pos, pos))
    }

    fn move_selection_horizontal(
        &self,
        (block_index, offset): (usize, usize),
        forward: bool,
        word: bool,
    ) -> (usize, usize) {
        let Some(block) = self.parsed.blocks.get(block_index) else {
            return (block_index, offset);
        };
        let text = &block.plain_text;
        let len = text.chars().count();
        let offset = offset.min(len);
        if forward {
            let next = if word {
                next_word_offset(text, offset)
            } else {
                grapheme_next(text, offset)
            };
            if next > offset {
                return (block_index, next);
            }
            if let Some(next_block) = self.next_readable_block(block_index + 1) {
                let next_text = &self.parsed.blocks[next_block].plain_text;
                let next_len = next_text.chars().count();
                let target = if word {
                    let target = next_word_offset(next_text, 0);
                    if target == 0 {
                        grapheme_next(next_text, 0).min(next_len)
                    } else {
                        target
                    }
                } else {
                    grapheme_next(next_text, 0)
                };
                return (next_block, target);
            }
            (block_index, len)
        } else {
            let prev = if word {
                prev_word_offset(text, offset)
            } else {
                grapheme_prev(text, offset)
            };
            if prev < offset {
                return (block_index, prev);
            }
            if let Some(prev_block) = self.prev_readable_block(block_index) {
                let prev_text = &self.parsed.blocks[prev_block].plain_text;
                let prev_len = prev_text.chars().count();
                let target = if word {
                    prev_word_offset(prev_text, prev_len)
                } else {
                    grapheme_prev(prev_text, prev_len)
                };
                return (prev_block, target);
            }
            (block_index, 0)
        }
    }

    fn move_selection_vertical(
        &self,
        (block_index, offset): (usize, usize),
        down: bool,
    ) -> (usize, usize) {
        let Some(layout) = self.layout.as_ref() else {
            return (block_index, offset);
        };
        let Some(block) = layout.blocks.get(block_index) else {
            return (block_index, offset);
        };
        let Some((row_index, _, _, x_local)) = block_row_at(block, offset) else {
            return (block_index, offset);
        };
        let desired_x = block.text_x + x_local;
        let target_block;
        let target_row;
        if down {
            let rows = block.galley.as_ref().map_or(0, |galley| galley.rows.len());
            if row_index + 1 < rows {
                target_block = block_index;
                target_row = row_index + 1;
            } else {
                let Some(next_block) = self.next_readable_block(block_index + 1) else {
                    return (block_index, offset);
                };
                target_block = next_block;
                target_row = 0;
            }
        } else if row_index > 0 {
            target_block = block_index;
            target_row = row_index - 1;
        } else {
            let Some(prev_block) = self.prev_readable_block(block_index) else {
                return (block_index, offset);
            };
            target_block = prev_block;
            target_row = layout
                .blocks
                .get(prev_block)
                .and_then(|block| block.galley.as_ref())
                .map_or(0, |galley| galley.rows.len().saturating_sub(1));
        }
        let Some(target) = layout.blocks.get(target_block) else {
            return (block_index, offset);
        };
        let Some(galley) = target.galley.as_ref() else {
            return (block_index, offset);
        };
        let Some(row) = galley.rows.get(target_row) else {
            return (block_index, offset);
        };
        let local_x = desired_x - target.text_x;
        let cursor = galley.cursor_from_pos(Vec2::new(local_x, row.pos.y + row.size.y * 0.5));
        (target_block, target.plain_offset(cursor.index.0))
    }

    fn keep_selection_end_visible(&mut self, (block_index, offset): (usize, usize)) {
        let mode = self
            .layout_key
            .as_ref()
            .map(|key| key.reading_mode)
            .unwrap_or(ReadingMode::Scroll);
        let viewport_h = self.viewport_h.max(1.0);
        let target_scroll = {
            let Some(layout) = self.layout.as_ref() else {
                return;
            };
            let Some(block) = layout.blocks.get(block_index) else {
                return;
            };
            let Some((top, bottom)) = block_row_span(block, offset) else {
                return;
            };
            let mut target = self.scroll;
            match mode {
                ReadingMode::Scroll => {
                    let margin = (viewport_h * 0.12).clamp(8.0, 48.0);
                    let max_scroll = (layout.total_height - viewport_h).max(0.0);
                    if top < target {
                        target = top - margin;
                    } else if bottom > target + viewport_h {
                        target = bottom + margin - viewport_h;
                    }
                    target.clamp(0.0, max_scroll)
                }
                ReadingMode::SinglePage | ReadingMode::DoublePage => {
                    let starts = layout.page_starts(viewport_h);
                    if starts.is_empty() {
                        return;
                    }
                    let current_page = starts
                        .partition_point(|&start| start <= self.scroll + 0.5)
                        .saturating_sub(1);
                    let visible_last = if mode == ReadingMode::DoublePage {
                        (current_page + 1).min(starts.len() - 1)
                    } else {
                        current_page
                    };
                    let target_page = starts
                        .partition_point(|&start| start <= top + 0.5)
                        .saturating_sub(1);
                    if target_page < current_page || target_page > visible_last {
                        starts[target_page]
                    } else {
                        self.scroll
                    }
                }
            }
        };
        if (target_scroll - self.scroll).abs() > 0.5 {
            self.scroll = target_scroll;
            self.reflow_anchor = Some((block_index, offset));
            self.scroll_anim = None;
            self.follow_speech = false;
            self.reveal_marked = false;
        }
    }

    fn apply_keyboard_selection(&mut self, anchor: (usize, usize), active: (usize, usize)) {
        self.keyboard_anchor = Some(anchor);
        self.keyboard_active = Some(active);
        let ordered = if anchor <= active {
            (anchor, active)
        } else {
            (active, anchor)
        };
        self.selection = (ordered.0 != ordered.1).then_some((ordered.0, ordered.1));
        self.drag_anchor = None;
        self.keep_selection_end_visible(active);
    }

    /// Extend or shrink the selection from the document anchor with Shift keys.
    pub(crate) fn handle_selection_keys(&mut self, ui: &Ui) -> bool {
        if !self.keyboard_selection_ready() || self.zoom.is_some() || self.footnote.is_some() {
            return false;
        }
        let Some((anchor, mut active)) = self.keyboard_endpoints() else {
            return false;
        };
        let actions = ui.input_mut(|input| {
            let mut actions = Vec::new();
            input.events.retain(|event| {
                let egui::Event::Key {
                    key,
                    pressed,
                    modifiers,
                    ..
                } = event
                else {
                    return true;
                };
                if !*pressed {
                    return true;
                }
                let Some(action) = selection_key_action(*key, *modifiers) else {
                    return true;
                };
                actions.push(action);
                false
            });
            actions
        });
        if actions.is_empty() {
            return false;
        }
        for action in actions {
            active = match action {
                SelectionKeyAction::Left { word } => {
                    self.move_selection_horizontal(active, false, word)
                }
                SelectionKeyAction::Right { word } => {
                    self.move_selection_horizontal(active, true, word)
                }
                SelectionKeyAction::Up => self.move_selection_vertical(active, false),
                SelectionKeyAction::Down => self.move_selection_vertical(active, true),
                SelectionKeyAction::BlockStart => (active.0, 0),
                SelectionKeyAction::BlockEnd => {
                    let len = self
                        .parsed
                        .blocks
                        .get(active.0)
                        .map_or(0, |block| block.plain_text.chars().count());
                    (active.0, len)
                }
                SelectionKeyAction::DocumentStart => self
                    .next_readable_block(0)
                    .map_or(active, |block| (block, 0)),
                SelectionKeyAction::DocumentEnd => {
                    self.last_readable_block().map_or(active, |block| {
                        let len = self.parsed.blocks[block].plain_text.chars().count();
                        (block, len)
                    })
                }
            };
        }
        self.apply_keyboard_selection(anchor, active);
        true
    }

    /// Screen position of the first visible text line for keyboard context menus.
    pub(crate) fn visible_anchor_screen(&self) -> Option<Pos2> {
        let (bi, offset) = self.visible_anchor()?;
        let layout = self.layout.as_ref()?;
        let block = layout.blocks.get(bi)?;
        let row_y = if block.text_len > 0 {
            layout.scroll_for_offset(bi, offset)
        } else {
            block.y
        };
        if let Some((_, origin)) = self.paged_origins.iter().find(|(rect, origin)| {
            let page_start = rect.top() - origin.y;
            row_y >= page_start - 0.5 && row_y <= page_start + rect.height() + 0.5
        }) {
            return Some(Pos2::new(
                origin.x + block.x + block.text_x,
                origin.y + row_y,
            ));
        }
        if let Some((_, origin)) = self.paged_origins.first() {
            return Some(Pos2::new(
                origin.x + block.x + block.text_x,
                origin.y + row_y,
            ));
        }
        Some(Pos2::new(
            self.article_origin.x + block.x + block.text_x,
            self.article_origin.y + row_y,
        ))
    }

    /// Jump to `(block, char_offset)` (search hits, bookmarks, ...). A manual
    /// jump ends speech follow mode so a newly spoken sentence is highlighted
    /// but no longer pulls the view away from the chosen place.
    pub(crate) fn seek(&mut self, block: usize, char_offset: usize) {
        self.reflow_anchor = Some((block, char_offset));
        self.follow_speech = false;
        self.reveal_marked = false;
        self.scroll_anim = None;
        if let Some(layout) = &self.layout {
            let target = layout.scroll_for_offset(block, char_offset);
            self.scroll = target.min(self.max_scroll.max(0.0));
        } else {
            self.pending_start = PendingScroll::Saved { block, char_offset };
            self.needs_start = true;
        }
    }

    /// Scroll to a chapter fraction `0.0..=1.0` (1.0 = chapter end).
    pub fn seek_fraction(&mut self, fraction: f32) {
        self.reflow_anchor = None;
        let fraction = if fraction.is_finite() {
            fraction.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.follow_speech = false;
        self.reveal_marked = false;
        self.scroll_anim = None;
        if self.layout.is_some() {
            self.scroll = fraction * self.max_scroll.max(0.0);
        } else {
            self.pending_start = PendingScroll::Fraction(fraction);
            self.needs_start = true;
        }
    }

    /// Take the footnote target clicked since the last call.
    pub fn take_footnote(&mut self) -> Option<Target> {
        self.footnote.take()
    }

    /// Take a chapter boundary turn requested since the last call.
    /// `Some(true)` loads the next chapter at its start, `Some(false)` loads
    /// the previous chapter at its end.
    pub fn take_chapter_step(&mut self) -> Option<bool> {
        self.chapter_step
            .take()
            .map(|step| matches!(step, ChapterStep::Next))
    }

    /// Close the enlarged image overlay.
    pub fn close_image(&mut self) {
        self.zoom = None;
    }

    /// Force the next `show` call to rebuild the layout with the current
    /// palette (the reading position is captured and restored).
    pub fn invalidate_layout(&mut self) {
        self.layout_key = None;
        self.scroll_anim = None;
    }

    pub fn clear(&mut self) {
        self.zoom = None;
        self.footnote = None;
        self.chapter_step = None;
        self.selection = None;
        self.keyboard_anchor = None;
        self.keyboard_active = None;
        self.drag_anchor = None;
        self.search_hit = None;
        self.search_rect = None;
        self.article_origin = Pos2::ZERO;
        self.paged_origins.clear();
        self.loaded = false;
        self.book_id.clear();
        self.chapter_path.clear();
        self.parsed = ParsedChapter::default();
        self.image_payloads.clear();
        self.images.clear();
        self.layout = None;
        self.layout_key = None;
        self.scroll = 0.0;
        self.reflow_anchor = None;
        self.viewport_h = 0.0;
        self.max_scroll = 0.0;
        self.scroll_anim = None;
        self.needs_start = false;
        self.pending_start = PendingScroll::Top;
        self.pending_anchor_missing = false;
        self.pending_position_reset = false;
        self.marked = None;
        self.follow_speech = true;
        self.reveal_marked = false;
        self.turn_pending = false;
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    pub fn chapter_path(&self) -> Option<&str> {
        self.loaded.then_some(self.chapter_path.as_str())
    }

    /// Install a parsed chapter (and its preloaded image bytes) and request a
    /// start position. Images are decoded lazily during the first layout.
    pub fn set_chapter(
        &mut self,
        book_id: &str,
        chapter_path: &str,
        parsed: ParsedChapter,
        images: ImagePayload,
        start: StartPosition,
    ) {
        self.book_id = book_id.to_owned();
        self.zoom = None;
        self.footnote = None;
        self.chapter_step = None;
        self.chapter_path = chapter_path.to_owned();
        self.parsed = parsed;
        self.loaded = true;
        self.selection = None;
        self.keyboard_anchor = None;
        self.keyboard_active = None;
        self.drag_anchor = None;
        self.search_hit = None;
        self.search_rect = None;
        self.article_origin = Pos2::ZERO;
        self.paged_origins.clear();

        // Free textures and payloads of the previous chapter.
        self.images.clear();
        self.image_payloads = images;

        self.layout = None;
        self.layout_key = None;
        self.scroll = 0.0;
        self.reflow_anchor = None;
        self.viewport_h = 0.0;
        self.max_scroll = 0.0;
        self.scroll_anim = None;
        self.needs_start = true;
        self.pending_start = PendingScroll::Top;
        self.pending_anchor_missing = false;
        self.pending_position_reset = false;
        self.marked = None;
        self.follow_speech = true;
        self.reveal_marked = false;
        self.turn_pending = false;

        match start {
            StartPosition::ChapterStart => {}
            StartPosition::Fraction(fraction) => {
                let fraction = if fraction.is_finite() {
                    fraction.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                self.pending_start = PendingScroll::Fraction(fraction);
            }
            StartPosition::Target { fragment } => {
                if let Some(fragment) = fragment {
                    match self.parsed.anchor(&fragment) {
                        Some(anchor) => {
                            self.pending_start = PendingScroll::Anchor {
                                block: anchor.block,
                                char_offset: anchor.char_offset,
                            };
                        }
                        None => {
                            self.pending_start = PendingScroll::Top;
                            self.pending_anchor_missing = true;
                        }
                    }
                }
            }
            StartPosition::Saved { block, char_offset } => {
                let valid = self
                    .parsed
                    .blocks
                    .get(block)
                    .is_some_and(|b| char_offset <= b.plain_text.chars().count());
                if valid {
                    self.pending_start = PendingScroll::Saved { block, char_offset };
                } else {
                    self.pending_start = PendingScroll::Top;
                    self.pending_position_reset = true;
                }
            }
        }
    }

    /// Anchor of a fragment in the current chapter.
    pub fn anchor(&self, fragment: &str) -> Option<Anchor> {
        self.parsed.anchor(fragment)
    }

    // -- layout -------------------------------------------------------------

    fn prepare_images(&mut self, ctx: &egui::Context) {
        if self.image_payloads.is_empty() && !self.images.is_empty() {
            return;
        }
        let srcs: Vec<String> = self
            .parsed
            .blocks
            .iter()
            .filter_map(|b| b.image.as_ref())
            .filter_map(|img| img.src.clone())
            .collect();
        let max_side = ctx
            .input(|i| i.max_texture_side)
            .min(super::image::MAX_IMAGE_SIDE as usize) as u32;
        for src in srcs {
            if self.images.contains_key(&src) {
                continue;
            }
            let slot = match self.image_payloads.get(&src) {
                Some(Ok(bytes)) => match decode_image_limited(bytes, max_side) {
                    Ok(decoded) => {
                        let color = egui::ColorImage::from_rgba_unmultiplied(
                            [decoded.width as usize, decoded.height as usize],
                            &decoded.rgba,
                        );
                        let texture = ctx.load_texture(
                            format!("reader-image:{src}"),
                            color,
                            TextureOptions::LINEAR,
                        );
                        ImageSlot::Ready {
                            texture,
                            width: decoded.width,
                            height: decoded.height,
                        }
                    }
                    Err(_) => ImageSlot::Failed,
                },
                _ => ImageSlot::Failed,
            };
            self.images.insert(src, slot);
        }
        // Raw image bytes are no longer needed once decoded (or failed).
        self.image_payloads.clear();
    }

    fn build_layout(
        &mut self,
        ui: &Ui,
        geom: &Geometry,
        prefs: &Preferences,
        palette: &Palette,
        texts: &ReaderTexts,
    ) -> ChapterLayout {
        let ctx = ui.ctx();
        self.prepare_images(ctx);

        let col_width = geom.col_width;
        let body = prefs.font_size.clamp(4.0, 200.0);
        let lh_body = prefs.line_height.clamp(1.0, 4.0);
        let spacing = prefs.paragraph_spacing.clamp(0.5, 2.5);
        let justify = prefs.justify;
        let letter_spacing = prefs.letter_spacing.clamp(0.0, 4.0);
        let hyphenation = prefs.hyphenation;
        let spec_for = |size: f32, line_height: f32, force_bold: bool| TextSpec {
            size,
            line_height,
            force_bold,
            justify,
            letter_spacing,
            hyphenation,
        };
        let mut laid_blocks: Vec<LaidBlock> = Vec::with_capacity(self.parsed.blocks.len());
        let mut y = body * 1.2;
        let mut first = true;
        let mut counters: Vec<u32> = Vec::new();

        for block in &self.parsed.blocks {
            if !matches!(block.kind, BlockKind::ListItem { .. }) {
                counters.clear();
            }
            if !first {
                y += space_before(block.kind, body) * spacing;
            }
            first = false;

            let mut lb = LaidBlock {
                y,
                height: 0.0,
                x: 0.0,
                width: col_width,
                text_x: 0.0,
                text_y: 0.0,
                galley: None,
                text_len: 0,
                text: String::new(),
                image: None,
                alt: None,
                marker: None,
                links: Vec::new(),
                quote: false,
                offsets: None,
            };

            match block.kind {
                BlockKind::Image => {
                    let unavailable = if texts.image_unavailable.is_empty() {
                        ""
                    } else {
                        texts.image_unavailable.as_str()
                    };
                    let alt = block
                        .image
                        .as_ref()
                        .map(|img| img.alt.trim())
                        .filter(|alt| !alt.is_empty())
                        .unwrap_or(unavailable);
                    lb.alt = Some(alt.to_owned());
                    let slot = block
                        .image
                        .as_ref()
                        .and_then(|img| img.src.as_ref())
                        .and_then(|src| self.images.get(src));
                    if let Some(ImageSlot::Ready {
                        texture,
                        width,
                        height,
                    }) = slot
                    {
                        let w = (*width).max(1) as f32;
                        let h = (*height).max(1) as f32;
                        let scale = (col_width / w).min(geom.img_max_h / h).min(1.0);
                        let dw = (w * scale).max(1.0);
                        let dh = (h * scale).max(1.0);
                        lb.height = dh;
                        lb.image = Some(LaidImage {
                            texture_id: texture.id(),
                            rect: Rect::from_min_size(
                                Pos2::new(((col_width - dw) * 0.5).max(0.0), 0.0),
                                Vec2::new(dw, dh),
                            ),
                        });
                    } else {
                        let galley = layout_fallback_text(
                            ctx,
                            alt,
                            palette,
                            body,
                            lh_body,
                            (col_width - 2.0 * body).max(40.0),
                        );
                        let gw = galley.rect.width();
                        lb.height = galley.size().y.max(body);
                        lb.text_x = ((col_width - gw) * 0.5).max(0.0);
                        lb.text_y = 0.0;
                        lb.galley = Some(galley);
                    }
                }
                BlockKind::Heading(level) => {
                    let size = body * heading_scale(level);
                    let spec = spec_for(size, (lh_body * 0.9).max(1.1), true);
                    let (galley, links, offsets) =
                        layout_text(ctx, block, palette, &spec, col_width);
                    lb.height = galley.size().y;
                    lb.galley = Some(galley);
                    lb.links = links;
                    lb.offsets = offsets;
                    lb.text_len = block.plain_text.chars().count();
                }
                BlockKind::Paragraph => {
                    let spec = spec_for(body, lh_body, false);
                    let (galley, links, offsets) =
                        layout_text(ctx, block, palette, &spec, col_width);
                    lb.height = galley.size().y;
                    lb.galley = Some(galley);
                    lb.links = links;
                    lb.offsets = offsets;
                    lb.text_len = block.plain_text.chars().count();
                }
                BlockKind::Quote => {
                    let pad_x = body * 0.9;
                    let pad_y = body * 0.45;
                    let wrap = (col_width - pad_x - body * 0.4).max(40.0);
                    let spec = spec_for(body, lh_body, false);
                    let (galley, links, offsets) = layout_text(ctx, block, palette, &spec, wrap);
                    lb.height = galley.size().y + 2.0 * pad_y;
                    lb.x = 0.0;
                    lb.width = col_width;
                    lb.text_x = pad_x;
                    lb.text_y = pad_y;
                    lb.galley = Some(galley);
                    lb.links = links;
                    lb.offsets = offsets;
                    lb.quote = true;
                    lb.text_len = block.plain_text.chars().count();
                }
                BlockKind::ListItem { ordered, depth } => {
                    let d = depth.max(1) as usize;
                    if counters.len() > d {
                        counters.truncate(d);
                    }
                    while counters.len() < d {
                        counters.push(0);
                    }
                    let marker_text = if ordered {
                        counters[d - 1] = counters[d - 1].saturating_add(1);
                        format!("{}.", counters[d - 1])
                    } else {
                        counters[d - 1] = 0;
                        "\u{2022}".to_owned()
                    };
                    let indent = depth.saturating_sub(1) as f32 * body * 1.25;
                    let marker_w = body * 1.5;
                    lb.x = indent;
                    lb.width = (col_width - indent).max(40.0);
                    let wrap = (lb.width - marker_w).max(40.0);
                    let spec = spec_for(body, lh_body, false);
                    let (galley, links, offsets) = layout_text(ctx, block, palette, &spec, wrap);
                    let marker = layout_marker(ctx, &marker_text, palette, body, lh_body);
                    let mx = (marker_w - marker.rect.width() - body * 0.3).max(0.0);
                    lb.marker = Some((marker, Vec2::new(mx, 0.0)));
                    lb.text_x = marker_w;
                    lb.height = galley.size().y;
                    lb.galley = Some(galley);
                    lb.links = links;
                    lb.offsets = offsets;
                    lb.text_len = block.plain_text.chars().count();
                }
            }

            lb.text = block.plain_text.clone();
            y = lb.y + lb.height + space_after(block.kind, body) * spacing;
            laid_blocks.push(lb);
        }

        // Chapters end with plain bottom padding; navigation lives in the
        // header bar and the table of contents only.
        let total_height = y + body * 1.6;

        ChapterLayout {
            blocks: laid_blocks,
            col_width,
            total_height,
        }
    }

    /// Queue a keyboard scroll step. Repeats in the same direction accumulate
    /// toward the pending destination; a reverse step drops the old destination
    /// and eases from the current position.
    fn queue_key_scroll(&mut self, delta: f32, max_scroll: f32) {
        let from = self.scroll;
        let dir = delta.signum();
        if let Some(anim) = self.scroll_anim.as_mut() {
            let active_dir = (anim.target - from).signum();
            let target = if active_dir == dir {
                anim.target + delta
            } else {
                from + delta
            };
            *anim = SmoothScroll::new(from, target.clamp(0.0, max_scroll));
        } else {
            self.scroll_anim = Some(SmoothScroll::new(
                from,
                (from + delta).clamp(0.0, max_scroll),
            ));
        }
        if self
            .scroll_anim
            .as_ref()
            .is_some_and(|anim| anim.target == anim.start)
        {
            self.scroll_anim = None;
        }
    }

    /// Scroll so the marked sentence stays in the central reading area. A
    /// sentence partly above the viewport shows its beginning; a visible
    /// sentence is left alone until it reaches the lower 60 % trigger, then
    /// centered near 45 % of the viewport. Overhigh sentences show their start.
    fn reveal_target(&self, sentence: &Sentence, viewport_h: f32, max_scroll: f32) -> Option<f32> {
        let layout = self.layout.as_ref()?;
        let (top, bottom) = layout.range_y(sentence.block, sentence.start, sentence.end)?;
        let height = viewport_h.max(1.0);
        if top < self.scroll {
            return Some(top.clamp(0.0, max_scroll));
        }
        if bottom <= self.scroll + height * SPEECH_FOLLOW_TRIGGER {
            return None;
        }
        if bottom - top > height * 0.9 {
            return Some(top.clamp(0.0, max_scroll));
        }
        let center = (top + bottom) * 0.5;
        Some((center - height * SPEECH_FOLLOW_ANCHOR).clamp(0.0, max_scroll))
    }

    // -- rendering ----------------------------------------------------------

    /// Render the reading surface into `ui`.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        prefs: &Preferences,
        palette: &Palette,
        texts: &ReaderTexts,
        has_prev: bool,
        has_next: bool,
        input_enabled: bool,
    ) -> ReaderOutput {
        let mut out = ReaderOutput::default();
        if !self.loaded {
            return out;
        }
        let just_started = self.needs_start;
        let has_next = has_next && prefs.auto_chapter;
        let has_prev = has_prev && prefs.auto_chapter;
        let reading_rect = ui.available_rect_before_wrap();

        // The enlarged-image overlay owns input while open and closes on
        // Escape or a primary click on the reading surface before the page
        // content sees that input. Header/sidebar clicks are left alone.
        let zoom_open = self.zoom.is_some();
        if zoom_open {
            let escape = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            let click_pos = ui.input(|i| {
                i.pointer
                    .primary_clicked()
                    .then(|| i.pointer.interact_pos())
                    .flatten()
            });
            let click =
                click_pos.is_some_and(|pos| Self::pointer_over_reader_at(ui, reading_rect, pos));
            if escape || click {
                self.zoom = None;
            }
        }
        let modal = zoom_open;
        if self.zoom.is_some() {
            let pointer_inside = ui
                .input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()))
                .is_some_and(|pos| reading_rect.contains(pos));
            if pointer_inside {
                ui.input_mut(|i| {
                    i.smooth_scroll_delta = Vec2::ZERO;
                    i.events
                        .retain(|event| !matches!(event, egui::Event::MouseWheel { .. }));
                });
            }
        }
        let popup_open = egui::Popup::is_any_open(ui.ctx());
        let content_input = input_enabled && !modal && !popup_open;
        let text_edit_focused = ui.ctx().text_edit_focused();
        let pointer_over_reader = Self::pointer_over_reader(ui, reading_rect);
        let (interaction_cancels, dt, raw_wheel, pointer_down) = ui.input(|i| {
            let wheel = i.smooth_scroll_delta != Vec2::ZERO
                || i.events
                    .iter()
                    .any(|event| matches!(event, egui::Event::MouseWheel { .. }));
            let pointer = i.pointer.any_pressed()
                || i.pointer.any_down()
                || i.events
                    .iter()
                    .any(|event| matches!(event, egui::Event::PointerButton { pressed: true, .. }));
            let raw_wheel: f32 = i
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::MouseWheel { delta, .. } => Some(delta.y),
                    _ => None,
                })
                .sum();
            (
                wheel || pointer,
                i.stable_dt.clamp(0.0, 0.1),
                raw_wheel,
                i.pointer.any_down(),
            )
        });

        let mode = prefs.reading_mode;
        // Geometry is derived from the outer available area; in scroll mode the
        // scroll bar space is reserved so the column fits inside the viewport.
        let scroll_reserve = ui.spacing().scroll.allocated_width();
        let reading_w = (ui.available_width()
            - if mode == ReadingMode::Scroll {
                scroll_reserve
            } else {
                0.0
            })
        .max(1.0);
        let reading_h = ui.available_height().max(1.0);
        let page_gap = if mode == ReadingMode::DoublePage {
            (reading_w * 0.035).clamp(16.0, 40.0)
        } else {
            0.0
        };
        let column_avail = if mode == ReadingMode::DoublePage {
            ((reading_w - page_gap) * 0.5).max(1.0)
        } else {
            reading_w
        };
        let geom = Geometry::compute(prefs, column_avail, reading_h);
        let key = LayoutKey::new(prefs, &geom, palette);

        let needs_rebuild = self.layout.is_none() || self.layout_key.as_ref() != Some(&key);
        if needs_rebuild {
            self.scroll_anim = None;
            let old_at_end =
                !self.needs_start && self.max_scroll > 0.0 && self.scroll >= self.max_scroll - 0.5;
            if !self.needs_start && !old_at_end && self.reflow_anchor.is_none() {
                self.reflow_anchor = self
                    .layout
                    .as_ref()
                    .and_then(|l| l.position_at(self.scroll, self.viewport_h));
            }
            let new_layout = self.build_layout(ui, &geom, prefs, palette, texts);
            let new_pages = if mode == ReadingMode::Scroll {
                Vec::new()
            } else {
                new_layout.page_starts(reading_h)
            };
            let new_max =
                Self::reachable_max_scroll(mode, &new_pages, new_layout.total_height, reading_h);
            let snap = |y: f32| {
                if new_pages.is_empty() {
                    y
                } else {
                    page_snap(&new_pages, y)
                }
            };
            let new_scroll = if self.needs_start {
                self.needs_start = false;
                match std::mem::replace(&mut self.pending_start, PendingScroll::Top) {
                    PendingScroll::Top => 0.0,
                    PendingScroll::Fraction(fraction) => {
                        snap(fraction.clamp(0.0, 1.0) * new_max.max(0.0))
                    }
                    PendingScroll::Saved { block, char_offset } => {
                        self.reflow_anchor = Some((block, char_offset));
                        snap(new_layout.scroll_for_offset(block, char_offset))
                    }
                    PendingScroll::Anchor { block, char_offset } => {
                        self.reflow_anchor = Some((block, char_offset));
                        snap(new_layout.scroll_for_block_top(block))
                    }
                }
            } else if let Some((block, offset)) = self.reflow_anchor {
                snap(new_layout.scroll_for_offset(block, offset))
            } else if old_at_end {
                new_max
            } else {
                snap(self.scroll)
            };
            self.scroll = new_scroll.max(0.0);
            self.layout = Some(new_layout);
            self.layout_key = Some(key);
        }

        let page_starts = {
            let layout = self.layout.as_ref().expect("layout was built above");
            if mode == ReadingMode::Scroll {
                Vec::new()
            } else {
                layout.page_starts(reading_h)
            }
        };
        let max_scroll = {
            let layout = self.layout.as_ref().expect("layout was built above");
            Self::reachable_max_scroll(mode, &page_starts, layout.total_height, reading_h)
        };
        self.max_scroll = max_scroll;
        if mode == ReadingMode::Scroll {
            self.scroll = self.scroll.clamp(0.0, max_scroll);
        } else {
            // Snap manual seeks (search hits, bookmarks, TOC) to the page that
            // contains the target line.
            self.scroll = page_snap(&page_starts, self.scroll).min(max_scroll);
        }

        // Bring a newly marked sentence into view.
        if self.reveal_marked {
            if self.follow_speech {
                if let Some(marked) = &self.marked {
                    self.reflow_anchor = Some((marked.block, marked.start));
                    if mode == ReadingMode::Scroll {
                        if let Some(target) = self.reveal_target(marked, reading_h, max_scroll) {
                            self.scroll = target;
                            self.scroll_anim = None;
                        }
                    } else {
                        let y = self
                            .layout
                            .as_ref()
                            .map_or(0.0, |l| l.scroll_for_offset(marked.block, marked.start));
                        self.scroll = page_snap(&page_starts, y).min(max_scroll);
                    }
                }
            }
            self.reveal_marked = false;
        }

        self.search_rect = None;
        if mode != ReadingMode::Scroll {
            self.paged_origins.clear();
            self.show_paged(
                ui,
                prefs,
                palette,
                reading_h,
                page_gap,
                &page_starts,
                has_prev,
                has_next,
                content_input,
                pointer_over_reader,
                &mut out,
            );
            if self.zoom.is_some() {
                self.show_image_zoom(ui);
            }
            if self.pending_anchor_missing {
                out.anchor_missing = true;
                self.pending_anchor_missing = false;
            }
            if self.pending_position_reset {
                out.position_reset = true;
                self.pending_position_reset = false;
            }
            return out;
        }

        self.paged_origins.clear();
        let initial_scroll = self.scroll;
        // Scroll mode: fill the reading area so custom book colours cover the
        // chrome panel surface underneath.
        ui.painter()
            .rect_filled(ui.available_rect_before_wrap(), 0.0, palette.bg);

        // Scroll commands come from the configurable bindings: page up/down
        // move ~0.9 viewport heights, line up/down one body line. Do not steal
        // keys from an active egui text edit.
        if !content_input || interaction_cancels {
            self.scroll_anim = None;
        }
        let selecting = self.drag_anchor.is_some() || pointer_down;
        let blocked_turn =
            self.zoom.is_some() || self.footnote.is_some() || selecting || self.marked.is_some();
        if content_input {
            if !interaction_cancels && !text_edit_focused {
                let (line_up, line_down, page_up, page_down) = ui.input(|i| {
                    (
                        shortcuts::command_pressed(i, &prefs.keyboard, ShortcutCommand::LineUp),
                        shortcuts::command_pressed(i, &prefs.keyboard, ShortcutCommand::LineDown),
                        shortcuts::command_pressed(i, &prefs.keyboard, ShortcutCommand::PageUp),
                        shortcuts::command_pressed(i, &prefs.keyboard, ShortcutCommand::PageDown),
                    )
                });
                let mut delta = 0.0_f32;
                if page_down {
                    delta += reading_h * 0.9;
                }
                if page_up {
                    delta -= reading_h * 0.9;
                }
                let line_step = (prefs.font_size * prefs.line_height).clamp(16.0, 80.0);
                if line_down {
                    delta += line_step;
                }
                if line_up {
                    delta -= line_step;
                }
                if delta != 0.0 {
                    let requested = if delta < 0.0 && self.scroll <= 0.5 && !blocked_turn {
                        self.request_chapter_step(false, has_prev, has_next, &mut out)
                    } else if delta > 0.0 && self.scroll >= max_scroll - 0.5 && !blocked_turn {
                        self.request_chapter_step(true, has_prev, has_next, &mut out)
                    } else {
                        false
                    };
                    if requested {
                        self.scroll_anim = None;
                    } else {
                        self.queue_key_scroll(delta, max_scroll);
                        self.follow_speech = false;
                        self.reveal_marked = false;
                    }
                }
            }

            // Reaching the top/bottom with a wheel moves to the previous/next
            // chapter only when the scroll was already at the boundary, a raw
            // wheel event arrived on the reading surface itself, and no
            // trailing smooth-scroll momentum is impersonating new input.
            if pointer_over_reader && !text_edit_focused && !blocked_turn && raw_wheel.abs() >= 1.0
            {
                let requested = if raw_wheel <= -1.0 && self.scroll >= max_scroll - 0.5 {
                    self.request_chapter_step(true, has_prev, has_next, &mut out)
                } else if raw_wheel >= 1.0 && self.scroll <= 0.5 {
                    self.request_chapter_step(false, has_prev, has_next, &mut out)
                } else {
                    false
                };
                if requested {
                    self.scroll_anim = None;
                }
            }

            let advance = self.scroll_anim.as_mut().map(|anim| {
                let (pos, done) = anim.advance(dt);
                (pos, anim.target, done)
            });
            if let Some((pos, target, done)) = advance {
                if done {
                    self.scroll = target.clamp(0.0, max_scroll);
                    self.scroll_anim = None;
                } else {
                    self.scroll = pos.clamp(0.0, max_scroll);
                    ui.ctx().request_repaint_after(SCROLL_FRAME_DELAY);
                }
            }
        }

        // Automatic scrolling advances the view at the configured speed and
        // requests the next chapter at the end; it pauses while read-aloud is
        // active or an overlay owns the surface.
        if content_input
            && prefs.auto_scroll
            && !just_started
            && !text_edit_focused
            && self.zoom.is_none()
            && self.footnote.is_none()
            && self.marked.is_none()
            && self.drag_anchor.is_none()
            && !pointer_down
        {
            if max_scroll <= 0.0 || self.scroll >= max_scroll - 0.5 {
                if has_next && !self.turn_pending {
                    self.request_chapter_step(true, has_prev, has_next, &mut out);
                } else if !has_next {
                    out.auto_scroll_finished = true;
                }
            } else {
                let speed = prefs.auto_scroll_speed.clamp(10.0, 300.0);
                self.scroll = (self.scroll + speed * dt).min(max_scroll);
                self.follow_speech = false;
                self.reveal_marked = false;
                self.scroll_anim = None;
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            }
        }

        let scroll_offset = self.scroll;
        let marked = self.marked.as_ref();
        let selection = self.selection;
        let search_hit = self.search_hit;
        let layout = self.layout.as_ref().expect("layout was built above");
        let interactive = content_input && self.footnote.is_none();
        let mut image_zoom_hit: Option<(egui::TextureId, Vec2)> = None;
        let mut footnote_click: Option<Target> = None;
        let output = egui::ScrollArea::vertical()
            .id_salt("reader-scroll")
            .auto_shrink(egui::Vec2b::new(false, false))
            .vertical_scroll_offset(scroll_offset)
            .show_viewport(ui, |ui, viewport| {
                let view_top = viewport.min.y;
                let view_bottom = viewport.max.y;
                let overscan = (viewport.height() * 0.5).max(200.0);
                let content_top = ui.max_rect().top();
                let col_left = ui.max_rect().left()
                    + ((ui.max_rect().width() - layout.col_width) * 0.5).max(0.0);
                self.article_origin = Pos2::new(col_left, content_top);
                let visible_rect = Rect::from_min_max(
                    Pos2::new(col_left, content_top + view_top),
                    Pos2::new(col_left + layout.col_width, content_top + view_bottom),
                )
                .intersect(ui.clip_rect());

                ui.set_height(layout.total_height.max(1.0));

                let start = layout
                    .blocks
                    .partition_point(|b| b.end_y() < view_top - overscan);
                for (bi, block) in layout.blocks.iter().enumerate().skip(start) {
                    if block.y > view_bottom + overscan {
                        break;
                    }
                    let painter = ui.painter();
                    if block.quote {
                        let rect = Rect::from_min_size(
                            Pos2::new(col_left + block.x, content_top + block.y),
                            Vec2::new(block.width, block.height),
                        );
                        painter.rect_filled(rect, 4.0, palette.panel_alt);
                        painter.rect_filled(
                            Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height())),
                            0.0,
                            palette.border,
                        );
                    }
                    if let Some((marker, mpos)) = &block.marker {
                        painter.galley(
                            Pos2::new(col_left + block.x + mpos.x, content_top + block.y + mpos.y),
                            marker.clone(),
                            palette.muted,
                        );
                    }
                    if let Some(image) = &block.image {
                        let rect = Rect::from_min_size(
                            Pos2::new(
                                col_left + block.x + image.rect.min.x,
                                content_top + block.y + image.rect.min.y,
                            ),
                            image.rect.size(),
                        );
                        painter.image(
                            image.texture_id,
                            rect,
                            Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        if interactive && ui.rect_contains_pointer(rect) {
                            ui.ctx().set_cursor_icon(CursorIcon::ZoomIn);
                            if ui.input(|i| i.pointer.primary_clicked()) {
                                image_zoom_hit = Some((image.texture_id, rect.size()));
                            }
                        }
                        if let Some(alt) = &block.alt {
                            let visible = rect.intersect(visible_rect);
                            if visible.width() > 0.5 && visible.height() > 0.5 {
                                let id = ui.make_persistent_id(("reader-image", bi));
                                let sense = if interactive {
                                    Sense::focusable_noninteractive()
                                } else {
                                    Sense::hover()
                                };
                                let response = ui.interact(rect, id, sense);
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(egui::Role::Image, true, alt)
                                });
                                if response.has_focus() {
                                    paint_focus_ring(painter, rect, palette);
                                }
                                if interactive && focus_activate(ui, &response) {
                                    image_zoom_hit = Some((image.texture_id, rect.size()));
                                }
                            }
                        }
                    } else if let Some(alt) = &block.alt {
                        let rect = Rect::from_min_size(
                            Pos2::new(col_left + block.x, content_top + block.y),
                            Vec2::new(block.width, block.height),
                        );
                        let visible = rect.intersect(visible_rect);
                        if visible.width() > 0.5 && visible.height() > 0.5 {
                            let id = ui.make_persistent_id(("reader-image", bi));
                            let response = ui.interact(rect, id, Sense::hover());
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::Role::Image, true, alt)
                            });
                        }
                    }
                    if let Some(marked) = marked {
                        if marked.block == bi {
                            for rect in block_sentence_rects(
                                block,
                                marked.start,
                                marked.end,
                                view_top,
                                view_bottom,
                            ) {
                                let rect = rect.translate(Vec2::new(col_left, content_top));
                                painter.rect_filled(rect, 2.0, palette.sentence);
                                painter.rect_stroke(
                                    rect,
                                    2.0,
                                    Stroke::new(1.0, palette.sentence_outline),
                                    egui::StrokeKind::Inside,
                                );
                            }
                        }
                    }
                    if let Some(((first, lo), (last, hi))) = selection {
                        if (first..=last).contains(&bi) {
                            let lo = if bi == first { lo } else { 0 };
                            let hi = if bi == last { hi } else { block.text_len };
                            for rect in block_sentence_rects(block, lo, hi, view_top, view_bottom) {
                                let rect = rect.translate(Vec2::new(col_left, content_top));
                                painter.rect_filled(rect, 2.0, palette.accent.gamma_multiply(0.32));
                            }
                        }
                    }
                    // Active search hit: temporary highlight in addition to
                    // the spoken sentence highlight above.
                    if let Some((lo, hi)) = search_hit
                        .filter(|hit| hit.0 == bi)
                        .map(|(_, lo, hi)| (lo, hi))
                    {
                        for rect in block_sentence_rects(block, lo, hi, view_top, view_bottom) {
                            let rect = rect.translate(Vec2::new(col_left, content_top));
                            self.search_rect =
                                Some(self.search_rect.map_or(rect, |union| union.union(rect)));
                            painter.rect_filled(rect, 2.0, palette.warning.gamma_multiply(0.32));
                        }
                    }
                    if let Some(galley) = &block.galley {
                        painter.galley(
                            Pos2::new(
                                col_left + block.text_x,
                                content_top + block.y + block.text_y,
                            ),
                            galley.clone(),
                            palette.text,
                        );
                        if block.text_len > 0 && block.end_y() >= view_top && block.y <= view_bottom
                        {
                            let rect = Rect::from_min_size(
                                Pos2::new(
                                    col_left + block.text_x,
                                    content_top + block.y + block.text_y,
                                ),
                                galley.size(),
                            )
                            .intersect(visible_rect);
                            if rect.width() > 0.5 && rect.height() > 0.5 {
                                let response = ui.interact(
                                    rect,
                                    ui.make_persistent_id(("reading-text", bi)),
                                    Sense::hover(),
                                );
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Paragraph,
                                        true,
                                        block.text.as_str(),
                                    )
                                });
                            }
                        }
                    }

                    if interactive && !block.links.is_empty() {
                        let hits = block_link_rects(block, view_top, view_bottom);
                        let offset = Vec2::new(col_left, content_top);
                        for (si, span) in block.links.iter().enumerate() {
                            if !matches!(
                                &span.target,
                                LinkTarget::Internal(_) | LinkTarget::Footnote(_)
                            ) {
                                continue;
                            }
                            let span_hits: Vec<&LinkHit> =
                                hits.iter().filter(|hit| hit.span_index == si).collect();
                            if span_hits.is_empty() {
                                continue;
                            }
                            for hit in &span_hits {
                                let rect = hit.rect.translate(offset);
                                let id = ui.make_persistent_id((
                                    "reader-link",
                                    bi,
                                    hit.span_index,
                                    hit.row_index,
                                ));
                                let response = ui.interact(rect, id, Sense::hover());
                                if ui.rect_contains_pointer(rect)
                                    && ui.input(|i| i.pointer.primary_clicked())
                                {
                                    emit_link(&hit.target, &mut out, &mut footnote_click);
                                }
                                response.on_hover_cursor(CursorIcon::PointingHand);
                            }
                            let focus_rect = span_hits
                                .iter()
                                .map(|hit| hit.rect.translate(offset))
                                .reduce(|a, b| a.union(b))
                                .expect("span hits");
                            let response = ui.interact(
                                focus_rect,
                                ui.make_persistent_id(("reader-link", bi, si)),
                                Sense::focusable_noninteractive(),
                            );
                            let label = block.link_label(span);
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::Role::Link, true, label.as_str())
                            });
                            if response.has_focus() {
                                for hit in &span_hits {
                                    paint_focus_ring(painter, hit.rect.translate(offset), palette);
                                }
                            }
                            if focus_activate(ui, &response) {
                                emit_link(&span.target, &mut out, &mut footnote_click);
                            }
                        }
                    }
                }
            });

        let rendered_scroll = output.state.clamped_offset().y.clamp(0.0, max_scroll);
        if modal {
            self.scroll = scroll_offset;
        } else {
            if (rendered_scroll - scroll_offset).abs() > 0.5 && interaction_cancels {
                // Only user scroll input ends follow mode; programmatic follow or reflow must not.
                self.follow_speech = false;
            }
            self.scroll = rendered_scroll;
        }
        if self.scroll != initial_scroll {
            self.reflow_anchor = None;
        }
        self.viewport_h = output.inner_rect.height().max(1.0);
        if let Some(hit) = image_zoom_hit {
            self.zoom = Some(hit);
        }
        if let Some(target) = footnote_click {
            if self.footnote.is_none() {
                self.footnote = Some(target);
            }
        }
        if self.zoom.is_some() {
            self.show_image_zoom(ui);
        }

        if self.pending_anchor_missing {
            out.anchor_missing = true;
            self.pending_anchor_missing = false;
        }
        if self.pending_position_reset {
            out.position_reset = true;
            self.pending_position_reset = false;
        }
        out
    }

    /// Single and double page presentation: shows one page (or a spread of two
    /// consecutive pages) and turns pages on wheel, paging keys, plain
    /// Left/Right arrows and clicks on the left/right page edge.
    #[allow(clippy::too_many_arguments)]
    fn show_paged(
        &mut self,
        ui: &mut Ui,
        prefs: &Preferences,
        palette: &Palette,
        reading_h: f32,
        page_gap: f32,
        page_starts: &[f32],
        has_prev: bool,
        has_next: bool,
        input_enabled: bool,
        pointer_over_reader: bool,
        out: &mut ReaderOutput,
    ) {
        let area = ui.available_rect_before_wrap();
        let double = prefs.reading_mode == ReadingMode::DoublePage;
        let step = if double { 2usize } else { 1usize };
        if page_starts.is_empty() {
            return;
        }
        let raw_index = page_starts
            .partition_point(|&start| start <= self.scroll + 0.5)
            .saturating_sub(1)
            .min(page_starts.len() - 1);
        // A spread always starts on an even page so switching from single to
        // double page keeps the target page in view.
        let page_index = if double {
            raw_index - raw_index % 2
        } else {
            raw_index
        };
        if let Some(&start) = page_starts.get(page_index) {
            self.scroll = start;
        }
        self.scroll_anim = None;

        let pointer_down = ui.input(|i| i.pointer.any_down());
        let text_edit_focused = ui.ctx().text_edit_focused();
        let can_turn = input_enabled
            && !self.turn_pending
            && self.zoom.is_none()
            && self.footnote.is_none()
            && self.drag_anchor.is_none()
            && !pointer_down;
        let mut forward = false;
        let mut backward = false;
        if can_turn && !text_edit_focused && pointer_over_reader {
            // Only count raw wheel events over the reading surface; never
            // consume global events meant for sidebar, header or popups, and
            // treat an exact single wheel line (+/-1) as a full page turn.
            let wheel: f32 = ui.input(|input| {
                input
                    .events
                    .iter()
                    .filter_map(|event| match event {
                        egui::Event::MouseWheel { delta, .. } => Some(delta.y),
                        _ => None,
                    })
                    .sum()
            });
            if wheel <= -1.0 {
                forward = true;
            } else if wheel >= 1.0 {
                backward = true;
            }
        }
        if can_turn && !text_edit_focused {
            let (line_up, line_down, page_up, page_down) = ui.input(|i| {
                (
                    shortcuts::command_pressed(i, &prefs.keyboard, ShortcutCommand::LineUp),
                    shortcuts::command_pressed(i, &prefs.keyboard, ShortcutCommand::LineDown),
                    shortcuts::command_pressed(i, &prefs.keyboard, ShortcutCommand::PageUp),
                    shortcuts::command_pressed(i, &prefs.keyboard, ShortcutCommand::PageDown),
                )
            });
            if page_down || line_down {
                forward = true;
            }
            if page_up || line_up {
                backward = true;
            }
            let arrow_right = consume_plain_key(ui, egui::Key::ArrowRight);
            let arrow_left = consume_plain_key(ui, egui::Key::ArrowLeft);
            if arrow_right {
                forward = true;
            }
            if arrow_left {
                backward = true;
            }
        }

        ui.painter().rect_filled(area, 0.0, palette.bg);
        let layout = self.layout.take().expect("layout was built above");
        let columns = if double && page_index + 1 < page_starts.len() {
            2
        } else {
            1
        };
        let total_w = columns as f32 * layout.col_width + (columns - 1) as f32 * page_gap;
        let start_x = area.left() + ((area.width() - total_w) * 0.5).max(0.0);
        let page_h = reading_h.min(area.height().max(1.0));
        let paint_input = input_enabled && self.footnote.is_none() && self.zoom.is_none();
        let mut zoom_click: Option<(egui::TextureId, Vec2)> = None;
        let mut footnote_click: Option<Target> = None;
        let mut search_rect: Option<Rect> = None;
        let mut seen_text: HashSet<usize> = HashSet::new();
        let mut seen_links: HashSet<(usize, usize)> = HashSet::new();
        let mut origins: Vec<(Rect, Pos2)> = Vec::with_capacity(columns);
        for slot in 0..columns {
            let page = page_index + slot;
            let page_start = page_starts.get(page).copied().unwrap_or(0.0);
            let page_end = page_starts
                .get(page + 1)
                .copied()
                .unwrap_or(layout.total_height + reading_h);
            let rect = Rect::from_min_size(
                Pos2::new(
                    start_x + slot as f32 * (layout.col_width + page_gap),
                    area.top(),
                ),
                Vec2::new(layout.col_width, page_h),
            );
            let origin = Pos2::new(rect.left(), rect.top() - page_start);
            origins.push((rect, origin));
            if slot == 0 {
                // Keeps cursor/selection coordinates of the first page aligned.
                self.article_origin = origin;
            }
            self.paint_page(
                ui,
                &layout,
                page,
                page_start,
                page_end,
                rect,
                palette,
                paint_input,
                out,
                &mut zoom_click,
                &mut footnote_click,
                &mut search_rect,
                &mut seen_text,
                &mut seen_links,
            );
        }
        self.paged_origins = origins;
        self.layout = Some(layout);
        self.viewport_h = page_h;
        self.search_rect = search_rect;
        if let Some(hit) = zoom_click {
            if self.zoom.is_none() {
                self.zoom = Some(hit);
            }
        }
        if let Some(target) = footnote_click {
            if self.footnote.is_none() {
                self.footnote = Some(target);
            }
        }

        // Clicks on the outer left/right band turn the page. Links, footnote
        // clicks, image zoom and text selection take precedence.
        if input_enabled
            && !self.turn_pending
            && out.link_clicked.is_none()
            && self.zoom.is_none()
            && self.footnote.is_none()
            && self.drag_anchor.is_none()
            && !ui.input(|i| i.pointer.any_down())
        {
            let click = ui
                .input(|i| {
                    i.pointer
                        .primary_clicked()
                        .then(|| i.pointer.interact_pos())
                })
                .flatten();
            if let Some(pos) = click {
                if area.contains(pos) && Self::pointer_over_reader_at(ui, area, pos) {
                    let edge = (area.width() * 0.12).clamp(36.0, 96.0);
                    if pos.x <= area.left() + edge {
                        backward = true;
                    } else if pos.x >= area.right() - edge {
                        forward = true;
                    }
                }
            }
        }

        let last_index = page_starts.len().saturating_sub(1);
        if forward && !backward {
            let target = page_index + step;
            if target <= last_index {
                self.scroll = page_starts[target];
                self.reflow_anchor = None;
                self.follow_speech = false;
                self.reveal_marked = false;
            } else if has_next {
                self.request_chapter_step(true, has_prev, has_next, out);
            }
        } else if backward && !forward {
            if page_index >= step {
                self.scroll = page_starts[page_index - step];
                self.reflow_anchor = None;
                self.follow_speech = false;
                self.reveal_marked = false;
            } else if has_prev {
                self.request_chapter_step(false, has_prev, has_next, out);
            } else if page_index > 0 {
                self.scroll = page_starts[0];
                self.reflow_anchor = None;
                self.follow_speech = false;
                self.reveal_marked = false;
            }
        }
    }

    /// Paint one page column, clipped to its rect. Coordinates inside a block
    /// are shifted so content y `page_start` sits at the top of `page_rect`.
    #[allow(clippy::too_many_arguments)]
    fn paint_page(
        &self,
        ui: &mut Ui,
        layout: &ChapterLayout,
        page: usize,
        page_start: f32,
        page_end: f32,
        page_rect: Rect,
        palette: &Palette,
        input_enabled: bool,
        out: &mut ReaderOutput,
        zoom_click: &mut Option<(egui::TextureId, Vec2)>,
        footnote_click: &mut Option<Target>,
        search_rect: &mut Option<Rect>,
        seen_text: &mut HashSet<usize>,
        seen_links: &mut HashSet<(usize, usize)>,
    ) {
        let origin = Pos2::new(page_rect.left(), page_rect.top() - page_start);
        let view_top = page_start;
        let view_bottom = page_end;
        // Clip the column at the next page's start so the top of its first row
        // is not visible twice at the bottom of this page.
        let page_clip = Rect::from_min_max(
            page_rect.min,
            Pos2::new(
                page_rect.max.x,
                page_rect.top() + (page_end - page_start).min(page_rect.height()).max(1.0),
            ),
        );
        let painter = ui.painter_at(page_clip);
        let marked = self.marked.as_ref();
        let selection = self.selection;
        let search_hit = self.search_hit;
        let start = layout.blocks.partition_point(|b| b.end_y() < view_top);
        for (bi, block) in layout.blocks.iter().enumerate().skip(start) {
            if block.y > view_bottom {
                break;
            }
            if block.quote {
                let rect = Rect::from_min_size(
                    Pos2::new(origin.x + block.x, origin.y + block.y),
                    Vec2::new(block.width, block.height),
                );
                painter.rect_filled(rect.intersect(page_clip), 4.0, palette.panel_alt);
                painter.rect_filled(
                    Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height()))
                        .intersect(page_clip),
                    0.0,
                    palette.border,
                );
            }
            if let Some((marker, mpos)) = &block.marker {
                painter.galley(
                    Pos2::new(origin.x + block.x + mpos.x, origin.y + block.y + mpos.y),
                    marker.clone(),
                    palette.muted,
                );
            }
            if let Some(image) = &block.image {
                let rect = Rect::from_min_size(
                    Pos2::new(
                        origin.x + block.x + image.rect.min.x,
                        origin.y + block.y + image.rect.min.y,
                    ),
                    image.rect.size(),
                );
                painter.image(
                    image.texture_id,
                    rect,
                    Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                if input_enabled && ui.rect_contains_pointer(rect) {
                    ui.ctx().set_cursor_icon(CursorIcon::ZoomIn);
                    if ui.input(|i| i.pointer.primary_clicked()) {
                        *zoom_click = Some((image.texture_id, rect.size()));
                    }
                }
                if let Some(alt) = &block.alt {
                    let id = ui.make_persistent_id(("reader-image", page, bi));
                    let sense = if input_enabled {
                        Sense::focusable_noninteractive()
                    } else {
                        Sense::hover()
                    };
                    let response = ui.interact(rect, id, sense);
                    response
                        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, alt));
                    if response.has_focus() {
                        paint_focus_ring(&painter, rect, palette);
                    }
                    if input_enabled && focus_activate(ui, &response) {
                        *zoom_click = Some((image.texture_id, rect.size()));
                    }
                }
            } else if let Some(alt) = &block.alt {
                let rect = Rect::from_min_size(
                    Pos2::new(origin.x + block.x, origin.y + block.y),
                    Vec2::new(block.width, block.height),
                );
                let id = ui.make_persistent_id(("reader-image", page, bi));
                let response = ui.interact(rect, id, Sense::hover());
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, alt));
            }
            if let Some(marked) = marked {
                if marked.block == bi {
                    for rect in
                        block_sentence_rects(block, marked.start, marked.end, view_top, view_bottom)
                    {
                        let rect = rect.translate(origin.to_vec2()).intersect(page_clip);
                        painter.rect_filled(rect, 2.0, palette.sentence);
                        painter.rect_stroke(
                            rect,
                            2.0,
                            Stroke::new(1.0, palette.sentence_outline),
                            egui::StrokeKind::Inside,
                        );
                    }
                }
            }
            if let Some(((first, lo), (last, hi))) = selection {
                if (first..=last).contains(&bi) {
                    let lo = if bi == first { lo } else { 0 };
                    let hi = if bi == last { hi } else { block.text_len };
                    for rect in block_sentence_rects(block, lo, hi, view_top, view_bottom) {
                        let rect = rect.translate(origin.to_vec2()).intersect(page_clip);
                        painter.rect_filled(rect, 2.0, palette.accent.gamma_multiply(0.32));
                    }
                }
            }
            if let Some((lo, hi)) = search_hit
                .filter(|hit| hit.0 == bi)
                .map(|(_, lo, hi)| (lo, hi))
            {
                for rect in block_sentence_rects(block, lo, hi, view_top, view_bottom) {
                    let rect = rect.translate(origin.to_vec2()).intersect(page_clip);
                    if rect.width() > 0.0 && rect.height() > 0.0 {
                        *search_rect = Some(search_rect.map_or(rect, |union| union.union(rect)));
                    }
                    painter.rect_filled(rect, 2.0, palette.warning.gamma_multiply(0.32));
                }
            }
            if let Some(galley) = &block.galley {
                if block.text_len > 0 && block.end_y() >= view_top && block.y <= view_bottom {
                    let rect = Rect::from_min_size(
                        Pos2::new(origin.x + block.text_x, origin.y + block.y + block.text_y),
                        galley.size(),
                    )
                    .intersect(page_clip);
                    if rect.width() > 0.5 && rect.height() > 0.5 && seen_text.insert(bi) {
                        let response = ui.interact(
                            rect,
                            ui.make_persistent_id(("reading-text", page, bi)),
                            Sense::hover(),
                        );
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Paragraph,
                                true,
                                block.text.as_str(),
                            )
                        });
                    }
                }
                painter.galley(
                    Pos2::new(origin.x + block.text_x, origin.y + block.y + block.text_y),
                    galley.clone(),
                    palette.text,
                );
            }
            if input_enabled && !block.links.is_empty() {
                let hits = block_link_rects(block, view_top, view_bottom);
                for (si, span) in block.links.iter().enumerate() {
                    if !matches!(
                        &span.target,
                        LinkTarget::Internal(_) | LinkTarget::Footnote(_)
                    ) {
                        continue;
                    }
                    let hits: Vec<&LinkHit> =
                        hits.iter().filter(|hit| hit.span_index == si).collect();
                    let mut rects = Vec::new();
                    for hit in hits {
                        let rect = hit.rect.translate(origin.to_vec2()).intersect(page_clip);
                        if rect.width() <= 0.5 || rect.height() <= 0.5 {
                            continue;
                        }
                        rects.push(rect);
                        let id = ui.make_persistent_id((
                            "reader-link",
                            page,
                            bi,
                            hit.span_index,
                            hit.row_index,
                        ));
                        let response = ui.interact(rect, id, Sense::hover());
                        if ui.rect_contains_pointer(rect)
                            && ui.input(|i| i.pointer.primary_clicked())
                        {
                            emit_link(&hit.target, out, footnote_click);
                        }
                        response.on_hover_cursor(CursorIcon::PointingHand);
                    }
                    if rects.is_empty() || !seen_links.insert((bi, si)) {
                        continue;
                    }
                    let focus_rect = rects
                        .iter()
                        .copied()
                        .reduce(|a, b| a.union(b))
                        .expect("link rects");
                    let response = ui.interact(
                        focus_rect,
                        ui.make_persistent_id(("reader-link", page, bi, si)),
                        Sense::focusable_noninteractive(),
                    );
                    let label = block.link_label(span);
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Link, true, label.as_str())
                    });
                    if response.has_focus() {
                        for rect in &rects {
                            paint_focus_ring(&painter, *rect, palette);
                        }
                    }
                    if focus_activate(ui, &response) {
                        emit_link(&span.target, out, footnote_click);
                    }
                }
            }
        }
    }

    /// Draw the enlarged image overlay on the foreground layer.
    fn show_image_zoom(&self, ui: &Ui) {
        let Some((texture_id, size)) = self.zoom else {
            return;
        };
        let screen = ui.ctx().content_rect();
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            ui.make_persistent_id("reader-image-zoom"),
        ));
        painter.rect_filled(screen, 0.0, Color32::from_black_alpha(190));
        let pad = 24.0;
        let avail_w = (screen.width() - 2.0 * pad).max(1.0);
        let avail_h = (screen.height() - 2.0 * pad).max(1.0);
        let w = size.x.max(1.0);
        let h = size.y.max(1.0);
        let scale = (avail_w / w).min(avail_h / h);
        let shown = Vec2::new(w * scale, h * scale);
        let rect = Rect::from_center_size(screen.center(), shown);
        painter.image(
            texture_id,
            rect,
            Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }

    /// Whether `pos` is inside the reader rect and not covered by another
    /// layer (sidebar overlay, search popup, menu, header).
    fn pointer_over_reader_at(ui: &Ui, rect: Rect, pos: Pos2) -> bool {
        rect.contains(pos)
            && match ui.ctx().layer_id_at(pos) {
                Some(layer) => layer == ui.layer_id(),
                None => true,
            }
    }

    /// Whether the current pointer location belongs to the reading surface.
    /// Without any pointer position (headless wheel input) the reader is the
    /// only intended target.
    fn pointer_over_reader(ui: &Ui, rect: Rect) -> bool {
        match ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos())) {
            Some(pos) => Self::pointer_over_reader_at(ui, rect, pos),
            None => true,
        }
    }

    /// Furthest reachable scroll offset for the active reading mode.
    fn reachable_max_scroll(
        mode: ReadingMode,
        page_starts: &[f32],
        total_height: f32,
        reading_h: f32,
    ) -> f32 {
        match mode {
            ReadingMode::Scroll => (total_height - reading_h).max(0.0),
            ReadingMode::SinglePage => page_starts.last().copied().unwrap_or(0.0),
            ReadingMode::DoublePage => {
                let last = page_starts.len().saturating_sub(1);
                let spread = last - last % 2;
                page_starts.get(spread).copied().unwrap_or(0.0)
            }
        }
    }

    /// Request a chapter boundary turn at most once until a chapter is loaded.
    fn request_chapter_step(
        &mut self,
        forward: bool,
        has_prev: bool,
        has_next: bool,
        out: &mut ReaderOutput,
    ) -> bool {
        if self.turn_pending
            || self.zoom.is_some()
            || self.footnote.is_some()
            || self.marked.is_some()
            || self.drag_anchor.is_some()
        {
            return false;
        }
        if (forward && !has_next) || (!forward && !has_prev) {
            return false;
        }
        self.turn_pending = true;
        self.chapter_step = Some(if forward {
            ChapterStep::Next
        } else {
            ChapterStep::Previous
        });
        if forward {
            out.next_clicked = true;
        } else {
            out.prev_clicked = true;
        }
        self.follow_speech = false;
        self.reveal_marked = false;
        self.scroll_anim = None;
        true
    }

    // -- reading position ---------------------------------------------------

    /// Reading progress inside the current chapter (`0.0` top ..= `1.0` end).
    pub fn chapter_progress(&self) -> f32 {
        if self.layout.is_none() {
            return 0.0;
        }
        if self.max_scroll <= 0.0 {
            return 1.0;
        }
        (self.scroll / self.max_scroll).clamp(0.0, 1.0)
    }

    fn pending_text_position(&self) -> Option<(usize, usize)> {
        let len = self.parsed.blocks.len();
        if len == 0 {
            return None;
        }
        match &self.pending_start {
            PendingScroll::Top | PendingScroll::Fraction(_) => self
                .parsed
                .blocks
                .iter()
                .position(|b| !b.plain_text.is_empty())
                .map(|i| (i, 0))
                .or(Some((0, 0))),
            PendingScroll::Saved { block, char_offset }
            | PendingScroll::Anchor { block, char_offset } => {
                Some(((*block).min(len - 1), *char_offset))
            }
        }
    }

    fn current_text(&self) -> Option<(usize, usize)> {
        if !self.loaded {
            return None;
        }
        if let Some(layout) = &self.layout {
            if let Some(pos) = layout.position_at(self.scroll, self.viewport_h) {
                return Some(pos);
            }
            if let Some(pos) = layout.last_row_position() {
                return Some(pos);
            }
            return Some((0, 0));
        }
        self.pending_text_position().or(Some((0, 0)))
    }

    /// Current reading position (first visible text location).
    pub fn current_position(&self) -> Option<ReadingPosition> {
        if !self.loaded {
            return None;
        }
        let (block, char_offset) = self.current_text().unwrap_or((0, 0));
        Some(ReadingPosition {
            book_id: self.book_id.clone(),
            chapter: self.chapter_path.clone(),
            block,
            char_offset,
        })
    }

    /// `(block, char_offset)` currently at the top of the viewport.
    pub fn visible_anchor(&self) -> Option<(usize, usize)> {
        if !self.loaded {
            return None;
        }
        Some(self.current_text().unwrap_or((0, 0)))
    }

    /// All readable sentences of the chapter in reading order.
    pub fn chapter_sentences(&self) -> Vec<Sentence> {
        if !self.loaded {
            return Vec::new();
        }
        let mut out: Vec<Sentence> = Vec::new();
        for (block_idx, block) in self.parsed.blocks.iter().enumerate() {
            if block.kind == BlockKind::Image || block.plain_text.is_empty() {
                continue;
            }
            let text = speech_block_text(block);
            let sentences = block_sentences(block_idx, &text);
            if sentences.is_empty() && !text.trim().is_empty() {
                // A punctuation-only block had raw sentences before speech
                // filtering; keep the paragraph pause instead of treating it
                // like a decorative divider.
                if !sentence_ranges(&text).is_empty() {
                    continue;
                }
                if let Some(previous) = out.last_mut() {
                    previous.pause = Pause::Sentence;
                }
                continue;
            }
            out.extend(sentences);
        }
        out
    }

    /// Sentences from the visible anchor to the end of the chapter, with their
    /// original character ranges. Starts with the full sentence containing the
    /// anchor; image blocks and whitespace skip to the next readable sentence.
    pub fn speech_sentences(&self) -> Vec<Sentence> {
        if !self.loaded {
            return Vec::new();
        }
        let Some((anchor_block, anchor_offset)) = self.visible_anchor() else {
            return Vec::new();
        };
        let all = self.chapter_sentences();
        let start = sentence_index_at(&all, anchor_block, anchor_offset);
        all.into_iter().skip(start).collect()
    }

    /// Sentences clipped to the current text selection (empty without one).
    pub fn selection_sentences(&self) -> Vec<Sentence> {
        if !self.loaded {
            return Vec::new();
        }
        let Some(((first, lo), (last, hi))) = self.selection else {
            return Vec::new();
        };
        let Some(end_block) = self.parsed.blocks.len().checked_sub(1) else {
            return Vec::new();
        };
        let mut out: Vec<Sentence> = Vec::new();
        for block_idx in first..=last.min(end_block) {
            let Some(block) = self.parsed.blocks.get(block_idx) else {
                break;
            };
            if block.kind == BlockKind::Image || block.plain_text.is_empty() {
                continue;
            }
            let text = speech_block_text(block);
            let chars: Vec<char> = text.chars().collect();
            let from = (if block_idx == first { lo } else { 0 }).min(chars.len());
            let to = (if block_idx == last { hi } else { chars.len() }).min(chars.len());
            if from >= to {
                continue;
            }
            for sentence in block_sentences(block_idx, &text) {
                let start = sentence.start.max(from);
                let end = sentence.end.min(to);
                if start >= end {
                    continue;
                }
                let raw: String = chars[start..end].iter().collect();
                let leading = raw.chars().take_while(|c| c.is_whitespace()).count();
                let trailing = raw.chars().rev().take_while(|c| c.is_whitespace()).count();
                let clipped_start = start + leading;
                let clipped_end = end.saturating_sub(trailing);
                if clipped_start >= clipped_end {
                    continue;
                }
                let clipped: String = raw
                    .chars()
                    .skip(leading)
                    .take(clipped_end - clipped_start)
                    .collect();
                let pause = if clipped_start == sentence.start && clipped_end == sentence.end {
                    sentence.pause
                } else {
                    Pause::Sentence
                };
                if !is_speakable(&clipped) {
                    continue;
                }
                if let Some(previous) = out.last_mut() {
                    if previous.block != block_idx {
                        previous.pause = Pause::Paragraph;
                    }
                }
                out.push(Sentence {
                    block: block_idx,
                    start: clipped_start,
                    end: clipped_end,
                    text: clipped,
                    pause,
                });
            }
        }
        if let Some(last) = out.last_mut() {
            last.pause = Pause::Paragraph;
        }
        out
    }

    /// The sentence currently highlighted by read-aloud, if any.
    pub(crate) fn marked_sentence(&self) -> Option<&Sentence> {
        self.marked.as_ref()
    }

    /// Whether the view still follows the spoken sentence. Cleared by manual
    /// scroll input or seek, and re-armed by `mark_sentence(None)`.
    pub(crate) fn follows_speech(&self) -> bool {
        self.follow_speech
    }

    /// Highlight the sentence being spoken. `None` clears the highlight and
    /// re-arms follow mode for the next playback start.
    pub fn mark_sentence(&mut self, sentence: Option<&Sentence>) {
        match sentence {
            Some(sentence) => {
                let changed = self.marked.as_ref() != Some(sentence);
                self.marked = Some(sentence.clone());
                if changed && self.follow_speech {
                    self.reveal_marked = true;
                }
            }
            None => {
                self.marked = None;
                self.follow_speech = true;
                self.reveal_marked = false;
            }
        }
    }

    /// Text visible at the top of the viewport, for tests and debugging.
    pub fn visible_text(&self, max_chars: usize) -> String {
        let Some((block, offset)) = self.current_text() else {
            return String::new();
        };
        let text = self
            .parsed
            .blocks
            .get(block)
            .map(|b| b.plain_text.as_str())
            .unwrap_or("");
        text.chars().skip(offset).take(max_chars).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        BindingKey, ChapterSource, ErrorKind, KeyBinding, ReadingFont, ReadingMode,
    };
    use crate::platform::Palette;
    use crate::reader::{fonts, parse_chapter, ParsedChapter};
    use crate::sample::{sample_book, SampleBook, SAMPLE_CHAPTER_1, SAMPLE_IMAGE};
    use eframe::egui::{
        Event, FontFamily, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton,
        RawInput, TouchPhase,
    };

    fn test_texts() -> ReaderTexts {
        ReaderTexts {
            next_chapter: "Next chapter".into(),
            prev_chapter: "Previous chapter".into(),
            end_of_book: "End of book".into(),
            image_unavailable: "Image unavailable".into(),
        }
    }

    fn new_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
            max_texture_side: Some(8192),
            ..Default::default()
        };
        let mut warmup = ctx.run_ui(input, |_ui| {});
        // Headless passes never upload textures; drop the pending delta cleanly.
        warmup.textures_delta.clear();
        ctx
    }

    fn load_real_font() -> Option<(String, fonts::SystemFont)> {
        let names = fonts::system_fonts();
        for preferred in ["Arial", "Calibri", "Segoe UI", "Tahoma", "Verdana"] {
            if let Some(name) = names.iter().find(|name| *name == preferred) {
                if let Some(font) = fonts::load_system_font(name) {
                    return Some((name.clone(), font));
                }
            }
        }
        names
            .iter()
            .find_map(|name| fonts::load_system_font(name).map(|font| (name.clone(), font)))
    }

    fn payload_for(parsed: &ParsedChapter, book: Option<&SampleBook>) -> ImagePayload {
        let mut images = ImagePayload::new();
        for block in &parsed.blocks {
            let Some(img) = &block.image else { continue };
            let Some(src) = &img.src else { continue };
            if images.contains_key(src) {
                continue;
            }
            let payload = match book.and_then(|b| b.resource(src)) {
                Some(res) => Ok(res.data.clone()),
                None => Err(ReaderError::invalid_image(src.clone())),
            };
            images.insert(src.clone(), payload);
        }
        images
    }

    fn parse_doc(body: &str) -> ParsedChapter {
        parse_chapter(&ChapterSource {
            path: "OEBPS/text/ch.xhtml".to_owned(),
            xhtml: format!("<html><body>{body}</body></html>"),
        })
    }

    struct Rig {
        ctx: egui::Context,
        view: ReaderView,
        prefs: Preferences,
        palette: Palette,
        texts: ReaderTexts,
        width: f32,
        height: f32,
        has_prev: bool,
        has_next: bool,
        input_enabled: bool,
    }

    impl Rig {
        fn sample(chapter: usize, start: StartPosition) -> Self {
            let book = sample_book();
            let src = &book.chapters[chapter];
            let parsed = parse_chapter(src);
            let images = payload_for(&parsed, Some(&book));
            let mut view = ReaderView::new();
            view.set_chapter(&book.index.id, &src.path, parsed, images, start);
            Self {
                ctx: new_ctx(),
                view,
                prefs: Preferences::default(),
                palette: Palette::light(),
                texts: test_texts(),
                width: 1000.0,
                height: 500.0,
                has_prev: true,
                has_next: false,
                input_enabled: true,
            }
        }

        fn synthetic(body: &str, start: StartPosition) -> Self {
            let parsed = parse_doc(body);
            let images = payload_for(&parsed, None);
            let mut view = ReaderView::new();
            view.set_chapter("test-book", "OEBPS/text/ch.xhtml", parsed, images, start);
            Self {
                ctx: new_ctx(),
                view,
                prefs: Preferences::default(),
                palette: Palette::light(),
                texts: test_texts(),
                width: 1000.0,
                height: 500.0,
                has_prev: false,
                has_next: false,
                input_enabled: true,
            }
        }

        fn show(&mut self, events: Vec<Event>) -> (ReaderOutput, egui::FullOutput) {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(self.width, self.height),
                )),
                max_texture_side: Some(8192),
                events,
                ..Default::default()
            };
            let mut out = ReaderOutput::default();
            let view = &mut self.view;
            let prefs = &self.prefs;
            let palette = &self.palette;
            let texts = &self.texts;
            let ctx = &self.ctx;
            let (hp, hn, ie) = (self.has_prev, self.has_next, self.input_enabled);
            let mut full = ctx.run_ui(input, |ui| {
                out = view.show(ui, prefs, palette, texts, hp, hn, ie);
            });
            // Headless passes never upload textures; drop the pending delta cleanly.
            full.textures_delta.clear();
            (out, full)
        }

        fn plain(&mut self) -> ReaderOutput {
            self.show(Vec::new()).0
        }

        /// Run idle frames until a keyboard scroll ease has settled.
        fn settle(&mut self) {
            for _ in 0..120 {
                if self.view.scroll_anim.is_none() {
                    return;
                }
                self.plain();
            }
            panic!("scroll ease did not settle");
        }

        fn press(&mut self, key: Key) {
            self.show(vec![key_event(key)]);
            self.settle();
        }

        /// Pump idle frames until egui's own animations (scroll bar fade) stop
        /// requesting repaints, so repaint assertions only see reader requests.
        fn pump_until_idle(&mut self) {
            for _ in 0..120 {
                let (_, full) = self.show(Vec::new());
                if repaint_delay(&full) == std::time::Duration::MAX {
                    return;
                }
            }
            panic!("reader never became idle");
        }

        fn layout(&self) -> &ChapterLayout {
            self.view.layout.as_ref().expect("layout")
        }

        /// Screen-space column left for the root ui used in the tests.
        fn col_left(&self) -> f32 {
            let geom = Geometry::compute(&self.prefs, self.width, self.height);
            ((self.width - geom.col_width) * 0.5).max(0.0)
        }

        fn click(&mut self, pos: Pos2) -> ReaderOutput {
            let _ = self.show(vec![Event::PointerMoved(pos)]);
            let _ = self.show(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ]);
            let (out, _) = self.show(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }]);
            out
        }

        /// Show the reader inside `area` and report whether a mouse-wheel
        /// event survived for other widgets after the reader ran.
        fn show_in(
            &mut self,
            events: Vec<Event>,
            area: Rect,
        ) -> (ReaderOutput, egui::FullOutput, bool) {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(self.width, self.height),
                )),
                max_texture_side: Some(8192),
                events,
                ..Default::default()
            };
            let mut out = ReaderOutput::default();
            let mut wheel_left = false;
            let view = &mut self.view;
            let prefs = &self.prefs;
            let palette = &self.palette;
            let texts = &self.texts;
            let ctx = &self.ctx;
            let (hp, hn, ie) = (self.has_prev, self.has_next, self.input_enabled);
            let mut full = ctx.run_ui(input, |ui| {
                ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                    out = view.show(ui, prefs, palette, texts, hp, hn, ie);
                    wheel_left = ui.input(|i| {
                        i.events
                            .iter()
                            .any(|event| matches!(event, egui::Event::MouseWheel { .. }))
                    });
                });
            });
            full.textures_delta.clear();
            (out, full, wheel_left)
        }

        fn click_in(&mut self, pos: Pos2, area: Rect) -> ReaderOutput {
            let _ = self.show_in(vec![Event::PointerMoved(pos)], area);
            let _ = self.show_in(
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
                area,
            );
            let (out, _, _) = self.show_in(
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
                area,
            );
            out
        }

        /// Show a foreground popup over `popup` before the reader renders.
        fn show_under_popup(
            &mut self,
            events: Vec<Event>,
            popup: Rect,
        ) -> (ReaderOutput, egui::FullOutput, bool) {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(self.width, self.height),
                )),
                max_texture_side: Some(8192),
                events,
                ..Default::default()
            };
            let mut out = ReaderOutput::default();
            let mut wheel_left = false;
            let view = &mut self.view;
            let prefs = &self.prefs;
            let palette = &self.palette;
            let texts = &self.texts;
            let ctx = &self.ctx;
            let (hp, hn, ie) = (self.has_prev, self.has_next, self.input_enabled);
            let mut full = ctx.run_ui(input, |ui| {
                let id = ui.make_persistent_id("reader-test-popup");
                egui::Area::new(id)
                    .order(egui::Order::Foreground)
                    .fixed_pos(popup.min)
                    .show(ui.ctx(), |ui| {
                        ui.set_min_size(popup.size());
                    });
                out = view.show(ui, prefs, palette, texts, hp, hn, ie);
                wheel_left = ui.input(|i| {
                    i.events
                        .iter()
                        .any(|event| matches!(event, egui::Event::MouseWheel { .. }))
                });
            });
            full.textures_delta.clear();
            (out, full, wheel_left)
        }
    }

    fn key_event(key: Key) -> Event {
        key_event_with_repeat(key, false)
    }

    fn key_event_with_repeat(key: Key, repeat: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers: Modifiers::NONE,
        }
    }

    fn wheel_event(delta_y: f32) -> Event {
        Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: Vec2::new(0.0, delta_y),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        }
    }

    fn key_event_with_modifiers(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn key_events(key: Key, modifiers: Modifiers) -> Vec<Event> {
        vec![
            key_event_with_modifiers(key, modifiers),
            Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers,
            },
        ]
    }

    #[derive(Clone, Debug)]
    struct AkNode {
        role: egui::accesskit::Role,
        label: String,
        focused: bool,
        rect: Option<Rect>,
    }

    fn ak_nodes(full: &egui::FullOutput) -> Vec<AkNode> {
        let Some(update) = full.platform_output.accesskit_update.as_ref() else {
            return Vec::new();
        };
        update
            .nodes
            .iter()
            .map(|(id, node)| AkNode {
                role: node.role(),
                label: node.label().unwrap_or("").to_owned(),
                focused: update.focus == *id,
                rect: node.bounds().map(|b| {
                    Rect::from_min_max(
                        Pos2::new(b.x0 as f32, b.y0 as f32),
                        Pos2::new(b.x1 as f32, b.y1 as f32),
                    )
                }),
            })
            .collect()
    }

    fn has_focus_ring(full: &egui::FullOutput, target: Rect, color: Color32) -> bool {
        fn walk(shape: &egui::Shape, target: Rect, color: Color32) -> bool {
            match shape {
                egui::Shape::Rect(rect) => {
                    rect.stroke.width >= 1.5
                        && rect.stroke.color == color
                        && (rect.rect.min - target.min).length() < 2.0
                        && (rect.rect.max - target.max).length() < 2.0
                }
                egui::Shape::Vec(shapes) => shapes.iter().any(|shape| walk(shape, target, color)),
                _ => false,
            }
        }
        full.shapes
            .iter()
            .any(|clipped| walk(&clipped.shape, target, color))
    }

    fn show_with_document(
        rig: &mut Rig,
        events: Vec<Event>,
        popup_open: bool,
    ) -> (ReaderOutput, egui::FullOutput) {
        let i18n =
            crate::platform::I18n::load(crate::model::LanguagePref::En, crate::model::Language::En);
        if popup_open {
            egui::Popup::open_id(&rig.ctx, egui::Id::unique("view-test-popup"));
        }
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(rig.width, rig.height),
            )),
            max_texture_side: Some(8192),
            events,
            ..Default::default()
        };
        let mut out = ReaderOutput::default();
        let view = &mut rig.view;
        let prefs = &rig.prefs;
        let palette = &rig.palette;
        let texts = &rig.texts;
        let ctx = &rig.ctx;
        let (hp, hn, ie) = (rig.has_prev, rig.has_next, rig.input_enabled);
        let mut full = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                crate::shelf::chapter::gesture(ui, &i18n, view, &mut Vec::new());
                out = view.show(ui, prefs, palette, texts, hp, hn, ie);
            });
        });
        full.textures_delta.clear();
        (out, full)
    }

    fn focus_document(rig: &mut Rig) {
        rig.ctx
            .memory_mut(|m| m.request_focus(crate::shelf::chapter::document_id()));
    }

    fn tab_to_focused(rig: &mut Rig, role: egui::accesskit::Role, label: &str) -> egui::FullOutput {
        for _ in 0..40 {
            let (_, full) = show_with_document(rig, key_events(Key::Tab, Modifiers::NONE), false);
            if ak_nodes(&full)
                .iter()
                .any(|node| node.focused && node.role == role && node.label == label)
            {
                return full;
            }
        }
        panic!("Tab did not reach {role:?} {label:?}");
    }

    fn selection_key(rig: &mut Rig, key: Key, modifiers: Modifiers) -> ReaderOutput {
        show_with_document(rig, vec![key_event_with_modifiers(key, modifiers)], false).0
    }

    fn ctrl_shift() -> Modifiers {
        Modifiers {
            ctrl: true,
            command: true,
            shift: true,
            ..Modifiers::NONE
        }
    }

    fn focus_reading_document(rig: &mut Rig) {
        focus_document(rig);
        let _ = show_with_document(rig, Vec::new(), false);
    }

    fn repaint_delay(full: &egui::FullOutput) -> std::time::Duration {
        full.viewport_output
            .values()
            .map(|viewport| viewport.repaint_delay)
            .min()
            .expect("viewport output")
    }

    fn row_top_for_offset(layout: &ChapterLayout, block: usize, offset: usize) -> f32 {
        let b = &layout.blocks[block];
        let galley = b.galley.as_ref().expect("galley");
        let mut start = 0usize;
        let mut last = b.y + b.text_y;
        for row in &galley.rows {
            let top = b.y + b.text_y + row.pos.y;
            last = top;
            let count = row_char_count(row);
            if offset < start + count {
                return top;
            }
            start += count;
        }
        last
    }

    fn row_range_for_offset(layout: &ChapterLayout, block: usize, offset: usize) -> (usize, usize) {
        let b = &layout.blocks[block];
        let galley = b.galley.as_ref().expect("galley");
        let mut start = 0usize;
        for row in &galley.rows {
            let count = row_char_count(row);
            if offset < start + count {
                return (start, start + count);
            }
            start += count;
        }
        (start, start)
    }

    const SATZ_ZWEI: &str = "Second section target sentence: the reader finds the second heading even after the font size changed.";

    // ------------------------------------------------------------------
    // Typography / reflow anchoring
    // ------------------------------------------------------------------

    #[test]
    fn same_sentence_stays_at_top_after_font_column_and_window_changes() {
        let mut rig = Rig::sample(
            1,
            StartPosition::Target {
                fragment: Some("satz-zwei".into()),
            },
        );
        let out = rig.plain();
        assert!(!out.anchor_missing);
        assert!(
            rig.view.visible_text(400).starts_with(SATZ_ZWEI),
            "initial top text: {:?}",
            rig.view.visible_text(80)
        );
        let anchor_block = rig.view.visible_anchor().unwrap().0;
        assert_eq!(rig.layout().col_width, 720.0);

        // 1. Font size 20 -> 32.
        rig.prefs.font_size = 32.0;
        let out = rig.plain();
        assert!(
            rig.view.visible_text(400).starts_with(SATZ_ZWEI),
            "after font change: {:?}",
            rig.view.visible_text(80)
        );
        assert_eq!(rig.view.visible_anchor().unwrap().0, anchor_block);
        assert!(!out.position_reset);

        // 2. Column width 720 -> 480.
        rig.prefs.max_column_width = 480.0;
        rig.plain();
        assert_eq!(rig.layout().col_width, 480.0);
        assert!(
            rig.view.visible_text(400).starts_with(SATZ_ZWEI),
            "after column change: {:?}",
            rig.view.visible_text(80)
        );
        assert_eq!(rig.view.visible_anchor().unwrap().0, anchor_block);

        // 3. Window narrowing: max column 720 again, window 1000 -> 620 wide.
        rig.prefs.max_column_width = 720.0;
        rig.width = 620.0;
        rig.plain();
        let narrowed_col = rig.layout().col_width;
        assert!(
            narrowed_col < 620.0 && narrowed_col > 0.0,
            "col={narrowed_col}"
        );
        assert!(
            rig.view.visible_text(400).starts_with(SATZ_ZWEI),
            "after window narrowing: {:?}",
            rig.view.visible_text(80)
        );
        assert_eq!(rig.view.visible_anchor().unwrap().0, anchor_block);

        // 4. Reading position reports the same chapter and block.
        let pos = rig.view.current_position().unwrap();
        assert_eq!(pos.book_id, "sample-book-two-chapters");
        assert_eq!(pos.chapter, "OEBPS/sample/ch2.xhtml");
        assert_eq!(pos.block, anchor_block);
        assert_eq!(pos.char_offset, 0);
    }

    #[test]
    fn mid_paragraph_line_is_restored_after_reflow() {
        let mut rig = Rig::sample(1, StartPosition::ChapterStart);
        rig.height = 300.0;
        rig.plain();
        rig.plain();
        rig.press(Key::PageDown);
        assert!(rig.view.scroll > 250.0, "scroll={}", rig.view.scroll);
        let before = rig.view.visible_anchor().unwrap();
        let row_before = row_range_for_offset(rig.layout(), before.0, before.1);
        assert!(before.1 < row_before.1);
        let old_top_text = rig.view.visible_text(30);

        // Font size 20 -> 32.
        rig.prefs.font_size = 32.0;
        rig.plain();
        let layout = rig.layout();
        let after = rig.view.visible_anchor().unwrap();
        assert_eq!(after.0, before.0, "same block stays at top");
        let row_after = row_range_for_offset(layout, after.0, after.1);
        assert!(
            row_after.0 <= before.1 && before.1 < row_after.1,
            "captured offset {} not in first visible row {:?} (after offset {})",
            before.1,
            row_after,
            after.1
        );
        let top = row_top_for_offset(layout, before.0, before.1);
        assert!(
            (rig.view.scroll - top).abs() < 1.0,
            "scroll={} row top={}",
            rig.view.scroll,
            top
        );
        let first_word = old_top_text.split_whitespace().next().unwrap_or("");
        assert!(
            rig.view.visible_text(200).contains(first_word),
            "old top word {first_word:?} missing in {:?}",
            rig.view.visible_text(80)
        );

        // Column width change keeps the anchored line as well.
        rig.prefs.max_column_width = 420.0;
        rig.plain();
        let after_col = rig.view.visible_anchor().unwrap();
        assert_eq!(after_col.0, before.0);
        let row_after_col = row_range_for_offset(rig.layout(), after_col.0, after_col.1);
        assert!(row_after_col.0 <= before.1 && before.1 < row_after_col.1);
    }

    #[test]
    fn theme_and_font_change_preserve_position_and_update_colors() {
        let mut rig = Rig::sample(
            0,
            StartPosition::Target {
                fragment: Some("nested".into()),
            },
        );
        rig.height = 300.0;
        rig.plain();
        assert!(rig.view.visible_text(100).starts_with("A Nested Section"));
        let before = rig.view.visible_anchor().unwrap();

        rig.palette = Palette::dark();
        rig.plain();
        assert_eq!(rig.view.visible_anchor().unwrap(), before);
        assert!(rig.view.visible_text(100).starts_with("A Nested Section"));
        let dark_link = Palette::dark().link;
        let has_link_color = rig.layout().blocks.iter().any(|b| {
            b.galley
                .as_ref()
                .is_some_and(|g| g.job.sections.iter().any(|s| s.format.color == dark_link))
        });
        assert!(has_link_color, "link colour not updated to dark palette");

        // Switching the reading font to an installed system font rebuilds the
        // layout with it while keeping the visible position.
        let (font_name, system_font) = load_real_font().expect("installed Windows reading font");
        let generation = fonts::generation();
        fonts::apply_system_font(&rig.ctx, Some(system_font));
        rig.plain();
        assert_eq!(fonts::generation(), generation.wrapping_add(1));
        assert_eq!(rig.view.visible_anchor().unwrap(), before);
        assert!(rig.view.visible_text(100).starts_with("A Nested Section"));
        assert_eq!(
            rig.view.layout_key.as_ref().map(|key| key.font_generation),
            Some(fonts::generation())
        );
        let active = fonts::family(ReadingFont::Serif);
        let active_used = rig.layout().blocks.iter().any(|b| {
            b.galley.as_ref().is_some_and(|g| {
                g.job
                    .sections
                    .iter()
                    .any(|s| s.format.font_id.family == active)
            })
        });
        assert!(active_used, "{font_name} not used after switching font");
    }

    #[test]
    fn system_font_switch_rebuilds_layout_and_keeps_position() {
        let mut rig = Rig::sample(
            1,
            StartPosition::Target {
                fragment: Some("satz-zwei".into()),
            },
        );
        rig.height = 300.0;
        rig.plain();
        assert!(rig.view.visible_text(400).starts_with(SATZ_ZWEI));
        let before = rig.view.visible_anchor().unwrap();
        let old_generation = rig.view.layout_key.as_ref().unwrap().font_generation;
        let serif_chain = |rig: &Rig| {
            rig.ctx.fonts(|f| {
                f.definitions()
                    .families
                    .get(&FontFamily::Name(fonts::SERIF_FAMILY.into()))
                    .cloned()
                    .unwrap_or_default()
            })
        };
        assert_eq!(
            serif_chain(&rig).first().map(String::as_str),
            Some("noto-serif-regular")
        );

        let (font_name, system_font) = load_real_font().expect("installed Windows reading font");
        fonts::apply_system_font(&rig.ctx, Some(system_font));
        rig.plain();
        assert!(
            rig.view.layout_key.as_ref().unwrap().font_generation > old_generation,
            "layout key must notice the applied font"
        );
        assert_eq!(rig.view.visible_anchor().unwrap(), before);
        assert!(
            rig.view.visible_text(400).starts_with(SATZ_ZWEI),
            "{font_name}: {:?}",
            rig.view.visible_text(80)
        );
        let chain = serif_chain(&rig);
        assert!(
            chain
                .first()
                .is_some_and(|key| key.starts_with("system-font-")),
            "{font_name}: {chain:?}"
        );
        let active = fonts::family(ReadingFont::Serif);
        let used = rig.layout().blocks.iter().any(|b| {
            b.galley.as_ref().is_some_and(|g| {
                g.job
                    .sections
                    .iter()
                    .any(|s| s.format.font_id.family == active)
            })
        });
        assert!(used, "{font_name} not used in the rebuilt layout");

        // Restoring the embedded fallback (None) reflows back to Noto Serif.
        let system_generation = rig.view.layout_key.as_ref().unwrap().font_generation;
        fonts::apply_system_font(&rig.ctx, None);
        rig.plain();
        assert!(rig.view.layout_key.as_ref().unwrap().font_generation > system_generation);
        assert_eq!(rig.view.visible_anchor().unwrap(), before);
        assert!(rig.view.visible_text(400).starts_with(SATZ_ZWEI));
        assert_eq!(
            serif_chain(&rig).first().map(String::as_str),
            Some("noto-serif-regular")
        );
    }

    #[test]
    fn system_font_bold_italic_runs_and_synthetic_italic() {
        let mut rig = Rig::synthetic(
            "<p>plain <strong>bold</strong> <em>italic</em> <strong><em>both</em></strong></p>",
            StartPosition::ChapterStart,
        );
        let (font_name, system_font) = load_real_font().expect("installed Windows reading font");
        fonts::apply_system_font(&rig.ctx, Some(system_font));
        rig.plain();

        let sections = |rig: &Rig| -> Vec<(FontFamily, bool, bool)> {
            rig.layout()
                .blocks
                .iter()
                .filter_map(|b| b.galley.as_ref())
                .flat_map(|g| g.job.sections.iter())
                .map(|section| {
                    let bold_coord = section
                        .format
                        .coords
                        .as_ref()
                        .iter()
                        .any(|(_, value)| (*value - 700.0).abs() < 0.01);
                    (
                        section.format.font_id.family.clone(),
                        section.format.italics,
                        bold_coord,
                    )
                })
                .collect()
        };
        let regular = fonts::reading_family(false, false);
        let bold = fonts::reading_family(true, false);
        let italic = fonts::reading_family(false, true);
        let bold_italic = fonts::reading_family(true, true);

        let found = sections(&rig);
        assert!(
            found
                .iter()
                .any(|(family, italics, bold_coord)| *family == regular && !italics && !bold_coord),
            "{font_name}: {found:?}"
        );
        assert!(
            found
                .iter()
                .any(|(family, italics, bold_coord)| *family == bold && !italics && *bold_coord),
            "{font_name}: {found:?}"
        );
        let synthetic = fonts::italic_synthetic();
        assert!(
            found
                .iter()
                .any(|(family, italics, bold_coord)| *family == italic
                    && *italics == synthetic
                    && !bold_coord),
            "{font_name} synthetic={synthetic}: {found:?}"
        );
        assert!(
            found
                .iter()
                .any(|(family, italics, bold_coord)| *family == bold_italic
                    && *italics == synthetic
                    && *bold_coord),
            "{font_name} synthetic={synthetic}: {found:?}"
        );
        if font_name == "Arial" {
            assert!(!synthetic, "Arial ships real italic faces");
        }

        // A font without italic faces gets egui's synthetic slant instead.
        fonts::apply_system_font(&rig.ctx, Some(fonts::test_font_without_italic()));
        rig.plain();
        assert!(fonts::italic_synthetic());
        let found = sections(&rig);
        assert!(found
            .iter()
            .any(|(family, italics, _)| *family == italic && *italics));
        assert!(found
            .iter()
            .any(|(family, italics, bold_coord)| *family == bold_italic
                && *italics
                && *bold_coord));
        assert!(found
            .iter()
            .any(|(family, italics, _)| *family == regular && !italics));
    }

    #[test]
    fn invalidate_layout_rebuilds_colours_and_keeps_position() {
        let mut rig = Rig::sample(
            0,
            StartPosition::Target {
                fragment: Some("nested".into()),
            },
        );
        rig.height = 300.0;
        rig.plain();
        let before = rig.view.visible_anchor().unwrap();

        // The coordinator applies a deferred theme switch by invalidating the
        // layout once egui's new theme is active.
        rig.palette = Palette::dark();
        rig.plain();
        rig.view.invalidate_layout();
        assert!(rig.view.layout_key.is_none());
        rig.plain();

        assert!(rig.view.layout_key.is_some());
        assert_eq!(rig.view.visible_anchor().unwrap(), before);
        assert!(rig.view.visible_text(100).starts_with("A Nested Section"));
        let dark_text = Palette::dark().text;
        let mut saw_dark_text = false;
        for section in rig
            .layout()
            .blocks
            .iter()
            .filter_map(|b| b.galley.as_ref())
            .flat_map(|g| g.job.sections.iter())
        {
            assert_ne!(
                section.format.color,
                Palette::light().text,
                "stale light-palette colour survived invalidation"
            );
            saw_dark_text |= section.format.color == dark_text;
        }
        assert!(
            saw_dark_text,
            "dark palette text colour missing after rebuild"
        );
    }

    #[test]
    fn real_bold_italic_families_sizes_and_colors() {
        let mut rig = Rig::sample(0, StartPosition::ChapterStart);
        rig.height = 900.0;
        rig.plain();
        let palette = rig.palette;
        let layout = rig.layout();

        // Heading block: h1 = 1.6 * 20, bold family.
        let h1 = layout.blocks.first().expect("first block");
        let galley = h1.galley.as_ref().unwrap();
        let h1_sec = &galley.job.sections[0];
        assert_eq!(h1_sec.format.font_id.size, 32.0);
        assert_eq!(
            h1_sec.format.font_id.family,
            FontFamily::Name(fonts::SERIF_BOLD_FAMILY.into())
        );
        assert_eq!(h1_sec.format.color, palette.text);
        let expected_lh = 32.0 * (1.5_f32 * 0.9).max(1.1);
        assert!((h1_sec.format.line_height.unwrap() - expected_lh).abs() < 0.01);

        // Italic and bold runs use the real italic/bold families.
        let italic_family = FontFamily::Name(fonts::SERIF_ITALIC_FAMILY.into());
        let bold_family = FontFamily::Name(fonts::SERIF_BOLD_FAMILY.into());
        let para = layout
            .blocks
            .iter()
            .find(|b| {
                b.galley.as_ref().is_some_and(|g| {
                    g.job
                        .sections
                        .iter()
                        .any(|s| s.format.font_id.family == italic_family)
                })
            })
            .expect("paragraph with italic run");
        let sections = &para.galley.as_ref().unwrap().job.sections;
        assert!(sections
            .iter()
            .any(|s| s.format.font_id.family == italic_family));
        assert!(sections
            .iter()
            .any(|s| s.format.font_id.family == bold_family));
        assert!(sections
            .iter()
            .any(|s| s.format.font_id.family == fonts::family(ReadingFont::Serif)));
        assert!(sections.iter().all(|s| s.format.font_id.size == 20.0));
        assert!(sections.iter().all(|s| s.format.color == palette.text));

        // Link runs are underlined and coloured with palette.link.
        let link_block = layout
            .blocks
            .iter()
            .find(|b| !b.links.is_empty())
            .expect("link block");
        let link_sections: Vec<_> = link_block
            .galley
            .as_ref()
            .unwrap()
            .job
            .sections
            .iter()
            .filter(|s| s.format.color == palette.link)
            .collect();
        assert!(!link_sections.is_empty());
        assert!(link_sections.iter().all(|s| s.format.underline.width > 0.0));

        // Quote block is marked for background drawing.
        assert!(layout.blocks.iter().any(|b| b.quote));

        // List items: bullets in chapter 1, ordered markers in chapter 2.
        let markers: Vec<String> = layout
            .blocks
            .iter()
            .filter_map(|b| b.marker.as_ref())
            .map(|(g, _)| g.job.text.clone())
            .collect();
        assert_eq!(markers.len(), 2);
        assert!(markers.iter().all(|m| m == "\u{2022}"));

        let mut ordered_rig = Rig::sample(1, StartPosition::ChapterStart);
        ordered_rig.height = 3000.0;
        ordered_rig.plain();
        let ordered: Vec<String> = ordered_rig
            .layout()
            .blocks
            .iter()
            .filter_map(|b| b.marker.as_ref())
            .map(|(g, _)| g.job.text.clone())
            .collect();
        assert_eq!(ordered, vec!["1.".to_owned(), "2.".to_owned()]);
    }

    #[test]
    fn layout_text_char_counts_match_plain_text() {
        for chapter in 0..2 {
            let mut rig = Rig::sample(chapter, StartPosition::ChapterStart);
            rig.height = 3000.0;
            rig.plain();
            let blocks = &rig.view.parsed.blocks;
            let layout = rig.layout();
            assert_eq!(blocks.len(), layout.blocks.len());
            for (block, laid) in blocks.iter().zip(layout.blocks.iter()) {
                if laid.text_len == 0 {
                    assert_eq!(block.kind, BlockKind::Image);
                    assert_eq!(block.plain_text, "");
                    continue;
                }
                let galley = laid.galley.as_ref().expect("text galley");
                assert_eq!(
                    galley.job.text.chars().count(),
                    block.plain_text.chars().count()
                );
                assert_eq!(galley.job.text.replace('\n', " "), block.plain_text);
                let row_chars: usize = galley.rows.iter().map(row_char_count).sum();
                assert_eq!(row_chars, block.plain_text.chars().count());
            }
        }
    }

    // ------------------------------------------------------------------
    // Start positions
    // ------------------------------------------------------------------

    #[test]
    fn target_fragment_puts_heading_at_top() {
        let mut rig = Rig::sample(
            1,
            StartPosition::Target {
                fragment: Some("zweiter-abschnitt".into()),
            },
        );
        let anchor = rig.view.anchor("zweiter-abschnitt").expect("anchor");
        let pos = rig.view.current_position().unwrap();
        assert_eq!(
            (pos.block, pos.char_offset),
            (anchor.block, anchor.char_offset)
        );

        let out = rig.plain();
        assert!(!out.anchor_missing);
        assert!(
            rig.view.visible_text(60).starts_with("Second Section"),
            "top: {:?}",
            rig.view.visible_text(60)
        );
        let block_top = rig.layout().blocks[anchor.block].y;
        assert!(
            (rig.view.scroll - block_top).abs() < 0.6,
            "scroll={} block_top={}",
            rig.view.scroll,
            block_top
        );
    }

    #[test]
    fn missing_fragment_starts_at_top_and_reports_once() {
        let mut rig = Rig::sample(
            1,
            StartPosition::Target {
                fragment: Some("nope".into()),
            },
        );
        let (out, _) = rig.show(Vec::new());
        assert!(out.anchor_missing);
        assert_eq!(rig.view.scroll, 0.0);
        assert!(rig
            .view
            .visible_text(60)
            .starts_with("Chapter 2: The Second Chapter"));
        let (out, _) = rig.show(Vec::new());
        assert!(!out.anchor_missing);
        let (out, _) = rig.show(Vec::new());
        assert!(!out.anchor_missing);

        let mut rig = Rig::sample(1, StartPosition::Target { fragment: None });
        let (out, _) = rig.show(Vec::new());
        assert!(!out.anchor_missing);
        assert_eq!(rig.view.scroll, 0.0);
        let mut rig = Rig::sample(1, StartPosition::ChapterStart);
        let (out, _) = rig.show(Vec::new());
        assert!(!out.anchor_missing);
        assert_eq!(rig.view.scroll, 0.0);
    }

    #[test]
    fn in_paragraph_anchor_scrolls_to_its_line() {
        let mut rig = Rig::sample(
            1,
            StartPosition::Target {
                fragment: Some("inline-anchor".into()),
            },
        );
        let anchor = rig.view.anchor("inline-anchor").expect("anchor");
        assert!(anchor.char_offset > 0);
        rig.height = 400.0;
        let out = rig.plain();
        assert!(!out.anchor_missing);
        let block = &rig.layout().blocks[anchor.block];
        let galley = block.galley.as_ref().unwrap();
        let mut start = 0usize;
        let mut row_top = block.y + block.text_y;
        for row in &galley.rows {
            let top = block.y + block.text_y + row.pos.y;
            let count = row_char_count(row);
            if anchor.char_offset < start + count {
                row_top = top;
                break;
            }
            start += count;
        }
        assert!(
            (rig.view.scroll - row_top).abs() < 0.6,
            "scroll={} row_top={}",
            rig.view.scroll,
            row_top
        );
        let (b, o) = rig.view.visible_anchor().unwrap();
        assert_eq!(b, anchor.block);
        let range = row_range_for_offset(rig.layout(), b, o);
        assert!(range.0 <= anchor.char_offset && anchor.char_offset < range.1);
    }

    #[test]
    fn saved_position_is_validated_and_restored() {
        let body = "<p>First paragraph text.</p><p>Second paragraph with a saved sentence.</p>";
        let block = 1usize;
        let mut rig = Rig::synthetic(
            body,
            StartPosition::Saved {
                block,
                char_offset: 13,
            },
        );
        rig.height = 60.0; // short viewport so the saved line can be scrolled to the top
        let (out, _) = rig.show(Vec::new());
        assert!(!out.position_reset);
        let (b, o) = rig.view.visible_anchor().unwrap();
        assert_eq!(b, block);
        let range = row_range_for_offset(rig.layout(), b, o);
        assert!(range.0 <= 13 && 13 < range.1);
        assert!(rig.view.visible_text(40).contains("saved sentence"));

        // Invalid block index.
        let mut rig = Rig::sample(
            1,
            StartPosition::Saved {
                block: 999,
                char_offset: 0,
            },
        );
        let (out, _) = rig.show(Vec::new());
        assert!(out.position_reset);
        assert_eq!(rig.view.scroll, 0.0);
        assert!(rig
            .view
            .visible_text(60)
            .starts_with("Chapter 2: The Second Chapter"));
        let (out, _) = rig.show(Vec::new());
        assert!(!out.position_reset);

        // Invalid offset (beyond the block text).
        let mut rig = Rig::sample(
            1,
            StartPosition::Saved {
                block: 1,
                char_offset: 100_000,
            },
        );
        let (out, _) = rig.show(Vec::new());
        assert!(out.position_reset);
        assert_eq!(rig.view.scroll, 0.0);
        let (out, _) = rig.show(Vec::new());
        assert!(!out.position_reset);

        // Offset equal to the text length is valid and lands on the last line.
        let len = rig.view.parsed.blocks[1].plain_text.chars().count();
        let mut rig2 = Rig::sample(
            1,
            StartPosition::Saved {
                block: 1,
                char_offset: len,
            },
        );
        rig2.height = 60.0; // make scrolling possible for this short target
        let (out, _) = rig2.show(Vec::new());
        assert!(!out.position_reset);
        assert_eq!(rig2.view.visible_anchor().unwrap().0, 1);
    }

    // ------------------------------------------------------------------
    // Text selection
    // ------------------------------------------------------------------

    fn text_point(view: &ReaderView, block: usize, offset: usize, right: bool) -> Pos2 {
        let b = &view.layout.as_ref().expect("layout").blocks[block];
        let galley = b.galley.as_ref().expect("text galley");
        let mut start = 0usize;
        let mut last = b.y + b.text_y;
        for row in &galley.rows {
            let glyphs = row.glyphs.len();
            let count = glyphs + usize::from(row.ends_with_newline);
            let y = b.y + b.text_y + row.pos.y + row.size.y * 0.5;
            last = y;
            if offset < start + glyphs {
                let glyph = &row.glyphs[offset - start];
                let x = if right {
                    glyph.pos.x + glyph.advance_width - 1.0
                } else {
                    glyph.pos.x + 1.0
                };
                return view.article_origin + egui::vec2(b.text_x + row.pos.x + x, y);
            }
            start += count;
        }
        view.article_origin + egui::vec2(b.text_x + 1.0, last)
    }

    #[test]
    fn long_chapter_drag_selection_keeps_anchor_without_link_or_scroll() {
        let mut body = String::new();
        for i in 0..30 {
            body.push_str(&format!(
                "<p>Absatz {i:02} mit <a href='#end'>Link {i:02}</a> und Öl.</p>"
            ));
        }
        body.push_str("<p id='end'>Ende.</p>");
        let mut r = Rig::synthetic(&body, StartPosition::ChapterStart);
        r.width = 600.0;
        r.height = 300.0;
        let i18n = crate::platform::I18n::load(LanguagePref::En, crate::model::Language::En);
        let mut draw = |events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(r.width, r.height),
                )),
                events,
                ..Default::default()
            };
            let mut out = ReaderOutput::default();
            let mut full = r.ctx.run_ui(input, |ui| {
                crate::shelf::chapter::gesture(ui, &i18n, &mut r.view, &mut vec![]);
                out = r
                    .view
                    .show(ui, &r.prefs, &r.palette, &r.texts, false, false, true);
            });
            full.textures_delta.clear();
            let link_start = r
                .view
                .layout
                .as_ref()
                .and_then(|l| l.blocks[0].links.first().map(|s| s.start))
                .unwrap_or(0);
            let max_scroll = r
                .view
                .layout
                .as_ref()
                .map(|l| (l.total_height - r.height).max(0.0))
                .unwrap_or(0.0);
            (
                out.link_clicked,
                r.view.selected_text(),
                r.view.selection,
                r.view.scroll,
                max_scroll,
                text_point(&r.view, 0, 0, false),
                text_point(&r.view, 0, link_start, false),
                text_point(&r.view, 2, 5, true),
            )
        };
        let (_, _, _, scroll0, max_scroll, p_start, p_link, p_end) = draw(vec![]);
        assert!(
            max_scroll > 500.0,
            "chapter must be scrollable: {max_scroll}"
        );
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };

        // Forward drag across paragraphs.
        draw(vec![Event::PointerMoved(p_start)]);
        draw(vec![button(p_start, true)]);
        draw(vec![Event::PointerMoved(p_end)]);
        let (link, selected, forward_sel, scroll, ..) = draw(vec![button(p_end, false)]);
        assert_eq!(link, None, "dragging must not open a link");
        assert_eq!(scroll, scroll0, "dragging must not scroll the reading area");
        let selected = selected.expect("forward selection");
        assert!(selected.starts_with("Absatz 00"), "{selected:?}");
        assert!(selected.contains("\n\nAbsatz 01"), "{selected:?}");
        assert!(selected.contains("Link 01"), "{selected:?}");
        assert_eq!(forward_sel.unwrap().0, (0, 0));

        // Reverse drag selects the same range without scrolling.
        draw(vec![Event::PointerMoved(p_end)]);
        draw(vec![button(p_end, true)]);
        draw(vec![Event::PointerMoved(p_start)]);
        let (link, reverse_text, reverse_sel, scroll, ..) = draw(vec![button(p_start, false)]);
        assert_eq!(link, None);
        assert_eq!(scroll, scroll0);
        assert_eq!(reverse_sel, forward_sel);
        assert_eq!(reverse_text.as_deref(), Some(selected.as_str()));

        // Drag that begins on a link selects text and releases inside it
        // without opening the link or moving the scroll area.
        let p_link_end = p_link + egui::vec2(20.0, 0.0);
        draw(vec![Event::PointerMoved(p_link)]);
        draw(vec![button(p_link, true)]);
        draw(vec![Event::PointerMoved(p_link_end)]);
        let (link, link_text, _, scroll, ..) = draw(vec![button(p_link_end, false)]);
        assert_eq!(link, None, "drag from a link must not open it");
        assert_eq!(scroll, scroll0);
        let link_text = link_text
            .expect("drag from a link selects text")
            .trim()
            .to_owned();
        assert!(
            !link_text.is_empty() && "Link 00".starts_with(&link_text),
            "link text must be selectable: {link_text:?}"
        );

        // Scrolling while the primary button stays held keeps the selection
        // start on the original text, not on whatever is at that screen spot.
        draw(vec![Event::PointerMoved(p_start)]);
        draw(vec![button(p_start, true)]);
        let (_, _, _, scroll_before, ..) = draw(vec![]);
        draw(vec![wheel_event(-80.0)]);
        for _ in 0..30 {
            draw(vec![]);
        }
        draw(vec![Event::PointerMoved(p_end)]);
        let (_, selected, anchor_after, scroll_after, ..) = draw(vec![button(p_end, false)]);
        assert!(
            scroll_after > scroll_before + 10.0,
            "wheel must scroll during the drag: {scroll_before} -> {scroll_after}"
        );
        let anchor_after = anchor_after.expect("selection after scroll");
        assert_eq!(
            anchor_after.0,
            (0, 0),
            "selection start must stay on the original text: {anchor_after:?}"
        );
        assert!(
            selected
                .as_deref()
                .is_some_and(|text| text.starts_with("Absatz 00")),
            "{selected:?}"
        );
    }

    #[test]
    fn selection_uses_text_offsets_and_resets_on_clear_and_chapter_switch() {
        let body = "<p>Das Öl <a href='#x'>ist</a></p><p>grün heute.</p>";
        let mut r = Rig::synthetic(body, StartPosition::ChapterStart);
        r.plain();
        r.view.selection = Some(((0, 4), (1, 4)));
        assert_eq!(r.view.selected_text().as_deref(), Some("Öl ist\n\ngrün"));
        assert!(
            r.view.parsed.blocks[0].plain_text.len()
                > r.view.parsed.blocks[0].plain_text.chars().count(),
            "umlauts use multiple bytes but one character offset"
        );
        r.view.drag_anchor = Some((0, 4));
        r.view.clear();
        assert_eq!(r.view.selected_text(), None);
        assert_eq!(r.view.selection, None);
        assert_eq!(r.view.drag_anchor, None);

        let mut r = Rig::synthetic(body, StartPosition::ChapterStart);
        r.plain();
        r.view.selection = Some(((0, 0), (1, 3)));
        r.view.drag_anchor = Some((0, 0));
        assert_eq!(r.view.selected_text().as_deref(), Some("Das Öl ist\n\ngrü"));
        let parsed = r.view.parsed.clone();
        r.view.set_chapter(
            "test-book",
            "OEBPS/text/ch.xhtml",
            parsed,
            ImagePayload::new(),
            StartPosition::ChapterStart,
        );
        assert_eq!(r.view.selected_text(), None);
        assert_eq!(r.view.selection, None);
        assert_eq!(r.view.drag_anchor, None);
    }

    #[test]
    fn pointer_selection_copies_across_link_and_paragraph_then_selects_word() {
        let mut r = Rig::synthetic(
            "<p>Blau <a href='#end'>Öl</a></p><p id='end'>grün heute.</p>",
            StartPosition::ChapterStart,
        );
        let i18n = crate::platform::I18n::load(LanguagePref::En, crate::model::Language::En);
        let mut draw = |events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(900., 540.))),
                events,
                ..Default::default()
            };
            let mut output = r.ctx.run_ui(input, |ui| {
                crate::shelf::chapter::gesture(ui, &i18n, &mut r.view, &mut vec![]);
                r.view
                    .show(ui, &r.prefs, &r.palette, &r.texts, false, false, true);
            });
            output.textures_delta.clear();
            let point = |index: usize, x: f32| {
                let b = &r.view.layout.as_ref().unwrap().blocks[index];
                r.view.article_origin + egui::vec2(b.text_x + x, b.y + b.text_y + b.height * 0.5)
            };
            (
                point(0, 0.),
                point(1, 270.),
                r.view.selected_text(),
                output.platform_output.commands,
            )
        };
        let (start, end, _, _) = draw(vec![]);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        draw(vec![Event::PointerMoved(start)]);
        draw(vec![button(start, true)]);
        draw(vec![Event::PointerMoved(end)]);
        draw(vec![button(end, false)]);
        let (_, _, text, commands) = draw(vec![Event::Copy]);
        assert_eq!(text.as_deref(), Some("Blau Öl\n\ngrün heute."));
        assert!(commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if Some(t) == text.as_ref())));
        let p = start + egui::vec2(10., 0.);
        draw(vec![Event::PointerMoved(p)]);
        for expected in [None, Some("Blau"), Some("Blau Öl")] {
            draw(vec![button(p, true)]);
            assert_eq!(draw(vec![button(p, false)]).2.as_deref(), expected);
        }
    }

    #[test]
    fn selection_copy_keeps_paragraph_breaks_not_screen_wraps_and_triple_click_selects_paragraph() {
        let first = "Eins zwei drei vier fünf sechs sieben acht neun zehn elf zwölf.";
        let second = "Zweiter Absatz mit Öl und Licht.";
        let body = format!("<p>{first}</p><p>{second}</p>");
        let mut r = Rig::synthetic(&body, StartPosition::ChapterStart);
        r.width = 360.0;
        r.height = 500.0;
        let i18n = crate::platform::I18n::load(LanguagePref::En, crate::model::Language::En);
        let mut draw = |events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(r.width, r.height),
                )),
                events,
                ..Default::default()
            };
            let mut output = r.ctx.run_ui(input, |ui| {
                crate::shelf::chapter::gesture(ui, &i18n, &mut r.view, &mut vec![]);
                r.view
                    .show(ui, &r.prefs, &r.palette, &r.texts, false, false, true);
            });
            output.textures_delta.clear();
            let layout = r.view.layout.as_ref().unwrap();
            let point = |index: usize, top: bool, right: bool| {
                let b = &layout.blocks[index];
                let galley = b.galley.as_ref().unwrap();
                let y = if top { 1.0 } else { galley.size().y - 1.0 };
                let x = if right { b.width } else { 0.0 };
                r.view.article_origin + egui::vec2(b.text_x + x, b.y + b.text_y + y)
            };
            let rows = layout.blocks[0].galley.as_ref().unwrap().rows.len();
            let points = (
                point(0, true, false),
                point(0, false, true),
                point(1, true, false),
                point(1, false, true),
            );
            (points, rows, r.view.selected_text(), r.view.selection)
        };
        let ((start0, end0, start1, end1), rows, _, _) = draw(vec![]);
        assert!(rows > 1, "first paragraph must wrap across screen rows");
        let button = |pos, button, pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        };

        draw(vec![Event::PointerMoved(start0)]);
        draw(vec![button(start0, PointerButton::Primary, true)]);
        draw(vec![Event::PointerMoved(end0)]);
        draw(vec![button(end0, PointerButton::Primary, false)]);
        assert_eq!(draw(vec![]).2.as_deref(), Some(first));

        draw(vec![Event::PointerMoved(start0)]);
        draw(vec![button(start0, PointerButton::Primary, true)]);
        draw(vec![Event::PointerMoved(end1)]);
        draw(vec![button(end1, PointerButton::Primary, false)]);
        let selected = draw(vec![]).2.expect("multi-paragraph selection");
        assert_eq!(selected, format!("{first}\n\n{second}"));
        assert_eq!(selected.matches("\n\n").count(), 1);
        assert!(!selected.replace("\n\n", " ").contains('\n'));

        let p = start1 + egui::vec2(20.0, 10.0);
        draw(vec![Event::PointerMoved(p)]);
        for expected in [None, Some("Zweiter"), Some(second)] {
            draw(vec![button(p, PointerButton::Primary, true)]);
            assert_eq!(
                draw(vec![button(p, PointerButton::Primary, false)])
                    .2
                    .as_deref(),
                expected
            );
        }
        let selected_before = draw(vec![]).3;
        assert_eq!(selected_before, Some(((1, 0), (1, second.chars().count()))));
        for pressed in [true, false] {
            draw(vec![button(p, PointerButton::Secondary, pressed)]);
        }
        assert_eq!(
            draw(vec![]).3,
            selected_before,
            "right-click inside the selection keeps it"
        );
    }

    // ------------------------------------------------------------------
    // Keyboard scrolling
    // ------------------------------------------------------------------

    #[test]
    fn page_keys_scroll_by_ninety_percent_and_respect_input_enabled() {
        let mut rig = Rig::sample(1, StartPosition::ChapterStart);
        rig.height = 300.0;
        rig.plain();
        rig.pump_until_idle();
        assert_eq!(rig.view.scroll, 0.0);
        let progress = rig.view.chapter_progress();

        // Trigger frame starts the short ease and requests another frame.
        let (_, full) = rig.show(vec![key_event(Key::PageDown)]);
        assert!(
            rig.view.scroll > 0.0 && rig.view.scroll < 270.0,
            "expected intermediate scroll, got {}",
            rig.view.scroll
        );
        assert!(rig.view.scroll_anim.is_some());
        assert!(
            repaint_delay(&full) <= super::SCROLL_FRAME_DELAY,
            "active ease must schedule the next paced frame"
        );

        // Intermediate frames move toward the destination without jumping.
        let mut prev = rig.view.scroll;
        for _ in 0..3 {
            rig.plain();
            assert!(rig.view.scroll > prev, "ease stalled at {prev}");
            assert!(rig.view.scroll < 270.0);
            prev = rig.view.scroll;
        }
        assert!(rig.view.chapter_progress() > progress);

        // Settles exactly at the original 90% page distance and stops repainting.
        rig.settle();
        assert!(
            (rig.view.scroll - 270.0).abs() < 1.0,
            "scroll={}",
            rig.view.scroll
        );
        let (_, idle) = rig.show(Vec::new());
        assert_eq!(
            repaint_delay(&idle),
            std::time::Duration::MAX,
            "idle reader must not request repaints"
        );
        let after_down = rig.view.scroll;

        rig.show(vec![key_event(Key::PageDown)]);
        assert!(
            rig.view.scroll > after_down && rig.view.scroll < 540.0,
            "scroll={}",
            rig.view.scroll
        );
        rig.settle();
        assert!(
            (rig.view.scroll - 540.0).abs() < 1.0,
            "scroll={}",
            rig.view.scroll
        );
        let moved = rig.view.visible_anchor().unwrap();
        assert!(moved.0 > 0 || moved.1 > 0);

        rig.show(vec![key_event(Key::PageUp)]);
        assert!(
            rig.view.scroll > after_down && rig.view.scroll < 540.0,
            "scroll={}",
            rig.view.scroll
        );
        rig.settle();
        assert!(
            (rig.view.scroll - after_down).abs() < 1.0,
            "scroll={}",
            rig.view.scroll
        );

        // input_enabled = false cancels an active ease and ignores keys.
        rig.show(vec![key_event(Key::PageDown)]);
        assert!(rig.view.scroll_anim.is_some());
        let before_disable = rig.view.scroll;
        rig.input_enabled = false;
        rig.show(Vec::new());
        assert!(rig.view.scroll_anim.is_none(), "disable cancels the ease");
        assert!((rig.view.scroll - before_disable).abs() < 0.01);
        let canceled_at = rig.view.scroll;
        rig.show(vec![key_event(Key::PageDown)]);
        assert!(rig.view.scroll_anim.is_none());
        assert_eq!(rig.view.scroll, canceled_at);
        // Drain egui's two-frame input repaint, then the reader stays idle.
        rig.plain();
        let (_, idle) = rig.show(Vec::new());
        assert_eq!(repaint_delay(&idle), std::time::Duration::MAX);
        assert_eq!(
            rig.view.scroll, canceled_at,
            "canceled ease must not resume"
        );
        rig.input_enabled = true;

        // Clamped at the bottom: repeated PageDown never exceeds max scroll.
        for _ in 0..20 {
            rig.show(vec![key_event(Key::PageDown)]);
            rig.settle();
        }
        let max_scroll = (rig.layout().total_height - rig.height).max(0.0);
        assert!((rig.view.scroll - max_scroll).abs() < 1.0);
        let pos = rig.view.current_position().unwrap();
        assert_eq!(pos.chapter, "OEBPS/sample/ch2.xhtml");
    }

    #[test]
    fn arrow_keys_scroll_one_line_and_respect_input_enabled() {
        let mut rig = Rig::sample(1, StartPosition::ChapterStart);
        rig.height = 300.0;
        rig.plain();
        let line = (rig.prefs.font_size * rig.prefs.line_height).clamp(16.0, 80.0);
        assert_eq!(rig.view.scroll, 0.0);

        rig.show(vec![key_event(Key::ArrowDown)]);
        assert!(
            rig.view.scroll > 0.0 && rig.view.scroll < line,
            "scroll={} line={line}",
            rig.view.scroll
        );
        rig.settle();
        assert!(
            (rig.view.scroll - line).abs() < 1.0,
            "scroll={} line={line}",
            rig.view.scroll
        );
        rig.show(vec![key_event(Key::ArrowDown)]);
        assert!(rig.view.scroll > line && rig.view.scroll < 2.0 * line);
        rig.settle();
        assert!(
            (rig.view.scroll - 2.0 * line).abs() < 1.0,
            "scroll={}",
            rig.view.scroll
        );
        rig.show(vec![key_event(Key::ArrowUp)]);
        assert!(rig.view.scroll > line && rig.view.scroll < 2.0 * line);
        rig.settle();
        assert!(
            (rig.view.scroll - line).abs() < 1.0,
            "scroll={}",
            rig.view.scroll
        );

        // While a dialog/overlay owns the input, arrow keys do nothing and
        // any running ease is cancelled.
        rig.show(vec![key_event(Key::ArrowDown)]);
        assert!(rig.view.scroll_anim.is_some());
        let before = rig.view.scroll;
        rig.input_enabled = false;
        rig.plain();
        assert!(rig.view.scroll_anim.is_none());
        let canceled = rig.view.scroll;
        assert!((canceled - before).abs() < 0.01);
        rig.show(vec![key_event(Key::ArrowDown)]);
        assert_eq!(rig.view.scroll, canceled);
        assert!(rig.view.scroll_anim.is_none());
        rig.plain();
        assert_eq!(rig.view.scroll, canceled);
        rig.input_enabled = true;

        // Clamped at both ends.
        for _ in 0..200 {
            rig.show(vec![key_event(Key::ArrowDown)]);
        }
        rig.settle();
        let max_scroll = (rig.layout().total_height - rig.height).max(0.0);
        assert!((rig.view.scroll - max_scroll).abs() < 1.0);
        for _ in 0..400 {
            rig.show(vec![key_event(Key::ArrowUp)]);
        }
        rig.settle();
        assert_eq!(rig.view.scroll, 0.0);
        assert!(rig.view.scroll_anim.is_none());
    }

    #[test]
    fn scroll_keys_follow_configurable_bindings() {
        let mut rig = Rig::sample(1, StartPosition::ChapterStart);
        rig.height = 300.0;
        rig.plain();
        assert_eq!(rig.view.scroll, 0.0);

        // Default: PageDown pages, Space does nothing.
        rig.show(vec![key_event(Key::Space)]);
        assert_eq!(rig.view.scroll, 0.0, "Space is unbound by default");
        assert!(rig.view.scroll_anim.is_none());
        rig.show(vec![key_event(Key::PageDown)]);
        assert!(rig.view.scroll > 0.0 && rig.view.scroll < 270.0);
        rig.settle();
        assert!((rig.view.scroll - 270.0).abs() < 1.0);

        // Rebind PageDown to Space and ArrowDown/ArrowUp is also remappable.
        rig.prefs
            .keyboard
            .assign(
                ShortcutCommand::PageDown,
                0,
                KeyBinding::new(BindingKey::Space),
            )
            .unwrap();
        rig.prefs.keyboard.remove(ShortcutCommand::LineUp, 0);
        let before = rig.view.scroll;
        rig.show(vec![key_event(Key::PageDown)]);
        assert!(rig.view.scroll_anim.is_none());
        assert_eq!(rig.view.scroll, before, "old PageDown binding is ignored");
        rig.show(vec![key_event(Key::Space)]);
        rig.settle();
        assert!(
            (rig.view.scroll - (before + 270.0).min(rig.layout().total_height - 300.0)).abs() < 1.0,
            "Space now pages down: scroll={}",
            rig.view.scroll
        );
        let after_space = rig.view.scroll;
        rig.show(vec![key_event(Key::ArrowUp)]);
        assert!(rig.view.scroll_anim.is_none());
        assert_eq!(rig.view.scroll, after_space, "cleared binding does nothing");

        // Rebinding line scroll to Ctrl+J moves by one line; plain J does nothing.
        rig.prefs
            .keyboard
            .assign(
                ShortcutCommand::LineDown,
                0,
                KeyBinding::ctrl(BindingKey::J),
            )
            .unwrap();
        let before = rig.view.scroll;
        rig.show(vec![key_event(Key::J)]);
        assert!(rig.view.scroll_anim.is_none());
        assert_eq!(rig.view.scroll, before);
        let line = (rig.prefs.font_size * rig.prefs.line_height).clamp(16.0, 80.0);
        rig.show(vec![Event::Key {
            key: Key::J,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers {
                ctrl: true,
                ..Modifiers::NONE
            },
        }]);
        assert!(rig.view.scroll > before && rig.view.scroll < before + line);
        rig.settle();
        assert!(
            (rig.view.scroll - (before + line).min(rig.layout().total_height - 300.0)).abs() < 1.0,
            "Ctrl+J scrolls one line: scroll={}",
            rig.view.scroll
        );
    }

    #[test]
    fn held_key_repeats_accumulate_and_direction_change_rebases_ease() {
        let mut rig = Rig::sample(1, StartPosition::ChapterStart);
        rig.height = 300.0;
        rig.plain();
        let line = (rig.prefs.font_size * rig.prefs.line_height).clamp(16.0, 80.0);
        assert_eq!(rig.view.scroll, 0.0);

        // First press plus two held-key repeats accumulate three lines.
        rig.show(vec![key_event(Key::ArrowDown)]);
        rig.show(vec![key_event_with_repeat(Key::ArrowDown, true)]);
        rig.show(vec![key_event_with_repeat(Key::ArrowDown, true)]);
        assert!(rig.view.scroll_anim.is_some());
        rig.settle();
        assert!(
            (rig.view.scroll - 3.0 * line).abs() < 1.0,
            "scroll={} expected={}",
            rig.view.scroll,
            3.0 * line
        );

        rig.press(Key::ArrowDown);
        let base = rig.view.scroll;
        assert!((base - 4.0 * line).abs() < 1.0);

        // Reversing mid-ease drops the old destination and rebases on the
        // current position instead of continuing toward the old target.
        rig.show(vec![key_event(Key::ArrowDown)]);
        assert!(rig.view.scroll > base && rig.view.scroll < base + line);
        let mid = rig.view.scroll;
        rig.show(vec![key_event(Key::ArrowUp)]);
        rig.settle();
        let expected = mid - line;
        assert!(
            (rig.view.scroll - expected).abs() < 1.0,
            "scroll={} expected={expected} (base={base})",
            rig.view.scroll
        );
        assert!(rig.view.scroll < base, "reversal must not reuse old target");
    }

    #[test]
    fn wheel_and_pointer_cancel_keyboard_ease() {
        let mut rig = Rig::sample(1, StartPosition::ChapterStart);
        rig.height = 300.0;
        rig.plain();
        rig.pump_until_idle();

        // Mouse wheel cancels the running ease; the keyboard animation must
        // not resume on later idle frames.
        rig.show(vec![key_event(Key::PageDown)]);
        assert!(rig.view.scroll_anim.is_some());
        let before_wheel = rig.view.scroll;
        rig.show(vec![wheel_event(-10.0)]);
        assert!(rig.view.scroll_anim.is_none(), "wheel cancels ease");
        assert!((rig.view.scroll - before_wheel).abs() < 0.01);
        let after_wheel = rig.view.scroll;
        for _ in 0..60 {
            let (_, full) = rig.show(Vec::new());
            assert!(rig.view.scroll_anim.is_none());
            assert!((rig.view.scroll - after_wheel).abs() < 0.01);
            if repaint_delay(&full) == std::time::Duration::MAX {
                break;
            }
        }
        let (_, idle) = rig.show(Vec::new());
        assert_eq!(
            repaint_delay(&idle),
            std::time::Duration::MAX,
            "wheel cancel must leave the reader idle"
        );

        // Pointer press cancels the ease and does not advance it that frame.
        rig.show(vec![key_event(Key::PageDown)]);
        assert!(rig.view.scroll_anim.is_some());
        let before_pointer = rig.view.scroll;
        let pos = Pos2::new(rig.width * 0.5, rig.height * 0.5);
        rig.show(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ]);
        assert!(rig.view.scroll_anim.is_none(), "pointer cancels ease");
        assert!((rig.view.scroll - before_pointer).abs() < 0.01);
        rig.show(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        let after_pointer = rig.view.scroll;
        for _ in 0..30 {
            rig.plain();
            assert!(rig.view.scroll_anim.is_none());
            assert!((rig.view.scroll - after_pointer).abs() < 0.01);
        }
    }

    #[test]
    fn relayout_and_chapter_change_cancel_keyboard_ease() {
        let mut rig = Rig::sample(1, StartPosition::ChapterStart);
        rig.height = 300.0;
        rig.plain();

        // Typography relayout cancels the running ease instead of resuming it
        // on the reflowed layout.
        rig.show(vec![key_event(Key::PageDown)]);
        assert!(rig.view.scroll_anim.is_some());
        rig.prefs.font_size = 32.0;
        rig.plain();
        assert!(rig.view.scroll_anim.is_none(), "relayout cancels ease");
        let anchored = rig.view.scroll;
        rig.plain();
        assert!(rig.view.scroll_anim.is_none());
        assert!((rig.view.scroll - anchored).abs() < 0.6);

        // Explicit layout invalidation cancels as well.
        rig.prefs.font_size = 20.0;
        rig.plain();
        rig.show(vec![key_event(Key::PageDown)]);
        assert!(rig.view.scroll_anim.is_some());
        rig.view.invalidate_layout();
        assert!(rig.view.scroll_anim.is_none());
        rig.plain();
        let anchored = rig.view.scroll;
        rig.plain();
        assert!(rig.view.scroll_anim.is_none());
        assert!((rig.view.scroll - anchored).abs() < 0.6);

        // Switching chapters drops the animation and starts at the new top.
        rig.show(vec![key_event(Key::PageDown)]);
        assert!(rig.view.scroll_anim.is_some());
        let book = sample_book();
        let src = &book.chapters[0];
        let parsed = parse_chapter(src);
        let images = payload_for(&parsed, Some(&book));
        rig.view.set_chapter(
            &book.index.id,
            &src.path,
            parsed,
            images,
            StartPosition::ChapterStart,
        );
        assert!(
            rig.view.scroll_anim.is_none(),
            "chapter change cancels ease"
        );
        rig.plain();
        assert_eq!(rig.view.scroll, 0.0);
        rig.plain();
        assert_eq!(rig.view.scroll, 0.0);
        assert!(rig.view.scroll_anim.is_none());

        // clear() resets the ease too.
        rig.show(vec![key_event(Key::PageDown)]);
        assert!(rig.view.scroll_anim.is_some());
        rig.view.clear();
        assert!(rig.view.scroll_anim.is_none());
    }

    // ------------------------------------------------------------------
    // Images
    // ------------------------------------------------------------------

    #[test]
    fn images_scale_fallback_and_alt_text() {
        let mut rig = Rig::sample(1, StartPosition::ChapterStart);
        rig.height = 600.0;
        rig.plain();
        let layout = rig.layout();
        // Image blocks have no plain text (their fallback galley is alt text).
        let image_blocks: Vec<&LaidBlock> =
            layout.blocks.iter().filter(|b| b.text_len == 0).collect();
        assert_eq!(image_blocks.len(), 3);

        // Local sample PNG (96x48) is decoded and drawn at natural size.
        let local = image_blocks[0];
        let image = local.image.as_ref().expect("local image decoded");
        assert_eq!(image.rect.size(), Vec2::new(96.0, 48.0));
        assert!(local.galley.is_none());
        assert!(matches!(
            rig.view.images.get(SAMPLE_IMAGE),
            Some(ImageSlot::Ready { .. })
        ));

        // Missing image bytes and external image show their alt text.
        let missing = image_blocks[1];
        assert!(missing.image.is_none());
        let missing_text = &missing.galley.as_ref().expect("fallback galley").job.text;
        assert_eq!(missing_text, "Missing sample image");
        let remote = image_blocks[2];
        assert!(remote.image.is_none());
        let remote_text = &remote.galley.as_ref().expect("fallback galley").job.text;
        assert_eq!(remote_text, "Remote image must stay offline");
        // Fallback text is italic and uses the muted palette colour.
        let fmt = &remote.galley.as_ref().unwrap().job.sections[0].format;
        assert_eq!(fmt.color, rig.palette.muted);
        assert_eq!(
            fmt.font_id.family,
            FontFamily::Name(fonts::SERIF_ITALIC_FAMILY.into())
        );

        // Proportional scaling to the column width: window 80 -> column 76.
        rig.width = 80.0;
        rig.plain();
        let col = rig.layout().col_width;
        assert_eq!(col, 76.0);
        let local = rig
            .layout()
            .blocks
            .iter()
            .find(|b| b.text_len == 0 && b.image.is_some())
            .expect("local image");
        let size = local.image.as_ref().unwrap().rect.size();
        assert!((size.x - col).abs() < 0.01, "size={size:?}");
        assert!(
            (size.x / size.y - 2.0).abs() < 0.02,
            "aspect not kept: {size:?}"
        );

        // Proportional scaling to 0.8 x viewport height: height 50 -> 40 px.
        rig.width = 1000.0;
        rig.height = 50.0;
        rig.plain();
        let local = rig
            .layout()
            .blocks
            .iter()
            .find(|b| b.text_len == 0 && b.image.is_some())
            .expect("local image");
        let size = local.image.as_ref().unwrap().rect.size();
        assert!(
            (size.x - 80.0).abs() < 0.01 && (size.y - 40.0).abs() < 0.01,
            "size={size:?}"
        );
    }

    #[test]
    fn invalid_and_oversized_images_fall_back_to_alt_or_unavailable_text() {
        // Invalid bytes for a local image -> alt text, chapter stays readable.
        let parsed = parse_doc(
            r#"<p id="p1">Before the broken image.</p><p><img src="broken.png" alt="Kaputtes Bild"/></p><p>After it.</p>"#,
        );
        let mut images = ImagePayload::new();
        images.insert(
            "OEBPS/text/broken.png".to_owned(),
            Ok(b"not a png".to_vec()),
        );
        let mut view = ReaderView::new();
        view.set_chapter(
            "b",
            "OEBPS/text/ch.xhtml",
            parsed,
            images,
            StartPosition::ChapterStart,
        );
        let mut rig = Rig::synthetic("<p>placeholder</p>", StartPosition::ChapterStart);
        rig.view = view;
        rig.height = 800.0;
        rig.plain();
        let layout = rig.layout();
        assert_eq!(layout.blocks.len(), 3);
        assert!(layout.blocks[1].image.is_none());
        assert_eq!(
            layout.blocks[1].galley.as_ref().unwrap().job.text,
            "Kaputtes Bild"
        );
        assert_eq!(
            layout.blocks[0].galley.as_ref().unwrap().job.text,
            "Before the broken image."
        );
        assert_eq!(
            layout.blocks[2].galley.as_ref().unwrap().job.text,
            "After it."
        );
        assert!(matches!(
            rig.view.images.get("OEBPS/text/broken.png"),
            Some(ImageSlot::Failed)
        ));

        // Header-declared 5000x5000 PNG is rejected before decoding.
        let oversized = png_with_dimensions(5000, 5000);
        let parsed = parse_doc(r#"<p><img src="huge.png" alt="Riesiges Bild"/></p>"#);
        let mut images = ImagePayload::new();
        images.insert("OEBPS/text/huge.png".to_owned(), Ok(oversized.clone()));
        let mut view = ReaderView::new();
        view.set_chapter(
            "b",
            "OEBPS/text/ch.xhtml",
            parsed,
            images,
            StartPosition::ChapterStart,
        );
        let mut rig = Rig::synthetic("<p>placeholder</p>", StartPosition::ChapterStart);
        rig.view = view;
        rig.plain();
        assert!(rig.layout().blocks[0].image.is_none());
        assert_eq!(
            rig.layout().blocks[0].galley.as_ref().unwrap().job.text,
            "Riesiges Bild"
        );
        let err = decode_image_limited(&oversized, 8192).err().unwrap();
        assert_eq!(err.kind, ErrorKind::LimitExceeded);

        // Empty alt text falls back to the localized "image unavailable" label.
        let mut rig = Rig::synthetic(
            r#"<p><img src="nothing.png" alt=""/></p>"#,
            StartPosition::ChapterStart,
        );
        rig.plain();
        assert_eq!(
            rig.layout().blocks[0].galley.as_ref().unwrap().job.text,
            "Image unavailable"
        );
    }

    /// Sample PNG with IHDR width/height patched (CRC fixed up).
    fn png_with_dimensions(width: u32, height: u32) -> Vec<u8> {
        fn crc32(bytes: &[u8]) -> u32 {
            let mut crc = 0xFFFF_FFFFu32;
            for &b in bytes {
                crc ^= u32::from(b);
                for _ in 0..8 {
                    let mask = (crc & 1).wrapping_neg();
                    crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
                }
            }
            !crc
        }
        let book = sample_book();
        let mut bytes = book
            .resource(SAMPLE_IMAGE)
            .expect("sample image")
            .data
            .clone();
        bytes[16..20].copy_from_slice(&width.to_be_bytes());
        bytes[20..24].copy_from_slice(&height.to_be_bytes());
        let crc = crc32(&bytes[12..29]);
        bytes[29..33].copy_from_slice(&crc.to_be_bytes());
        bytes
    }

    #[test]
    fn set_chapter_and_clear_release_old_images() {
        let mut rig = Rig::sample(1, StartPosition::ChapterStart);
        rig.height = 600.0;
        rig.plain();
        assert!(rig.view.images.contains_key(SAMPLE_IMAGE));

        // Switching chapter drops the textures of the previous chapter.
        rig.view.set_chapter(
            "sample-book-two-chapters",
            "OEBPS/sample/ch1.xhtml",
            ParsedChapter::default(),
            HashMap::new(),
            StartPosition::ChapterStart,
        );
        assert!(rig.view.images.is_empty());
        assert!(rig.view.image_payloads.is_empty());
        assert!(rig.view.layout.is_none());

        // clear() resets everything.
        rig.plain();
        rig.view.clear();
        assert!(!rig.view.is_loaded());
        assert_eq!(rig.view.chapter_path(), None);
        assert!(rig.view.current_position().is_none());
        assert!(rig.view.visible_anchor().is_none());
        assert!(rig.view.visible_text(10).is_empty());
        assert!(rig.view.images.is_empty());
    }

    // ------------------------------------------------------------------
    // Links and chapter-end controls
    // ------------------------------------------------------------------

    #[test]
    fn internal_link_click_emits_target_and_external_link_does_nothing() {
        let mut rig = Rig::sample(1, StartPosition::ChapterStart);
        rig.height = 600.0;
        rig.has_prev = true;
        rig.has_next = true;
        rig.plain();

        let scroll = rig.view.scroll;
        let view_top = scroll;
        let view_bottom = scroll + rig.height;
        let col_left = rig.col_left();
        let content_top = -scroll;
        let mut internal: Option<(Rect, Target)> = None;
        let mut external: Option<Rect> = None;
        for block in &rig.layout().blocks {
            for hit in block_link_rects(block, view_top, view_bottom) {
                let rect = hit.rect.translate(Vec2::new(col_left, content_top));
                match &hit.target {
                    LinkTarget::Internal(target) if internal.is_none() => {
                        internal = Some((rect, target.clone()));
                    }
                    LinkTarget::External(_) if external.is_none() => {
                        external = Some(rect);
                    }
                    _ => {}
                }
            }
        }
        let (internal_rect, target) = internal.expect("internal link rect");
        let external_rect = external.expect("external link rect");
        assert_eq!(target, Target::new(SAMPLE_CHAPTER_1, Some("nested".into())));

        // Clicking the internal link returns its target once.
        let out = rig.click(internal_rect.center());
        assert_eq!(out.link_clicked, Some(target));
        // External links never produce an action.
        let out = rig.click(external_rect.center());
        assert_eq!(out.link_clicked, None);

        // With input disabled no link events are emitted.
        rig.input_enabled = false;
        let out = rig.click(internal_rect.center());
        assert_eq!(out.link_clicked, None);
    }

    fn button_rects_in_area(full: &egui::FullOutput, area: Rect) -> Vec<Rect> {
        let mut rects: Vec<Rect> = full
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(r) => Some(r.rect),
                _ => None,
            })
            .filter(|r| {
                area.contains(r.center())
                    && r.width() > 24.0
                    && r.width() < area.width() - 1.0
                    && r.height() >= 12.0
                    && r.height() <= 80.0
            })
            .collect();
        rects.sort_by(|a, b| a.min.y.total_cmp(&b.min.y));
        rects.dedup_by(|a, b| (a.min.y - b.min.y).abs() < 0.5);
        rects
    }

    #[test]
    fn chapter_end_renders_no_buttons_or_labels() {
        for (chapter, has_prev, has_next) in [(0, false, true), (1, true, false), (1, true, true)] {
            let mut rig = Rig::sample(chapter, StartPosition::ChapterStart);
            rig.height = 300.0;
            rig.has_prev = has_prev;
            rig.has_next = has_next;
            rig.plain();

            let max_scroll = (rig.layout().total_height - rig.height).max(0.0);
            assert!(max_scroll > 0.0, "test chapter must be scrollable");
            rig.view.scroll = max_scroll;
            let (out, full) = rig.show(Vec::new());
            assert!(!out.prev_clicked && !out.next_clicked);

            let last = rig.layout().blocks.last().expect("last block");
            let bottom_area = Rect::from_min_size(
                Pos2::new(rig.col_left(), -rig.view.scroll + last.end_y()),
                Vec2::new(rig.layout().col_width, 200.0),
            );
            let rects = button_rects_in_area(&full, bottom_area);
            assert!(
                rects.is_empty(),
                "chapter-end buttons still rendered: {rects:?}"
            );
            let labels: Vec<String> = full
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect();
            for forbidden in ["Previous chapter", "Next chapter", "End of book"] {
                assert!(
                    !labels.iter().any(|text| text.contains(forbidden)),
                    "chapter-end label {forbidden:?} still rendered"
                );
            }
            assert!(
                !labels.is_empty(),
                "document text missing at the chapter end"
            );
        }
    }

    #[test]
    fn visible_text_and_anchor_skip_image_only_blocks() {
        let mut rig = Rig::synthetic(
            r#"<p><img src="remote.png" alt="Remote picture"/></p><p>First text after image.</p><p>Second paragraph.</p>"#,
            StartPosition::ChapterStart,
        );
        rig.height = 500.0;
        rig.plain();
        let (block, offset) = rig.view.visible_anchor().unwrap();
        assert_eq!((block, offset), (1, 0));
        assert!(rig
            .view
            .visible_text(40)
            .starts_with("First text after image."));
        let pos = rig.view.current_position().unwrap();
        assert_eq!(pos.block, 1);
        assert_eq!(pos.char_offset, 0);
    }

    #[test]
    fn narrow_window_reduces_margin_and_keeps_column_positive() {
        let g = Geometry::compute(&Preferences::default(), 1000.0, 600.0);
        assert_eq!(g.col_width, 720.0);
        let g = Geometry::compute(&Preferences::default(), 700.0, 600.0);
        assert_eq!(g.col_width, 652.0);
        let g = Geometry::compute(&Preferences::default(), 340.0, 600.0);
        // margin = min(24, (340 - 300).max(4) / 2 = 20) -> column 300
        assert_eq!(g.col_width, 300.0);
        let g = Geometry::compute(&Preferences::default(), 200.0, 600.0);
        // margin = min(24, 4 / 2 = 2) -> column 196
        assert_eq!(g.col_width, 196.0);
        let g = Geometry::compute(&Preferences::default(), 10.0, 600.0);
        assert!(g.col_width > 0.0);
    }

    // ------------------------------------------------------------------
    // Speech sentences and sentence marking
    // ------------------------------------------------------------------

    fn approx_rect(a: Rect, b: Rect) -> bool {
        (a.min.x - b.min.x).abs() < 0.75
            && (a.min.y - b.min.y).abs() < 0.75
            && (a.max.x - b.max.x).abs() < 0.75
            && (a.max.y - b.max.y).abs() < 0.75
    }

    /// Rects covering the original character range of `sentence` in the current
    /// layout, relative to (column left, content top).
    fn expected_sentence_rects(layout: &ChapterLayout, sentence: &Sentence) -> Vec<Rect> {
        let block = &layout.blocks[sentence.block];
        let Some(galley) = block.galley.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut row_start = 0usize;
        for row in &galley.rows {
            let glyph_len = row.glyphs.len();
            let count = glyph_len + usize::from(row.ends_with_newline);
            let lo = sentence.start.max(row_start);
            let hi = sentence.end.min(row_start + glyph_len);
            if lo < hi {
                let g0 = &row.glyphs[lo - row_start];
                let g1 = &row.glyphs[hi - 1 - row_start];
                let x0 = block.text_x + row.pos.x + g0.pos.x;
                let x1 = block.text_x + row.pos.x + g1.pos.x + g1.advance_width;
                let top = block.y + block.text_y + row.pos.y;
                out.push(Rect::from_min_max(
                    Pos2::new(x0, top),
                    Pos2::new(x1.max(x0 + 1.0), top + row.size.y),
                ));
            }
            row_start += count;
        }
        out
    }

    fn sentence_extent(layout: &ChapterLayout, sentence: &Sentence) -> Option<(f32, f32)> {
        let rects = expected_sentence_rects(layout, sentence);
        let first = rects.first()?;
        let last = rects.last()?;
        Some((first.min.y, last.max.y))
    }

    /// Filled highlight rectangles: a fill in `palette.sentence` whose exact
    /// geometry is also stroked with `palette.sentence_outline`.
    fn highlight_rects(full: &egui::FullOutput, palette: &Palette) -> Vec<Rect> {
        let outlines: Vec<Rect> = full
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(r)
                    if r.fill == Color32::TRANSPARENT
                        && r.stroke.width == 1.0
                        && r.stroke.color == palette.sentence_outline =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .collect();
        let mut rects: Vec<Rect> = full
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(r)
                    if r.fill == palette.sentence && outlines.contains(&r.rect) =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .collect();
        rects.sort_by(|a, b| {
            a.min
                .y
                .total_cmp(&b.min.y)
                .then(a.min.x.total_cmp(&b.min.x))
        });
        rects
    }

    fn assert_highlight_matches(rig: &Rig, full: &egui::FullOutput, sentence: &Sentence) {
        let view_top = rig.view.scroll;
        let view_bottom = rig.view.scroll + rig.view.viewport_h;
        let mut expected: Vec<Rect> = expected_sentence_rects(rig.layout(), sentence)
            .into_iter()
            .filter(|r| r.max.y >= view_top && r.min.y <= view_bottom)
            .map(|r| r.translate(Vec2::new(rig.col_left(), -rig.view.scroll)))
            .collect();
        expected.sort_by(|a, b| {
            a.min
                .y
                .total_cmp(&b.min.y)
                .then(a.min.x.total_cmp(&b.min.x))
        });
        let actual = highlight_rects(full, &rig.palette);
        assert_eq!(
            actual.len(),
            expected.len(),
            "highlight line count: actual={actual:?} expected={expected:?}"
        );
        for (a, e) in actual.iter().zip(expected.iter()) {
            assert!(
                approx_rect(*a, *e),
                "highlight rect {a:?} != expected {e:?}"
            );
        }
    }

    fn long_body() -> String {
        let mut body = String::new();
        for i in 0..6 {
            body.push_str(&format!(
                "<p>Paragraph {i} starts with a first sentence that has a handful of words. \
                 A second sentence in paragraph {i} continues the thought for a bit longer. \
                 Third sentence number {i} closes this paragraph cleanly.</p>"
            ));
        }
        body
    }

    #[test]
    fn speech_preserves_explicit_breaks_and_skips_decorations() {
        use crate::tts::sentence::Pause;
        let mut rig = Rig::synthetic(
            "<p>Grüße<br/><em>weiter</em> *** danach.</p><p>- - -</p><p>Ende.</p>",
            StartPosition::ChapterStart,
        );
        rig.plain();
        let sentences = rig.view.speech_sentences();
        assert_eq!(
            sentences
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>(),
            ["Grüße", "weiter", "danach.", "Ende."]
        );
        assert_eq!(sentences[0].pause, Pause::Line);
        assert_eq!(sentences[1].pause, Pause::Sentence);
        assert_eq!(sentences[2].pause, Pause::Sentence);
        assert_eq!(sentences[3].pause, Pause::Paragraph);
        assert_eq!(sentences[1].start, 6);
        assert_eq!(sentences[2].start, 17);
    }

    #[test]
    fn chapter_sentences_and_selection_cover_clipped_text() {
        use crate::tts::sentence::Pause;
        let body = "<p>First sentence. Second sentence? Third one!</p><p>Other block.</p>";
        let mut rig = Rig::synthetic(body, StartPosition::ChapterStart);
        rig.height = 400.0;
        rig.plain();
        let all = rig.view.chapter_sentences();
        let texts: Vec<&str> = all.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "First sentence.",
                "Second sentence?",
                "Third one!",
                "Other block."
            ]
        );
        assert_eq!(all.last().unwrap().pause, Pause::Paragraph);
        assert!(rig.view.marked_sentence().is_none());

        // Selection from inside the first sentence into the second block.
        rig.view.selection = Some(((0, 3), (1, 5)));
        let selected = rig.view.selection_sentences();
        let texts: Vec<&str> = selected.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(
            texts,
            ["st sentence.", "Second sentence?", "Third one!", "Other"]
        );
        assert_eq!(
            (selected[0].block, selected[0].start, selected[0].end),
            (0, 3, 15)
        );
        assert_eq!(
            (selected[3].block, selected[3].start, selected[3].end),
            (1, 0, 5)
        );
        assert_eq!(selected[2].pause, Pause::Paragraph);
        assert_eq!(selected.last().unwrap().pause, Pause::Paragraph);
        for sentence in &selected {
            let whole = &rig.view.parsed.blocks[sentence.block].plain_text;
            let clipped: String = whole
                .chars()
                .skip(sentence.start)
                .take(sentence.end - sentence.start)
                .collect();
            assert_eq!(clipped, sentence.text);
        }
        rig.view.selection = None;
        assert!(rig.view.selection_sentences().is_empty());

        // The visible-anchor slice is a suffix of the chapter sentences.
        rig.view.scroll = 0.0;
        rig.plain();
        assert_eq!(rig.view.speech_sentences(), all);

        // Marked sentence is exposed for app integration and cleared again.
        rig.view.mark_sentence(all.first());
        assert_eq!(rig.view.marked_sentence(), all.first());
        rig.view.mark_sentence(None);
        assert!(rig.view.marked_sentence().is_none());

        // Umlauts keep character (not byte) offsets and clipped sentences.
        let mut umlaut = Rig::synthetic(
            "<p>Äpfel sind rot. Birnen sind grün!</p>",
            StartPosition::ChapterStart,
        );
        umlaut.plain();
        umlaut.view.selection = Some(((0, 3), (0, 20)));
        let selected = umlaut.view.selection_sentences();
        assert_eq!(
            selected
                .iter()
                .map(|s| (s.start, s.end, s.text.as_str()))
                .collect::<Vec<_>>(),
            [(3, 15, "el sind rot."), (16, 20, "Birn")]
        );
    }

    #[test]
    fn selection_omits_punctuation_only_fragments_and_keeps_neighbors() {
        use crate::tts::sentence::Pause;
        let body = r#"<p>Er sagte:<br/>" ...<br/>Dann kam er.</p><p>„ ...</p><p>« ...</p><p>"</p><p>Äpfel sind rot. „Grüße…“ Dann kam Öl.</p><p>He said "Hi." Then left.</p>"#;
        let mut rig = Rig::synthetic(body, StartPosition::ChapterStart);
        rig.height = 700.0;
        rig.plain();
        assert_eq!(rig.view.parsed.blocks.len(), 6);

        let last = rig.view.parsed.blocks.len() - 1;
        let last_len = rig.view.parsed.blocks[last].plain_text.chars().count();
        rig.view.selection = Some(((0, 0), (last, last_len)));
        let selected = rig.view.selection_sentences();
        let expected = [
            "Er sagte:",
            "Dann kam er.",
            "Äpfel sind rot.",
            "„Grüße…“",
            "Dann kam Öl.",
            "He said \"Hi.\"",
            "Then left.",
        ];
        assert_eq!(
            selected.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            selected.iter().map(|s| s.pause).collect::<Vec<_>>(),
            [
                Pause::Line,
                Pause::Paragraph,
                Pause::Sentence,
                Pause::Sentence,
                Pause::Paragraph,
                Pause::Sentence,
                Pause::Paragraph,
            ]
        );
        for sentence in &selected {
            assert!(
                crate::tts::sentence::is_speakable(&sentence.text),
                "unspeakable selection segment {:?}",
                sentence.text
            );
            let whole = speech_block_text(&rig.view.parsed.blocks[sentence.block]);
            let chars: Vec<char> = whole.chars().collect();
            let slice: String = chars[sentence.start..sentence.end].iter().collect();
            assert_eq!(slice, sentence.text);
        }
        assert_eq!(
            rig.view
                .chapter_sentences()
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>(),
            expected
        );

        // Pure punctuation blocks produce no sentences when selected whole.
        for block in [1usize, 2, 3] {
            let len = rig.view.parsed.blocks[block].plain_text.chars().count();
            rig.view.selection = Some(((block, 0), (block, len)));
            assert!(
                rig.view.selection_sentences().is_empty(),
                "punctuation-only block {block}"
            );
        }

        // Clipping a normal sentence to only its quote/ellipsis leaves nothing.
        let mixed = 4usize;
        let text = rig.view.parsed.blocks[mixed].plain_text.clone();
        let chars: Vec<char> = text.chars().collect();
        let quote = chars.iter().position(|&c| c == '„').unwrap();
        let ellipsis = chars.iter().position(|&c| c == '…').unwrap();
        assert_eq!(ellipsis, quote + 6);
        for (start, end) in [
            (quote, quote + 1),
            (quote + 7, quote + 8),
            (ellipsis, ellipsis + 2),
        ] {
            rig.view.selection = Some(((mixed, start), (mixed, end)));
            assert!(
                rig.view.selection_sentences().is_empty(),
                "clipped fragment {start}..{end}"
            );
        }

        // A clipped mixed-Unicode selection keeps its exact text and offsets.
        let start = quote + 3;
        let end = quote + 8;
        rig.view.selection = Some(((mixed, start), (mixed, end)));
        let selected = rig.view.selection_sentences();
        assert_eq!(selected.len(), 1);
        let sentence = &selected[0];
        let expected_text: String = chars[start..end].iter().collect();
        assert_eq!(expected_text, "üße…“");
        assert_eq!(
            (sentence.block, sentence.start, sentence.end),
            (mixed, start, end)
        );
        assert_eq!(sentence.text, expected_text);
        assert_eq!(sentence.pause, Pause::Paragraph);

        // Clipped straight quote inside English direct speech is dropped too.
        let english = 5usize;
        let text = rig.view.parsed.blocks[english].plain_text.clone();
        let first_quote = text.chars().position(|c| c == '"').unwrap();
        rig.view.selection = Some(((english, first_quote), (english, first_quote + 1)));
        assert!(rig.view.selection_sentences().is_empty());
    }

    #[test]
    fn punctuation_only_blocks_keep_paragraph_pause_unlike_decorative_dividers() {
        use crate::tts::sentence::Pause;
        let body = r#"<p>Mid one.</p><p>" ...</p><p>„ …</p><p>« ... »</p><p>Mid two.</p><p>…</p>"#;
        let mut rig = Rig::synthetic(body, StartPosition::ChapterStart);
        rig.plain();
        let sentences = rig.view.chapter_sentences();
        assert_eq!(
            sentences
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>(),
            ["Mid one.", "Mid two."]
        );
        assert_eq!(sentences[0].pause, Pause::Paragraph);
        assert_eq!(sentences[1].pause, Pause::Paragraph);

        let last = rig.view.parsed.blocks.len() - 1;
        let last_len = rig.view.parsed.blocks[last].plain_text.chars().count();
        rig.view.selection = Some(((0, 0), (last, last_len)));
        let selected = rig.view.selection_sentences();
        assert_eq!(
            selected.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(),
            ["Mid one.", "Mid two."]
        );
        assert_eq!(selected[0].pause, Pause::Paragraph);
        assert_eq!(selected[1].pause, Pause::Paragraph);

        // Following blocks after a skipped punctuation block stay intact.
        let body = r#"<p>Alpha.</p><p>" ...</p><p>Beta. Gamma.</p><p>Delta!</p>"#;
        let mut rig = Rig::synthetic(body, StartPosition::ChapterStart);
        rig.plain();
        let sentences = rig.view.chapter_sentences();
        assert_eq!(
            sentences
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>(),
            ["Alpha.", "Beta.", "Gamma.", "Delta!"]
        );
        assert_eq!(sentences[0].pause, Pause::Paragraph);
        assert_eq!(sentences[1].pause, Pause::Sentence);
        assert_eq!(sentences[2].pause, Pause::Paragraph);
        assert_eq!(sentences[3].pause, Pause::Paragraph);

        // Real decorative dividers keep the existing Sentence demotion.
        let body = "<p>Alpha.</p><p>- - -</p><p>Beta.</p><p>***</p><p>Gamma.</p>";
        let mut rig = Rig::synthetic(body, StartPosition::ChapterStart);
        rig.plain();
        let sentences = rig.view.chapter_sentences();
        assert_eq!(
            sentences
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>(),
            ["Alpha.", "Beta.", "Gamma."]
        );
        assert_eq!(sentences[0].pause, Pause::Sentence);
        assert_eq!(sentences[1].pause, Pause::Sentence);
        assert_eq!(sentences[2].pause, Pause::Paragraph);
    }

    #[test]
    fn speech_sentences_start_with_full_sentence_at_visible_anchor() {
        let first = "Opening sentence.";
        let second = "Second sentence with Dr. Smith in it keeps going with enough extra words to wrap across several lines of the reading column so that the visible anchor definitely lies well inside this sentence and not in the one before it.";
        let third = "Third sentence ends here.";
        let paragraph = format!("{first} {second} {third}");
        let body = format!(
            "<h1>Chapter Heading</h1><p>{paragraph}</p>\
             <p><img src=\"remote.png\" alt=\"Remote picture\"/></p>\
             <ul><li>First list item sentence. Second list item sentence.</li></ul>\
             <blockquote><p>A quoted sentence.</p></blockquote>"
        );
        let mut rig = Rig::synthetic(&body, StartPosition::ChapterStart);
        rig.height = 200.0;
        rig.plain();
        let paragraph_plain = rig.view.parsed.blocks[1].plain_text.clone();
        assert!(matches!(
            rig.view.parsed.blocks[0].kind,
            BlockKind::Heading(_)
        ));
        assert_eq!(rig.view.parsed.blocks[2].kind, BlockKind::Image);
        assert_eq!(paragraph_plain, paragraph);

        let inside_second = first.chars().count() + 1 + 100;
        let target_scroll = row_top_for_offset(rig.layout(), 1, inside_second);
        rig.view.scroll = target_scroll;
        rig.plain();
        assert!(
            (rig.view.scroll - target_scroll).abs() < 1.0,
            "scroll={} target={target_scroll}",
            rig.view.scroll
        );
        let (anchor_block, anchor_offset) = rig.view.visible_anchor().unwrap();
        assert_eq!(anchor_block, 1);
        assert_ne!(anchor_offset, 0);

        let sentences = rig.view.speech_sentences();
        let first_out = &sentences[0];
        assert_eq!(first_out.block, 1);
        assert_eq!(first_out.text, second);
        assert!(
            first_out.start <= anchor_offset && anchor_offset < first_out.end,
            "anchor {anchor_offset} must be inside {:?}",
            first_out
        );
        let texts: Vec<&str> = sentences.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(
            texts,
            vec![
                second,
                third,
                "First list item sentence.",
                "Second list item sentence.",
                "A quoted sentence.",
            ]
        );
        let blocks_seq: Vec<usize> = sentences.iter().map(|s| s.block).collect();
        assert_eq!(blocks_seq, vec![1, 1, 3, 3, 4]);
        for s in &sentences {
            let chars: Vec<char> = rig.view.parsed.blocks[s.block].plain_text.chars().collect();
            let slice: String = chars[s.start..s.end].iter().collect();
            assert_eq!(slice, s.text);
        }
    }

    #[test]
    fn speech_sentences_skip_images_whitespace_and_end_of_chapter() {
        let body = "<p><img src=\"remote.png\" alt=\"Remote picture\"/></p>\
                    <p>First text sentence. Second text sentence.</p>";
        let parsed = parse_doc(body);
        assert_eq!(parsed.blocks[0].kind, BlockKind::Image);
        let mut rig = Rig::synthetic(body, StartPosition::ChapterStart);
        rig.height = 400.0;
        rig.plain();
        // Anchor on the image block skips to the next readable sentence.
        rig.view.set_chapter(
            "test-book",
            "OEBPS/text/ch.xhtml",
            parsed,
            ImagePayload::new(),
            StartPosition::Saved {
                block: 0,
                char_offset: 0,
            },
        );
        let sentences = rig.view.speech_sentences();
        let texts: Vec<&str> = sentences.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, vec!["First text sentence.", "Second text sentence."]);

        // Anchor at the very end leaves nothing to speak.
        let last = rig.view.parsed.blocks.len() - 1;
        let len = rig.view.parsed.blocks[last].plain_text.chars().count();
        rig.view.set_chapter(
            "test-book",
            "OEBPS/text/ch.xhtml",
            parse_doc(body),
            ImagePayload::new(),
            StartPosition::Saved {
                block: last,
                char_offset: len,
            },
        );
        assert!(rig.view.speech_sentences().is_empty());

        // Unloaded view and empty chapters yield no sentences.
        let mut empty = Rig::synthetic("<p></p>", StartPosition::ChapterStart);
        empty.plain();
        assert!(empty.view.speech_sentences().is_empty());
        assert!(ReaderView::new().speech_sentences().is_empty());
    }

    #[test]
    fn sentence_ranges_stay_on_original_text_before_any_speech_replacement() {
        let body = "<p>Two Pegasi fly. Two Pegasus stay calm.</p>";
        let mut rig = Rig::synthetic(body, StartPosition::ChapterStart);
        rig.height = 400.0;
        rig.plain();
        let sentences = rig.view.speech_sentences();
        assert_eq!(sentences.len(), 2);
        assert_eq!(sentences[0].text, "Two Pegasi fly.");
        assert_eq!(sentences[1].text, "Two Pegasus stay calm.");

        // Dictionary replacements differ in length; they only touch the speech copy.
        let spoken_short = sentences[0].text.replace("Pegasi", "pegasee");
        let spoken_long = sentences[1]
            .text
            .replace("Pegasus", "Pegasus the flying horse");
        assert_ne!(
            spoken_short.chars().count(),
            sentences[0].text.chars().count()
        );
        assert_ne!(
            spoken_long.chars().count(),
            sentences[1].text.chars().count()
        );

        rig.view.mark_sentence(Some(&sentences[1]));
        let (_, full) = rig.show(Vec::new());
        assert_highlight_matches(&rig, &full, &sentences[1]);
        let block = &rig.view.parsed.blocks[sentences[1].block];
        assert_eq!(block.plain_text, "Two Pegasi fly. Two Pegasus stay calm.");
        let chars: Vec<char> = block.plain_text.chars().collect();
        let marked: String = chars[sentences[1].start..sentences[1].end].iter().collect();
        assert_eq!(marked, "Two Pegasus stay calm.");
    }

    #[test]
    fn sentence_highlight_paints_per_line_and_follows_reflow() {
        let first = "This first sentence is long enough to wrap over several lines in the reading column so the highlight must cover more than one laid-out row without changing the layout or the scroll position.";
        let body = format!("<p>{first} Short tail sentence.</p>");
        let mut rig = Rig::synthetic(&body, StartPosition::ChapterStart);
        rig.height = 600.0;
        rig.plain();
        let sentence = rig.view.speech_sentences().into_iter().next().unwrap();
        assert_eq!(sentence.text, first);
        let key_before = rig.view.layout_key.clone();
        let total_before = rig.layout().total_height;
        let scroll_before = rig.view.scroll;
        let lines_before = expected_sentence_rects(rig.layout(), &sentence).len();
        assert!(
            lines_before >= 2,
            "sentence must wrap: {lines_before} lines"
        );

        rig.view.mark_sentence(Some(&sentence));
        let (_, full) = rig.show(Vec::new());
        assert!(
            rig.view.layout_key == key_before,
            "marking must not rebuild the layout"
        );
        assert_eq!(rig.layout().total_height, total_before);
        assert_eq!(rig.view.scroll, scroll_before, "marking must not scroll");
        assert_highlight_matches(&rig, &full, &sentence);

        // Highlight shapes sit behind the block's glyphs.
        let highlight_index = full
            .shapes
            .iter()
            .position(|clipped| {
                matches!(&clipped.shape, egui::Shape::Rect(r)
                    if r.fill == rig.palette.sentence && r.stroke.width == 0.0)
            })
            .expect("highlight fill shape");
        let block_text = &rig.view.parsed.blocks[sentence.block].plain_text;
        let text_index = full
            .shapes
            .iter()
            .position(|clipped| {
                matches!(&clipped.shape, egui::Shape::Text(t) if t.galley.text() == block_text.as_str())
            })
            .expect("block text shape");
        assert!(
            highlight_index < text_index,
            "highlight must be painted before the glyphs"
        );

        // Reflow in a narrower column: rectangles are recomputed from the new rows.
        rig.prefs.max_column_width = 420.0;
        rig.plain();
        assert_eq!(rig.view.marked.as_ref(), Some(&sentence));
        let sentences_after = rig.view.speech_sentences();
        let sentence_after = sentences_after
            .iter()
            .find(|s| s.text == first)
            .expect("same sentence after reflow");
        assert_eq!(sentence_after.start, sentence.start);
        assert_eq!(sentence_after.end, sentence.end);
        let lines_after = expected_sentence_rects(rig.layout(), &sentence).len();
        assert!(
            lines_after > lines_before,
            "narrow column must add lines: {lines_before} -> {lines_after}"
        );
        let (_, full) = rig.show(Vec::new());
        assert_highlight_matches(&rig, &full, &sentence);

        // A font size change rebuilds the layout; the mark follows the original range.
        rig.prefs.font_size = 30.0;
        rig.plain();
        let (_, full) = rig.show(Vec::new());
        assert_highlight_matches(&rig, &full, &sentence);
    }

    #[test]
    fn marking_scrolls_minimally_and_manual_scroll_stops_following() {
        let body = long_body();
        let mut rig = Rig::synthetic(&body, StartPosition::ChapterStart);
        rig.height = 220.0;
        rig.plain();
        let sentences = rig.view.speech_sentences();
        assert!(sentences.len() >= 12);
        let first = sentences[0].clone();
        let last = sentences.last().unwrap().clone();
        let (last_top, last_bottom) = sentence_extent(rig.layout(), &last).unwrap();
        let max_scroll = (rig.layout().total_height - rig.height).max(0.0);
        assert!(
            last_top > rig.view.scroll + rig.height,
            "last sentence must start below the first viewport"
        );

        // Marking a sentence below the viewport scrolls it toward 45 %.
        rig.view.mark_sentence(Some(&last));
        let (_, full) = rig.show(Vec::new());
        let expected =
            (((last_top + last_bottom) * 0.5) - rig.height * 0.45).clamp(0.0, max_scroll);
        assert!(
            (rig.view.scroll - expected).abs() < 1.0,
            "scroll={} expected={expected}",
            rig.view.scroll
        );
        assert_highlight_matches(&rig, &full, &last);

        // Marking the same sentence again does not move the view.
        let after_last = rig.view.scroll;
        rig.view.mark_sentence(Some(&last));
        rig.plain();
        assert!((rig.view.scroll - after_last).abs() < 0.01);

        // A sentence above the viewport scrolls its beginning to the top.
        let (first_top, _) = sentence_extent(rig.layout(), &first).unwrap();
        assert!(first_top < rig.view.scroll);
        rig.view.mark_sentence(Some(&first));
        rig.plain();
        assert!(
            (rig.view.scroll - first_top).abs() < 0.01,
            "scroll={} first_top={first_top}",
            rig.view.scroll
        );

        // A sentence already visible in the upper reading band leaves the
        // scroll untouched (only lower sentences trigger the early scroll).
        let visible = sentences
            .iter()
            .find(|s| {
                let (top, bottom) = sentence_extent(rig.layout(), s).unwrap();
                s.start > first.start
                    && top >= rig.view.scroll
                    && bottom <= rig.view.scroll + rig.height * 0.60
            })
            .expect("fully visible sentence in the upper reading band")
            .clone();
        rig.view.mark_sentence(Some(&visible));
        let (_, full) = rig.show(Vec::new());
        assert!((rig.view.scroll - first_top).abs() < 0.01);
        assert_highlight_matches(&rig, &full, &visible);

        // Wheel scrolling ends follow mode while the mark keeps running.
        let pointer = Pos2::new(rig.width * 0.5, rig.height * 0.5);
        rig.show(vec![Event::PointerMoved(pointer)]);
        rig.show(vec![wheel_event(-160.0)]);
        for _ in 0..40 {
            rig.plain();
        }
        assert!(
            rig.view.scroll > first_top + 10.0,
            "wheel must scroll: {}",
            rig.view.scroll
        );
        assert!(!rig.view.follow_speech, "manual scroll ends follow mode");
        assert_eq!(rig.view.marked.as_ref(), Some(&visible));
        let manual_scroll = rig.view.scroll;

        // The sentence at the new anchor is highlighted without scrolling.
        let at_anchor = rig.view.speech_sentences().into_iter().next().unwrap();
        rig.view.mark_sentence(Some(&at_anchor));
        let (_, full) = rig.show(Vec::new());
        assert!((rig.view.scroll - manual_scroll).abs() < 0.01);
        assert_highlight_matches(&rig, &full, &at_anchor);

        // A sentence below the viewport is not followed any more.
        let (below_top, _) = sentence_extent(rig.layout(), &last).unwrap();
        assert!(
            below_top > rig.view.scroll + rig.height,
            "last sentence must still be below the viewport"
        );
        rig.view.mark_sentence(Some(&last));
        rig.plain();
        assert!((rig.view.scroll - manual_scroll).abs() < 0.01);
        assert_eq!(rig.view.marked.as_ref(), Some(&last));

        // None clears the highlight and re-arms following for the next start.
        rig.view.mark_sentence(None);
        let (_, full) = rig.show(Vec::new());
        assert!(rig.view.marked.is_none());
        assert!(rig.view.follow_speech);
        assert!(
            highlight_rects(&full, &rig.palette).is_empty(),
            "None must clear the highlight"
        );
        rig.view.mark_sentence(Some(&last));
        rig.plain();
        assert!(
            rig.view.scroll > manual_scroll + 10.0,
            "next start follows again: {} vs {}",
            rig.view.scroll,
            manual_scroll
        );
    }

    #[test]
    fn scrollbar_drag_ends_follow_but_programmatic_follow_and_reflow_keep_it() {
        let body = long_body();
        let mut rig = Rig::synthetic(&body, StartPosition::ChapterStart);
        rig.height = 220.0;
        rig.plain();
        let sentences = rig.view.speech_sentences();
        let last = sentences.last().unwrap().clone();
        let first = sentences[0].clone();

        // Programmatic follow scrolling keeps follow mode armed.
        rig.view.mark_sentence(Some(&last));
        rig.plain();
        assert!(rig.view.scroll > 10.0, "follow must scroll");
        assert!(rig.view.follows_speech(), "follow is not manual scrolling");

        // Programmatic reflow keeps follow mode armed as well.
        rig.prefs.font_size = 26.0;
        rig.plain();
        assert!(rig.view.follows_speech(), "reflow is not manual scrolling");

        rig.prefs.font_size = 18.0;
        let before_first = {
            rig.plain();
            rig.view.scroll
        };
        rig.view.mark_sentence(Some(&first));
        rig.plain();
        assert!(rig.view.follows_speech());
        assert!(
            rig.view.scroll < before_first - 10.0,
            "first sentence scrolls back toward the top: {} vs {before_first}",
            rig.view.scroll
        );
        let max_scroll = (rig.layout().total_height - rig.height).max(0.0);
        assert!(max_scroll > 200.0);

        // Dragging the vertical scroll bar ends follow mode.
        rig.plain();
        let x = rig.width - 5.0;
        let start = Pos2::new(x, 30.0);
        let end = Pos2::new(x, 150.0);
        rig.show(vec![Event::PointerMoved(start)]);
        rig.show(vec![
            Event::PointerMoved(start),
            Event::PointerButton {
                pos: start,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ]);
        rig.show(vec![Event::PointerMoved(end)]);
        rig.show(vec![
            Event::PointerMoved(end),
            Event::PointerButton {
                pos: end,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ]);
        assert!(rig.view.scroll > 20.0, "scroll={}", rig.view.scroll);
        assert!(
            !rig.view.follows_speech(),
            "scrollbar drag ends follow mode"
        );
    }

    #[test]
    fn speech_follow_scrolls_earlier_and_centers_the_highlight() {
        let body = long_body();
        let mut rig = Rig::synthetic(&body, StartPosition::ChapterStart);
        rig.height = 260.0;
        rig.plain();
        let max_scroll = (rig.layout().total_height - rig.height).max(0.0);
        let sentences = rig.view.speech_sentences();
        // A fully visible sentence near the lower edge: the old follow logic
        // left it alone until it almost left the viewport.
        let low = sentences
            .iter()
            .find(|s| {
                let (top, bottom) = sentence_extent(rig.layout(), s).unwrap();
                let target = ((top + bottom) * 0.5 - rig.height * 0.45).clamp(0.0, max_scroll);
                top >= rig.view.scroll
                    && bottom <= rig.view.scroll + rig.height - 1.0
                    && bottom > rig.view.scroll + rig.height * 0.60
                    && target > rig.view.scroll + 5.0
            })
            .expect("visible sentence in the lower trigger zone")
            .clone();
        let (top, bottom) = sentence_extent(rig.layout(), &low).unwrap();
        let expected = ((top + bottom) * 0.5 - rig.height * 0.45).clamp(0.0, max_scroll);
        rig.view.mark_sentence(Some(&low));
        let (_, full) = rig.show(Vec::new());
        assert!(rig.view.scroll > 5.0, "scrolls before leaving the viewport");
        assert!(
            (rig.view.scroll - expected).abs() < 1.0,
            "scroll={} expected={expected}",
            rig.view.scroll
        );
        assert!(
            (((top + bottom) * 0.5 - rig.view.scroll) / rig.height - 0.45).abs() < 0.01,
            "highlight sits around 45 % of the viewport"
        );
        assert_highlight_matches(&rig, &full, &low);

        // Advance to a later sentence below the trigger and keep it centered too.
        let later = rig
            .view
            .speech_sentences()
            .into_iter()
            .find(|s| {
                sentence_extent(rig.layout(), s)
                    .is_some_and(|(top, _)| top > rig.view.scroll + rig.height * 0.60)
            })
            .expect("later sentence below the center band");
        let (top, bottom) = sentence_extent(rig.layout(), &later).unwrap();
        let expected = ((top + bottom) * 0.5 - rig.height * 0.45).clamp(0.0, max_scroll);
        let before = rig.view.scroll;
        rig.view.mark_sentence(Some(&later));
        rig.plain();
        assert!(
            rig.view.scroll > before,
            "advances earlier than the bottom edge"
        );
        assert!(
            (rig.view.scroll - expected).abs() < 1.0,
            "scroll={} expected={expected}",
            rig.view.scroll
        );
        let (current_top, _) = sentence_extent(rig.layout(), &later).unwrap();
        let relative_center = ((top + bottom) * 0.5 - rig.view.scroll) / rig.height;
        assert!(
            (relative_center - 0.45).abs() < 0.01 || (rig.view.scroll - max_scroll).abs() < 0.01,
            "unclamped highlight stays near the center: top={current_top} center={relative_center}"
        );
    }

    #[test]
    fn keyboard_scroll_also_stops_following_until_next_start() {
        let body = long_body();
        let mut rig = Rig::synthetic(&body, StartPosition::ChapterStart);
        rig.height = 220.0;
        rig.plain();
        let first = rig.view.speech_sentences().into_iter().next().unwrap();
        rig.view.mark_sentence(Some(&first));
        rig.plain();
        assert!(rig.view.follow_speech);

        rig.show(vec![key_event(Key::PageDown)]);
        rig.settle();
        assert!(rig.view.scroll > 100.0, "scroll={}", rig.view.scroll);
        assert!(!rig.view.follow_speech, "keyboard scroll ends follow mode");
        assert_eq!(rig.view.marked.as_ref(), Some(&first));
        let after_key = rig.view.scroll;

        let below = rig.view.speech_sentences().last().unwrap().clone();
        rig.view.mark_sentence(Some(&below));
        rig.plain();
        assert!(
            (rig.view.scroll - after_key).abs() < 0.01,
            "no auto-scroll after manual scroll"
        );
        assert_eq!(rig.view.marked.as_ref(), Some(&below));

        rig.view.mark_sentence(None);
        rig.view.mark_sentence(Some(&below));
        rig.plain();
        assert!(
            rig.view.scroll > after_key + 10.0,
            "None resets follow for the next start: {} vs {}",
            rig.view.scroll,
            after_key
        );
    }

    #[test]
    fn overhigh_sentence_reveals_its_beginning() {
        let huge = "This single sentence keeps going with many words so that it wraps over numerous lines of the short viewport and becomes taller than the whole reading area once it is laid out on screen for the test.";
        let body = format!("<p>Short opening.</p><p>{huge}</p>");
        let mut rig = Rig::synthetic(&body, StartPosition::ChapterStart);
        rig.height = 70.0;
        rig.plain();
        let huge_sentence = rig
            .view
            .speech_sentences()
            .into_iter()
            .find(|s| s.text == huge)
            .expect("huge sentence");
        let (top, bottom) = sentence_extent(rig.layout(), &huge_sentence).unwrap();
        assert!(
            bottom - top > rig.height,
            "sentence {top}..{bottom} must be taller than the viewport"
        );
        let max_scroll = (rig.layout().total_height - rig.height).max(0.0);
        rig.view.mark_sentence(Some(&huge_sentence));
        rig.plain();
        let expected = top.clamp(0.0, max_scroll);
        assert!(
            (rig.view.scroll - expected).abs() < 1.0,
            "scroll={} expected={expected}",
            rig.view.scroll
        );
        let (block, offset) = rig.view.visible_anchor().unwrap();
        assert_eq!(block, huge_sentence.block);
        assert!(
            offset <= huge_sentence.start,
            "beginning visible: offset={offset}"
        );
    }

    #[test]
    fn mark_sentence_is_cleared_on_chapter_change_and_clear() {
        let mut rig = Rig::sample(1, StartPosition::ChapterStart);
        rig.height = 500.0;
        rig.plain();
        let sentence = rig.view.speech_sentences().into_iter().next().unwrap();
        rig.view.mark_sentence(Some(&sentence));
        let (_, full) = rig.show(Vec::new());
        assert!(!highlight_rects(&full, &rig.palette).is_empty());

        // A stale sentence from another chapter draws nothing and never panics.
        let stale = Sentence {
            pause: crate::tts::sentence::Pause::Sentence,
            block: 999,
            start: 0,
            end: 4,
            text: "Nope".into(),
        };
        rig.view.mark_sentence(Some(&stale));
        let (_, full) = rig.show(Vec::new());
        assert!(highlight_rects(&full, &rig.palette).is_empty());

        rig.view.mark_sentence(Some(&sentence));
        let (_, full) = rig.show(Vec::new());
        assert!(!highlight_rects(&full, &rig.palette).is_empty());

        // clear() resets highlight and follow mode.
        rig.view.follow_speech = false;
        rig.view.clear();
        assert!(rig.view.marked.is_none());
        assert!(rig.view.follow_speech);

        // Switching chapters drops the mark.
        let mut rig = Rig::sample(1, StartPosition::ChapterStart);
        rig.height = 500.0;
        rig.plain();
        let sentence = rig.view.speech_sentences().into_iter().next().unwrap();
        rig.view.mark_sentence(Some(&sentence));
        rig.plain();
        rig.view.follow_speech = false;
        let book = sample_book();
        let src = &book.chapters[0];
        let parsed = parse_chapter(src);
        let images = payload_for(&parsed, Some(&book));
        rig.view.set_chapter(
            &book.index.id,
            &src.path,
            parsed,
            images,
            StartPosition::ChapterStart,
        );
        assert!(rig.view.marked.is_none());
        assert!(rig.view.follow_speech);
        let (_, full) = rig.show(Vec::new());
        assert!(highlight_rects(&full, &rig.palette).is_empty());
    }

    #[test]
    fn search_seek_disables_follow_and_highlights_hit_beside_spoken_sentence() {
        let body = &format!(
            "<p>Erster Absatz mit einem Satz.</p><p>Zweiter Absatz mit einem weiteren Satz. {}</p>",
            "Genug Text zum Scrollen. ".repeat(120)
        );
        let mut rig = Rig::synthetic(body, StartPosition::ChapterStart);
        rig.plain();
        assert_eq!(rig.view.parsed().blocks.len(), 2);

        // Manual seek jumps to the block and switches speech follow off.
        rig.view.follow_speech = true;
        rig.view.seek(1, 0);
        assert!(!rig.view.follow_speech);
        assert!(!rig.view.reveal_marked);
        assert!(rig.view.scroll_anim.is_none());
        let expected = rig.layout().scroll_for_offset(1, 0);
        assert!((rig.view.scroll - expected).abs() < 0.01);
        let position = rig.view.current_position().expect("position");
        assert_eq!(position.book_id, "test-book");
        assert_eq!(position.chapter, "OEBPS/text/ch.xhtml");
        assert_eq!((position.block, position.char_offset), (1, 0));

        // Spoken sentence and search hit are highlighted together.
        let spoken = Sentence {
            block: 1,
            start: 0,
            end: 7,
            text: "Zweiter".to_owned(),
            pause: crate::tts::sentence::Pause::Sentence,
        };
        let hit_range = Sentence {
            block: 1,
            start: 8,
            end: 14,
            text: "Absatz".to_owned(),
            pause: crate::tts::sentence::Pause::Sentence,
        };
        rig.view.search_hit = Some((1, 8, 14));
        rig.view.mark_sentence(Some(&spoken));
        assert!(!rig.view.reveal_marked, "manual seek keeps follow off");
        let scroll_before = rig.view.scroll;
        let (_, full) = rig.show(Vec::new());
        assert!(
            (rig.view.scroll - scroll_before).abs() < 0.01,
            "a spoken sentence does not undo the manual seek"
        );
        assert_highlight_matches(&rig, &full, &spoken);

        let hit_color = rig.palette.warning.gamma_multiply(0.32);
        let mut hits: Vec<Rect> = full
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(r) if r.fill == hit_color => Some(r.rect),
                _ => None,
            })
            .collect();
        let mut expected_hits: Vec<Rect> = expected_sentence_rects(rig.layout(), &hit_range)
            .into_iter()
            .filter(|r| {
                r.max.y >= rig.view.scroll && r.min.y <= rig.view.scroll + rig.view.viewport_h
            })
            .map(|r| r.translate(Vec2::new(rig.col_left(), -rig.view.scroll)))
            .collect();
        let order = |a: &Rect, b: &Rect| {
            a.min
                .y
                .total_cmp(&b.min.y)
                .then(a.min.x.total_cmp(&b.min.x))
        };
        hits.sort_by(order);
        expected_hits.sort_by(order);
        assert!(!expected_hits.is_empty());
        assert_eq!(
            hits.len(),
            expected_hits.len(),
            "search hit highlight lines: {hits:?}"
        );
        for (actual, expected) in hits.iter().zip(expected_hits.iter()) {
            assert!(
                approx_rect(*actual, *expected),
                "{actual:?} != {expected:?}"
            );
        }
        let expected_rect = expected_hits
            .iter()
            .copied()
            .reduce(|a, b| a.union(b))
            .expect("visible hit rect");
        assert!(
            approx_rect(rig.view.search_rect.expect("search rect"), expected_rect),
            "search rect reported for the overlay: {:?}",
            rig.view.search_rect
        );

        // Seeking before the first layout starts at the requested place.
        let parsed = parse_doc(body);
        let mut fresh = ReaderView::new();
        fresh.set_chapter(
            "test-book",
            "OEBPS/text/ch.xhtml",
            parsed,
            ImagePayload::new(),
            StartPosition::ChapterStart,
        );
        fresh.seek(1, 0);
        assert!(!fresh.follow_speech);
        let mut rig = Rig::synthetic(body, StartPosition::ChapterStart);
        rig.view = fresh;
        rig.plain();
        assert_eq!(rig.view.current_position().unwrap().block, 1);

        // Chapter switch and clear drop the search highlight.
        rig.view.search_hit = Some((1, 0, 6));
        rig.view.set_chapter(
            "test-book",
            "OEBPS/text/ch2.xhtml",
            parse_doc("<p>Neu.</p>"),
            ImagePayload::new(),
            StartPosition::ChapterStart,
        );
        assert!(rig.view.search_hit.is_none());
        assert!(rig.view.search_rect.is_none());
        rig.view.search_hit = Some((0, 0, 3));
        rig.view.clear();
        assert!(rig.view.search_hit.is_none());
        assert!(rig.view.search_rect.is_none());
    }

    // -----------------------------------------------------------------------
    // Reading modes, typography and book colours
    // -----------------------------------------------------------------------

    fn shape_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Rect, Color32)> {
        fn walk(shape: &egui::Shape, out: &mut Vec<(String, Rect, Color32)>) {
            match shape {
                egui::Shape::Text(text) => {
                    let color = text
                        .galley
                        .job
                        .sections
                        .first()
                        .map(|section| section.format.color)
                        .unwrap_or(Color32::TRANSPARENT);
                    out.push((
                        text.galley.text().to_owned(),
                        text.visual_bounding_rect(),
                        color,
                    ));
                }
                egui::Shape::Vec(inner) => {
                    for shape in inner {
                        walk(shape, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for primitive in shapes {
            walk(&primitive.shape, &mut out);
        }
        out
    }

    fn shape_rect_fills(shapes: &[egui::epaint::ClippedShape]) -> Vec<Color32> {
        fn walk(shape: &egui::Shape, out: &mut Vec<Color32>) {
            match shape {
                egui::Shape::Rect(rect) => out.push(rect.fill),
                egui::Shape::Vec(inner) => {
                    for shape in inner {
                        walk(shape, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for primitive in shapes {
            walk(&primitive.shape, &mut out);
        }
        out
    }

    fn row_width(row: &egui::epaint::text::PlacedRow) -> f32 {
        let end = row
            .glyphs
            .iter()
            .rposition(|glyph| !glyph.chr.is_whitespace())
            .map_or(0, |index| index + 1);
        let glyphs = &row.glyphs[..end];
        let left = glyphs.first().map_or(0.0, |glyph| glyph.pos.x);
        let right = glyphs
            .iter()
            .map(|glyph| glyph.pos.x + glyph.advance_width)
            .fold(left, f32::max);
        right - left
    }

    fn long_story_body(paragraphs: usize) -> String {
        (0..paragraphs)
            .map(|index| {
                format!(
                    "<p>Absatz {index}: Dies ist ein langer Text über das Lesen, der über mehrere Zeilen läuft und genügend Inhalt für mehrere Seiten liefert. Die Sterne leuchten über der Stadt und der Fuchs läuft durch den Wald.</p>"
                )
            })
            .collect::<Vec<_>>()
            .join("")
    }

    fn hyphen_word(word: &str) -> Vec<HyphenChar> {
        word.chars()
            .enumerate()
            .map(|(plain, ch)| HyphenChar {
                ch,
                run: 0,
                plain,
                synthetic: false,
            })
            .collect()
    }

    #[test]
    fn hyphen_points_use_a_conservative_syllable_heuristic() {
        let points = hyphen_points(&hyphen_word("Silbentrennung"));
        assert_eq!(points, vec![3, 6, 10]);
        let breaks: Vec<String> = points
            .iter()
            .map(|&point| {
                format!(
                    "{}-{}",
                    &"Silbentrennung"[..point],
                    &"Silbentrennung"[point..]
                )
            })
            .collect();
        assert_eq!(
            breaks,
            vec![
                "Sil-bentrennung".to_owned(),
                "Silben-trennung".to_owned(),
                "Silbentren-nung".to_owned()
            ]
        );
        assert!(hyphen_points(&hyphen_word("Fuchs")).is_empty());
        assert!(hyphen_points(&hyphen_word("lesen")).contains(&2), "le|sen");
        // Acronyms, words with digits and short words are never split.
        assert!(hyphen_points(&hyphen_word("ABCXYZ")).is_empty());
        assert!(hyphen_points(&hyphen_word("Test1234")).is_empty());
        assert!(hyphen_points(&hyphen_word("kurz")).is_empty());
    }

    #[test]
    fn justify_stretches_non_final_rows_and_letter_spacing_widens_text() {
        let mut rig = Rig::synthetic(
            "<p>Dieser Absatz ist absichtlich so lang geschrieben, dass er in der schmalen Spalte über mehrere Zeilen umbrechen muss und genügend Wörter für einen Blocksatz enthält. Noch ein Satz.</p>",
            StartPosition::ChapterStart,
        );
        rig.width = 440.0;
        rig.plain();
        let col = rig.layout().col_width;
        let plain_row = row_width(&rig.layout().blocks[0].galley.as_ref().unwrap().rows[0]);
        assert!(
            plain_row < col - 20.0,
            "unjustified row is ragged: {plain_row}"
        );

        rig.prefs.justify = true;
        rig.plain();
        let justified_galley = rig.layout().blocks[0].galley.as_ref().unwrap();
        let justified_row = row_width(&justified_galley.rows[0]);
        assert!(
            (justified_row - col).abs() < 1.5,
            "justified row fills the column: {justified_row} vs {col}"
        );
        assert!(justified_row > plain_row + 10.0);
        let last_row = row_width(justified_galley.rows.last().unwrap());
        assert!(last_row < col - 5.0, "final row stays ragged: {last_row}");

        rig.prefs.justify = false;
        let height_before = rig.layout().blocks[0].height;
        assert_eq!(
            rig.layout().blocks[0].galley.as_ref().unwrap().job.sections[0]
                .format
                .extra_letter_spacing,
            0.0
        );
        rig.prefs.letter_spacing = 2.0;
        rig.plain();
        let block = &rig.layout().blocks[0];
        assert_eq!(
            block.galley.as_ref().unwrap().job.sections[0]
                .format
                .extra_letter_spacing,
            2.0
        );
        assert!(
            block.height > height_before,
            "wider letters need more rows: {} vs {height_before}",
            block.height
        );
    }

    #[test]
    fn paragraph_spacing_scales_the_gaps_between_blocks() {
        let mut rig = Rig::synthetic(
            "<p>Eins</p><p>Zwei</p><p>Drei</p>",
            StartPosition::ChapterStart,
        );
        rig.plain();
        let gap = |rig: &Rig| {
            let blocks = &rig.layout().blocks;
            blocks[1].y - (blocks[0].y + blocks[0].height)
        };
        let normal = gap(&rig);
        assert!(normal > 0.0);
        rig.prefs.paragraph_spacing = 2.0;
        rig.plain();
        let wide = gap(&rig);
        assert!((wide - normal * 2.0).abs() < 0.5, "{wide} vs {normal}");
        rig.prefs.paragraph_spacing = 0.5;
        rig.plain();
        let tight = gap(&rig);
        assert!((tight - normal * 0.5).abs() < 0.5, "{tight} vs {normal}");
    }

    #[test]
    fn hyphenation_breaks_long_words_and_keeps_plain_offsets_addressable() {
        let word = "Donaudampfschifffahrtsgesellschaft";
        let mut rig = Rig::synthetic(
            &format!("<p>{word}</p><p>Kurz.</p>"),
            StartPosition::ChapterStart,
        );
        rig.width = 320.0;
        rig.plain();
        assert!(
            !rig.layout().blocks[0]
                .galley
                .as_ref()
                .unwrap()
                .text()
                .contains("-\n"),
            "no hyphens without the option"
        );
        assert!(rig.layout().blocks[0].offsets.is_none());

        rig.prefs.hyphenation = true;
        rig.plain();
        let layout = rig.layout();
        let col = layout.col_width;
        let block = &layout.blocks[0];
        let galley = block.galley.as_ref().unwrap();
        let layout_text = galley.text().to_owned();
        assert!(
            layout_text.contains("-\n"),
            "word hyphenated: {layout_text}"
        );
        let offsets = block.offsets.as_ref().expect("offset map");
        let plain_len = rig.view.parsed.blocks[0].plain_text.chars().count();
        assert_eq!(offsets.plain_to_layout.len(), plain_len + 1);
        assert_eq!(offsets.layout_to_plain.len(), layout_text.chars().count());
        assert!(
            offsets.layout_to_plain.len() > plain_len,
            "synthetic chars added"
        );
        for index in 0..plain_len {
            let layout_index = offsets.plain_to_layout[index];
            assert!(layout_index < offsets.layout_to_plain.len());
            assert_eq!(
                offsets.layout_to_plain[layout_index], index,
                "plain char {index} maps back to itself"
            );
        }
        for row in &galley.rows {
            let width = row_width(row);
            assert!(
                width <= col + 1.0,
                "hyphenated row fits column: {width} > {col}"
            );
        }

        // Position helpers work with plain offsets despite the extra glyphs.
        let mut y = block.y;
        for offset in [0usize, 5, plain_len / 2, plain_len - 1, plain_len] {
            let top = layout.scroll_for_offset(0, offset);
            let (block_index, plain_offset) = layout.position_at(top, 200.0).expect("position");
            assert_eq!(block_index, 0);
            assert!(plain_offset <= plain_len);
            y = y.max(top);
        }
        let rects = block_sentence_rects(block, 0, plain_len, -1.0, y + 1000.0);
        assert!(
            !rects.is_empty(),
            "highlight rects exist for the hyphenated block"
        );
        assert!(y > block.y);

        // Short words need no mapping even with hyphenation enabled.
        let mut short = Rig::synthetic("<p>Kurz und gut.</p>", StartPosition::ChapterStart);
        short.prefs.hyphenation = true;
        short.plain();
        assert!(short.layout().blocks[0].offsets.is_none());
    }

    #[test]
    fn single_page_turns_by_keys_wheel_and_edges_and_across_chapters() {
        let mut rig = Rig::synthetic(&long_story_body(9), StartPosition::ChapterStart);
        rig.width = 520.0;
        rig.height = 420.0;
        rig.prefs.reading_mode = ReadingMode::SinglePage;
        rig.has_next = true;
        rig.has_prev = true;
        rig.plain();
        let starts = rig.layout().page_starts(rig.height);
        assert!(starts.len() >= 4, "pages: {starts:?}");
        assert_eq!(rig.view.scroll, starts[0]);

        let (out, _) = rig.show(vec![key_event(Key::ArrowRight)]);
        assert_eq!(rig.view.scroll, starts[1], "right arrow turns forward");
        assert!(!out.next_clicked);
        rig.plain();

        let _ = rig.show(vec![wheel_event(-40.0)]);
        assert_eq!(rig.view.scroll, starts[2], "wheel down turns forward");
        rig.plain();

        let _ = rig.show(vec![key_event(Key::ArrowLeft)]);
        assert_eq!(rig.view.scroll, starts[1], "left arrow turns back");
        rig.plain();

        let right_edge = Pos2::new(rig.width - 15.0, rig.height * 0.5);
        let out = rig.click(right_edge);
        assert!(!out.next_clicked);
        assert_eq!(rig.view.scroll, starts[2], "right edge click turns forward");
        rig.plain();
        let left_edge = Pos2::new(15.0, rig.height * 0.5);
        let _ = rig.click(left_edge);
        assert_eq!(rig.view.scroll, starts[1], "left edge click turns back");
        rig.plain();

        // Middle clicks do not turn pages.
        let center = Pos2::new(rig.width * 0.5, rig.height * 0.5);
        let _ = rig.click(center);
        assert_eq!(rig.view.scroll, starts[1]);

        // Last page: forward requests the next chapter exactly once.
        rig.view.scroll = *starts.last().unwrap();
        rig.plain();
        let (out, _) = rig.show(vec![key_event(Key::ArrowRight)]);
        assert!(out.next_clicked, "next chapter requested at the last page");
        assert!(rig.view.turn_pending);
        assert_eq!(rig.view.take_chapter_step(), Some(true));
        let (out, _) = rig.show(vec![key_event(Key::ArrowRight)]);
        assert!(!out.next_clicked, "no repeated request while loading");

        // The coordinator installs the next chapter: page 0, turns work again.
        let parsed = rig.view.parsed.clone();
        rig.view.set_chapter(
            "test-book",
            "OEBPS/text/ch2.xhtml",
            parsed,
            ImagePayload::new(),
            StartPosition::ChapterStart,
        );
        rig.plain();
        assert!(!rig.view.turn_pending);
        assert_eq!(rig.view.scroll, 0.0);
        let (out, _) = rig.show(vec![key_event(Key::ArrowRight)]);
        assert!(!out.next_clicked);
        assert_eq!(rig.view.scroll, starts[1]);

        // First page: backward requests the previous chapter at its end.
        rig.view.scroll = 0.0;
        rig.plain();
        let (out, _) = rig.show(vec![key_event(Key::ArrowLeft)]);
        assert!(out.prev_clicked);
        assert_eq!(rig.view.take_chapter_step(), Some(false));
    }

    #[test]
    fn double_page_paints_two_columns_and_turns_spreads() {
        let mut rig = Rig::synthetic(&long_story_body(9), StartPosition::ChapterStart);
        rig.width = 820.0;
        rig.height = 480.0;
        rig.prefs.reading_mode = ReadingMode::DoublePage;
        rig.has_next = true;
        let (_, full) = rig.show(Vec::new());
        let starts = rig.layout().page_starts(rig.height);
        assert!(starts.len() >= 4, "pages: {starts:?}");
        let col = rig.layout().col_width;
        let gap = (rig.width * 0.035).clamp(16.0, 40.0);
        assert!(
            col <= (rig.width - gap) * 0.5 + 0.5,
            "half-width column: {col}"
        );
        let total = 2.0 * col + gap;
        let start_x = ((rig.width - total) * 0.5).max(0.0);
        let right_column_left = start_x + col + gap;
        let texts = shape_texts(&full.shapes);
        assert!(
            texts
                .iter()
                .any(|(text, rect, _)| rect.left() >= right_column_left - 2.0
                    && rect.width() > 4.0
                    && !text.trim().is_empty()),
            "second page column painted on the right: {texts:?}"
        );
        assert!(
            texts
                .iter()
                .any(|(text, rect, _)| rect.left() < start_x + col
                    && rect.width() > 4.0
                    && !text.trim().is_empty()),
            "first page column painted on the left"
        );

        // Turning advances a whole spread of two pages.
        let expected = if starts.len() > 2 {
            starts[2]
        } else {
            starts[0]
        };
        let _ = rig.show(vec![key_event(Key::ArrowRight)]);
        assert_eq!(rig.view.scroll, expected);
        let (out, _) = rig.show(vec![key_event(Key::ArrowLeft)]);
        assert_eq!(rig.view.scroll, starts[0]);
        assert!(!out.prev_clicked);

        // Last spread: forward requests the next chapter.
        rig.view.scroll = *starts.last().unwrap();
        rig.plain();
        let (out, _) = rig.show(vec![key_event(Key::ArrowRight)]);
        assert!(out.next_clicked);
        assert_eq!(rig.view.take_chapter_step(), Some(true));
    }

    #[test]
    fn changing_mode_font_and_width_keeps_the_text_place_visible() {
        let mut rig = Rig::synthetic(&long_story_body(10), StartPosition::ChapterStart);
        rig.width = 560.0;
        rig.height = 460.0;
        rig.plain();
        rig.view.scroll = rig.layout().scroll_for_offset(1, 0);
        rig.plain();
        assert!(rig.view.scroll > 0.0);
        let anchor = rig.view.visible_anchor().expect("anchor");
        let anchor_visible = |rig: &Rig, anchor: (usize, usize)| {
            let layout = rig.layout();
            let y = layout.scroll_for_offset(anchor.0, anchor.1);
            let end = if rig.prefs.reading_mode == ReadingMode::DoublePage {
                let pages = layout.page_starts(rig.view.viewport_h);
                let second = pages.partition_point(|&start| start <= rig.view.scroll + 0.5);
                pages
                    .get(second + 1)
                    .copied()
                    .unwrap_or(layout.total_height)
            } else {
                rig.view.scroll + rig.view.viewport_h
            };
            y >= rig.view.scroll - 0.5 && y < end + 0.5
        };
        assert!(anchor_visible(&rig, anchor));

        rig.prefs.reading_mode = ReadingMode::SinglePage;
        rig.plain();
        assert!(
            anchor_visible(&rig, anchor),
            "single page keeps the place visible"
        );
        assert!(rig.view.viewport_h <= rig.height + 0.5);

        rig.prefs.reading_mode = ReadingMode::DoublePage;
        rig.plain();
        assert!(
            anchor_visible(&rig, anchor),
            "double page keeps the place visible"
        );

        rig.prefs.font_size = 28.0;
        rig.plain();
        assert!(
            anchor_visible(&rig, anchor),
            "font size keeps the place visible"
        );

        rig.width = 660.0;
        rig.plain();
        assert!(
            anchor_visible(&rig, anchor),
            "window width keeps the place visible"
        );

        rig.prefs.reading_mode = ReadingMode::Scroll;
        rig.plain();
        assert!(
            anchor_visible(&rig, anchor),
            "returning to scroll keeps the place visible"
        );
    }

    #[test]
    fn repeated_reflow_keeps_the_original_search_hit_visible() {
        let mut rig = Rig::synthetic(&long_story_body(30), StartPosition::ChapterStart);
        rig.width = 560.;
        rig.height = 640.;
        rig.plain();
        rig.view.seek(6, 137);
        rig.view.search_hit = Some((6, 137, 140));
        for mode in [
            ReadingMode::Scroll,
            ReadingMode::SinglePage,
            ReadingMode::DoublePage,
            ReadingMode::Scroll,
            ReadingMode::DoublePage,
        ] {
            rig.prefs.reading_mode = mode;
            rig.plain();
            let rect = rig.view.search_rect.expect("hit in view");
            assert!(
                rect.top() >= -0.5 && rect.bottom() <= rig.height + 0.5,
                "{mode:?} {rect:?}"
            );
        }
        rig.width = 1000.;
        rig.height = 720.;
        rig.prefs.reading_font = ReadingFont::Sans;
        rig.prefs.font_size = 26.;
        rig.prefs.line_height = 1.7;
        rig.prefs.max_column_width = 700.;
        rig.plain();
        assert!(rig.view.search_rect.is_some());
        rig.show(vec![key_event(Key::ArrowRight)]);
        rig.plain();
        let next = rig.view.visible_anchor().unwrap();
        rig.prefs.reading_mode = ReadingMode::Scroll;
        rig.plain();
        assert!((rig.layout().scroll_for_offset(next.0, next.1) - rig.view.scroll).abs() <= 0.5);
    }

    #[test]
    fn disabling_chapter_changes_stops_auto_scroll_and_page_turns_at_the_boundary() {
        let mut rig = Rig::synthetic("<p>Ende.</p>", StartPosition::ChapterStart);
        rig.has_next = true;
        rig.has_prev = true;
        rig.prefs.auto_chapter = false;
        rig.prefs.auto_scroll = true;
        rig.plain();
        let out = rig.show(vec![]).0;
        assert!(out.auto_scroll_finished && !out.next_clicked);
        rig.prefs.auto_scroll = false;
        for mode in [
            ReadingMode::Scroll,
            ReadingMode::SinglePage,
            ReadingMode::DoublePage,
        ] {
            rig.prefs.reading_mode = mode;
            rig.plain();
            for key in [Key::PageDown, Key::PageUp] {
                let out = rig.show(vec![key_event(key)]).0;
                assert!(!out.next_clicked && !out.prev_clicked);
                assert_eq!(rig.view.take_chapter_step(), None);
            }
        }
    }

    #[test]
    fn auto_scroll_advances_at_the_configured_speed_and_continues_across_chapters() {
        let mut rig = Rig::synthetic(&long_story_body(10), StartPosition::ChapterStart);
        rig.width = 520.0;
        rig.height = 420.0;
        rig.has_next = true;
        rig.prefs.auto_scroll = true;
        rig.prefs.auto_scroll_speed = 120.0;
        rig.plain();
        assert_eq!(rig.view.scroll, 0.0);
        // Without the option nothing moves.
        let mut still = Rig::synthetic(&long_story_body(3), StartPosition::ChapterStart);
        still.plain();
        let before = still.view.scroll;
        for _ in 0..4 {
            still.plain();
        }
        assert_eq!(still.view.scroll, before);

        let (_, full) = rig.show(Vec::new());
        let delay = repaint_delay(&full);
        assert!(
            delay <= std::time::Duration::from_millis(17),
            "repaint requested: {delay:?}"
        );
        for _ in 0..4 {
            rig.plain();
        }
        assert!(
            rig.view.scroll > 0.5,
            "auto-scroll advances: {}",
            rig.view.scroll
        );

        // Near the end the next chapter is requested once.
        let layout = rig.view.layout.as_ref().unwrap();
        let max_scroll = (layout.total_height - rig.height).max(0.0);
        rig.view.scroll = max_scroll - 0.01;
        let mut requested = false;
        for _ in 0..3 {
            let (out, _) = rig.show(Vec::new());
            requested |= out.next_clicked;
        }
        assert!(requested, "next chapter requested at the end");
        assert!(rig.view.turn_pending);

        // The new chapter starts at the top and continues scrolling.
        let parsed = rig.view.parsed.clone();
        rig.view.set_chapter(
            "test-book",
            "OEBPS/text/ch2.xhtml",
            parsed,
            ImagePayload::new(),
            StartPosition::ChapterStart,
        );
        rig.plain();
        assert!(!rig.view.turn_pending);
        for _ in 0..4 {
            rig.plain();
        }
        assert!(
            rig.view.scroll > 0.5,
            "auto-scroll continues in the next chapter"
        );

        // At the last chapter nothing is requested.
        let mut last = Rig::synthetic(&long_story_body(1), StartPosition::ChapterStart);
        last.prefs.auto_scroll = true;
        last.prefs.auto_scroll_speed = 300.0;
        last.has_next = false;
        let mut asked = false;
        for _ in 0..6 {
            asked |= last.show(Vec::new()).0.next_clicked;
        }
        assert!(!asked, "no chapter request after the last chapter");
    }

    #[test]
    fn custom_reader_colours_paint_only_the_book_surface() {
        let mut rig = Rig::synthetic("<p>Hallo Welt</p>", StartPosition::ChapterStart);
        let bg = [0x10, 0x14, 0x18];
        let text = [0xE0, 0xC0, 0x80];
        rig.palette = Palette::light().with_reader_colors(Some(bg), Some(text));
        let (_, full) = rig.show(Vec::new());
        let fills = shape_rect_fills(&full.shapes);
        assert!(
            fills.contains(&Color32::from_rgb(bg[0], bg[1], bg[2])),
            "custom background filled"
        );
        let texts = shape_texts(&full.shapes);
        assert!(
            texts
                .iter()
                .any(|(content, _, color)| content.contains("Hallo")
                    && *color == Color32::from_rgb(text[0], text[1], text[2])),
            "custom ink colour used for the text: {texts:?}"
        );
    }

    #[test]
    fn chapter_progress_tracks_scroll_and_fraction_jumps() {
        let body = long_story_body(8);
        let mut rig = Rig::synthetic(&body, StartPosition::ChapterStart);
        rig.width = 520.0;
        rig.height = 420.0;
        rig.plain();
        assert_eq!(rig.view.chapter_progress(), 0.0);
        let max_scroll = (rig.layout().total_height - rig.height).max(0.0);
        assert!(max_scroll > 200.0);

        rig.view.seek_fraction(0.5);
        rig.plain();
        assert!(
            (rig.view.chapter_progress() - 0.5).abs() < 0.02,
            "half progress: {}",
            rig.view.chapter_progress()
        );
        rig.view.seek_fraction(1.0);
        rig.plain();
        assert_eq!(rig.view.chapter_progress(), 1.0);
        assert!((rig.view.scroll - max_scroll).abs() < 0.5);

        // Loading a chapter at fraction 1.0 jumps to its end.
        let parsed = parse_doc(&body);
        let mut fresh = ReaderView::new();
        fresh.set_chapter(
            "test-book",
            "OEBPS/text/ch.xhtml",
            parsed.clone(),
            ImagePayload::new(),
            StartPosition::Fraction(1.0),
        );
        let mut rig = Rig::synthetic("<p>placeholder</p>", StartPosition::ChapterStart);
        rig.view = fresh;
        rig.width = 520.0;
        rig.height = 420.0;
        rig.plain();
        let max_scroll = (rig.layout().total_height - rig.height).max(0.0);
        assert_eq!(rig.view.chapter_progress(), 1.0);
        assert!((rig.view.scroll - max_scroll).abs() < 0.5);

        // Page modes reach 100 % at their last page/spread too.
        for mode in [ReadingMode::SinglePage, ReadingMode::DoublePage] {
            let mut fresh = ReaderView::new();
            fresh.set_chapter(
                "test-book",
                "OEBPS/text/ch.xhtml",
                parsed.clone(),
                ImagePayload::new(),
                StartPosition::Fraction(1.0),
            );
            let mut rig = Rig::synthetic("<p>placeholder</p>", StartPosition::ChapterStart);
            rig.view = fresh;
            rig.prefs.reading_mode = mode;
            rig.width = 520.0;
            rig.height = 420.0;
            rig.plain();
            assert_eq!(rig.view.chapter_progress(), 1.0, "{mode:?} jumps to 100%");
        }
    }

    #[test]
    fn chapter_boundaries_need_input_and_skip_idle_tts_selection_or_popup() {
        // Idle frames at the bottom never request the next chapter.
        let mut rig = Rig::synthetic(&long_story_body(4), StartPosition::ChapterStart);
        rig.width = 520.0;
        rig.height = 420.0;
        rig.has_next = true;
        rig.has_prev = true;
        rig.plain();
        let layout = rig.layout();
        let max_scroll = (layout.total_height - rig.height).max(0.0);
        rig.view.scroll = max_scroll;
        let (out, _) = rig.show(Vec::new());
        assert!(!out.next_clicked && !out.prev_clicked);
        assert!(!rig.view.turn_pending);

        // The far end with a paging key requests next once.
        let (out, _) = rig.show(vec![key_event(Key::PageDown)]);
        assert!(out.next_clicked);
        assert_eq!(rig.view.take_chapter_step(), Some(true));
        let (out, _) = rig.show(vec![key_event(Key::PageDown)]);
        assert!(!out.next_clicked);

        // Scroll wheel up at the top requests the previous chapter at its end.
        let mut top = Rig::synthetic(&long_story_body(4), StartPosition::ChapterStart);
        top.width = 520.0;
        top.height = 420.0;
        top.has_prev = true;
        top.has_next = true;
        top.plain();
        let (out, _) = top.show(vec![wheel_event(40.0)]);
        assert!(out.prev_clicked);
        assert_eq!(top.view.take_chapter_step(), Some(false));
        // A trailing wheel at the top while idle does not repeat.
        let (out, _) = top.show(vec![wheel_event(40.0)]);
        assert!(!out.prev_clicked);

        // Selection drags and pending popups do not turn chapters.
        let mut busy = Rig::synthetic(&long_story_body(4), StartPosition::ChapterStart);
        busy.width = 520.0;
        busy.height = 420.0;
        busy.has_next = true;
        busy.plain();
        let max_scroll = (busy.layout().total_height - busy.height).max(0.0);
        busy.view.scroll = max_scroll;
        busy.view.selection = Some(((0, 0), (0, 3)));
        busy.view.drag_anchor = Some((0, 0));
        let (out, _) = busy.show(vec![key_event(Key::PageDown)]);
        assert!(!out.next_clicked, "selection drag must not turn chapters");
        assert_eq!(busy.view.selection, Some(((0, 0), (0, 3))));
        busy.view.drag_anchor = None;

        busy.view.footnote = Some(Target::new("notes.xhtml", Some("n1".into())));
        let (out, _) = busy.show(vec![key_event(Key::PageDown)]);
        assert!(!out.next_clicked, "open footnote stops chapter turns");
        busy.view.footnote = None;

        // Read-aloud pauses auto-scroll and chapter turns.
        let mut spoken = Rig::synthetic(&long_story_body(4), StartPosition::ChapterStart);
        spoken.width = 520.0;
        spoken.height = 420.0;
        spoken.has_next = true;
        spoken.prefs.auto_scroll = true;
        spoken.prefs.auto_scroll_speed = 300.0;
        spoken.plain();
        let sentence = spoken.view.speech_sentences().into_iter().next().unwrap();
        spoken.view.mark_sentence(Some(&sentence));
        spoken.plain();
        let max_scroll = (spoken.layout().total_height - spoken.height).max(0.0);
        spoken.view.scroll = max_scroll - 0.01;
        let before = spoken.view.scroll;
        let (out, _) = spoken.show(vec![key_event(Key::PageDown)]);
        assert!(!out.next_clicked, "TTS keeps chapter ownership");
        assert!((spoken.view.scroll - before).abs() < 0.01);
    }

    #[test]
    fn footnote_click_is_signalled_without_navigating() {
        let mut rig = Rig::synthetic(
            r##"<p>Text mit <a href="#fn1" epub:type="noteref">1</a> Hinweis.</p>"##,
            StartPosition::ChapterStart,
        );
        rig.width = 520.0;
        rig.height = 420.0;
        rig.has_next = true;
        rig.plain();
        let block = &rig.layout().blocks[0];
        let hit = block_link_rects(block, rig.view.scroll, rig.view.scroll + rig.height)
            .into_iter()
            .next()
            .expect("footnote link hit");
        let target = match &hit.target {
            LinkTarget::Footnote(target) => target.clone(),
            other => panic!("expected footnote link, got {other:?}"),
        };
        let rect = hit
            .rect
            .translate(Vec2::new(rig.col_left(), -rig.view.scroll));
        let out = rig.click(rect.center());
        assert!(
            out.link_clicked.is_none(),
            "footnotes do not navigate directly"
        );
        assert_eq!(rig.view.footnote.as_ref(), Some(&target));
        assert_eq!(rig.view.take_footnote(), Some(target));
        assert!(rig.view.take_footnote().is_none());

        // A footnote click on a page edge does not turn the page.
        rig.prefs.reading_mode = ReadingMode::SinglePage;
        rig.plain();
        let foot_rect = rig
            .layout()
            .blocks
            .iter()
            .filter_map(|block| {
                block_link_rects(block, 0.0, rig.height)
                    .into_iter()
                    .find(|hit| matches!(hit.target, LinkTarget::Footnote(_)))
            })
            .next()
            .map(|hit| {
                let page_rect = rig
                    .view
                    .paged_origins
                    .first()
                    .map(|(rect, _)| *rect)
                    .expect("page rect");
                let origin = Pos2::new(page_rect.left(), page_rect.top());
                hit.rect.translate(origin.to_vec2())
            })
            .expect("paged footnote rect");
        let before = rig.view.scroll;
        let out = rig.click(foot_rect.center());
        assert!(out.link_clicked.is_none());
        assert!(rig.view.take_footnote().is_some());
        assert_eq!(rig.view.scroll, before, "footnote click must not turn page");
    }

    #[test]
    fn image_zoom_opens_and_closes_on_escape_or_click() {
        let mut rig = Rig::sample(1, StartPosition::ChapterStart);
        rig.height = 420.0;
        rig.plain();
        let image_block = rig
            .layout()
            .blocks
            .iter()
            .position(|block| block.image.is_some())
            .expect("sample image block");
        let block_y = rig.layout().blocks[image_block].y;
        let max_scroll = (rig.layout().total_height - rig.height).max(0.0);
        rig.view.scroll = block_y.min(max_scroll);
        rig.plain();
        let block = &rig.layout().blocks[image_block];
        let image = block.image.as_ref().unwrap();
        let origin = rig.view.article_origin;
        let rect = Rect::from_min_size(
            origin + Vec2::new(block.x + image.rect.min.x, block.y + image.rect.min.y),
            image.rect.size(),
        );

        let out = rig.click(rect.center());
        assert!(!out.next_clicked);
        assert!(rig.view.zoom.is_some(), "image click enlarges it");
        let before = rig.view.scroll;
        let _ = rig.show(vec![wheel_event(-160.0)]);
        assert!(
            (rig.view.scroll - before).abs() < 0.01,
            "overlay blocks background scrolling"
        );
        let _ = rig.show(vec![key_event(Key::Escape)]);
        assert!(rig.view.zoom.is_none(), "Escape closes the image");
        assert!((rig.view.scroll - before).abs() < 0.01);

        let _ = rig.click(rect.center());
        assert!(rig.view.zoom.is_some());
        let _ = rig.click(Pos2::new(rig.width * 0.5, rig.height * 0.5));
        assert!(rig.view.zoom.is_none(), "click closes the image");
    }

    #[test]
    fn reading_text_role_uses_plain_unicode_without_hyphen_or_spread_duplicates() {
        let word = "Donaudampfschifffahrtsgesellschaft";
        let body = format!(
            "<h2>Über Öl</h2><p>Grüße aus Köln: {word} und Äpfel.</p><p>Letzter Absatz mit schönen Wörtern.</p>"
        );
        let mut rig = Rig::synthetic(&body, StartPosition::ChapterStart);
        rig.ctx.enable_accesskit();
        rig.width = 360.0;
        rig.height = 700.0;
        rig.prefs.hyphenation = true;
        let (_, full) = rig.show(Vec::new());
        let paragraphs: Vec<String> = ak_nodes(&full)
            .into_iter()
            .filter(|node| node.role == egui::accesskit::Role::Paragraph)
            .map(|node| node.label)
            .collect();
        let expected: Vec<String> = rig
            .view
            .parsed
            .blocks
            .iter()
            .filter(|block| block.kind != BlockKind::Image && !block.plain_text.is_empty())
            .map(|block| block.plain_text.clone())
            .collect();
        assert_eq!(
            paragraphs, expected,
            "scroll reading order and plain Unicode text"
        );
        assert!(
            paragraph_texts_have_hyphens(rig.layout()),
            "hyphenation must be active for this test"
        );
        assert!(
            paragraphs.iter().any(|text| text.contains(word)),
            "no artificial hyphenation in accessible text: {paragraphs:?}"
        );
        assert!(paragraphs.iter().all(|text| !text.contains('\n')));

        // A paragraph spanning both columns of a spread is exposed only once.
        let long = format!(
            "Langer Absatz mit Öl und Grüßen. {}",
            "Satzinhalt ".repeat(120)
        );
        let mut spread = Rig::synthetic(&format!("<p>{long}</p>"), StartPosition::ChapterStart);
        spread.ctx.enable_accesskit();
        spread.width = 360.0;
        spread.height = 300.0;
        spread.prefs.reading_mode = ReadingMode::DoublePage;
        spread.prefs.hyphenation = true;
        let (_, full) = spread.show(Vec::new());
        let starts = spread.layout().page_starts(spread.height);
        assert!(starts.len() >= 3, "test needs multiple pages: {starts:?}");
        let paragraphs: Vec<String> = ak_nodes(&full)
            .into_iter()
            .filter(|node| node.role == egui::accesskit::Role::Paragraph)
            .map(|node| node.label)
            .collect();
        assert_eq!(
            paragraphs,
            vec![spread.view.parsed.blocks[0].plain_text.clone()],
            "double page must not duplicate a spanning paragraph or leak hyphenation"
        );
    }

    fn paragraph_texts_have_hyphens(layout: &ChapterLayout) -> bool {
        layout.blocks.iter().any(|block| {
            block
                .galley
                .as_ref()
                .is_some_and(|galley| galley.text().contains("-\n"))
        })
    }

    #[test]
    fn links_and_footnotes_are_keyboard_focusable_with_ring_and_enter() {
        for mode in [ReadingMode::Scroll, ReadingMode::SinglePage] {
            let body = "<p>Text mit <a href='#ziel'>Öllicht</a> und <a href='#fn1' epub:type='noteref'>1</a> Hinweis.</p><p id='ziel'>Ziel.</p>";
            let mut rig = Rig::synthetic(body, StartPosition::ChapterStart);
            rig.ctx.enable_accesskit();
            rig.width = 360.0;
            rig.height = 600.0;
            rig.prefs.reading_mode = mode;
            rig.plain();
            focus_document(&mut rig);
            let (_, warm) = show_with_document(&mut rig, Vec::new(), false);
            let nodes = ak_nodes(&warm);
            let links: Vec<&AkNode> = nodes
                .iter()
                .filter(|node| node.role == egui::accesskit::Role::Link)
                .collect();
            assert_eq!(
                links
                    .iter()
                    .map(|node| node.label.as_str())
                    .collect::<Vec<_>>(),
                vec!["Öllicht", "1"],
                "{mode:?}: visible links keep reading order"
            );
            let full = tab_to_focused(&mut rig, egui::accesskit::Role::Link, "Öllicht");
            let focused = ak_nodes(&full)
                .into_iter()
                .find(|node| node.focused)
                .expect("focused link");
            let rect = focused.rect.expect("link bounds");
            assert!(
                has_focus_ring(&full, rect, rig.palette.accent),
                "{mode:?}: focused link must draw accent ring around {rect:?}"
            );
            let (out, _) = show_with_document(
                &mut rig,
                vec![key_event_with_modifiers(Key::Enter, Modifiers::NONE)],
                false,
            );
            assert_eq!(
                out.link_clicked,
                Some(Target::new("OEBPS/text/ch.xhtml", Some("ziel".into()))),
                "{mode:?}: Enter activates internal link"
            );
            let _ = show_with_document(&mut rig, Vec::new(), false);
            let _ = tab_to_focused(&mut rig, egui::accesskit::Role::Link, "1");
            let (out, _) = show_with_document(
                &mut rig,
                vec![key_event_with_modifiers(Key::Enter, Modifiers::NONE)],
                false,
            );
            assert!(
                out.link_clicked.is_none(),
                "{mode:?}: footnote does not navigate"
            );
            assert_eq!(
                rig.view.take_footnote(),
                Some(Target::new("OEBPS/text/ch.xhtml", Some("fn1".into()))),
                "{mode:?}: Enter opens footnote"
            );
        }
    }

    #[test]
    fn image_zoom_is_keyboard_focusable_with_alt_text_ring_and_enter() {
        for mode in [ReadingMode::Scroll, ReadingMode::SinglePage] {
            let mut rig = Rig::sample(1, StartPosition::ChapterStart);
            rig.ctx.enable_accesskit();
            rig.width = 360.0;
            rig.height = 600.0;
            rig.prefs.reading_mode = mode;
            focus_document(&mut rig);
            let _ = show_with_document(&mut rig, Vec::new(), false);
            let image_block = rig
                .layout()
                .blocks
                .iter()
                .position(|block| block.image.is_some())
                .expect("sample image block");
            let target_y = rig.layout().blocks[image_block].y;
            if mode == ReadingMode::Scroll {
                let max_scroll = (rig.layout().total_height - rig.view.viewport_h).max(0.0);
                rig.view.scroll = target_y.min(max_scroll);
            } else {
                let starts = rig.layout().page_starts(rig.view.viewport_h.max(1.0));
                let page = starts
                    .partition_point(|&start| start <= target_y + 0.5)
                    .saturating_sub(1);
                rig.view.scroll = starts[page];
            }
            let (_, warm) = show_with_document(&mut rig, Vec::new(), false);
            let alt = rig.layout().blocks[image_block]
                .alt
                .clone()
                .expect("image alt text");
            let image_nodes: Vec<AkNode> = ak_nodes(&warm)
                .into_iter()
                .filter(|node| node.role == egui::accesskit::Role::Image && node.label == alt)
                .collect();
            assert_eq!(
                image_nodes.len(),
                1,
                "{mode:?}: image exposes alt text once: {image_nodes:?}"
            );
            let full = tab_to_focused(&mut rig, egui::accesskit::Role::Image, &alt);
            let focused = ak_nodes(&full)
                .into_iter()
                .find(|node| node.focused)
                .expect("focused image");
            let rect = focused.rect.expect("image bounds");
            assert!(
                has_focus_ring(&full, rect, rig.palette.accent),
                "{mode:?}: focused image must draw accent ring around {rect:?}"
            );
            let _ = show_with_document(
                &mut rig,
                vec![key_event_with_modifiers(Key::Enter, Modifiers::NONE)],
                false,
            );
            assert!(rig.view.zoom.is_some(), "{mode:?}: Enter enlarges image");
        }
    }

    #[test]
    fn keyboard_activation_does_not_fire_behind_popups() {
        let body = "<p>Text mit <a href='#ziel'>Öllicht</a>.</p><p id='ziel'>Ziel.</p>";
        let mut rig = Rig::synthetic(body, StartPosition::ChapterStart);
        rig.ctx.enable_accesskit();
        rig.width = 360.0;
        rig.height = 600.0;
        rig.plain();
        focus_document(&mut rig);
        let _ = show_with_document(&mut rig, Vec::new(), false);
        let _ = tab_to_focused(&mut rig, egui::accesskit::Role::Link, "Öllicht");
        let (out, _) = show_with_document(
            &mut rig,
            vec![key_event_with_modifiers(Key::Enter, Modifiers::NONE)],
            true,
        );
        assert!(out.link_clicked.is_none(), "popup blocks link activation");
    }

    #[test]
    fn keyboard_selection_moves_by_grapheme_and_word_across_paragraphs() {
        let first = "Öl e\u{0301}lig ist schön.";
        let second = "Zweiter Absatz mit Äpfeln.";
        let body = format!("<p>{first}</p><p>{second}</p>");
        let mut rig = Rig::synthetic(&body, StartPosition::ChapterStart);
        rig.width = 520.0;
        rig.height = 400.0;
        rig.plain();
        focus_reading_document(&mut rig);
        assert_eq!(rig.view.visible_anchor(), Some((0, 0)));
        let parsed_before = rig.view.parsed.clone();

        selection_key(&mut rig, Key::ArrowRight, Modifiers::SHIFT);
        assert_eq!(rig.view.selected_text().as_deref(), Some("Ö"));
        selection_key(&mut rig, Key::ArrowRight, Modifiers::SHIFT);
        selection_key(&mut rig, Key::ArrowRight, Modifiers::SHIFT);
        assert_eq!(rig.view.selected_text().as_deref(), Some("Öl "));
        selection_key(&mut rig, Key::ArrowRight, Modifiers::SHIFT);
        assert_eq!(
            rig.view.selected_text().as_deref(),
            Some("Öl e\u{0301}"),
            "combining mark stays with its grapheme"
        );
        assert_eq!(rig.view.selection, Some(((0, 0), (0, 5))));
        selection_key(&mut rig, Key::ArrowLeft, Modifiers::SHIFT);
        assert_eq!(rig.view.selected_text().as_deref(), Some("Öl "));
        selection_key(&mut rig, Key::ArrowLeft, Modifiers::SHIFT);
        selection_key(&mut rig, Key::ArrowLeft, Modifiers::SHIFT);
        selection_key(&mut rig, Key::ArrowLeft, Modifiers::SHIFT);
        assert_eq!(
            rig.view.selected_text(),
            None,
            "selection collapses at block start"
        );

        selection_key(&mut rig, Key::End, Modifiers::SHIFT);
        assert_eq!(rig.view.selected_text().as_deref(), Some(first));
        selection_key(&mut rig, Key::Home, Modifiers::SHIFT);
        assert_eq!(rig.view.selected_text(), None);

        selection_key(&mut rig, Key::ArrowRight, ctrl_shift());
        assert_eq!(
            rig.view.selected_text().as_deref(),
            Some("Öl "),
            "word selection stops before the next word"
        );
        selection_key(&mut rig, Key::ArrowRight, ctrl_shift());
        assert_eq!(
            rig.view.selected_text().as_deref(),
            Some("Öl e\u{0301}lig "),
            "word selection includes combining marks and trailing space"
        );
        selection_key(&mut rig, Key::ArrowLeft, ctrl_shift());
        assert_eq!(rig.view.selected_text().as_deref(), Some("Öl "));

        // Shift+End then Shift+Right continues into the next paragraph.
        selection_key(&mut rig, Key::End, Modifiers::SHIFT);
        selection_key(&mut rig, Key::ArrowRight, Modifiers::SHIFT);
        assert_eq!(
            rig.view.selected_text().as_deref(),
            Some(format!("{first}\n\nZ").as_str())
        );
        selection_key(&mut rig, Key::Home, Modifiers::SHIFT);
        assert_eq!(rig.view.selection, Some(((0, 0), (1, 0))));
        assert_eq!(rig.view.selected_text().as_deref(), Some(first));

        // Backwards across a paragraph boundary selects the previous grapheme/word.
        let tail = "Fülltext ".repeat(40);
        let back_body = format!("<p>{first}</p><p>{second}</p><p>{tail}</p>");
        let mut back = Rig::synthetic(
            &back_body,
            StartPosition::Saved {
                block: 1,
                char_offset: 0,
            },
        );
        back.width = 360.0;
        back.height = 150.0;
        back.plain();
        focus_reading_document(&mut back);
        assert_eq!(back.view.visible_anchor(), Some((1, 0)));
        selection_key(&mut back, Key::ArrowLeft, Modifiers::SHIFT);
        assert_eq!(back.view.selected_text().as_deref(), Some("."));
        selection_key(&mut back, Key::ArrowLeft, Modifiers::SHIFT);
        assert_eq!(back.view.selected_text().as_deref(), Some("n."));

        let mut back_word = Rig::synthetic(
            &back_body,
            StartPosition::Saved {
                block: 1,
                char_offset: 0,
            },
        );
        back_word.width = 360.0;
        back_word.height = 150.0;
        back_word.plain();
        focus_reading_document(&mut back_word);
        selection_key(&mut back_word, Key::ArrowLeft, ctrl_shift());
        assert_eq!(back_word.view.selected_text().as_deref(), Some("schön."));

        assert_eq!(
            rig.view.parsed, parsed_before,
            "selection never edits book text"
        );
        let sentences_before = {
            let mut original = Rig::synthetic(&body, StartPosition::ChapterStart);
            original.plain();
            original.view.chapter_sentences()
        };
        assert_eq!(
            rig.view.chapter_sentences(),
            sentences_before,
            "speech sentence offsets stay unchanged"
        );
    }

    #[test]
    fn keyboard_selection_handles_lines_block_edges_and_autoscroll() {
        let first = "Erster langer Absatz mit Öl, Grüßen und schönen Wörtern, der über mehrere Zeilen umbrechen muss, damit Auswahl per Auf und Ab sowie Bildlauf geprüft werden kann. Noch mehr Text.";
        let second = "Zweiter Absatz mit Äpfeln und Birnen.";
        let third = "Dritter Absatz am Ende.";
        let body = format!("<p>{first}</p><p>{second}</p><p>{third}</p>");
        let expected_all = format!("{first}\n\n{second}\n\n{third}");

        let mut rig = Rig::synthetic(&body, StartPosition::ChapterStart);
        rig.width = 360.0;
        rig.height = 240.0;
        rig.plain();
        focus_reading_document(&mut rig);
        let rows = rig.layout().blocks[0]
            .galley
            .as_ref()
            .expect("galley")
            .rows
            .len();
        assert!(rows >= 3, "paragraph must wrap over lines: {rows}");
        let scroll_before = rig.view.scroll;
        selection_key(&mut rig, Key::ArrowRight, Modifiers::SHIFT);
        let after_first = rig.view.selection.expect("selection");
        selection_key(&mut rig, Key::ArrowDown, Modifiers::SHIFT);
        let after_down = rig.view.selection.expect("line selection");
        assert!(
            after_down.1 .1 > after_first.1 .1 || after_down.1 .0 > after_first.1 .0,
            "Shift+Down moves the active end to the next visual line"
        );
        assert_eq!(
            rig.view.scroll, scroll_before,
            "visible line does not scroll yet"
        );
        for _ in 0..40 {
            selection_key(&mut rig, Key::ArrowDown, Modifiers::SHIFT);
            if rig
                .view
                .selection
                .is_some_and(|selection| selection.1 .0 == 2)
            {
                break;
            }
        }
        assert!(
            rig.view
                .selection
                .is_some_and(|selection| selection.1 .0 == 2),
            "Shift+Down crosses into the third paragraph"
        );
        selection_key(&mut rig, Key::End, Modifiers::SHIFT);
        let selected = rig.view.selected_text().expect("multi-paragraph selection");
        assert_eq!(selected, expected_all);
        assert!(rig.view.scroll > 0.0, "active end scrolls into view");
        let end = rig.view.selection.expect("selection end").1;
        let layout = rig.view.layout.as_ref().expect("layout");
        let (top, bottom) = block_row_span(&layout.blocks[end.0], end.1).expect("row span");
        assert!(
            top >= rig.view.scroll - 0.5 && bottom <= rig.view.scroll + rig.view.viewport_h + 0.5,
            "active end must stay visible: span={top}..{bottom} scroll={} viewport={}",
            rig.view.scroll,
            rig.view.viewport_h
        );
        selection_key(&mut rig, Key::Home, Modifiers::SHIFT);
        assert_eq!(
            rig.view.selection.expect("selection").1,
            (2, 0),
            "Shift+Home selects back to the paragraph start"
        );
        assert_eq!(
            rig.view.selected_text().as_deref(),
            Some(format!("{first}\n\n{second}").as_str())
        );
        selection_key(&mut rig, Key::End, Modifiers::SHIFT);
        assert_eq!(
            rig.view.selected_text().as_deref(),
            Some(expected_all.as_str())
        );
        selection_key(&mut rig, Key::ArrowUp, Modifiers::SHIFT);
        let shorter = rig.view.selected_text().expect("selection after Up");
        assert!(shorter.chars().count() < selected.chars().count());

        // Paged modes keep the moving end visible and selection correct.
        for mode in [ReadingMode::SinglePage, ReadingMode::DoublePage] {
            let mut paged = Rig::synthetic(&body, StartPosition::ChapterStart);
            paged.width = 360.0;
            paged.height = 300.0;
            paged.prefs.reading_mode = mode;
            paged.plain();
            focus_reading_document(&mut paged);
            selection_key(&mut paged, Key::End, ctrl_shift());
            assert_eq!(
                paged.view.selected_text().as_deref(),
                Some(expected_all.as_str()),
                "{mode:?}: Ctrl+Shift+End selects to chapter end"
            );
            assert!(
                paged.view.scroll > 0.0,
                "{mode:?}: last page scrolls into view"
            );
            let end_block = paged.view.selection.expect("selection").1 .0;
            let end_offset = paged.view.selection.expect("selection").1 .1;
            let layout = paged.view.layout.as_ref().expect("layout");
            let (top, bottom) =
                block_row_span(&layout.blocks[end_block], end_offset).expect("row span");
            assert!(
                paged.view.paged_origins.iter().any(|(rect, origin)| {
                    let page_start = rect.top() - origin.y;
                    top >= page_start - 0.5 && bottom <= page_start + rect.height() + 0.5
                }),
                "{mode:?}: active end visible on current page"
            );
        }
    }

    #[test]
    fn keyboard_selection_ignores_text_field_menu_and_clears_on_chapter_change() {
        // Focused text field and open menu must not leak keys into reader selection.
        let body = "<p>Öl und Licht.</p><p>Zweiter Absatz.</p>";
        let mut rig = Rig::synthetic(body, StartPosition::ChapterStart);
        rig.width = 520.0;
        rig.height = 400.0;
        rig.plain();
        focus_reading_document(&mut rig);
        selection_key(&mut rig, Key::ArrowRight, Modifiers::SHIFT);
        assert!(rig.view.selection.is_some());
        let parsed = rig.view.parsed.clone();
        rig.view.set_chapter(
            "test-book",
            "OEBPS/text/ch2.xhtml",
            parsed,
            ImagePayload::new(),
            StartPosition::ChapterStart,
        );
        assert_eq!(rig.view.selection, None);
        assert_eq!(rig.view.keyboard_anchor, None);
        assert_eq!(rig.view.keyboard_active, None);
        rig.view.clear();
        assert_eq!(rig.view.keyboard_anchor, None);
        assert_eq!(rig.view.keyboard_active, None);

        // Alt+Shift+Left stays available for history navigation.
        let mut history = Rig::synthetic(body, StartPosition::ChapterStart);
        history.width = 520.0;
        history.height = 400.0;
        history.plain();
        focus_reading_document(&mut history);
        let alt_shift = Modifiers {
            alt: true,
            shift: true,
            ..Modifiers::NONE
        };
        let _ = show_with_document(
            &mut history,
            vec![key_event_with_modifiers(Key::ArrowLeft, alt_shift)],
            false,
        );
        assert_eq!(history.view.selection, None);
        assert_eq!(history.view.keyboard_anchor, None);
        assert_eq!(history.view.keyboard_active, None);

        // Alt+Shift+Left also leaves paged navigation untouched for history.
        let mut paged = Rig::synthetic(&long_story_body(9), StartPosition::ChapterStart);
        paged.width = 520.0;
        paged.height = 420.0;
        paged.prefs.reading_mode = ReadingMode::SinglePage;
        paged.plain();
        focus_reading_document(&mut paged);
        let page = paged.view.scroll;
        let _ = show_with_document(
            &mut paged,
            vec![key_event_with_modifiers(Key::ArrowLeft, alt_shift)],
            false,
        );
        assert_eq!(
            paged.view.scroll, page,
            "history shortcut does not turn pages"
        );
        assert_eq!(paged.view.selection, None);
    }

    #[test]
    fn selection_drag_at_page_edge_does_not_turn_or_drop_selection() {
        let mut rig = Rig::synthetic(&long_story_body(9), StartPosition::ChapterStart);
        rig.width = 520.0;
        rig.height = 420.0;
        rig.prefs.reading_mode = ReadingMode::SinglePage;
        rig.has_next = true;
        rig.plain();
        let starts = rig.layout().page_starts(rig.height);
        assert_eq!(rig.view.scroll, starts[0]);
        rig.view.selection = Some(((0, 0), (0, 3)));
        rig.view.drag_anchor = Some((0, 0));
        let right_edge = Pos2::new(rig.width - 15.0, rig.height * 0.5);
        let out = rig.click(right_edge);
        assert!(!out.next_clicked);
        assert_eq!(
            rig.view.scroll, starts[0],
            "drag selection blocks page turn"
        );
        assert_eq!(rig.view.selection, Some(((0, 0), (0, 3))));
    }

    #[test]
    fn auto_scroll_pauses_with_overlay_and_continues_afterwards() {
        let mut rig = Rig::synthetic(&long_story_body(10), StartPosition::ChapterStart);
        rig.width = 520.0;
        rig.height = 420.0;
        rig.has_next = true;
        rig.prefs.auto_scroll = true;
        rig.prefs.auto_scroll_speed = 200.0;
        rig.plain();
        rig.plain();
        assert!(rig.view.scroll > 0.0);
        rig.view.zoom = Some((egui::TextureId::Managed(0), Vec2::new(48.0, 48.0)));
        let frozen = rig.view.scroll;
        for _ in 0..4 {
            let (out, _) = rig.show(Vec::new());
            assert!(!out.next_clicked);
        }
        assert!(
            (rig.view.scroll - frozen).abs() < 0.01,
            "overlay pauses auto-scroll"
        );
        rig.view.close_image();
        rig.plain();
        rig.plain();
        assert!(rig.view.scroll > frozen + 0.5, "auto-scroll resumes");
    }

    fn short_last_single_page_rig() -> (Rig, Vec<f32>) {
        for paragraphs in 2..=16 {
            let mut rig = Rig::synthetic(&long_story_body(paragraphs), StartPosition::ChapterStart);
            rig.width = 520.0;
            rig.height = 300.0;
            rig.prefs.reading_mode = ReadingMode::SinglePage;
            rig.has_next = true;
            rig.has_prev = true;
            rig.plain();
            let starts = rig.layout().page_starts(rig.height);
            if starts.len() >= 2 {
                let old_max = (rig.layout().total_height - rig.height).max(0.0);
                if old_max < *starts.last().unwrap() - 1.0 {
                    return (rig, starts);
                }
            }
        }
        panic!("no short last single page test case found");
    }

    fn short_last_odd_spread_rig() -> (Rig, Vec<f32>) {
        for height in [280.0_f32, 320.0, 360.0, 400.0, 440.0] {
            for paragraphs in 3..=22 {
                let body = format!("{}<p>Schluss.</p>", long_story_body(paragraphs));
                let mut rig = Rig::synthetic(&body, StartPosition::ChapterStart);
                rig.width = 820.0;
                rig.height = height;
                rig.prefs.reading_mode = ReadingMode::DoublePage;
                rig.has_next = true;
                rig.has_prev = true;
                rig.plain();
                let starts = rig.layout().page_starts(rig.height);
                if starts.len() >= 3 && starts.len() % 2 == 1 {
                    let old_max = (rig.layout().total_height - rig.height).max(0.0);
                    let last_start = *starts.last().unwrap();
                    let last_block = rig.view.parsed.blocks.len() - 1;
                    if old_max < last_start - 1.0
                        && rig.layout().scroll_for_offset(last_block, 0) >= last_start
                    {
                        return (rig, starts);
                    }
                }
            }
        }
        panic!("no short last odd spread test case found");
    }

    #[test]
    fn seek_and_tts_reveal_reach_short_last_page_and_odd_last_spread() {
        // Single page mode: a target on the short last page must not snap back
        // to the previous page through total-height-minus-viewport clamping.
        let (mut rig, starts) = short_last_single_page_rig();
        let last_start = *starts.last().unwrap();
        let last_block = rig.view.parsed.blocks.len() - 1;
        let last_offset = rig.view.parsed.blocks[last_block]
            .plain_text
            .chars()
            .count()
            .saturating_sub(1);
        let target = rig.layout().scroll_for_offset(last_block, last_offset);
        assert!(
            target >= last_start,
            "target={target} last_start={last_start}"
        );
        rig.view.seek(last_block, last_offset);
        rig.plain();
        assert_eq!(rig.view.scroll, last_start, "seek stays on last page");
        assert_eq!(rig.view.chapter_progress(), 1.0);

        // Switching mode at the chapter end keeps the end (last page/spread)
        // for a chapter that has several paged spreads.
        let mut mode_rig = Rig::synthetic(&long_story_body(10), StartPosition::ChapterStart);
        mode_rig.width = 520.0;
        mode_rig.height = 300.0;
        mode_rig.prefs.reading_mode = ReadingMode::SinglePage;
        mode_rig.has_next = true;
        mode_rig.has_prev = true;
        mode_rig.plain();
        let last_block = mode_rig.view.parsed.blocks.len() - 1;
        let last_offset = mode_rig.view.parsed.blocks[last_block]
            .plain_text
            .chars()
            .count()
            .saturating_sub(1);
        mode_rig.view.seek(last_block, last_offset);
        mode_rig.plain();
        assert_eq!(mode_rig.view.chapter_progress(), 1.0);
        for mode in [
            ReadingMode::DoublePage,
            ReadingMode::Scroll,
            ReadingMode::SinglePage,
        ] {
            mode_rig.prefs.reading_mode = mode;
            mode_rig.plain();
            assert!(
                mode_rig.view.max_scroll > 0.0,
                "{mode:?} test layout must span multiple pages"
            );
            assert_eq!(
                mode_rig.view.chapter_progress(),
                1.0,
                "{mode:?} keeps chapter end after mode switch"
            );
            assert!(
                (mode_rig.view.scroll - mode_rig.view.max_scroll).abs() < 0.5,
                "{mode:?} stays at reachable end: scroll={} max={}",
                mode_rig.view.scroll,
                mode_rig.view.max_scroll
            );
        }

        // Double page mode with an odd page count: the last spread has one
        // page. Seek and TTS reveal must land on that last spread, not the
        // previous spread.
        let (mut rig, starts) = short_last_odd_spread_rig();
        let last_start = *starts.last().unwrap();
        assert_eq!(starts.len() % 2, 1);
        let last_block = rig.view.parsed.blocks.len() - 1;
        let last_offset = rig.view.parsed.blocks[last_block]
            .plain_text
            .chars()
            .count()
            .saturating_sub(1);
        let target = rig.layout().scroll_for_offset(last_block, last_offset);
        assert!(
            target >= last_start,
            "target={target} last_start={last_start}"
        );
        rig.view.seek(last_block, last_offset);
        rig.plain();
        assert_eq!(
            rig.view.scroll, last_start,
            "seek lands on the last spread start"
        );
        assert_eq!(rig.view.chapter_progress(), 1.0);

        rig.view.scroll = 0.0;
        rig.plain();
        rig.view.mark_sentence(None);
        let last_sentence = rig
            .view
            .chapter_sentences()
            .last()
            .expect("last sentence")
            .clone();
        rig.view.mark_sentence(Some(&last_sentence));
        rig.plain();
        assert_eq!(
            rig.view.scroll, last_start,
            "TTS reveal lands on the last spread"
        );
        assert!(rig.view.follows_speech());
    }

    #[test]
    fn paged_wheel_line_of_one_turns_and_foreign_wheels_stay_harmless() {
        let mut rig = Rig::synthetic(&long_story_body(6), StartPosition::ChapterStart);
        rig.width = 520.0;
        rig.height = 420.0;
        rig.prefs.reading_mode = ReadingMode::SinglePage;
        rig.has_prev = true;
        rig.has_next = true;
        rig.plain();
        let starts = rig.layout().page_starts(rig.height);
        assert!(starts.len() >= 2, "{starts:?}");
        let center = Pos2::new(rig.width * 0.5, rig.height * 0.5);
        let _ = rig.show(vec![Event::PointerMoved(center)]);

        let _ = rig.show(vec![Event::PointerMoved(center), wheel_event(-1.0)]);
        assert_eq!(rig.view.scroll, starts[1], "wheel line -1 turns forward");
        let _ = rig.show(vec![Event::PointerMoved(center), wheel_event(1.0)]);
        assert_eq!(rig.view.scroll, starts[0], "wheel line +1 turns back");

        // Header and docked sidebar areas: wheel must neither turn the page
        // nor be consumed for other widgets.
        let area = Rect::from_min_max(Pos2::new(120.0, 80.0), Pos2::new(rig.width, rig.height));
        rig.view.scroll = 0.0;
        let (out, _, wheel_left) = rig.show_in(
            vec![
                Event::PointerMoved(Pos2::new(300.0, 30.0)),
                wheel_event(-40.0),
            ],
            area,
        );
        assert!(!out.next_clicked && !out.prev_clicked);
        assert_eq!(rig.view.scroll, 0.0, "header wheel must not turn");
        assert!(wheel_left, "header wheel must reach other widgets");

        let (out, _, wheel_left) = rig.show_in(
            vec![
                Event::PointerMoved(Pos2::new(50.0, 200.0)),
                wheel_event(-40.0),
            ],
            area,
        );
        assert!(!out.next_clicked && !out.prev_clicked);
        assert_eq!(rig.view.scroll, 0.0, "sidebar wheel must not turn");
        assert!(wheel_left, "sidebar wheel must reach the sidebar");

        // A search/menu-style foreground popup over the page also shields the
        // page and keeps the wheel event available.
        let mut rig = Rig::synthetic(&long_story_body(6), StartPosition::ChapterStart);
        rig.width = 520.0;
        rig.height = 420.0;
        rig.prefs.reading_mode = ReadingMode::SinglePage;
        rig.has_prev = true;
        rig.has_next = true;
        rig.plain();
        let center = Pos2::new(rig.width * 0.5, rig.height * 0.5);
        let popup = Rect::from_center_size(center, Vec2::new(220.0, 160.0));
        let _ = rig.show_under_popup(vec![Event::PointerMoved(center)], popup);
        let (out, _, wheel_left) =
            rig.show_under_popup(vec![Event::PointerMoved(center), wheel_event(-40.0)], popup);
        assert!(!out.next_clicked && !out.prev_clicked);
        assert_eq!(rig.view.scroll, 0.0, "popup wheel must not turn");
        assert!(wheel_left, "popup wheel must stay with the popup");
    }

    #[test]
    fn scroll_boundary_ignores_smooth_momentum_and_foreign_wheels() {
        let mut rig = Rig::synthetic(&long_story_body(5), StartPosition::ChapterStart);
        rig.width = 520.0;
        rig.height = 300.0;
        rig.has_prev = true;
        rig.has_next = true;
        rig.plain();
        let max_scroll = (rig.layout().total_height - rig.height).max(0.0);
        assert!(max_scroll > 30.0);
        rig.view.scroll = max_scroll - 6.0;
        rig.plain();
        let center = Pos2::new(rig.width * 0.5, rig.height * 0.5);
        let _ = rig.show(vec![Event::PointerMoved(center)]);
        let (out, _) = rig.show(vec![Event::PointerMoved(center), wheel_event(-40.0)]);
        assert!(!out.next_clicked, "reaching the end is not a chapter turn");
        // Trailing smoothed scroll momentum while already at the end must not
        // request the next chapter without fresh raw wheel input.
        for _ in 0..60 {
            let (out, _) = rig.show(Vec::new());
            assert!(
                !out.next_clicked,
                "smooth momentum must not skip the chapter"
            );
        }
        assert!(
            rig.view.scroll >= max_scroll - 1.0,
            "setup should reach the end: scroll={} max={max_scroll}",
            rig.view.scroll
        );
        // A fresh real one-line wheel at the end does turn the chapter.
        let (out, _) = rig.show(vec![Event::PointerMoved(center), wheel_event(-1.0)]);
        assert!(out.next_clicked, "fresh wheel at end requests next chapter");

        // Foreign wheel targets (header, sidebar, foreground popup) must not
        // scroll the book or trigger the top boundary.
        let mut rig = Rig::synthetic(&long_story_body(5), StartPosition::ChapterStart);
        rig.width = 520.0;
        rig.height = 420.0;
        rig.has_prev = true;
        rig.has_next = true;
        rig.plain();
        let area = Rect::from_min_max(Pos2::new(120.0, 80.0), Pos2::new(rig.width, rig.height));
        let _ = rig.show_in(Vec::new(), area);
        let base_scroll = rig.view.scroll;
        let (out, _, wheel_left) = rig.show_in(
            vec![
                Event::PointerMoved(Pos2::new(300.0, 30.0)),
                wheel_event(40.0),
            ],
            area,
        );
        assert!(!out.prev_clicked && !out.next_clicked);
        assert_eq!(
            rig.view.scroll, base_scroll,
            "header wheel must not scroll book"
        );
        assert!(wheel_left, "header wheel must reach other widgets");

        let (out, _, wheel_left) = rig.show_in(
            vec![
                Event::PointerMoved(Pos2::new(50.0, 200.0)),
                wheel_event(40.0),
            ],
            area,
        );
        assert!(!out.prev_clicked && !out.next_clicked);
        assert_eq!(
            rig.view.scroll, base_scroll,
            "sidebar wheel must not scroll book"
        );
        assert!(wheel_left, "sidebar wheel must reach the sidebar");

        let mut rig = Rig::synthetic(&long_story_body(5), StartPosition::ChapterStart);
        rig.width = 520.0;
        rig.height = 420.0;
        rig.has_prev = true;
        rig.has_next = true;
        rig.plain();
        let center = Pos2::new(rig.width * 0.5, rig.height * 0.5);
        let popup = Rect::from_center_size(center, Vec2::new(220.0, 160.0));
        let _ = rig.show_under_popup(vec![Event::PointerMoved(center)], popup);
        let (out, _, wheel_left) =
            rig.show_under_popup(vec![Event::PointerMoved(center), wheel_event(40.0)], popup);
        assert!(!out.prev_clicked && !out.next_clicked);
        assert_eq!(rig.view.scroll, 0.0, "popup wheel must not scroll book");
        assert!(wheel_left, "popup wheel must stay with the popup");
    }

    #[test]
    fn zoom_close_ignores_underlying_link_page_and_header() {
        // Closing over a page edge must not turn the page underneath.
        let mut rig = Rig::synthetic(&long_story_body(6), StartPosition::ChapterStart);
        rig.width = 520.0;
        rig.height = 420.0;
        rig.prefs.reading_mode = ReadingMode::SinglePage;
        rig.has_prev = true;
        rig.has_next = true;
        rig.plain();
        let starts = rig.layout().page_starts(rig.height);
        assert!(starts.len() >= 2);
        rig.view.zoom = Some((egui::TextureId::Managed(0), Vec2::new(48.0, 48.0)));
        let out = rig.click(Pos2::new(rig.width - 15.0, rig.height * 0.5));
        assert!(rig.view.zoom.is_none(), "edge click closes the overlay");
        assert_eq!(rig.view.scroll, starts[0], "closing must not turn the page");
        assert!(!out.next_clicked && !out.prev_clicked);

        // Closing over a link must not follow the link underneath.
        let mut rig = Rig::synthetic(
            r##"<p>Text <a href="#ende">Link</a> weiter.</p><p id="ende">Ende.</p>"##,
            StartPosition::ChapterStart,
        );
        rig.width = 520.0;
        rig.height = 420.0;
        rig.plain();
        let hit = block_link_rects(&rig.layout().blocks[0], 0.0, rig.height)
            .into_iter()
            .next()
            .expect("link hit");
        let link_rect = hit
            .rect
            .translate(Vec2::new(rig.col_left(), -rig.view.scroll));
        rig.view.zoom = Some((egui::TextureId::Managed(0), Vec2::new(48.0, 48.0)));
        let out = rig.click(link_rect.center());
        assert!(rig.view.zoom.is_none(), "link click closes the overlay");
        assert!(out.link_clicked.is_none(), "underlying link not activated");
        assert!(rig.view.footnote.is_none());
        assert_eq!(rig.view.scroll, 0.0);

        // Header clicks are ignored by the overlay and the reader.
        rig.view.zoom = Some((egui::TextureId::Managed(0), Vec2::new(48.0, 48.0)));
        let area = Rect::from_min_max(Pos2::new(0.0, 80.0), Pos2::new(rig.width, rig.height));
        let out = rig.click_in(Pos2::new(rig.width * 0.5, 30.0), area);
        assert!(
            rig.view.zoom.is_some(),
            "header click keeps the overlay open"
        );
        assert!(out.link_clicked.is_none());
        assert_eq!(rig.view.scroll, 0.0);

        // A click on the reading surface closes it without a page turn.
        let out = rig.click_in(
            Pos2::new(rig.width - 15.0, 80.0 + (rig.height - 80.0) * 0.5),
            area,
        );
        assert!(rig.view.zoom.is_none(), "reading click closes the overlay");
        assert_eq!(rig.view.scroll, 0.0, "closing must not turn the page");
        assert!(!out.next_clicked && !out.prev_clicked);
    }
}
