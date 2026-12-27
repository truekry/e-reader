//! XHTML chapter parser: turns one chapter into text blocks and anchors.
//!
//! The parser is deliberately lenient (it never panics and stops gracefully on
//! malformed input), ignores scripts/styles/head content, resolves links and
//! image sources with the shared `crate::model::resolve_href` logic and never
//! performs any I/O or network access.

use std::borrow::Cow;
use std::collections::BTreeMap;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use crate::model::{resolve_href, ChapterSource, Href};

use super::{Anchor, Block, BlockKind, ImageBlock, LinkTarget, ParsedChapter, Run};

#[derive(Clone, Debug)]
pub(crate) struct BlockSpan {
    pub start: usize,
    pub open_end: usize,
    pub close_start: usize,
    pub end: usize,
    pub wrapped: bool,
}

/// Parse one XHTML chapter. Never panics; unknown markup keeps its text.
pub fn parse_chapter(source: &ChapterSource) -> ParsedChapter {
    parse_chapter_impl(source).0
}

/// Parse a chapter and keep the source byte range of every block for edits.
pub(crate) fn parse_chapter_with_spans(
    source: &ChapterSource,
) -> (ParsedChapter, Vec<Option<BlockSpan>>) {
    parse_chapter_impl(source)
}

fn parse_chapter_impl(source: &ChapterSource) -> (ParsedChapter, Vec<Option<BlockSpan>>) {
    let mut parser = Parser::new(&source.path);
    let mut reader = Reader::from_str(&source.xhtml);
    {
        let config = reader.config_mut();
        config.check_end_names = false;
        config.allow_unmatched_ends = true;
        config.allow_dangling_amp = true;
        config.expand_empty_elements = false;
        config.trim_text_start = false;
        config.trim_text_end = false;
    }
    loop {
        let start = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(event) => {
                let end = reader.buffer_position() as usize;
                parser.handle_event(event, start, end);
            }
            // Broken markup: keep what was parsed so far instead of failing.
            Err(_) => break,
        }
    }
    parser.finish()
}

// ---------------------------------------------------------------------------
// Whitespace normalization (shared with the layout)
// ---------------------------------------------------------------------------

/// The normalized text of a block plus a mapping from raw run character
/// indices to offsets in the normalized plain text.
pub(crate) struct NormalizedText {
    pub plain_text: String,
    /// Runs for layout. Their concatenation equals the layout text, which has
    /// the same character count as `plain_text`; `<br>` newlines appear as
    /// `'\n'` here and as `' '` in `plain_text`.
    pub runs: Vec<NormalizedRun>,
    /// `offset_map[raw]` = character offset of the first emitted character at
    /// or after raw character index `raw` in the concatenated raw runs.
    offset_map: Vec<usize>,
}

pub(crate) struct NormalizedRun {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub link: Option<LinkTarget>,
}

impl NormalizedText {
    pub(crate) fn offset_for_raw(&self, raw: usize) -> usize {
        let last = self.offset_map.len().saturating_sub(1);
        self.offset_map
            .get(raw.min(last))
            .copied()
            .unwrap_or_else(|| self.plain_text.chars().count())
    }
}

/// Collapse whitespace runs to one space, trim, and keep the run boundaries.
///
/// A whitespace run that contains a `'\n'` produced by `<br>` is rendered as a
/// line break in `runs` and as a single space in `plain_text`.
pub(crate) fn normalize_runs(runs: &[Run]) -> NormalizedText {
    let total_raw: usize = runs.iter().map(|r| r.text.chars().count()).sum();
    let mut emitted: Vec<Option<usize>> = Vec::with_capacity(total_raw);
    let mut out_runs: Vec<NormalizedRun> = Vec::new();
    let mut layout_chars: Vec<char> = Vec::with_capacity(total_raw);
    let mut pending_space = false;
    let mut pending_break = false;
    let mut emitted_any = false;
    let mut norm_len = 0usize;

    for run in runs {
        for ch in run.text.chars() {
            if ch.is_whitespace() {
                if ch == '\n' {
                    pending_break = true;
                }
                pending_space = true;
                emitted.push(None);
                continue;
            }
            if pending_space && emitted_any {
                let ws = if pending_break { '\n' } else { ' ' };
                push_normalized_char(
                    &mut out_runs,
                    &mut layout_chars,
                    ws,
                    run.bold,
                    run.italic,
                    &run.link,
                );
                norm_len += 1;
            }
            pending_space = false;
            pending_break = false;
            emitted_any = true;
            push_normalized_char(
                &mut out_runs,
                &mut layout_chars,
                ch,
                run.bold,
                run.italic,
                &run.link,
            );
            emitted.push(Some(norm_len));
            norm_len += 1;
        }
    }

    let mut offset_map = vec![0usize; total_raw + 1];
    offset_map[total_raw] = norm_len;
    for k in (0..total_raw).rev() {
        offset_map[k] = emitted[k].unwrap_or(offset_map[k + 1]);
    }

    let plain_text = layout_chars
        .iter()
        .map(|&c| if c == '\n' { ' ' } else { c })
        .collect();

    NormalizedText {
        plain_text,
        runs: out_runs,
        offset_map,
    }
}

fn push_normalized_char(
    out: &mut Vec<NormalizedRun>,
    layout: &mut Vec<char>,
    ch: char,
    bold: bool,
    italic: bool,
    link: &Option<LinkTarget>,
) {
    layout.push(ch);
    if let Some(last) = out.last_mut() {
        if last.bold == bold && last.italic == italic && last.link == *link {
            last.text.push(ch);
            return;
        }
    }
    out.push(NormalizedRun {
        text: ch.to_string(),
        bold,
        italic,
        link: link.clone(),
    });
}

// ---------------------------------------------------------------------------
// Parser state
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Style {
    bold: bool,
    italic: bool,
    link: Option<LinkTarget>,
}

struct SourceDraft {
    start: usize,
    open_end: usize,
    end: usize,
    wrapped: bool,
    content_start: Option<usize>,
}

struct BlockBuilder {
    kind: BlockKind,
    runs: Vec<Run>,
    image: Option<ImageBlock>,
    plain_text: String,
    /// Anchors found inside this block: `(fragment, raw char index)`.
    anchors: Vec<(String, usize)>,
    source: Option<SourceDraft>,
    wrapper: Option<&'static str>,
}

impl BlockBuilder {
    fn new(kind: BlockKind) -> Self {
        Self {
            kind,
            runs: Vec::new(),
            image: None,
            plain_text: String::new(),
            anchors: Vec::new(),
            source: None,
            wrapper: None,
        }
    }

    fn wrapped(kind: BlockKind, start: usize, open_end: usize, wrapper: &'static str) -> Self {
        let mut b = Self::new(kind);
        b.source = Some(SourceDraft {
            start,
            open_end,
            end: open_end,
            wrapped: true,
            content_start: None,
        });
        b.wrapper = Some(wrapper);
        b
    }

    fn lazy(kind: BlockKind, start: usize) -> Self {
        let mut b = Self::new(kind);
        b.source = Some(SourceDraft {
            start,
            open_end: start,
            end: start,
            wrapped: false,
            content_start: Some(start),
        });
        b
    }

