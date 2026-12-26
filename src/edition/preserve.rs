//! Formatting-preserving chapter rewrite. Unchanged blocks keep their source
//! markup; edited blocks keep their outer element/attributes and carry inline
//! tags (bold, italic, spans, links, ...) onto the new text via a small diff.

use std::collections::HashMap;

use quick_xml::events::Event;
use quick_xml::Reader;

use crate::reader::{resolve_reference, Block, BlockSpan};

use super::{escape_xml, paragraphs};

const CELL_LIMIT: usize = 4_000_000;

#[derive(Clone)]
struct OldBlock {
    text: String,
    span: BlockSpan,
}

#[derive(Clone, Copy, Debug)]
enum Item {
    Keep(usize),
    Replace(usize, usize),
    Delete(usize),
    Insert(usize),
}

pub(super) fn preserve_chapter(
    xhtml: &str,
    blocks: &[Block],
    spans: &[Option<BlockSpan>],
    new_text: &str,
) -> Option<String> {
    if spans.len() != blocks.len() {
        return None;
    }
    let new_paragraphs = paragraphs(new_text);
    let mut old = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        if block.image.is_some() {
            continue;
        }
        let text = block.plain_text.trim();
        if text.is_empty() {
            continue;
        }
        let span = spans[index].clone()?;
        if !valid_span(xhtml, &span) {
            return None;
        }
        old.push(OldBlock {
            text: text.to_owned(),
            span,
        });
    }
    if old
        .windows(2)
        .any(|pair| pair[0].span.end > pair[1].span.start)
    {
        return None;
    }

    let old_refs: Vec<&str> = old.iter().map(|block| block.text.as_str()).collect();
    let new_refs: Vec<&str> = new_paragraphs.iter().map(String::as_str).collect();
    let items = align_blocks(&old_refs, &new_refs)?;
    let mut patches: Vec<(usize, usize, String)> = Vec::new();
    for (position, item) in items.iter().enumerate() {
        match *item {
            Item::Keep(_) => {}
            Item::Replace(old_idx, new_idx) => {
                let block = &old[old_idx];
                let replacement = rebuild_block(xhtml, block, &new_paragraphs[new_idx])
                    .unwrap_or_else(|| {
                        let inner = escape_xml(&new_paragraphs[new_idx]);
                        if block.span.wrapped {
                            format!(
                                "{}{}{}",
                                &xhtml[block.span.start..block.span.open_end],
                                inner,
                                &xhtml[block.span.close_start..block.span.end]
                            )
                        } else {
                            inner
                        }
                    });
                patches.push((block.span.start, block.span.end, replacement));
            }
            Item::Delete(old_idx) => {
                let span = &old[old_idx].span;
                patches.push((span.start, span.end, String::new()));
            }
            Item::Insert(new_idx) => {
                let next_old = items[position + 1..].iter().find_map(|item| match *item {
                    Item::Keep(index) | Item::Replace(index, _) | Item::Delete(index) => {
                        Some(index)
                    }
                    Item::Insert(_) => None,
                });
                let previous_old = items[..position].iter().rev().find_map(|item| match *item {
                    Item::Keep(index) | Item::Replace(index, _) | Item::Delete(index) => {
                        Some(index)
                    }
                    Item::Insert(_) => None,
                });
                let at = if let Some(index) = next_old {
                    old[index].span.start
                } else if let Some(index) = previous_old {
                    old[index].span.end
                } else {
                    body_close_position(xhtml)?
                };
                patches.push((
                    at,
                    at,
                    format!("<p>{}</p>", escape_xml(&new_paragraphs[new_idx])),
                ));
            }
        }
    }
    apply_patches(xhtml, patches)
}

fn valid_span(xhtml: &str, span: &BlockSpan) -> bool {
    if span.start > span.end || span.end > xhtml.len() {
        return false;
    }
    if xhtml.get(span.start..span.end).is_none() {
        return false;
    }
    if span.wrapped {
        span.start <= span.open_end
            && span.open_end <= span.close_start
            && span.close_start <= span.end
            && xhtml.get(span.start..span.open_end).is_some()
            && xhtml.get(span.open_end..span.close_start).is_some()
            && xhtml.get(span.close_start..span.end).is_some()
            && xhtml[span.close_start..span.end].starts_with("</")
    } else {
        span.open_end == span.start && span.close_start == span.end
    }
}