    fn touch(&mut self, end: usize) {
        if let Some(source) = &mut self.source {
            source.end = end;
        }
    }

    fn mark_content_start(&mut self, start: usize) {
        if let Some(source) = &mut self.source {
            if source.content_start.is_none() {
                source.content_start = Some(start);
            }
        }
    }

    fn rebind_wrapper(&mut self, start: usize, open_end: usize, wrapper: &'static str) {
        self.source = Some(SourceDraft {
            start,
            open_end,
            end: open_end,
            wrapped: true,
            content_start: None,
        });
        self.wrapper = Some(wrapper);
    }

    fn raw_char_count(&self) -> usize {
        self.runs.iter().map(|r| r.text.chars().count()).sum()
    }

    fn is_empty(&self) -> bool {
        self.runs.is_empty() && self.image.is_none()
    }

    fn push_text(&mut self, text: &str, style: &Style) {
        if text.is_empty() {
            return;
        }
        if let Some(last) = self.runs.last_mut() {
            if last.bold == style.bold && last.italic == style.italic && last.link == style.link {
                last.text.push_str(text);
                return;
            }
        }
        self.runs.push(Run {
            text: text.to_owned(),
            bold: style.bold,
            italic: style.italic,
            link: style.link.clone(),
        });
    }
}

struct Parser<'a> {
    base_path: &'a str,
    blocks: Vec<Block>,
    spans: Vec<Option<BlockSpan>>,
    current: Option<BlockBuilder>,
    anchors: BTreeMap<String, Anchor>,
    /// Anchors on block-level elements: `(fragment, block index)`.
    pending_anchors: Vec<(String, usize)>,
    bold: bool,
    italic: bool,
    /// One entry per open `<a>` element; `None` for anchors without `href`.
    links: Vec<Option<LinkTarget>>,
    quote_depth: usize,
    /// One entry per open `<ul>`/`<ol>`: `true` for ordered.
    list_stack: Vec<bool>,
    ignore_depth: usize,
    styles: Vec<(String, bool, bool)>,
}

impl<'a> Parser<'a> {
    fn new(base_path: &'a str) -> Self {
        Self {
            base_path,
            blocks: Vec::new(),
            spans: Vec::new(),
            current: None,
            anchors: BTreeMap::new(),
            pending_anchors: Vec::new(),
            bold: false,
            italic: false,
            links: Vec::new(),
            quote_depth: 0,
            list_stack: Vec::new(),
            ignore_depth: 0,
            styles: Vec::new(),
        }
    }

    fn current_style(&self) -> Style {
        Style {
            bold: self.bold,
            italic: self.italic,
            link: self.links.last().cloned().flatten(),
        }
    }

    fn lazy_kind(&self) -> BlockKind {
        if self.quote_depth > 0 {
            BlockKind::Quote
        } else {
            BlockKind::Paragraph
        }
    }

    // -- events -------------------------------------------------------------

    fn handle_event(&mut self, event: Event<'_>, start: usize, end: usize) {
        match event {
            Event::Start(e) => {
                if self.ignore_depth > 0 {
                    self.ignore_depth += 1;
                    return;
                }
                let name = local_name(&e);
                if is_ignored(&name) {
                    self.ignore_depth = 1;
                    return;
                }
                let attrs = parse_attrs(&e);
                self.start_element(&name, &attrs, start, end);
            }
            Event::Empty(e) => {
                if self.ignore_depth > 0 {
                    return;
                }
                let name = local_name(&e);
                if is_ignored(&name) {
                    return;
                }
                let attrs = parse_attrs(&e);
                self.empty_element(&name, &attrs, start, end);
            }
            Event::End(e) => {
                if self.ignore_depth > 0 {
                    self.ignore_depth -= 1;
                    return;
                }
                let name = e.name().local_name().into_inner().to_ascii_lowercase();
                self.end_element(&name, start, end);
            }
            Event::Text(e) => {
                if self.ignore_depth > 0 {
                    return;
                }
                let inner = e.into_inner();
                let raw = sanitize_whitespace(&inner);
                self.push_text(&raw, start, end);
            }
            Event::CData(e) => {
                if self.ignore_depth > 0 {
                    return;
                }
                let inner = e.into_inner();
                let raw = sanitize_whitespace(&inner);
                self.push_text(&raw, start, end);
            }
            Event::GeneralRef(e) => {
                if self.ignore_depth > 0 {
                    return;
                }
                let name = e.into_inner();
                match resolve_reference(&name) {
                    Some(decoded) => {
                        let text = sanitize_whitespace(&decoded);
                        self.push_text(&text, start, end);
                    }
                    // Unknown entity: keep it visible as literal text.
                    None => {
                        let literal = format!("&{name};");
                        self.push_text(&literal, start, end);
                    }
                }
            }
            Event::Comment(_) | Event::Decl(_) | Event::PI(_) | Event::DocType(_) | Event::Eof => {}
        }
    }

    fn touch_current(&mut self, end: usize) {
        if let Some(cur) = &mut self.current {
            cur.touch(end);
        }
    }

    fn mark_content_start(&mut self, start: usize) {
        if let Some(cur) = &mut self.current {
            cur.mark_content_start(start);
        }
    }

    fn start_element(&mut self, name: &str, attrs: &[(String, String)], start: usize, end: usize) {
        if !matches!(name, "br" | "img" | "hr" | "wbr" | "image") {
            self.styles.push((name.to_owned(), self.bold, self.italic));
            match name {
                "th" | "b" | "strong" => self.bold = true,
                "i" | "em" => self.italic = true,
                _ => {}
            }
            if let Some(css) = attr(attrs, "style") {
                let css = css.to_ascii_lowercase();
                for (key, value) in css.split(';').filter_map(|s| s.split_once(':')) {
                    match (key.trim(), value.trim()) {
                        ("font-weight", "bold" | "bolder" | "600" | "700" | "800" | "900") => {
                            self.bold = true
                        }
                        ("font-style", "italic" | "oblique") => self.italic = true,
                        ("font-weight", "normal") => self.bold = false,
                        ("font-style", "normal") => self.italic = false,
                        _ => {}
                    }
                }
            }
        }
        let is_anchor_tag = name == "a";
        match name {
            "blockquote" => {
                self.finish_current(None);
                self.quote_depth += 1;
                self.record_attrs_anchor(attrs, false);
                self.current = Some(BlockBuilder::wrapped(
                    BlockKind::Quote,
                    start,
                    end,
                    "blockquote",
                ));
            }
            "ul" | "ol" => {
                self.finish_current(None);
                self.list_stack.push(name == "ol");
                self.record_attrs_anchor(attrs, false);
                let tag = if name == "ul" { "ul" } else { "ol" };
                self.current = Some(BlockBuilder::wrapped(self.lazy_kind(), start, end, tag));
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.finish_current(None);
                let level = heading_level(name).unwrap_or(1);
                let tag = heading_tag(name);
                self.current = Some(BlockBuilder::wrapped(
                    BlockKind::Heading(level),
                    start,
                    end,
                    tag,
                ));
                self.record_attrs_anchor(attrs, false);
            }
            "p" => {
                // `<li><p>text</p></li>`: let the paragraph fill the empty list item.
                let reuse_list_item = self.current.as_ref().is_some_and(|cur| {
                    cur.is_empty() && matches!(cur.kind, BlockKind::ListItem { .. })
                });
                if reuse_list_item {
                    if let Some(cur) = &mut self.current {
                        cur.rebind_wrapper(start, end, "p");
                    }
                } else {
                    self.finish_current(None);
                    self.current = Some(BlockBuilder::wrapped(self.lazy_kind(), start, end, "p"));
                }
                self.record_attrs_anchor(attrs, false);
            }
            "li" => {
                self.finish_current(None);
                let ordered = *self.list_stack.last().unwrap_or(&false);
                let depth = self.list_stack.len().clamp(1, u8::MAX as usize) as u8;
                self.current = Some(BlockBuilder::wrapped(
                    BlockKind::ListItem { ordered, depth },
                    start,
                    end,
                    "li",
                ));
                self.record_attrs_anchor(attrs, false);
            }
            // HTML void elements written without the XML self-closing slash.
            "br" => self.append_break(start, end),
            "img" | "image" => self.insert_image(attrs, start, end),
            "hr" => {
                self.finish_current(None);
                self.record_attrs_anchor(attrs, false);
            }
            "wbr" => {}
            "html" => {
                self.finish_current(None);
                self.record_attrs_anchor(attrs, false);
            }
            _ if block_container(name).is_some() => {
                let tag = block_container(name).unwrap_or("div");
                self.finish_current(None);
                self.record_attrs_anchor(attrs, false);
                self.current = Some(BlockBuilder::wrapped(self.lazy_kind(), start, end, tag));
            }
            "b" | "strong" | "i" | "em" => {
                self.record_attrs_anchor(attrs, false);
                self.mark_content_start(start);
                self.touch_current(end);
            }
            "a" => {
                self.record_attrs_anchor(attrs, true);
                let link =
                    attr(attrs, "href").and_then(|href| match resolve_href(self.base_path, href) {
                        Href::Internal(target)
                            if attr(attrs, "type")
                                .is_some_and(|s| s.split_whitespace().any(|t| t == "noteref"))
                                || attr(attrs, "role") == Some("doc-noteref") =>
                        {
                            Some(LinkTarget::Footnote(target))
                        }
                        Href::Internal(target) => Some(LinkTarget::Internal(target)),
                        Href::External(uri) => Some(LinkTarget::External(uri)),
                        Href::Empty => None,
                    });
                self.links.push(link);
                self.mark_content_start(start);
                self.touch_current(end);
            }
            _ => {
                self.record_attrs_anchor(attrs, is_anchor_tag);
                self.mark_content_start(start);
                self.touch_current(end);
            }
        }
    }

    fn end_element(&mut self, name: &str, start: usize, end: usize) {
        match name {
            "a" => {
                self.links.pop();
                self.touch_current(end);
            }
            "blockquote" => {
                self.finish_current(Some((start, end, name)));
                self.quote_depth = self.quote_depth.saturating_sub(1);
            }
            "ul" | "ol" => {
                self.finish_current(Some((start, end, name)));
                self.list_stack.pop();
            }
            "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "li" => {
                self.finish_current(Some((start, end, name)));
            }
            _ if block_container(name).is_some() => {
                self.finish_current(Some((start, end, name)));
            }
            _ => self.touch_current(end),
        }
        if let Some((_, bold, italic)) = self.styles.pop_if(|s| s.0 == name) {
            self.bold = bold;
            self.italic = italic;
        }
    }

    fn empty_element(&mut self, name: &str, attrs: &[(String, String)], start: usize, end: usize) {
        match name {
            "br" => self.append_break(start, end),
            "img" | "image" => self.insert_image(attrs, start, end),
            "hr" => {
                self.finish_current(None);
                self.record_attrs_anchor(attrs, false);
            }
            "wbr" => {}
            "a" => self.record_attrs_anchor(attrs, true),
            "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "li" | "blockquote" | "ul" | "ol" => {
                self.finish_current(None);
                self.record_attrs_anchor(attrs, false);
            }
            _ if block_container(name).is_some() => {
                self.finish_current(None);
                self.record_attrs_anchor(attrs, false);
            }
            _ => {
                self.record_attrs_anchor(attrs, false);
                self.touch_current(end);
            }
        }
    }

    // -- content ------------------------------------------------------------

    fn push_text(&mut self, text: &str, start: usize, end: usize) {
        if text.is_empty() {
            return;
        }
        if self.current.is_none() {
            if !text.chars().any(|c| !c.is_whitespace()) {
                return;
            }
            let kind = self.lazy_kind();
            self.current = Some(BlockBuilder::lazy(kind, start));
        }
        let style = self.current_style();
        if let Some(cur) = &mut self.current {
            cur.mark_content_start(start);
            cur.push_text(text, &style);
            cur.touch(end);
        }
    }

    fn append_break(&mut self, start: usize, end: usize) {
        if self.current.is_none() {
            let kind = self.lazy_kind();
            self.current = Some(BlockBuilder::lazy(kind, start));
        }
        let style = self.current_style();
        if let Some(cur) = &mut self.current {
            cur.mark_content_start(start);
            cur.push_text("\n", &style);
            cur.touch(end);
        }
    }

    fn insert_image(&mut self, attrs: &[(String, String)], start: usize, end: usize) {
        let src = attr(attrs, "src")
            .or_else(|| attr(attrs, "href"))
            .and_then(|raw| match resolve_href(self.base_path, raw) {
                Href::Internal(target) => Some(target.path),
                Href::External(_) | Href::Empty => None,
            });
        let alt = attr(attrs, "alt").unwrap_or("").to_owned();
        let image = ImageBlock { src, alt };

        let reuse_paragraph = self
            .current
            .as_ref()
            .is_some_and(|cur| cur.is_empty() && !matches!(cur.kind, BlockKind::ListItem { .. }));
        if !reuse_paragraph {
            self.finish_current(None);
            self.current = Some(BlockBuilder::new(BlockKind::Image));
        }
        if let Some(cur) = &mut self.current {
            cur.kind = BlockKind::Image;
            cur.image = Some(image);
            cur.mark_content_start(start);
            cur.touch(end);
        }
        self.record_attrs_anchor(attrs, false);
        // The image is a block of its own; following text starts a new block.
        self.finish_current(None);
    }

    fn record_attrs_anchor(&mut self, attrs: &[(String, String)], allow_name: bool) {
        let mut fragments: Vec<&str> = Vec::new();
        if let Some(id) = attr(attrs, "id") {
            fragments.push(id);
        }
        if allow_name {
            if let Some(name) = attr(attrs, "name") {
                fragments.push(name);
            }
        }
        for fragment in fragments {
            self.record_anchor(fragment);
        }
    }

    fn record_anchor(&mut self, fragment: &str) {
        let fragment = fragment.trim();
        if fragment.is_empty() {
            return;
        }
        if let Some(cur) = &mut self.current {
            let raw = cur.raw_char_count();
            cur.anchors.push((fragment.to_owned(), raw));
        } else {
            self.pending_anchors
                .push((fragment.to_owned(), self.blocks.len()));
        }
    }

    fn finish_current(&mut self, closing: Option<(usize, usize, &str)>) {
        let Some(mut cur) = self.current.take() else {
            return;
        };
        let norm = normalize_runs(&cur.runs);
        if cur.image.is_none() && norm.plain_text.is_empty() {
            // The block is dropped; anchors inside it point to the next block.
            for (fragment, _) in cur.anchors {
                self.pending_anchors.push((fragment, self.blocks.len()));
            }
            return;
        }
        let source = match cur.source.take() {
            Some(source) if source.wrapped => match (closing, cur.wrapper) {
                (Some((close_start, end, name)), Some(wrapper)) if name == wrapper => {
                    Some(BlockSpan {
                        start: source.start,
                        open_end: source.open_end,
                        close_start,
                        end,
                        wrapped: true,
                    })
                }
                _ => source.content_start.and_then(|start| {
                    (start < source.end).then_some(BlockSpan {
                        start,
                        open_end: start,
                        close_start: source.end,
                        end: source.end,
                        wrapped: false,
                    })
                }),
            },
            Some(source) => Some(BlockSpan {
                start: source.start,
                open_end: source.start,
                close_start: source.end,
                end: source.end,
                wrapped: false,
            }),
            None => None,
        };
        let anchors: Vec<(String, usize)> = std::mem::take(&mut cur.anchors)
            .into_iter()
            .map(|(fragment, raw)| {
                let offset = norm.offset_for_raw(raw);
                (fragment, offset)
            })
            .collect();
        cur.plain_text = norm.plain_text;
        let index = self.blocks.len();
        self.blocks.push(Block {
            kind: cur.kind,
            runs: cur.runs,
            image: cur.image,
            plain_text: cur.plain_text,
        });
        self.spans.push(source);
        for (fragment, char_offset) in anchors {
            self.anchors.entry(fragment).or_insert(Anchor {
                block: index,
                char_offset,
            });
        }
    }

    fn finish(mut self) -> (ParsedChapter, Vec<Option<BlockSpan>>) {
        self.finish_current(None);
        let block_count = self.blocks.len();
        for (fragment, idx) in self.pending_anchors {
            if idx < block_count {
                self.anchors.entry(fragment).or_insert(Anchor {
                    block: idx,
                    char_offset: 0,
                });
            }
        }
        (
            ParsedChapter {
                blocks: self.blocks,
                anchors: self.anchors,
            },
            self.spans,
        )
    }
}