fn rebuild_block(xhtml: &str, block: &OldBlock, new_text: &str) -> Option<String> {
    let span = &block.span;
    if span.wrapped {
        let open = &xhtml[span.start..span.open_end];
        let close = &xhtml[span.close_start..span.end];
        let inner = &xhtml[span.open_end..span.close_start];
        let rebuilt =
            preserve_inline(inner, &block.text, new_text).unwrap_or_else(|| escape_xml(new_text));
        Some(format!("{open}{rebuilt}{close}"))
    } else {
        let raw = &xhtml[span.start..span.end];
        Some(preserve_inline(raw, &block.text, new_text).unwrap_or_else(|| escape_xml(new_text)))
    }
}

fn apply_patches(xhtml: &str, mut patches: Vec<(usize, usize, String)>) -> Option<String> {
    patches.sort_by_key(|patch| patch.0);
    let mut out = String::with_capacity(xhtml.len());
    let mut cursor = 0usize;
    for (start, end, replacement) in patches {
        if start < cursor || end < start || end > xhtml.len() {
            return None;
        }
        out.push_str(xhtml.get(cursor..start)?);
        out.push_str(&replacement);
        cursor = end;
    }
    out.push_str(xhtml.get(cursor..)?);
    Some(out)
}

fn body_close_position(xhtml: &str) -> Option<usize> {
    let mut reader = Reader::from_str(xhtml);
    loop {
        let start = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::End(end)) => {
                if end
                    .name()
                    .local_name()
                    .as_ref()
                    .eq_ignore_ascii_case("body")
                {
                    return Some(start);
                }
            }
            Ok(Event::Eof) => return None,
            Ok(_) => {}
            Err(_) => return None,
        }
    }
}

// ---------------------------------------------------------------------------
// Paragraph alignment
// ---------------------------------------------------------------------------

fn align_blocks(old: &[&str], new: &[&str]) -> Option<Vec<Item>> {
    let Some(matches) = lcs_matches(old, new) else {
        return Some(positional_items(old, new, 0, old.len(), 0, new.len()));
    };
    let mut items = Vec::new();
    let mut old_at = 0usize;
    let mut new_at = 0usize;
    for (old_idx, new_idx) in matches
        .into_iter()
        .chain(std::iter::once((old.len(), new.len())))
    {
        items.extend(align_hunk(old, new, old_at, old_idx, new_at, new_idx));
        if old_idx < old.len() {
            items.push(Item::Keep(old_idx));
            old_at = old_idx + 1;
            new_at = new_idx + 1;
        }
    }
    Some(items)
}