fn heading_tag(name: &str) -> &'static str {
    match name {
        "h2" => "h2",
        "h3" => "h3",
        "h4" => "h4",
        "h5" => "h5",
        "h6" => "h6",
        _ => "h1",
    }
}

fn block_container(name: &str) -> Option<&'static str> {
    Some(match name {
        "pre" => "pre",
        "div" => "div",
        "section" => "section",
        "article" => "article",
        "aside" => "aside",
        "header" => "header",
        "footer" => "footer",
        "main" => "main",
        "nav" => "nav",
        "figure" => "figure",
        "figcaption" => "figcaption",
        "table" => "table",
        "thead" => "thead",
        "tbody" => "tbody",
        "tfoot" => "tfoot",
        "tr" => "tr",
        "td" => "td",
        "th" => "th",
        "dl" => "dl",
        "dt" => "dt",
        "dd" => "dd",
        "body" => "body",
        "center" => "center",
        "address" => "address",
        "details" => "details",
        "summary" => "summary",
        "form" => "form",
        "fieldset" => "fieldset",
        "legend" => "legend",
        "caption" => "caption",
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn local_name(e: &BytesStart<'_>) -> String {
    e.name().local_name().into_inner().to_ascii_lowercase()
}

fn is_ignored(name: &str) -> bool {
    matches!(name, "head" | "script" | "style" | "title")
}

fn heading_level(name: &str) -> Option<u8> {
    match name {
        "h1" => Some(1),
        "h2" => Some(2),
        "h3" => Some(3),
        "h4" => Some(4),
        "h5" => Some(5),
        "h6" => Some(6),
        _ => None,
    }
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn parse_attrs(e: &BytesStart<'_>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for attr in e.attributes().flatten() {
        let key = attr.key.local_name().into_inner().to_ascii_lowercase();
        let value = decode_entities(&attr.value);
        out.push((key, value));
    }
    out
}

/// Replace control whitespace from source text with ordinary spaces so that
/// only `<br>` produces `'\n'` (which the normalizer renders as a line break).
fn sanitize_whitespace(input: &str) -> Cow<'_, str> {
    if !input
        .chars()
        .any(|c| matches!(c, '\r' | '\n' | '\t' | '\u{000B}' | '\u{000C}'))
    {
        return Cow::Borrowed(input);
    }
    Cow::Owned(
        input
            .chars()
            .map(|c| match c {
                '\r' | '\n' | '\t' | '\u{000B}' | '\u{000C}' => ' ',
                other => other,
            })
            .collect(),
    )
}

/// Decode HTML named entities and numeric character references in raw text
/// (used for attribute values such as `href`, `id` and `alt`).
pub(crate) fn decode_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        let mut consumed = None;
        for (i, ch) in after.char_indices().take(48) {
            if ch == ';' {
                consumed = Some(i);
                break;
            }
            if ch == '&' || ch.is_whitespace() {
                break;
            }
        }
        if let Some(end) = consumed {
            let name = &after[..end];
            if let Some(replacement) = resolve_reference(name) {
                out.push_str(&replacement);
                rest = &after[end + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Resolve the body of an entity reference (`amp`, `#8212`, `#x2014`).
pub(crate) fn resolve_reference(name: &str) -> Option<String> {
    if let Some(rest) = name.strip_prefix('#') {
        let code = if let Some(hex) = rest.strip_prefix('x').or_else(|| rest.strip_prefix('X')) {
            u32::from_str_radix(hex, 16).ok()?
        } else {
            rest.parse::<u32>().ok()?
        };
        let ch = if code == 0 {
            '\u{FFFD}'
        } else {
            char::from_u32(code).unwrap_or('\u{FFFD}')
        };
        return Some(ch.to_string());
    }
    named_entity(name).map(str::to_owned)
}

fn named_entity(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" | "NonBreakingSpace" => "\u{00A0}",
        "ensp" => "\u{2002}",
        "emsp" => "\u{2003}",
        "thinsp" => "\u{2009}",
        "zwnj" => "\u{200C}",
        "zwj" => "\u{200D}",
        "shy" => "\u{00AD}",
        "mdash" => "\u{2014}",
        "ndash" => "\u{2013}",
        "horbar" => "\u{2015}",
        "hellip" => "\u{2026}",
        "lsquo" => "\u{2018}",
        "rsquo" => "\u{2019}",
        "sbquo" => "\u{201A}",
        "ldquo" => "\u{201C}",
        "rdquo" => "\u{201D}",
        "bdquo" => "\u{201E}",
        "laquo" => "\u{00AB}",
        "raquo" => "\u{00BB}",
        "lsaquo" => "\u{2039}",
        "rsaquo" => "\u{203A}",
        "dagger" => "\u{2020}",
        "Dagger" => "\u{2021}",
        "bull" => "\u{2022}",
        "middot" => "\u{00B7}",
        "copy" => "\u{00A9}",
        "reg" => "\u{00AE}",
        "trade" => "\u{2122}",
        "euro" => "\u{20AC}",
        "pound" => "\u{00A3}",
        "yen" => "\u{00A5}",
        "cent" => "\u{00A2}",
        "curren" => "\u{00A4}",
        "sect" => "\u{00A7}",
        "para" => "\u{00B6}",
        "deg" => "\u{00B0}",
        "plusmn" => "\u{00B1}",
        "times" => "\u{00D7}",
        "divide" => "\u{00F7}",
        "frac12" => "\u{00BD}",
        "frac14" => "\u{00BC}",
        "frac34" => "\u{00BE}",
        "sup1" => "\u{00B9}",
        "sup2" => "\u{00B2}",
        "sup3" => "\u{00B3}",
        "micro" => "\u{00B5}",
        "ordm" => "\u{00BA}",
        "ordf" => "\u{00AA}",
        "iexcl" => "\u{00A1}",
        "iquest" => "\u{00BF}",
        "brvbar" => "\u{00A6}",
        "uml" => "\u{00A8}",
        "macr" => "\u{00AF}",
        "acute" => "\u{00B4}",
        "cedil" => "\u{00B8}",
        "not" => "\u{00AC}",
        "Agrave" => "\u{00C0}",
        "Aacute" => "\u{00C1}",
        "Acirc" => "\u{00C2}",
        "Atilde" => "\u{00C3}",
        "Auml" => "\u{00C4}",
        "Aring" => "\u{00C5}",
        "AElig" => "\u{00C6}",
        "Ccedil" => "\u{00C7}",
        "Egrave" => "\u{00C8}",
        "Eacute" => "\u{00C9}",
        "Ecirc" => "\u{00CA}",
        "Euml" => "\u{00CB}",
        "Igrave" => "\u{00CC}",
        "Iacute" => "\u{00CD}",
        "Icirc" => "\u{00CE}",
        "Iuml" => "\u{00CF}",
        "Ntilde" => "\u{00D1}",
        "Ograve" => "\u{00D2}",
        "Oacute" => "\u{00D3}",
        "Ocirc" => "\u{00D4}",
        "Otilde" => "\u{00D5}",
        "Ouml" => "\u{00D6}",
        "Oslash" => "\u{00D8}",
        "Ugrave" => "\u{00D9}",
        "Uacute" => "\u{00DA}",
        "Ucirc" => "\u{00DB}",
        "Uuml" => "\u{00DC}",
        "Yacute" => "\u{00DD}",
        "THORN" => "\u{00DE}",
        "szlig" => "\u{00DF}",
        "agrave" => "\u{00E0}",
        "aacute" => "\u{00E1}",
        "acirc" => "\u{00E2}",
        "atilde" => "\u{00E3}",
        "auml" => "\u{00E4}",
        "aring" => "\u{00E5}",
        "aelig" => "\u{00E6}",
        "ccedil" => "\u{00E7}",
        "egrave" => "\u{00E8}",
        "eacute" => "\u{00E9}",
        "ecirc" => "\u{00EA}",
        "euml" => "\u{00EB}",
        "igrave" => "\u{00EC}",
        "iacute" => "\u{00ED}",
        "icirc" => "\u{00EE}",
        "iuml" => "\u{00EF}",
        "ntilde" => "\u{00F1}",
        "ograve" => "\u{00F2}",
        "oacute" => "\u{00F3}",
        "ocirc" => "\u{00F4}",
        "otilde" => "\u{00F5}",
        "ouml" => "\u{00F6}",
        "oslash" => "\u{00F8}",
        "ugrave" => "\u{00F9}",
        "uacute" => "\u{00FA}",
        "ucirc" => "\u{00FB}",
        "uuml" => "\u{00FC}",
        "yacute" => "\u{00FD}",
        "thorn" => "\u{00FE}",
        "yuml" => "\u{00FF}",
        "OElig" => "\u{0152}",
        "oelig" => "\u{0153}",
        "Scaron" => "\u{0160}",
        "scaron" => "\u{0161}",
        "Yuml" => "\u{0178}",
        "fnof" => "\u{0192}",
        "circ" => "\u{02C6}",
        "tilde" => "\u{02DC}",
        "larr" => "\u{2190}",
        "uarr" => "\u{2191}",
        "rarr" => "\u{2192}",
        "darr" => "\u{2193}",
        "harr" => "\u{2194}",
        "lArr" => "\u{21D0}",
        "uArr" => "\u{21D1}",
        "rArr" => "\u{21D2}",
        "dArr" => "\u{21D3}",
        "hArr" => "\u{21D4}",
        "minus" => "\u{2212}",
        "lowast" => "\u{2217}",
        "radic" => "\u{221A}",
        "prop" => "\u{221D}",
        "infin" => "\u{221E}",
        "ang" => "\u{2220}",
        "and" => "\u{2227}",
        "or" => "\u{2228}",
        "cap" => "\u{2229}",
        "cup" => "\u{222A}",
        "int" => "\u{222B}",
        "there4" => "\u{2234}",
        "sim" => "\u{223C}",
        "cong" => "\u{2245}",
        "asymp" => "\u{2248}",
        "ne" => "\u{2260}",
        "equiv" => "\u{2261}",
        "le" => "\u{2264}",
        "ge" => "\u{2265}",
        "sub" => "\u{2282}",
        "sup" => "\u{2283}",
        "nsub" => "\u{2284}",
        "sube" => "\u{2286}",
        "supe" => "\u{2287}",
        "oplus" => "\u{2295}",
        "otimes" => "\u{2297}",
        "perp" => "\u{22A5}",
        "sdot" => "\u{22C5}",
        "lceil" => "\u{2308}",
        "rceil" => "\u{2309}",
        "lfloor" => "\u{230A}",
        "rfloor" => "\u{230B}",
        "lang" => "\u{27E8}",
        "rang" => "\u{27E9}",
        "loz" => "\u{25CA}",
        "spades" => "\u{2660}",
        "clubs" => "\u{2663}",
        "hearts" => "\u{2665}",
        "diams" => "\u{2666}",
        "alpha" => "\u{03B1}",
        "beta" => "\u{03B2}",
        "gamma" => "\u{03B3}",
        "delta" => "\u{03B4}",
        "epsilon" => "\u{03B5}",
        "zeta" => "\u{03B6}",
        "eta" => "\u{03B7}",
        "theta" => "\u{03B8}",
        "iota" => "\u{03B9}",
        "kappa" => "\u{03BA}",
        "lambda" => "\u{03BB}",
        "mu" => "\u{03BC}",
        "nu" => "\u{03BD}",
        "xi" => "\u{03BE}",
        "omicron" => "\u{03BF}",
        "pi" => "\u{03C0}",
        "rho" => "\u{03C1}",
        "sigma" => "\u{03C3}",
        "tau" => "\u{03C4}",
        "upsilon" => "\u{03C5}",
        "phi" => "\u{03C6}",
        "chi" => "\u{03C7}",
        "psi" => "\u{03C8}",
        "omega" => "\u{03C9}",
        "Alpha" => "\u{0391}",
        "Beta" => "\u{0392}",
        "Gamma" => "\u{0393}",
        "Delta" => "\u{0394}",
        "Theta" => "\u{0398}",
        "Lambda" => "\u{039B}",
        "Pi" => "\u{03A0}",
        "Sigma" => "\u{03A3}",
        "Phi" => "\u{03A6}",
        "Psi" => "\u{03A8}",
        "Omega" => "\u{03A9}",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Target;
    use crate::sample::{sample_book, SAMPLE_CHAPTER_1};

    fn parse(xhtml: &str) -> ParsedChapter {
        parse_chapter(&ChapterSource {
            path: "OEBPS/text/ch.xhtml".to_owned(),
            xhtml: xhtml.to_owned(),
        })
    }

    fn doc(body: &str) -> ParsedChapter {
        parse(&format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Hidden Title</title>
<style>p {{ color: red; }}</style></head><body>{body}</body></html>"#
        ))
    }

    #[test]
    fn table_headings_css_svg_wrappers_and_note_links() {
        let nested = doc(
            r#"<p><strong>A<span style="FONT-WEIGHT: Normal">B</span>C</strong><i style="font-style:normal">D</i></p>"#,
        );
        let runs = &nested.blocks[0].runs;
        assert!(runs[0].bold && !runs[1].bold && runs[2].bold);
        assert!(!runs[3].italic && !runs[3].bold);
        let parsed = doc(
            r#"<table><tr><th>Name</th><td style="font-style: italic">Öl</td></tr></table><p><a role="doc-noteref" href="notes.xhtml#n">1</a></p><svg><image href="ill.png"/></svg>"#,
        );
        assert!(parsed.blocks[0].runs[0].bold);
        assert!(parsed.blocks[1].runs[0].italic);
        assert!(!parsed.blocks[2].runs[0].italic);
        assert!(matches!(
            parsed.blocks[2].runs[0].link,
            Some(LinkTarget::Footnote(_))
        ));
        assert!(parsed.blocks[3]
            .image
            .as_ref()
            .unwrap()
            .src
            .as_ref()
            .unwrap()
            .ends_with("ill.png"));
    }

    #[test]
    fn footnote_links_need_local_target_and_keep_other_links() {
        let parsed = doc(
            r##"<p><a href="#fn1" epub:type="noteref">1</a> <a href="#fn2">2</a> <a href="ch2.xhtml#x" role="doc-noteref">3</a> <a href="https://example.org/x" role="doc-noteref">4</a></p>"##,
        );
        let links: Vec<&LinkTarget> = parsed.blocks[0]
            .runs
            .iter()
            .filter_map(|r| r.link.as_ref())
            .collect();
        assert!(matches!(
            links[0],
            LinkTarget::Footnote(Target { path, fragment: Some(f) })
                if path == "OEBPS/text/ch.xhtml" && f == "fn1"
        ));
        assert!(matches!(links[1], LinkTarget::Internal(_)));
        assert!(matches!(links[2], LinkTarget::Footnote(_)));
        assert!(matches!(links[3], LinkTarget::External(_)));
    }

    #[test]
    fn headings_paragraphs_and_inline_formatting() {
        let parsed = doc(
            "<h1>Title</h1><p>Hello <em>world</em> and <strong>bold <em>both</em></strong>.</p><h3>Sub</h3>",
        );
        assert_eq!(parsed.blocks.len(), 3);
        assert_eq!(parsed.blocks[0].kind, BlockKind::Heading(1));
        assert_eq!(parsed.blocks[0].plain_text, "Title");
        assert_eq!(parsed.blocks[1].kind, BlockKind::Paragraph);
        assert_eq!(parsed.blocks[1].plain_text, "Hello world and bold both.");
        // Runs keep emphasis flags.
        let runs = &parsed.blocks[1].runs;
        assert!(runs
            .iter()
            .any(|r| r.text == "world" && r.italic && !r.bold));
        assert!(runs
            .iter()
            .any(|r| r.text == "bold " && r.bold && !r.italic));
        assert!(runs.iter().any(|r| r.text == "both" && r.bold && r.italic));
        assert_eq!(parsed.blocks[2].kind, BlockKind::Heading(3));
        assert_eq!(parsed.blocks[2].plain_text, "Sub");
        // Head content is not part of the chapter.
        assert!(!parsed
            .blocks
            .iter()
            .any(|b| b.plain_text.contains("Hidden")));
        assert!(!parsed.blocks.iter().any(|b| b.plain_text.contains("color")));
    }

    #[test]
    fn whitespace_between_inline_elements_is_kept() {
        let parsed = doc("<p>\n   Hello\n   <em>world</em>\n   !\n</p>");
        assert_eq!(parsed.blocks.len(), 1);
        assert_eq!(parsed.blocks[0].plain_text, "Hello world !");
        let re = super::normalize_runs(&parsed.blocks[0].runs);
        assert_eq!(re.plain_text, "Hello world !");
    }

    #[test]
    fn nested_lists_keep_order_depth_and_markers() {
        let parsed = doc(
            "<ul><li>One<ul><li>Nested A</li><li>Nested B</li></ul></li><li>Two</li></ul>\
             <ol><li>First</li><li>Second</li></ol>",
        );
        let kinds: Vec<BlockKind> = parsed.blocks.iter().map(|b| b.kind).collect();
        assert_eq!(
            kinds,
            vec![
                BlockKind::ListItem {
                    ordered: false,
                    depth: 1
                },
                BlockKind::ListItem {
                    ordered: false,
                    depth: 2
                },
                BlockKind::ListItem {
                    ordered: false,
                    depth: 2
                },
                BlockKind::ListItem {
                    ordered: false,
                    depth: 1
                },
                BlockKind::ListItem {
                    ordered: true,
                    depth: 1
                },
                BlockKind::ListItem {
                    ordered: true,
                    depth: 1
                },
            ]
        );
        let texts: Vec<&str> = parsed
            .blocks
            .iter()
            .map(|b| b.plain_text.as_str())
            .collect();
        assert_eq!(
            texts,
            vec!["One", "Nested A", "Nested B", "Two", "First", "Second"]
        );
    }

    #[test]
    fn list_item_with_paragraph_keeps_list_kind() {
        let parsed = doc("<ul><li><p>Wrapped item</p></li></ul>");
        assert_eq!(parsed.blocks.len(), 1);
        assert_eq!(
            parsed.blocks[0].kind,
            BlockKind::ListItem {
                ordered: false,
                depth: 1
            }
        );
        assert_eq!(parsed.blocks[0].plain_text, "Wrapped item");
    }

    #[test]
    fn blockquote_becomes_quote_blocks() {
        let parsed = doc(
            "<blockquote><p>Quoted paragraph.</p></blockquote><blockquote>Plain quote</blockquote>",
        );
        assert_eq!(parsed.blocks.len(), 2);
        assert_eq!(parsed.blocks[0].kind, BlockKind::Quote);
        assert_eq!(parsed.blocks[0].plain_text, "Quoted paragraph.");
        assert_eq!(parsed.blocks[1].kind, BlockKind::Quote);
        assert_eq!(parsed.blocks[1].plain_text, "Plain quote");
    }

    #[test]
    fn ids_inside_paragraphs_map_to_char_offsets() {
        let parsed = doc(
            r#"<p id="para">Hello <span id="mid">middle words</span> end.</p>
               <p>Prefix <a name="named">named target</a> suffix.</p>
               <p>Äpfel <em id="umlaut">Öl</em> Ende.</p>"#,
        );
        assert_eq!(parsed.blocks[0].plain_text, "Hello middle words end.");
        assert_eq!(
            parsed.anchor("para"),
            Some(Anchor {
                block: 0,
                char_offset: 0
            })
        );
        assert_eq!(
            parsed.anchor("mid"),
            Some(Anchor {
                block: 0,
                char_offset: 6
            })
        );

        assert_eq!(parsed.blocks[1].plain_text, "Prefix named target suffix.");
        assert_eq!(
            parsed.anchor("named"),
            Some(Anchor {
                block: 1,
                char_offset: 7
            })
        );

        assert_eq!(parsed.blocks[2].plain_text, "Äpfel Öl Ende.");
        assert_eq!(
            parsed.anchor("umlaut"),
            Some(Anchor {
                block: 2,
                char_offset: 6
            })
        );
        // Offsets are validated against the normalized plain text.
        let anchor = parsed.anchor("mid").unwrap();
        let chars: Vec<char> = parsed.blocks[anchor.block].plain_text.chars().collect();
        assert_eq!(chars[anchor.char_offset], 'm');
    }

    #[test]
    fn block_level_ids_point_to_first_block_inside() {
        let parsed = doc(
            r#"<div id="chap"><h2 id="head">Heading</h2><p id="body">Text</p></div>
               <blockquote id="quote"><p>Quoted</p></blockquote>
               <body id="ignored-body-id"></body>"#,
        );
        assert_eq!(
            parsed.anchor("chap"),
            Some(Anchor {
                block: 0,
                char_offset: 0
            })
        );
        assert_eq!(
            parsed.anchor("head"),
            Some(Anchor {
                block: 0,
                char_offset: 0
            })
        );
        assert_eq!(
            parsed.anchor("body"),
            Some(Anchor {
                block: 1,
                char_offset: 0
            })
        );
        assert_eq!(
            parsed.anchor("quote"),
            Some(Anchor {
                block: 2,
                char_offset: 0
            })
        );
    }

    #[test]
    fn anchors_on_whitespace_skip_to_next_visible_char() {
        let parsed = doc(r#"<p>Hello <span id="gap">   world</span></p>"#);
        assert_eq!(parsed.blocks[0].plain_text, "Hello world");
        let anchor = parsed.anchor("gap").unwrap();
        assert_eq!(
            anchor,
            Anchor {
                block: 0,
                char_offset: 6
            }
        );
        let chars: Vec<char> = parsed.blocks[0].plain_text.chars().collect();
        assert_eq!(chars[anchor.char_offset], 'w');
    }

    #[test]
    fn entities_are_decoded_or_kept_safely() {
        let parsed = doc(
            "<p>a&nbsp;b &mdash; &uuml;ber &amp; &lt;tag&gt; &#8212; &#x2014; &quot;q&quot; &apos;s&apos; &unknownxyz; end</p>",
        );
        let text = &parsed.blocks[0].plain_text;
        assert_eq!(
            text,
            "a b \u{2014} \u{00FC}ber & <tag> \u{2014} \u{2014} \"q\" 's' &unknownxyz; end"
        );
        // Attribute values decode HTML entities too.
        let parsed =
            doc(r#"<p><img src="pics/a&amp;b.png" alt="A&nbsp;&amp;&nbsp;B &#252;ber"/></p>"#);
        let image = parsed.blocks[0].image.as_ref().unwrap();
        assert_eq!(image.src.as_deref(), Some("OEBPS/text/pics/a&b.png"));
        assert_eq!(image.alt, "A\u{00A0}&\u{00A0}B \u{00FC}ber");
    }

    #[test]
    fn unknown_entities_and_numeric_edges_do_not_break() {
        assert_eq!(resolve_reference("bogus"), None);
        assert_eq!(decode_entities("x&bogus;y"), "x&bogus;y");
        assert_eq!(decode_entities("a &amp; b & b"), "a & b & b");
        assert_eq!(decode_entities("&#0;"), "\u{FFFD}");
        assert_eq!(decode_entities("&#x110000;"), "\u{FFFD}");
        assert_eq!(decode_entities("100% & more"), "100% & more");
        let parsed = doc("<p>broken & dangling &amp; ok</p>");
        assert_eq!(parsed.blocks.len(), 1);
        assert_eq!(parsed.blocks[0].plain_text, "broken & dangling & ok");
    }

    #[test]
    fn links_resolve_internal_and_mark_external_without_fetching() {
        let parsed = doc(
            r##"<p>See <a href="ch2.xhtml#part%202">internal</a> and <a href="https://example.org/x?a=1">external</a> and <a href="#local">local</a> and <a href="mailto:a@b.c">mail</a>.</p>"##,
        );
        assert_eq!(parsed.blocks.len(), 1);
        let block = &parsed.blocks[0];
        assert_eq!(
            block.plain_text,
            "See internal and external and local and mail."
        );
        let links: Vec<&LinkTarget> = block.runs.iter().filter_map(|r| r.link.as_ref()).collect();
        assert_eq!(links.len(), 4);
        assert_eq!(
            links[0],
            &LinkTarget::Internal(Target::new("OEBPS/text/ch2.xhtml", Some("part 2".into())))
        );
        assert_eq!(
            links[1],
            &LinkTarget::External("https://example.org/x?a=1".into())
        );
        assert_eq!(
            links[2],
            &LinkTarget::Internal(Target::new("OEBPS/text/ch.xhtml", Some("local".into())))
        );
        assert_eq!(links[3], &LinkTarget::External("mailto:a@b.c".into()));
    }

    #[test]
    fn images_local_external_and_missing_sources() {
        let parsed = doc(r#"<p><img src="../images/pic%201.png" alt="Local"/></p>
               <p><img src="https://example.org/remote.png" alt="Remote"/></p>
               <p><img src="data:image/png;base64,AAAA" alt="Inline"/></p>
               <p><img alt="No source"/></p>
               <p>before <img src="pic.png" alt="Inline image"/> after</p>"#);
        assert_eq!(parsed.blocks.len(), 7);
        let local = &parsed.blocks[0];
        assert_eq!(local.kind, BlockKind::Image);
        assert_eq!(local.plain_text, "");
        let img = local.image.as_ref().unwrap();
        assert_eq!(img.src.as_deref(), Some("OEBPS/images/pic 1.png"));
        assert_eq!(img.alt, "Local");

        let remote = parsed.blocks[1].image.as_ref().unwrap();
        assert_eq!(remote.src, None);
        assert_eq!(remote.alt, "Remote");

        let data = parsed.blocks[2].image.as_ref().unwrap();
        assert_eq!(data.src, None);
        assert_eq!(data.alt, "Inline");

        let missing = parsed.blocks[3].image.as_ref().unwrap();
        assert_eq!(missing.src, None);
        assert_eq!(missing.alt, "No source");

        assert_eq!(parsed.blocks[4].kind, BlockKind::Paragraph);
        assert_eq!(parsed.blocks[4].plain_text, "before");
        assert_eq!(parsed.blocks[5].kind, BlockKind::Image);
        assert_eq!(
            parsed.blocks[5].image.as_ref().unwrap().src.as_deref(),
            Some("OEBPS/text/pic.png")
        );
        assert_eq!(parsed.blocks[6].kind, BlockKind::Paragraph);
        assert_eq!(parsed.blocks[6].plain_text, "after");
    }

    #[test]
    fn br_breaks_lines_and_normalizes_to_space() {
        let parsed = doc("<p>line one<br/>line two<br/>line three</p>");
        assert_eq!(parsed.blocks.len(), 1);
        let block = &parsed.blocks[0];
        assert_eq!(block.plain_text, "line one line two line three");
        let raw: String = block.runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(raw, "line one\nline two\nline three");
        let norm = super::normalize_runs(&block.runs);
        let layout_text: String = norm.runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(layout_text, "line one\nline two\nline three");
        assert_eq!(
            layout_text.chars().count(),
            block.plain_text.chars().count()
        );

        // HTML-style void tags without the self-closing slash.
        let parsed = doc("<p>line<br>two<img src=\"a.png\" alt=\"A\">three</p>");
        assert_eq!(parsed.blocks.len(), 3);
        assert_eq!(parsed.blocks[0].plain_text, "line two");
        assert_eq!(parsed.blocks[1].image.as_ref().unwrap().alt, "A");
        assert_eq!(parsed.blocks[2].plain_text, "three");
    }

    #[test]
    fn anchors_on_dropped_empty_blocks_point_to_next_block() {
        let parsed = doc(r#"<div id="empty"></div><p id="empty-p"></p><p>After.</p>"#);
        assert_eq!(parsed.blocks.len(), 1);
        assert_eq!(parsed.blocks[0].plain_text, "After.");
        assert_eq!(
            parsed.anchor("empty"),
            Some(Anchor {
                block: 0,
                char_offset: 0
            })
        );
        assert_eq!(
            parsed.anchor("empty-p"),
            Some(Anchor {
                block: 0,
                char_offset: 0
            })
        );
    }

    #[test]
    fn unknown_elements_keep_text_and_scripts_styles_are_dropped() {
        let parsed = doc(
            "<p>Keep <custom>visible text</custom> and <u>underlined</u> too.</p>\
             <script>var secret = 1 &lt; 2;</script>\
             <style>.x { display: none; }</style>\
             <p><![CDATA[CDATA text & <raw>]]></p>\
             <h2>After <span>inline</span></h2>",
        );
        assert_eq!(parsed.blocks.len(), 3);
        assert_eq!(
            parsed.blocks[0].plain_text,
            "Keep visible text and underlined too."
        );
        assert_eq!(parsed.blocks[1].plain_text, "CDATA text & <raw>");
        assert_eq!(parsed.blocks[2].kind, BlockKind::Heading(2));
        assert_eq!(parsed.blocks[2].plain_text, "After inline");
        assert!(!parsed
            .blocks
            .iter()
            .any(|b| b.plain_text.contains("secret")));
        assert!(!parsed
            .blocks
            .iter()
            .any(|b| b.plain_text.contains("display")));
    }

    #[test]
    fn unknown_containers_keep_reading_order() {
        let parsed = doc("<section><h2>One</h2><p>First</p></section>\
             <unknown><h2>Two</h2><p>Second</p></unknown>");
        let texts: Vec<&str> = parsed
            .blocks
            .iter()
            .map(|b| b.plain_text.as_str())
            .collect();
        assert_eq!(texts, vec!["One", "First", "Two", "Second"]);
    }

    #[test]
    fn malformed_xhtml_never_panics() {
        let inputs = [
            "",
            "<",
            "<html><body><p>Hello <b>unclosed",
            "<p>a & b</p>",
            "<p>text <span></p>",
            "<p><<broken>></p>",
            "<p>mismatch</em></p>",
            "<p>a<br>b</p>",
            "<p>line<br>two</p>",
            "<h1>Head</h1></div></div><p>Tail</p>",
            "<p><a href=\"x.xhtml\">unclosed link text</p>",
            "<div id=\"empty\"></div><p>after empty anchor</p>",
            "<p><img src=\"x.png\" alt=\"unclosed\"><b>after image",
            "<ul><li>one<li>two</ul>",
            "<p>&#xZZZ; &#; &;</p>",
            "<body><p>ok</p>",
        ];
        for input in inputs {
            let parsed = parse(input);
            // Must not panic; input with a parsable sentence keeps it.
            if input.contains("Hello") {
                assert!(
                    parsed.blocks.iter().any(|b| b.plain_text.contains("Hello")),
                    "lost text for input: {input}"
                );
            }
            if input.contains("Tail") {
                assert!(
                    parsed.blocks.iter().any(|b| b.plain_text.contains("Tail")),
                    "lost text for input: {input}"
                );
            }
            if input.contains("unclosed link text") {
                assert!(parsed
                    .blocks
                    .iter()
                    .any(|b| b.plain_text.contains("unclosed link text")));
            }
            for block in &parsed.blocks {
                // plain_text invariants hold for broken input too.
                assert_eq!(block.plain_text.trim(), block.plain_text);
                assert!(!block.plain_text.contains("  "));
                assert!(!block.plain_text.contains('\n'));
            }
        }
    }

    #[test]
    fn sample_chapter_parses_with_anchors_and_unknown_text() {
        let book = sample_book();
        let src = book.chapter(SAMPLE_CHAPTER_1).unwrap();
        let parsed = parse_chapter(src);
        let texts: Vec<&str> = parsed
            .blocks
            .iter()
            .map(|b| b.plain_text.as_str())
            .collect();
        assert!(texts.contains(&"Chapter 1: The Beginning"));
        assert!(
            texts
                .iter()
                .any(|t| t
                    .contains("Unknown elements keep their readable text: visible sample text."))
        );
        assert_eq!(
            parsed.anchor("nested-sentence"),
            Some(Anchor {
                block: parsed
                    .blocks
                    .iter()
                    .position(|b| b.plain_text.starts_with("This is the unique sentence"))
                    .unwrap(),
                char_offset: 0
            })
        );
        assert!(parsed.anchor("start").is_some());
        // The internal link points to the nested fragment in the same chapter.
        let link = parsed
            .blocks
            .iter()
            .flat_map(|b| b.runs.iter())
            .find_map(|r| r.link.as_ref())
            .expect("link run");
        assert_eq!(
            link,
            &LinkTarget::Internal(Target::new(SAMPLE_CHAPTER_1, Some("nested".into())))
        );
    }

    #[test]
    fn normalized_runs_offsets_follow_normalization() {
        let runs = vec![
            Run {
                text: "  Hello ".into(),
                bold: false,
                italic: false,
                link: None,
            },
            Run {
                text: "world".into(),
                bold: true,
                italic: false,
                link: None,
            },
            Run {
                text: "!\n".into(),
                bold: false,
                italic: false,
                link: None,
            },
        ];
        let norm = normalize_runs(&runs);
        assert_eq!(norm.plain_text, "Hello world!");
        assert_eq!(norm.offset_for_raw(0), 0);
        assert_eq!(norm.offset_for_raw(7), 6); // space before 'w' resolves to 'w'
        assert_eq!(norm.offset_for_raw(8), 6); // 'w'
        assert_eq!(norm.offset_for_raw(13), 11); // '!'
        assert_eq!(norm.offset_for_raw(15), 12); // end
        let layout: String = norm.runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(layout.chars().count(), norm.plain_text.chars().count());
    }
}