fn lcs_matches(old: &[&str], new: &[&str]) -> Option<Vec<(usize, usize)>> {
    let width = new.len() + 1;
    let cells = (old.len() + 1).checked_mul(width)?;
    if cells > CELL_LIMIT {
        return None;
    }
    let mut dp = vec![0u32; cells];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            dp[i * width + j] = if old[i] == new[j] {
                dp[(i + 1) * width + j + 1] + 1
            } else {
                dp[(i + 1) * width + j].max(dp[i * width + j + 1])
            };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < old.len() && j < new.len() {
        if old[i] == new[j] {
            out.push((i, j));
            i += 1;
            j += 1;
        } else if dp[(i + 1) * width + j] >= dp[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    Some(out)
}

fn positional_items(
    old: &[&str],
    new: &[&str],
    old_start: usize,
    old_end: usize,
    new_start: usize,
    new_end: usize,
) -> Vec<Item> {
    let mut items = Vec::new();
    let old_len = old_end - old_start;
    let new_len = new_end - new_start;
    let paired = old_len.min(new_len);
    for k in 0..paired {
        let (oi, ni) = (old_start + k, new_start + k);
        if old[oi] == new[ni] {
            items.push(Item::Keep(oi));
        } else {
            items.push(Item::Replace(oi, ni));
        }
    }
    items.extend((old_start + paired..old_end).map(Item::Delete));
    items.extend((new_start + paired..new_end).map(Item::Insert));
    items
}

fn align_hunk(
    old: &[&str],
    new: &[&str],
    old_start: usize,
    old_end: usize,
    new_start: usize,
    new_end: usize,
) -> Vec<Item> {
    let rows = old_end - old_start;
    let cols = new_end - new_start;
    if rows == 0 {
        return (new_start..new_end).map(Item::Insert).collect();
    }
    if cols == 0 {
        return (old_start..old_end).map(Item::Delete).collect();
    }
    let Some(cells) = (rows + 1)
        .checked_mul(cols + 1)
        .filter(|&n| n <= CELL_LIMIT)
    else {
        return positional_items(old, new, old_start, old_end, new_start, new_end);
    };
    let stride = cols + 1;
    let mut pair = vec![0i64; rows * cols];
    for i in 0..rows {
        for j in 0..cols {
            pair[i * cols + j] = 1 + similarity(old[old_start + i], new[new_start + j]);
        }
    }
    let mut dp = vec![0i64; cells];
    for i in (0..rows).rev() {
        for j in (0..cols).rev() {
            dp[i * stride + j] = (dp[(i + 1) * stride + j + 1] + pair[i * cols + j])
                .max(dp[(i + 1) * stride + j])
                .max(dp[i * stride + j + 1]);
        }
    }
    let mut out = Vec::with_capacity(rows + cols);
    let (mut i, mut j) = (0, 0);
    while i < rows || j < cols {
        if i < rows
            && j < cols
            && dp[i * stride + j] == dp[(i + 1) * stride + j + 1] + pair[i * cols + j]
        {
            let (oi, ni) = (old_start + i, new_start + j);
            if old[oi] == new[ni] {
                out.push(Item::Keep(oi));
            } else {
                out.push(Item::Replace(oi, ni));
            }
            i += 1;
            j += 1;
        } else if i < rows && dp[i * stride + j] == dp[(i + 1) * stride + j] {
            out.push(Item::Delete(old_start + i));
            i += 1;
        } else {
            out.push(Item::Insert(new_start + j));
            j += 1;
        }
    }
    out
}

fn similarity(a: &str, b: &str) -> i64 {
    if a == b {
        return 1000;
    }
    let left: Vec<char> = a.chars().collect();
    let right: Vec<char> = b.chars().collect();
    if left.len() < 2 || right.len() < 2 {
        return i64::from(left.iter().any(|ch| right.contains(ch))) * 500;
    }
    let mut counts: HashMap<(char, char), u32> = HashMap::new();
    for pair in left.windows(2) {
        *counts.entry((pair[0], pair[1])).or_default() += 1;
    }
    let mut common = 0u32;
    for pair in right.windows(2) {
        if let Some(count) = counts.get_mut(&(pair[0], pair[1])) {
            if *count > 0 {
                *count -= 1;
                common += 1;
            }
        }
    }
    let total = (left.len() - 1 + right.len() - 1) as i64;
    ((2 * i64::from(common) * 1000) / total).min(1000)
}

// ---------------------------------------------------------------------------
// Inline markup tracking
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct InlineTag {
    name: String,
    open: String,
    close: String,
}

#[derive(Clone)]
struct InlineChar {
    ch: char,
    style: Vec<usize>,
    line_break: Option<String>,
}

struct InlineScan {
    tags: Vec<InlineTag>,
    chars: Vec<InlineChar>,
    stack: Vec<usize>,
    pending_space: bool,
    pending_style: Vec<usize>,
    pending_break: Option<String>,
    emitted: bool,
}

impl InlineScan {
    fn new() -> Self {
        Self {
            tags: Vec::new(),
            chars: Vec::new(),
            stack: Vec::new(),
            pending_space: false,
            pending_style: Vec::new(),
            pending_break: None,
            emitted: false,
        }
    }

    fn break_tag(&mut self, raw: &str) {
        if !self.pending_space {
            self.pending_style = self.stack.clone();
        }
        self.pending_space = true;
        self.pending_break = Some(raw.to_owned());
    }

    fn feed(&mut self, input: &str) {
        for raw in input.chars() {
            let ch = match raw {
                '\r' | '\n' | '\t' | '\u{000B}' | '\u{000C}' => ' ',
                other => other,
            };
            if ch.is_whitespace() {
                if !self.pending_space {
                    self.pending_style = self.stack.clone();
                }
                self.pending_space = true;
                continue;
            }
            if self.pending_space && self.emitted {
                self.chars.push(InlineChar {
                    ch: ' ',
                    style: self.pending_style.clone(),
                    line_break: self.pending_break.take(),
                });
            }
            self.pending_space = false;
            self.pending_break = None;
            self.chars.push(InlineChar {
                ch,
                style: self.stack.clone(),
                line_break: None,
            });
            self.emitted = true;
        }
    }
}

fn local_name(name: quick_xml::name::QName<'_>) -> String {
    name.local_name().into_inner().to_ascii_lowercase()
}

fn scan_inline(raw: &str, expected: &str) -> Option<InlineScan> {
    let mut reader = Reader::from_str(raw);
    {
        let config = reader.config_mut();
        config.check_end_names = false;
        config.allow_unmatched_ends = true;
        config.allow_dangling_amp = true;
        config.expand_empty_elements = false;
        config.trim_text_start = false;
        config.trim_text_end = false;
    }
    let mut scan = InlineScan::new();
    loop {
        let start = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(event)) => {
                let end = reader.buffer_position() as usize;
                let name = local_name(event.name());
                let raw_tag = raw.get(start..end)?.to_owned();
                if name == "br" {
                    scan.break_tag(&raw_tag);
                } else if matches!(name.as_str(), "img" | "image" | "hr" | "input" | "embed") {
                    return None;
                } else {
                    let id = scan.tags.len();
                    scan.tags.push(InlineTag {
                        name: name.clone(),
                        open: raw_tag,
                        close: format!("</{name}>"),
                    });
                    scan.stack.push(id);
                }
            }
            Ok(Event::Empty(event)) => {
                let end = reader.buffer_position() as usize;
                let name = local_name(event.name());
                let raw_tag = raw.get(start..end)?;
                if name == "br" {
                    scan.break_tag(raw_tag);
                } else if !matches!(name.as_str(), "wbr") {
                    return None;
                }
            }
            Ok(Event::End(event)) => {
                let end = reader.buffer_position() as usize;
                let name = local_name(event.name());
                if name == "br" {
                    continue;
                }
                let close = raw.get(start..end)?.to_owned();
                let id = scan.stack.pop()?;
                if scan.tags[id].name != name {
                    return None;
                }
                scan.tags[id].close = close;
            }
            Ok(Event::Text(event)) => {
                let inner = event.into_inner();
                scan.feed(&inner);
            }
            Ok(Event::CData(event)) => {
                let inner = event.into_inner();
                scan.feed(&inner);
            }
            Ok(Event::GeneralRef(event)) => {
                let name = event.into_inner();
                match resolve_reference(&name) {
                    Some(text) => scan.feed(&text),
                    None => scan.feed(&format!("&{name};")),
                }
            }
            Ok(Event::Comment(_))
            | Ok(Event::Decl(_))
            | Ok(Event::PI(_))
            | Ok(Event::DocType(_)) => {}
            Err(_) => return None,
        }
    }
    if !scan.stack.is_empty() {
        return None;
    }
    let text: String = scan.chars.iter().map(|item| item.ch).collect();
    if text != expected {
        return None;
    }
    Some(scan)
}

fn preserve_inline(raw_inner: &str, old_plain: &str, new_plain: &str) -> Option<String> {
    let scan = scan_inline(raw_inner, old_plain)?;
    let old: Vec<char> = old_plain.chars().collect();
    let new: Vec<char> = new_plain.chars().collect();
    if old.len() != scan.chars.len() {
        return None;
    }
    let matches = char_matches(&old, &new);
    let mut styles: Vec<Vec<usize>> = vec![Vec::new(); new.len()];
    let mut breaks: Vec<Option<String>> = vec![None; new.len()];
    let mut previous: Option<(usize, usize)> = None;
    for &(old_idx, new_idx) in matches
        .iter()
        .chain(std::iter::once(&(old.len(), new.len())))
    {
        let (old_from, new_from) = previous.map_or((0, 0), |(o, n)| (o + 1, n + 1));
        fill_gap(
            &scan.chars,
            &new,
            old_from,
            old_idx,
            new_from,
            new_idx,
            previous.map(|(o, _)| o),
            Some(old_idx),
            &mut styles,
            &mut breaks,
        );
        if old_idx < old.len() && new_idx < new.len() {
            styles[new_idx] = scan.chars[old_idx].style.clone();
            if new[new_idx] == ' ' {
                breaks[new_idx] = scan.chars[old_idx].line_break.clone();
            }
        }
        previous = Some((old_idx, new_idx));
    }
    Some(render_inline(&scan.tags, &new, &styles, &breaks))
}

#[allow(clippy::too_many_arguments)]
fn fill_gap(
    old_chars: &[InlineChar],
    new_chars: &[char],
    old_from: usize,
    old_to: usize,
    new_from: usize,
    new_to: usize,
    previous_old: Option<usize>,
    _next_old: Option<usize>,
    styles: &mut [Vec<usize>],
    breaks: &mut [Option<String>],
) {
    if new_from >= new_to {
        return;
    }
    let old_len = old_to.saturating_sub(old_from);
    let new_len = new_to - new_from;
    if old_len > 0 {
        for offset in 0..new_len {
            let new_idx = new_from + offset;
            let old_idx = old_from + (offset * old_len / new_len).min(old_len - 1);
            styles[new_idx] = old_chars[old_idx].style.clone();
            if new_chars[new_idx] == ' ' {
                breaks[new_idx] = old_chars[old_idx].line_break.clone();
            }
        }
    } else if let Some(old_idx) = previous_old {
        let inherited = old_chars[old_idx].style.clone();
        for style in &mut styles[new_from..new_to] {
            *style = inherited.clone();
        }
    }
}

fn char_matches(old: &[char], new: &[char]) -> Vec<(usize, usize)> {
    let mut prefix = 0;
    while prefix < old.len() && prefix < new.len() && old[prefix] == new[prefix] {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old.len() - prefix
        && suffix < new.len() - prefix
        && old[old.len() - 1 - suffix] == new[new.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let mut matches: Vec<(usize, usize)> = (0..prefix).map(|i| (i, i)).collect();
    let old_mid = &old[prefix..old.len() - suffix];
    let new_mid = &new[prefix..new.len() - suffix];
    let cells = (old_mid.len() + 1).checked_mul(new_mid.len() + 1);
    if cells.is_some_and(|n| n <= 1_000_000) && !old_mid.is_empty() && !new_mid.is_empty() {
        let width = new_mid.len() + 1;
        let mut dp = vec![0u16; cells.unwrap_or(0)];
        for i in (0..old_mid.len()).rev() {
            for j in (0..new_mid.len()).rev() {
                dp[i * width + j] = if old_mid[i] == new_mid[j] {
                    dp[(i + 1) * width + j + 1] + 1
                } else {
                    dp[(i + 1) * width + j].max(dp[i * width + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < old_mid.len() && j < new_mid.len() {
            if old_mid[i] == new_mid[j] {
                matches.push((prefix + i, prefix + j));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * width + j] >= dp[i * width + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    for offset in 0..suffix {
        matches.push((old.len() - suffix + offset, new.len() - suffix + offset));
    }
    matches
}

fn render_inline(
    tags: &[InlineTag],
    new_chars: &[char],
    styles: &[Vec<usize>],
    breaks: &[Option<String>],
) -> String {
    let mut out = String::new();
    let mut current: &[usize] = &[];
    for (index, &ch) in new_chars.iter().enumerate() {
        let style = &styles[index];
        let mut common = 0;
        while common < current.len() && common < style.len() && current[common] == style[common] {
            common += 1;
        }
        for id in current[common..].iter().rev() {
            out.push_str(&tags[*id].close);
        }
        for id in &style[common..] {
            out.push_str(&tags[*id].open);
        }
        current = style;
        if ch == ' ' {
            if let Some(line_break) = &breaks[index] {
                out.push_str(line_break);
                continue;
            }
        }
        push_escaped_char(&mut out, ch);
    }
    for id in current.iter().rev() {
        out.push_str(&tags[*id].close);
    }
    out
}

fn push_escaped_char(out: &mut String, ch: char) {
    match ch {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '"' => out.push_str("&quot;"),
        '\'' => out.push_str("&apos;"),
        ch => out.push(ch),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_scan_and_preserve_styles_across_edits() {
        let raw = "<span style=\"font-weight:bold\">Hello</span> <em>world</em>!";
        let styled = preserve_inline(raw, "Hello world!", "Hello brave world!").expect("preserve");
        assert_eq!(
            styled,
            "<span style=\"font-weight:bold\">Hello</span> brave <em>world</em>!"
        );
        let replaced = preserve_inline(raw, "Hello world!", "Hello earth!").expect("preserve");
        assert_eq!(
            replaced,
            "<span style=\"font-weight:bold\">Hello</span> <em>earth</em>!"
        );
        let breaks = preserve_inline("A<br/>B <i>C</i>", "A B C", "A B D").expect("preserve");
        assert_eq!(breaks, "A<br/>B <i>D</i>");
    }

    #[test]
    fn preserves_heading_and_unchanged_paragraph_markup() {
        let xhtml = "<html><body><h1 class=\"title\">Chapter One</h1><p>First <b>bold</b> paragraph.</p><p><i>Second</i> stays.</p></body></html>";
        let mut spans = Vec::new();
        let source = crate::model::ChapterSource {
            path: "ch.xhtml".into(),
            xhtml: xhtml.into(),
        };
        let (parsed, found) = crate::reader::parse_chapter_with_spans(&source);
        spans.extend(found);
        assert_eq!(
            preserve_chapter(
                xhtml,
                &parsed.blocks,
                &spans,
                "Chapter One\n\nFirst changed paragraph.\n\nSecond stays."
            )
            .unwrap(),
            "<html><body><h1 class=\"title\">Chapter One</h1><p>First <b>changed</b> paragraph.</p><p><i>Second</i> stays.</p></body></html>"
        );
    }

    fn rewrite_for(xhtml: &str, new_text: &str) -> String {
        let source = crate::model::ChapterSource {
            path: "ch.xhtml".into(),
            xhtml: xhtml.into(),
        };
        let (parsed, spans) = crate::reader::parse_chapter_with_spans(&source);
        preserve_chapter(xhtml, &parsed.blocks, &spans, new_text).expect("preserve chapter")
    }

    #[test]
    fn inserts_deletes_and_keeps_untouched_formatting() {
        let xhtml = "<html><body><h1 class=\"chapter\">One</h1><p>First <em>kept</em>.</p><p><span style=\"font-size:150%\">Middle removed</span>.</p><p>Last <b>bold</b>.</p></body></html>";
        let deleted = rewrite_for(xhtml, "One\n\nFirst kept.\n\nLast bold.");
        assert_eq!(
            deleted,
            "<html><body><h1 class=\"chapter\">One</h1><p>First <em>kept</em>.</p><p>Last <b>bold</b>.</p></body></html>"
        );
        let inserted = rewrite_for(
            xhtml,
            "One\n\nFirst kept.\n\nA new paragraph.\n\nMiddle removed.\n\nLast strong.",
        );
        assert_eq!(
            inserted,
            "<html><body><h1 class=\"chapter\">One</h1><p>First <em>kept</em>.</p><p>A new paragraph.</p><p><span style=\"font-size:150%\">Middle removed</span>.</p><p>Last <b>strong</b>.</p></body></html>"
        );
    }

    #[test]
    fn changed_paragraph_keeps_inline_styles_links_and_entities() {
        let xhtml = "<html><body><p><span style=\"font-size:2em\">Big <strong>bold</strong></span> &amp; <a href=\"note.xhtml\">linked</a>.</p></body></html>";
        let out = rewrite_for(xhtml, "Big bold edited & linked again.");
        assert!(
            out.contains("<span style=\"font-size:2em\">Big <strong>bold</strong></span>"),
            "{out}"
        );
        assert!(out.contains("&amp;"), "{out}");
        assert!(
            out.contains("<a href=\"note.xhtml\">linked again</a>"),
            "{out}"
        );
        let source = crate::model::ChapterSource {
            path: "ch.xhtml".into(),
            xhtml: out,
        };
        assert_eq!(
            crate::reader::parse_chapter(&source).blocks[0].plain_text,
            "Big bold edited & linked again."
        );
    }

    #[test]
    fn edited_text_around_inline_image_keeps_image() {
        let xhtml =
            "<html><body><p>Before <img src=\"pic.png\" alt=\"x\"/> after</p></body></html>";
        let out = rewrite_for(xhtml, "Before edited\n\nafter edited");
        assert!(out.contains("<img src=\"pic.png\" alt=\"x\"/>"), "{out}");
        let source = crate::model::ChapterSource {
            path: "ch.xhtml".into(),
            xhtml: out,
        };
        let parsed = crate::reader::parse_chapter(&source);
        let text: Vec<&str> = parsed
            .blocks
            .iter()
            .filter(|block| !block.plain_text.is_empty())
            .map(|block| block.plain_text.as_str())
            .collect();
        assert_eq!(text, vec!["Before edited", "after edited"]);
    }

    #[test]
    fn added_line_breaks_and_multiline_paragraph_edits_keep_style() {
        let xhtml = "<html><body><h2>Verse</h2><p><i>Roses are red</i></p></body></html>";
        let out = rewrite_for(xhtml, "Verse\n\nRoses are blue");
        assert_eq!(
            out,
            "<html><body><h2>Verse</h2><p><i>Roses are blue</i></p></body></html>"
        );
    }
}
