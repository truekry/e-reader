//! Conversion of non-EPUB documents into a minimal, valid EPUB 3 archive.
//!
//! [`convert`] takes the original file path (format detection by extension,
//! PDF magic sniffing as fallback) and the file bytes, extracts structure and
//! metadata, and returns the bytes of an EPUB 3 package that
//! [`crate::epub::EpubBook`] can index and read.
//!
//! Supported inputs: PDF (text via `pdf-extract`), DOCX, ODT, HTML/HTM/XHTML,
//! Markdown and plain text (UTF-8, UTF-16 with BOM, Windows-1252 fallback).
//!
//! Headings become `<h1>`-`<h6>` blocks. Every heading of level 1 or 2 starts
//! a new chapter; chapters appear in the EPUB 3 navigation document. PDF and
//! plain text carry no heading structure and become a single chapter of
//! paragraphs (PDF: one paragraph per extracted line).
//!
//! # Limits and safety
//!
//! - Input size, ZIP entry count, per-entry and total uncompressed bytes read
//!   from DOCX/ODT containers, extracted text size, chapter count, chapter
//!   size (oversized chapters are split; the TOC lists only the first part)
//!   and output size are bounded. Exceeding a bound yields
//!   `ErrorKind::LimitExceeded`.
//! - Encrypted ZIP entries yield `ErrorKind::UnsupportedDrm`.
//! - Broken containers yield `ErrorKind::InvalidArchive`, malformed XML parts
//!   yield `ErrorKind::Xml`, unreadable/empty/unsupported sources yield
//!   `ErrorKind::Io` (with a `detail` parameter).
//! - PDF text extraction runs inside `catch_unwind`; a parser panic becomes a
//!   read error instead of unwinding (requires `panic = "unwind"`).
//! - All text is XML-escaped and stripped of characters that are illegal in
//!   XML 1.0; generated archive paths and the language tag are validated.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{Cursor, Read, Write};
use std::path::Path;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use sha2::{Digest, Sha256};
use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::model::{ErrorKind, ReaderError};

// ---------------------------------------------------------------------------
// Limits
// ---------------------------------------------------------------------------

/// Largest accepted source file.
const MAX_INPUT_BYTES: usize = 128 * 1024 * 1024;
/// Largest number of entries in a DOCX/ODT ZIP container.
const MAX_ZIP_ENTRIES: usize = 4096;
/// Largest uncompressed size of a single DOCX/ODT part.
const MAX_ENTRY_BYTES: u64 = 32 * 1024 * 1024;
/// Largest total uncompressed size read from one DOCX/ODT container.
const MAX_TOTAL_BYTES: u64 = 128 * 1024 * 1024;
/// Largest total amount of extracted text per document.
const MAX_TEXT_BYTES: usize = 32 * 1024 * 1024;
/// Paragraphs longer than this are split into multiple blocks.
const MAX_BLOCK_BYTES: usize = 32 * 1024;
/// Chapters larger than this are split into continuation spine items.
const MAX_CHAPTER_BYTES: usize = 512 * 1024;
/// Largest number of spine items (chapters) produced.
const MAX_CHAPTERS: usize = 1000;
/// Largest total size of the generated EPUB text files.
const MAX_OUTPUT_BYTES: usize = 128 * 1024 * 1024;
/// Longest title / heading label in characters.
const MAX_TITLE_CHARS: usize = 300;

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Convert a PDF, DOCX, ODT, HTML/HTM/XHTML, Markdown or plain-text document
/// into EPUB bytes.
///
/// The format is chosen from the extension of `path` (case-insensitive);
/// files with an unknown or missing extension are accepted only when they
/// carry a `%PDF-` signature.
pub fn convert(path: &Path, bytes: &[u8]) -> Result<Vec<u8>, ReaderError> {
    if bytes.is_empty() {
        return Err(unsupported("input file is empty"));
    }
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(ReaderError::limit(format!(
            "{} MiB input size",
            MAX_INPUT_BYTES / (1024 * 1024)
        )));
    }
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let doc = match extension.as_str() {
        "pdf" => from_pdf(bytes)?,
        "docx" => from_docx(bytes)?,
        "odt" => from_odt(bytes)?,
        "html" | "htm" | "xhtml" => from_html(bytes)?,
        "md" | "markdown" => from_markdown(bytes)?,
        "txt" | "text" => from_text(bytes)?,
        _ if bytes.starts_with(b"%PDF-") => from_pdf(bytes)?,
        _ => {
            let shown = if extension.is_empty() {
                "(none)"
            } else {
                extension.as_str()
            };
            return Err(unsupported(format!("unsupported input format: {shown}")));
        }
    };
    let fallback_title = fallback_title(path);
    build_epub(doc, bytes, &fallback_title)
}

// ---------------------------------------------------------------------------
// Document model
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct Document {
    meta: Meta,
    blocks: Vec<Block>,
}

#[derive(Debug, Default)]
struct Meta {
    title: Option<String>,
    author: Option<String>,
    language: Option<String>,
}

#[derive(Debug)]
enum Block {
    /// Heading with level 1..=6.
    Heading(u8, String),
    Para(String),
}

impl Block {
    fn text(&self) -> &str {
        match self {
            Block::Heading(_, text) | Block::Para(text) => text,
        }
    }
}

/// Collects blocks while enforcing the total extracted-text bound.
#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    text_bytes: usize,
}

impl Builder {
    fn add_text(&mut self, len: usize) -> Result<(), ReaderError> {
        self.text_bytes = self.text_bytes.saturating_add(len);
        if self.text_bytes > MAX_TEXT_BYTES {
            return Err(ReaderError::limit(format!(
                "{} MiB of extracted text",
                MAX_TEXT_BYTES / (1024 * 1024)
            )));
        }
        Ok(())
    }

    fn heading(&mut self, level: u8, text: &str) -> Result<(), ReaderError> {
        let text = collapse_ws(text);
        if text.is_empty() {
            return Ok(());
        }
        let text = truncate_chars(&text, MAX_TITLE_CHARS);
        self.add_text(text.len())?;
        self.blocks.push(Block::Heading(level.clamp(1, 6), text));
        Ok(())
    }

    fn para(&mut self, text: &str) -> Result<(), ReaderError> {
        let text = collapse_ws(text);
        if text.is_empty() {
            return Ok(());
        }
        self.add_text(text.len())?;
        push_split_paragraphs(&mut self.blocks, &text);
        Ok(())
    }
}

/// Split an over-long paragraph at whitespace (or a char boundary) so single
/// blocks stay below [`MAX_BLOCK_BYTES`].
fn push_split_paragraphs(blocks: &mut Vec<Block>, text: &str) {
    let mut rest = text;
    while rest.len() > MAX_BLOCK_BYTES {
        let mut cut = MAX_BLOCK_BYTES;
        while !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        let piece_len = rest[..cut]
            .rfind(char::is_whitespace)
            .filter(|&pos| pos > 0)
            .unwrap_or(cut);
        blocks.push(Block::Para(rest[..piece_len].trim_end().to_owned()));
        rest = rest[piece_len..].trim_start();
    }
    if !rest.is_empty() {
        blocks.push(Block::Para(rest.to_owned()));
    }
}

// ---------------------------------------------------------------------------
// Error helpers
// ---------------------------------------------------------------------------

fn unsupported(detail: impl Into<String>) -> ReaderError {
    ReaderError::io(detail)
}

fn zip_error(error: ZipError) -> ReaderError {
    ReaderError::new(ErrorKind::InvalidArchive).with_param("detail", error.to_string())
}

// ---------------------------------------------------------------------------
// Text helpers
// ---------------------------------------------------------------------------

/// Collapse every run of Unicode whitespace to one space and trim.
fn collapse_ws(text: &str) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        text.chars()
            .take(max)
            .collect::<String>()
            .trim_end()
            .to_owned()
    }
}

/// Book title: metadata title if usable, otherwise the fallback, never empty.
fn clean_label(raw: Option<&str>, fallback: &str) -> String {
    let candidate = raw
        .map(collapse_ws)
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| collapse_ws(fallback));
    let candidate = truncate_chars(&candidate, MAX_TITLE_CHARS);
    if candidate.is_empty() {
        "Untitled".to_owned()
    } else {
        candidate
    }
}

fn fallback_title(path: &Path) -> String {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .map(collapse_ws)
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| "Untitled".to_owned())
}

/// Escape text for XML text and attribute values; drop characters that are
/// not allowed in XML 1.0.
fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(ch),
            ch if (ch as u32) < 0x20 || ch == '\u{FFFE}' || ch == '\u{FFFF}' => {}
            ch => out.push(ch),
        }
    }
    out
}

/// Validate and normalize a BCP 47-like language tag; `None` if unusable.
fn valid_language(raw: Option<&str>) -> Option<String> {
    let raw = raw?.trim();
    if raw.is_empty() || raw.len() > 35 {
        return None;
    }
    let mut out = String::new();
    for part in raw.split(['-', '_']) {
        if part.is_empty() || part.len() > 8 || !part.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        if !out.is_empty() {
            out.push('-');
        }
        out.push_str(&part.to_ascii_lowercase());
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            if little_endian {
                u16::from_le_bytes([pair[0], pair[1]])
            } else {
                u16::from_be_bytes([pair[0], pair[1]])
            }
        })
        .collect();
    let mut text = String::from_utf16_lossy(&units);
    if bytes.len() % 2 == 1 {
        text.push(char::REPLACEMENT_CHARACTER);
    }
    text
}

/// Windows-1252 code points for bytes 0x80..=0x9F (undefined -> U+FFFD).
const CP1252_HIGH: [char; 32] = [
    '\u{20AC}', '\u{FFFD}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{FFFD}', '\u{017D}', '\u{FFFD}',
    '\u{FFFD}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{FFFD}', '\u{017E}', '\u{0178}',
];

fn decode_windows1252(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &byte in bytes {
        let ch = match byte {
            0x80..=0x9F => CP1252_HIGH[usize::from(byte - 0x80)],
            _ => char::from(byte),
        };
        out.push(ch);
    }
    out
}

/// Decode a plain-text source (TXT, Markdown, HTML): UTF-8 with optional BOM,
/// UTF-16 with BOM, and Windows-1252 when the bytes are not valid UTF-8.
fn decode_source(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        // UTF-32 LE (00 00 after the BOM) is not supported and falls through.
        if !rest.starts_with(&[0x00, 0x00]) {
            return decode_utf16(rest, true);
        }
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return decode_utf16(rest, false);
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => decode_windows1252(bytes),
    }
}

/// Decode an XML part inside a DOCX/ODT container.
fn decode_xml_text(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return decode_utf16(rest, true);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return decode_utf16(rest, false);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn local_name(qname: &str) -> &str {
    qname.rsplit_once(':').map_or(qname, |(_, local)| local)
}

/// Resolve a named HTML entity or numeric character reference (without the
/// surrounding `&` and `;`).
fn decode_entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = if let Some(hex) = number
            .strip_prefix('x')
            .or_else(|| number.strip_prefix('X'))
        {
            u32::from_str_radix(hex, 16).ok()?
        } else {
            number.parse::<u32>().ok()?
        };
        return char::from_u32(code).filter(|ch| *ch != '\0');
    }
    let ch = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{00A0}',
        "ensp" => '\u{2002}',
        "emsp" => '\u{2003}',
        "thinsp" => '\u{2009}',
        "shy" => '\u{00AD}',
        "ndash" => '\u{2013}',
        "mdash" => '\u{2014}',
        "hellip" => '\u{2026}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "sbquo" => '\u{201A}',
        "ldquo" => '\u{201C}',
        "rdquo" => '\u{201D}',
        "bdquo" => '\u{201E}',
        "laquo" => '\u{00AB}',
        "raquo" => '\u{00BB}',
        "middot" => '\u{00B7}',
        "bull" => '\u{2022}',
        "copy" => '\u{00A9}',
        "reg" => '\u{00AE}',
        "trade" => '\u{2122}',
        "deg" => '\u{00B0}',
        "plusmn" => '\u{00B1}',
        "times" => '\u{00D7}',
        "divide" => '\u{00F7}',
        "euro" => '\u{20AC}',
        "pound" => '\u{00A3}',
        "yen" => '\u{00A5}',
        "cent" => '\u{00A2}',
        "szlig" => '\u{00DF}',
        "auml" => '\u{00E4}',
        "ouml" => '\u{00F6}',
        "uuml" => '\u{00FC}',
        "Auml" => '\u{00C4}',
        "Ouml" => '\u{00D6}',
        "Uuml" => '\u{00DC}',
        "eacute" => '\u{00E9}',
        "egrave" => '\u{00E8}',
        "ecirc" => '\u{00EA}',
        "euml" => '\u{00EB}',
        "agrave" => '\u{00E0}',
        "acirc" => '\u{00E2}',
        "aring" => '\u{00E5}',
        "aelig" => '\u{00E6}',
        "ccedil" => '\u{00E7}',
        "Eacute" => '\u{00C9}',
        "Egrave" => '\u{00C8}',
        "Ecirc" => '\u{00CA}',
        "Agrave" => '\u{00C0}',
        "Acirc" => '\u{00C2}',
        "Ccedil" => '\u{00C7}',
        "iacute" => '\u{00ED}',
        "igrave" => '\u{00EC}',
        "icirc" => '\u{00EE}',
        "iuml" => '\u{00EF}',
        "oacute" => '\u{00F3}',
        "ograve" => '\u{00F2}',
        "ocirc" => '\u{00F4}',
        "otilde" => '\u{00F5}',
        "uacute" => '\u{00FA}',
        "ugrave" => '\u{00F9}',
        "ucirc" => '\u{00FB}',
        "ntilde" => '\u{00F1}',
        "oslash" => '\u{00F8}',
        "yacute" => '\u{00FD}',
        "yuml" => '\u{00FF}',
        "iexcl" => '\u{00A1}',
        "iquest" => '\u{00BF}',
        _ => return None,
    };
    Some(ch)
}

/// Decode `&...;` references in HTML text and attribute values; unknown
/// references stay literal.
fn decode_entities(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let name = &after[..semi];
            if !name.is_empty()
                && name.len() <= 32
                && !name
                    .chars()
                    .any(|ch| ch.is_whitespace() || ch == '&' || ch == '<')
            {
                if let Some(ch) = decode_entity(name) {
                    out.push(ch);
                    rest = &after[semi + 1..];
                    continue;
                }
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Find the attribute whose local name matches `local`; value is entity
/// decoded.
fn attr_local(start: &BytesStart<'_>, local: &str) -> Result<Option<String>, ReaderError> {
    for attribute in start.attributes() {
        let attribute = attribute.map_err(|error| ReaderError::xml(error.to_string()))?;
        let key = attribute.key.0;
        if local_name(key) == local {
            return Ok(Some(decode_entities(attribute.value.as_ref())));
        }
    }
    Ok(None)
}

/// Append `text` to `buffer`, collapsing whitespace runs to single spaces.
fn append_collapsed(buffer: &mut String, text: &str) {
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !buffer.is_empty() && !buffer.ends_with(' ') {
                buffer.push(' ');
            }
        } else {
            buffer.push(ch);
        }
    }
}

// ---------------------------------------------------------------------------
// TXT
// ---------------------------------------------------------------------------

fn from_text(bytes: &[u8]) -> Result<Document, ReaderError> {
    let text = decode_source(bytes);
    let mut builder = Builder::default();
    parse_prose(&text, &mut builder)?;
    Ok(Document {
        meta: Meta::default(),
        blocks: builder.blocks,
    })
}

/// Blank-line separated paragraphs; lines inside a paragraph join with spaces.
fn parse_prose(text: &str, builder: &mut Builder) -> Result<(), ReaderError> {
    let mut para = String::new();
    for raw_line in text.split('\n') {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if !para.is_empty() {
                builder.para(&para)?;
                para.clear();
            }
            continue;
        }
        if !para.is_empty() {
            para.push(' ');
        }
        para.push_str(trimmed);
    }
    if !para.is_empty() {
        builder.para(&para)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// PDF
// ---------------------------------------------------------------------------

fn from_pdf(bytes: &[u8]) -> Result<Document, ReaderError> {
    let extracted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pdf_extract::extract_text_from_mem(bytes)
    }));
    let text = match extracted {
        Ok(Ok(text)) => text,
        Ok(Err(error)) => {
            return Err(unsupported(format!("PDF could not be read: {error}")));
        }
        Err(_) => {
            return Err(unsupported("PDF could not be read: internal parser error"));
        }
    };
    let mut builder = Builder::default();
    // PDF text has no reliable paragraph markers; keep each extracted line as
    // its own paragraph.
    for line in text.lines() {
        builder.para(line)?;
    }
    Ok(Document {
        meta: Meta::default(),
        blocks: builder.blocks,
    })
}

// ---------------------------------------------------------------------------
// Markdown
// ---------------------------------------------------------------------------

fn from_markdown(bytes: &[u8]) -> Result<Document, ReaderError> {
    let text = decode_source(bytes);
    let (meta_title, meta_author, body) = split_front_matter(&text);
    let mut builder = Builder::default();
    let mut para = String::new();
    let mut in_fence = false;
    for raw_line in body.lines() {
        let trimmed = raw_line.trim();
        if in_fence {
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                in_fence = false;
            } else if trimmed.is_empty() {
                flush_md_para(&mut para, &mut builder)?;
            } else {
                flush_md_para(&mut para, &mut builder)?;
                builder.para(trimmed)?;
            }
            continue;
        }
        if trimmed.is_empty() {
            flush_md_para(&mut para, &mut builder)?;
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            flush_md_para(&mut para, &mut builder)?;
            in_fence = true;
            continue;
        }
        if let Some((level, title)) = atx_heading(trimmed) {
            flush_md_para(&mut para, &mut builder)?;
            builder.heading(level, &strip_md_inline(title))?;
            continue;
        }
        if is_horizontal_rule(trimmed) {
            flush_md_para(&mut para, &mut builder)?;
            continue;
        }
        if let Some((marker, item)) = list_item(trimmed) {
            flush_md_para(&mut para, &mut builder)?;
            builder.para(&format!("{marker} {}", strip_md_inline(item)))?;
            continue;
        }
        let mut content = trimmed;
        while let Some(rest) = content.strip_prefix('>') {
            content = rest.trim_start();
        }
        if content.is_empty() {
            flush_md_para(&mut para, &mut builder)?;
            continue;
        }
        if !para.is_empty() {
            para.push(' ');
        }
        para.push_str(content);
    }
    flush_md_para(&mut para, &mut builder)?;
    Ok(Document {
        meta: Meta {
            title: meta_title,
            author: meta_author,
            language: None,
        },
        blocks: builder.blocks,
    })
}

fn flush_md_para(para: &mut String, builder: &mut Builder) -> Result<(), ReaderError> {
    if para.trim().is_empty() {
        para.clear();
        return Ok(());
    }
    let text = std::mem::take(para);
    builder.para(&strip_md_inline(&text))
}

/// Simple YAML-style front matter: `title:` and `author:` between `---` lines.
fn split_front_matter(text: &str) -> (Option<String>, Option<String>, &str) {
    let rest = if let Some(rest) = text.strip_prefix("---\n") {
        rest
    } else if let Some(rest) = text.strip_prefix("---\r\n") {
        rest
    } else {
        return (None, None, text);
    };
    let mut title: Option<String> = None;
    let mut author: Option<String> = None;
    let mut offset = 0usize;
    let mut body_start: Option<usize> = None;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed == "---" || trimmed == "..." {
            body_start = Some(offset + line.len());
            break;
        }
        if let Some((key, value)) = trimmed.split_once(':') {
            let value = value.trim().trim_matches('"').trim_matches('\'').trim();
            if !value.is_empty() {
                match key.trim().to_ascii_lowercase().as_str() {
                    "title" => title = Some(value.to_owned()),
                    "author" | "authors" => author = Some(value.to_owned()),
                    _ => {}
                }
            }
        }
        offset += line.len();
    }
    match body_start {
        Some(start) => (title, author, &rest[start..]),
        None => (None, None, text),
    }
}

fn atx_heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.bytes().take_while(|byte| *byte == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &line[hashes..];
    if !rest.is_empty() && !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let title = rest.trim().trim_end_matches('#').trim_end();
    Some((hashes as u8, title))
}

fn is_horizontal_rule(line: &str) -> bool {
    let mut marker: Option<char> = None;
    let mut count = 0usize;
    for ch in line.chars() {
        if ch.is_whitespace() {
            continue;
        }
        if !matches!(ch, '-' | '*' | '_') {
            return false;
        }
        match marker {
            None => {
                marker = Some(ch);
                count = 1;
            }
            Some(existing) if existing == ch => count += 1,
            Some(_) => return false,
        }
    }
    marker.is_some() && count >= 3
}

/// Returns the bullet/number prefix and item text of a Markdown list item.
fn list_item(line: &str) -> Option<(String, &str)> {
    for bullet in ["- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(bullet) {
            return Some(("\u{2022}".to_owned(), rest.trim_start()));
        }
    }
    let digits = line
        .bytes()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if (1..=3).contains(&digits) {
        let rest = &line[digits..];
        if let Some(after) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return Some((format!("{}.", &line[..digits]), after.trim_start()));
        }
    }
    None
}

/// Remove common inline Markdown markers and keep link/image labels as text.
fn strip_md_inline(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(ch) = input[i..].chars().next() else {
            break;
        };
        if ch == '!' && bytes.get(i + 1) == Some(&b'[') {
            i += 1;
            continue;
        }
        if ch == '[' {
            if let Some((label, next)) = md_link(input, i) {
                out.push_str(&strip_md_markers(label));
                i = next;
            } else {
                out.push('[');
                i += 1;
            }
            continue;
        }
        push_md_char(input, &mut i, &mut out, bytes);
    }
    collapse_ws(&out)
}

/// Like [`strip_md_inline`] but without link parsing (no recursion).
fn strip_md_markers(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        push_md_char(input, &mut i, &mut out, bytes);
    }
    collapse_ws(&out)
}

fn push_md_char(input: &str, i: &mut usize, out: &mut String, bytes: &[u8]) {
    let Some(ch) = input[*i..].chars().next() else {
        return;
    };
    match ch {
        '*' | '`' => *i += 1,
        '_' if bytes.get(*i + 1) == Some(&b'_') => *i += 2,
        '\\' => match input.get(*i + 1..).and_then(|rest| rest.chars().next()) {
            Some(next) => {
                out.push(next);
                *i += 1 + next.len_utf8();
            }
            None => {
                out.push('\\');
                *i += 1;
            }
        },
        other => {
            out.push(other);
            *i += other.len_utf8();
        }
    }
}

/// Parse `[label](target)` at `start` (which points at `[`).
fn md_link(input: &str, start: usize) -> Option<(&str, usize)> {
    let rest = &input[start + 1..];
    let close = rest.find(']')?;
    let label = &rest[..close];
    let after = &rest[close + 1..];
    let inner = after.strip_prefix('(')?;
    let end = inner.find(')')?;
    Some((label, start + 1 + close + 1 + 1 + end + 1))
}

// ---------------------------------------------------------------------------
// HTML
// ---------------------------------------------------------------------------

const BLOCK_TAGS: &[&str] = &[
    "p",
    "div",
    "ul",
    "ol",
    "dl",
    "dt",
    "dd",
    "blockquote",
    "pre",
    "table",
    "thead",
    "tbody",
    "tr",
    "td",
    "th",
    "section",
    "article",
    "header",
    "footer",
    "main",
    "aside",
    "nav",
    "figure",
    "figcaption",
    "hr",
    "address",
    "form",
    "fieldset",
];

#[derive(Default)]
struct HtmlDoc {
    builder: Builder,
    title: Option<String>,
    author: Option<String>,
    in_head: bool,
    in_title: bool,
    title_buf: String,
    skip_tag: Option<String>,
    para: String,
    heading: Option<(u8, String)>,
}

fn from_html(bytes: &[u8]) -> Result<Document, ReaderError> {
    let text = decode_source(bytes);
    let mut doc = HtmlDoc::default();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    let mut text_start = 0usize;
    while i < bytes.len() {
        if let Some(tag) = doc.skip_tag.clone() {
            let close = text[i..]
                .to_ascii_lowercase()
                .find(&format!("</{tag}"))
                .and_then(|offset| {
                    let start = i + offset;
                    text[start..].find('>').map(|end| start + end + 1)
                });
            i = close.unwrap_or(bytes.len());
            text_start = i;
            doc.skip_tag = None;
            continue;
        }
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let next = bytes.get(i + 1).copied().unwrap_or(0);
        if !(next.is_ascii_alphabetic() || matches!(next, b'/' | b'!' | b'?')) {
            i += 1;
            continue;
        }
        if i > text_start {
            doc.handle_text(&text[text_start..i])?;
        }
        if text[i..].starts_with("<!--") {
            i = text[i + 4..]
                .find("-->")
                .map_or(bytes.len(), |offset| i + 4 + offset + 3);
            text_start = i;
            continue;
        }
        let Some(end) = find_tag_end(&text[i..]) else {
            doc.handle_text(&text[i..])?;
            i = bytes.len();
            text_start = i;
            break;
        };
        let raw = &text[i + 1..i + end];
        i += end + 1;
        text_start = i;
        doc.handle_tag(raw)?;
    }
    if text_start < bytes.len() {
        doc.handle_text(&text[text_start..])?;
    }
    doc.finish()?;
    Ok(Document {
        meta: Meta {
            title: doc.title,
            author: doc.author,
            language: None,
        },
        blocks: doc.builder.blocks,
    })
}

/// Byte index of the `>` ending a tag whose `<` is at index 0, honouring
/// quoted attribute values.
fn find_tag_end(text: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (offset, byte) in text.bytes().enumerate().skip(1) {
        match quote {
            Some(open) => {
                if byte == open {
                    quote = None;
                }
            }
            None => match byte {
                b'"' | b'\'' => quote = Some(byte),
                b'>' => return Some(offset),
                _ => {}
            },
        }
    }
    None
}

impl HtmlDoc {
    fn handle_text(&mut self, raw: &str) -> Result<(), ReaderError> {
        if self.skip_tag.is_some() {
            return Ok(());
        }
        let decoded = decode_entities(raw);
        if self.in_title {
            append_collapsed(&mut self.title_buf, &decoded);
            return Ok(());
        }
        if self.in_head {
            return Ok(());
        }
        if let Some((_, buffer)) = &mut self.heading {
            append_collapsed(buffer, &decoded);
        } else {
            append_collapsed(&mut self.para, &decoded);
        }
        Ok(())
    }

    fn flush_para(&mut self) -> Result<(), ReaderError> {
        if self.para.trim().is_empty() {
            self.para.clear();
            return Ok(());
        }
        let text = std::mem::take(&mut self.para);
        self.builder.para(&text)
    }

    fn flush_heading(&mut self) -> Result<(), ReaderError> {
        if let Some((level, text)) = self.heading.take() {
            self.builder.heading(level, &text)?;
        }
        Ok(())
    }

    fn handle_tag(&mut self, raw: &str) -> Result<(), ReaderError> {
        let raw = raw.trim();
        let (is_close, rest) = match raw.strip_prefix('/') {
            Some(rest) => (true, rest.trim_start()),
            None => (false, raw),
        };
        if rest.starts_with('!') || rest.starts_with('?') {
            return Ok(());
        }
        let name_end = rest
            .find(|ch: char| ch.is_whitespace() || ch == '/')
            .unwrap_or(rest.len());
        let name = rest[..name_end].to_ascii_lowercase();
        if name.is_empty() {
            return Ok(());
        }
        let tail = &rest[name_end..];
        let self_closing = tail.trim_end().ends_with('/');
        match name.as_str() {
            "script" | "style" | "noscript" | "template" => {
                if !is_close && !self_closing {
                    self.skip_tag = Some(name.clone());
                }
                return Ok(());
            }
            "title" => {
                if is_close {
                    self.in_title = false;
                    let title = collapse_ws(&self.title_buf);
                    if !title.is_empty() && self.title.is_none() {
                        self.title = Some(title);
                    }
                } else if !self_closing {
                    self.in_title = true;
                    self.title_buf.clear();
                }
                return Ok(());
            }
            "head" => {
                self.in_head = !is_close;
                return Ok(());
            }
            "body" => {
                self.in_head = false;
                self.in_title = false;
                self.flush_heading()?;
                self.flush_para()?;
                return Ok(());
            }
            "meta" => {
                if !is_close {
                    let attrs = parse_attrs(tail);
                    let mut meta_name: Option<&str> = None;
                    let mut content: Option<&str> = None;
                    for (key, value) in &attrs {
                        match key.as_str() {
                            "name" => meta_name = Some(value.as_str()),
                            "content" => content = Some(value.as_str()),
                            _ => {}
                        }
                    }
                    if meta_name.is_some_and(|value| value.eq_ignore_ascii_case("author")) {
                        if let Some(content) = content {
                            let author = collapse_ws(content);
                            if !author.is_empty() && self.author.is_none() {
                                self.author = Some(author);
                            }
                        }
                    }
                }
                return Ok(());
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                if is_close {
                    self.flush_heading()?;
                } else {
                    self.flush_heading()?;
                    self.flush_para()?;
                    let level = name.as_bytes()[1] - b'0';
                    self.heading = Some((level, String::new()));
                }
                return Ok(());
            }
            "br" => {
                if let Some((_, buffer)) = &mut self.heading {
                    buffer.push(' ');
                } else {
                    self.flush_para()?;
                }
                return Ok(());
            }
            "li" => {
                self.flush_heading()?;
                self.flush_para()?;
                if !is_close {
                    self.para.push_str("\u{2022} ");
                }
                return Ok(());
            }
            _ => {}
        }
        if BLOCK_TAGS.contains(&name.as_str()) {
            self.flush_heading()?;
            self.flush_para()?;
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), ReaderError> {
        self.in_title = false;
        self.flush_heading()?;
        self.flush_para()?;
        if self.title.is_none() {
            let title = collapse_ws(&self.title_buf);
            if !title.is_empty() {
                self.title = Some(title);
            }
        }
        Ok(())
    }
}

/// Minimal HTML attribute parser: `name=value`, `name="value"`, `name='value'`.
fn parse_attrs(raw: &str) -> Vec<(String, String)> {
    let mut attrs = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        let key_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        if key_start == i {
            i += 1;
            continue;
        }
        let key = raw[key_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i];
                i += 1;
                let value_start = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                value = decode_entities(&raw[value_start..i]);
                if i < bytes.len() {
                    i += 1;
                }
            } else {
                let value_start = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                value = decode_entities(&raw[value_start..i]);
            }
        }
        attrs.push((key, value));
    }
    attrs
}

// ---------------------------------------------------------------------------
// ZIP container helpers (DOCX / ODT)
// ---------------------------------------------------------------------------

fn open_zip(bytes: &[u8]) -> Result<ZipArchive<Cursor<&[u8]>>, ReaderError> {
    let zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| {
        ReaderError::new(ErrorKind::InvalidArchive)
            .with_param("detail", "file is not a readable ZIP container")
    })?;
    if zip.len() > MAX_ZIP_ENTRIES {
        return Err(ReaderError::limit(format!("{MAX_ZIP_ENTRIES} ZIP entries")));
    }
    Ok(zip)
}

/// Read one part by exact archive name (leading `/` ignored). Enforces entry
/// and total size bounds on both the declared size and the decompressed data.
fn read_part(
    zip: &mut ZipArchive<Cursor<&[u8]>>,
    wanted: &str,
    budget: &mut u64,
) -> Result<Option<Vec<u8>>, ReaderError> {
    let mut found: Option<usize> = None;
    for index in 0..zip.len() {
        let (name, encrypted, is_dir) = {
            let entry = zip.by_index_data(index).map_err(zip_error)?;
            let name = entry
                .name()
                .map(|name| name.trim_start_matches('/').to_owned())
                .unwrap_or_default();
            (name, entry.encrypted(), entry.is_dir())
        };
        if name == wanted && !is_dir {
            if encrypted {
                return Err(ReaderError::new(ErrorKind::UnsupportedDrm));
            }
            found = Some(index);
            break;
        }
    }
    let Some(index) = found else {
        return Ok(None);
    };
    let mut file = zip.by_index(index).map_err(zip_error)?;
    if file.encrypted() {
        return Err(ReaderError::new(ErrorKind::UnsupportedDrm));
    }
    let declared = file.size();
    if declared > MAX_ENTRY_BYTES {
        return Err(ReaderError::limit(format!(
            "{MAX_ENTRY_BYTES} bytes per archive entry"
        )));
    }
    let allowed = MAX_ENTRY_BYTES.min(*budget);
    if declared > allowed {
        return Err(ReaderError::limit(format!(
            "{MAX_TOTAL_BYTES} bytes extracted"
        )));
    }
    let capacity = usize::try_from(declared.min(allowed)).unwrap_or(0);
    let mut data = Vec::with_capacity(capacity);
    {
        let mut limited = (&mut file).take(allowed.saturating_add(1));
        limited.read_to_end(&mut data).map_err(|error| {
            ReaderError::new(ErrorKind::InvalidArchive).with_param("detail", error.to_string())
        })?;
    }
    if data.len() as u64 > allowed {
        let limit = if allowed == MAX_ENTRY_BYTES {
            format!("{MAX_ENTRY_BYTES} bytes per archive entry")
        } else {
            format!("{MAX_TOTAL_BYTES} bytes extracted")
        };
        return Err(ReaderError::limit(limit));
    }
    *budget -= data.len() as u64;
    Ok(Some(data))
}

// ---------------------------------------------------------------------------
// Metadata XML (docProps/core.xml and meta.xml)
// ---------------------------------------------------------------------------

/// Extract `title`, `creator` (falling back to `initial-creator`) and
/// `language` from an OOXML core-properties or ODF meta document.
fn parse_metadata_xml(bytes: &[u8]) -> Result<Meta, ReaderError> {
    #[derive(Clone, Copy)]
    enum Field {
        Title,
        Creator,
        InitialCreator,
        Language,
    }

    let xml = decode_xml_text(bytes);
    let mut reader = Reader::from_str(&xml);
    {
        let config = reader.config_mut();
        config.allow_dangling_amp = true;
        config.expand_empty_elements = false;
        config.check_end_names = true;
    }
    let mut meta = Meta::default();
    let mut field: Option<Field> = None;
    let mut buf = String::new();
    loop {
        let event = reader
            .read_event()
            .map_err(|error| ReaderError::xml(error.to_string()))?;
        match event {
            Event::Start(start) => {
                let next = match local_name(start.name().0) {
                    "title" => Some(Field::Title),
                    "creator" => Some(Field::Creator),
                    "initial-creator" => Some(Field::InitialCreator),
                    "language" => Some(Field::Language),
                    _ => None,
                };
                if let Some(next) = next {
                    field = Some(next);
                    buf.clear();
                }
            }
            Event::Text(text) => {
                if field.is_some() {
                    buf.push_str(&text.xml10_content());
                }
            }
            Event::CData(data) => {
                if field.is_some() {
                    buf.push_str(&data.xml10_content());
                }
            }
            Event::GeneralRef(reference) => {
                if field.is_some() {
                    let raw: &str = &reference;
                    match decode_entity(raw) {
                        Some(ch) => buf.push(ch),
                        None => {
                            buf.push('&');
                            buf.push_str(raw);
                            buf.push(';');
                        }
                    }
                }
            }
            Event::End(_) => {
                if let Some(current) = field.take() {
                    let value = collapse_ws(&buf);
                    buf.clear();
                    if !value.is_empty() {
                        match current {
                            Field::Title => {
                                if meta.title.is_none() {
                                    meta.title = Some(value);
                                }
                            }
                            Field::Creator => {
                                if meta.author.is_none() {
                                    meta.author = Some(value);
                                }
                            }
                            Field::InitialCreator => {
                                if meta.author.is_none() {
                                    meta.author = Some(value);
                                }
                            }
                            Field::Language => {
                                if meta.language.is_none() {
                                    meta.language = Some(value);
                                }
                            }
                        }
                    }
                }
            }
            Event::Empty(_) => {}
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(meta)
}

// ---------------------------------------------------------------------------
// DOCX
// ---------------------------------------------------------------------------

fn from_docx(bytes: &[u8]) -> Result<Document, ReaderError> {
    let mut zip = open_zip(bytes)?;
    let mut budget = MAX_TOTAL_BYTES;
    let document = read_part(&mut zip, "word/document.xml", &mut budget)?.ok_or_else(|| {
        ReaderError::new(ErrorKind::InvalidArchive)
            .with_param("detail", "DOCX is missing word/document.xml")
    })?;
    let styles = read_part(&mut zip, "word/styles.xml", &mut budget)?;
    let core = read_part(&mut zip, "docProps/core.xml", &mut budget)?;
    let style_levels = match styles.as_deref() {
        Some(xml) => parse_docx_styles(&decode_xml_text(xml))?,
        None => HashMap::new(),
    };
    let meta = match core.as_deref() {
        Some(xml) => parse_metadata_xml(xml)?,
        None => Meta::default(),
    };
    let blocks = parse_word_document(&decode_xml_text(&document), &style_levels)?;
    Ok(Document { meta, blocks })
}

/// Map paragraph style ids to heading levels using `word/styles.xml`.
fn parse_docx_styles(xml: &str) -> Result<HashMap<String, u8>, ReaderError> {
    let mut reader = Reader::from_str(xml);
    {
        let config = reader.config_mut();
        config.allow_dangling_amp = true;
        config.expand_empty_elements = false;
        config.check_end_names = true;
    }
    let mut levels: HashMap<String, u8> = HashMap::new();
    let mut current: Option<(String, Option<String>, Option<u8>)> = None;
    loop {
        let event = reader
            .read_event()
            .map_err(|error| ReaderError::xml(error.to_string()))?;
        match event {
            Event::Start(start) => {
                if local_name(start.name().0) == "style" {
                    finalize_style(&mut current, &mut levels);
                    let id = attr_local(&start, "styleId")?.unwrap_or_default();
                    current = Some((id.trim().to_owned(), None, None));
                } else {
                    style_child(&start, &mut current)?;
                }
            }
            Event::Empty(start) => {
                style_child(&start, &mut current)?;
            }
            Event::End(end) => {
                if local_name(end.name().0) == "style" {
                    finalize_style(&mut current, &mut levels);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(levels)
}

/// Record `w:name` and `w:outlineLvl` children of the current `w:style`.
fn style_child(
    start: &BytesStart<'_>,
    current: &mut Option<(String, Option<String>, Option<u8>)>,
) -> Result<(), ReaderError> {
    match local_name(start.name().0) {
        "name" => {
            if let Some((_, name, _)) = current.as_mut() {
                if let Some(value) = attr_local(start, "val")? {
                    *name = Some(value);
                }
            }
        }
        "outlineLvl" => {
            if let Some((_, _, outline)) = current.as_mut() {
                if let Some(value) = attr_local(start, "val")? {
                    if let Ok(number) = value.trim().parse::<u8>() {
                        *outline = Some(number.min(7));
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn finalize_style(
    current: &mut Option<(String, Option<String>, Option<u8>)>,
    levels: &mut HashMap<String, u8>,
) {
    if let Some((id, name, outline)) = current.take() {
        if id.is_empty() {
            return;
        }
        let level = name
            .as_deref()
            .and_then(heading_level_from_name)
            .or_else(|| outline.map(|value| (value + 1).min(6)));
        if let Some(level) = level {
            levels.insert(id, level.clamp(1, 6));
        }
    }
}

/// `heading 1`..`heading 6` (also `Heading1`), plus `Title`/`Subtitle`.
fn heading_level_from_name(name: &str) -> Option<u8> {
    let lower = name.trim().to_ascii_lowercase();
    if lower == "title" {
        return Some(1);
    }
    if lower == "subtitle" {
        return Some(2);
    }
    let rest = lower.strip_prefix("heading")?.trim();
    if rest.len() == 1 {
        let digit = rest.as_bytes()[0];
        if (b'1'..=b'6').contains(&digit) {
            return Some(digit - b'0');
        }
    }
    None
}

fn heading_level_for_style(style: &str, custom: &HashMap<String, u8>) -> Option<u8> {
    if let Some(level) = custom.get(style) {
        return Some(*level);
    }
    heading_level_from_name(style)
}

/// Extract paragraphs from `word/document.xml`. Paragraphs styled as headings
/// (style name/id or `w:outlineLvl`) become heading blocks; runs of `w:t`
/// concatenate, `w:tab`/`w:br` become spaces.
fn parse_word_document(
    xml: &str,
    style_levels: &HashMap<String, u8>,
) -> Result<Vec<Block>, ReaderError> {
    let mut reader = Reader::from_str(xml);
    {
        let config = reader.config_mut();
        config.allow_dangling_amp = true;
        config.expand_empty_elements = false;
        config.check_end_names = true;
    }
    let mut builder = Builder::default();
    let mut para = String::new();
    let mut style: Option<String> = None;
    let mut outline: Option<u8> = None;
    let mut in_text = false;
    loop {
        let event = reader
            .read_event()
            .map_err(|error| ReaderError::xml(error.to_string()))?;
        match event {
            Event::Start(start) => match local_name(start.name().0) {
                "p" => {
                    para.clear();
                    style = None;
                    outline = None;
                }
                "pStyle" => {
                    if let Some(value) = attr_local(&start, "val")? {
                        style = Some(value.trim().to_owned());
                    }
                }
                "outlineLvl" => {
                    if let Some(value) = attr_local(&start, "val")? {
                        if let Ok(number) = value.trim().parse::<u8>() {
                            outline = Some(number.min(7));
                        }
                    }
                }
                "t" => in_text = true,
                "tab" | "br" | "cr" => {
                    if !para.is_empty() {
                        para.push(' ');
                    }
                }
                "noBreakHyphen" => para.push('-'),
                _ => {}
            },
            Event::Empty(start) => match local_name(start.name().0) {
                "pStyle" => {
                    if let Some(value) = attr_local(&start, "val")? {
                        style = Some(value.trim().to_owned());
                    }
                }
                "outlineLvl" => {
                    if let Some(value) = attr_local(&start, "val")? {
                        if let Ok(number) = value.trim().parse::<u8>() {
                            outline = Some(number.min(7));
                        }
                    }
                }
                "tab" | "br" | "cr" => {
                    if !para.is_empty() {
                        para.push(' ');
                    }
                }
                "noBreakHyphen" => para.push('-'),
                _ => {}
            },
            Event::End(end) => match local_name(end.name().0) {
                "t" => in_text = false,
                "p" => {
                    let text = collapse_ws(&para);
                    para.clear();
                    if !text.is_empty() {
                        let level = outline.map(|value| value + 1).or_else(|| {
                            style
                                .as_deref()
                                .and_then(|id| heading_level_for_style(id, style_levels))
                        });
                        match level {
                            Some(level) => builder.heading(level, &text)?,
                            None => builder.para(&text)?,
                        }
                    }
                    style = None;
                    outline = None;
                }
                _ => {}
            },
            Event::Text(text) => {
                if in_text {
                    para.push_str(&text.xml10_content());
                }
            }
            Event::CData(data) => {
                if in_text {
                    para.push_str(&data.xml10_content());
                }
            }
            Event::GeneralRef(reference) => {
                if in_text {
                    let raw: &str = &reference;
                    match decode_entity(raw) {
                        Some(ch) => para.push(ch),
                        None => {
                            para.push('&');
                            para.push_str(raw);
                            para.push(';');
                        }
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(builder.blocks)
}

// ---------------------------------------------------------------------------
// ODT
// ---------------------------------------------------------------------------

fn from_odt(bytes: &[u8]) -> Result<Document, ReaderError> {
    let mut zip = open_zip(bytes)?;
    let mut budget = MAX_TOTAL_BYTES;
    let content = read_part(&mut zip, "content.xml", &mut budget)?.ok_or_else(|| {
        ReaderError::new(ErrorKind::InvalidArchive)
            .with_param("detail", "ODT is missing content.xml")
    })?;
    let meta_xml = read_part(&mut zip, "meta.xml", &mut budget)?;
    let meta = match meta_xml.as_deref() {
        Some(xml) => parse_metadata_xml(xml)?,
        None => Meta::default(),
    };
    let blocks = parse_odf_content(&decode_xml_text(&content))?;
    Ok(Document { meta, blocks })
}

fn odf_space_count(start: &BytesStart<'_>) -> Result<usize, ReaderError> {
    let count = match attr_local(start, "c")? {
        Some(value) => value.trim().parse::<usize>().unwrap_or(1),
        None => 1,
    };
    Ok(count.min(1000))
}

/// Extract `text:p` paragraphs and `text:h` headings from ODT `content.xml`.
/// `text:s` expands to spaces, annotations/tracked changes/notes are skipped.
fn parse_odf_content(xml: &str) -> Result<Vec<Block>, ReaderError> {
    let mut reader = Reader::from_str(xml);
    {
        let config = reader.config_mut();
        config.allow_dangling_amp = true;
        config.expand_empty_elements = false;
        config.check_end_names = true;
    }
    let mut builder = Builder::default();
    let mut buf = String::new();
    // (level, is_heading); level 0 for paragraphs.
    let mut block: Option<(u8, bool)> = None;
    let mut skip: Option<(String, usize)> = None;
    loop {
        let event = reader
            .read_event()
            .map_err(|error| ReaderError::xml(error.to_string()))?;
        match event {
            Event::Start(start) => {
                if skip.is_some() {
                    if let Some((_, depth)) = skip.as_mut() {
                        *depth += 1;
                    }
                    continue;
                }
                let local = local_name(start.name().0);
                match local {
                    "annotation" | "tracked-changes" | "note" => {
                        skip = Some((local.to_owned(), 1));
                    }
                    "p" => {
                        if block.is_none() {
                            buf.clear();
                            block = Some((0, false));
                        }
                    }
                    "h" => {
                        if block.is_none() {
                            let level = match attr_local(&start, "outline-level")? {
                                Some(value) => {
                                    value.trim().parse::<u8>().ok().unwrap_or(1).clamp(1, 6)
                                }
                                None => 1,
                            };
                            buf.clear();
                            block = Some((level, true));
                        }
                    }
                    "s" => {
                        if block.is_some() {
                            let count = odf_space_count(&start)?;
                            for _ in 0..count {
                                buf.push(' ');
                            }
                        }
                    }
                    "tab" | "line-break" if block.is_some() => buf.push(' '),
                    _ => {}
                }
            }
            Event::Empty(start) => {
                if skip.is_some() {
                    continue;
                }
                match local_name(start.name().0) {
                    "s" => {
                        if block.is_some() {
                            let count = odf_space_count(&start)?;
                            for _ in 0..count {
                                buf.push(' ');
                            }
                        }
                    }
                    "tab" | "line-break" if block.is_some() => buf.push(' '),
                    _ => {}
                }
            }
            Event::End(end) => {
                if skip.is_some() {
                    let closed = match skip.as_mut() {
                        Some((_, depth)) => {
                            *depth = depth.saturating_sub(1);
                            *depth == 0
                        }
                        None => false,
                    };
                    if closed {
                        skip = None;
                    }
                    continue;
                }
                let local = local_name(end.name().0);
                let closes_block = match &block {
                    Some((_, true)) => local == "h",
                    Some((_, false)) => local == "p",
                    None => false,
                };
                if closes_block {
                    if let Some((level, is_heading)) = block.take() {
                        let text = collapse_ws(&buf);
                        buf.clear();
                        if !text.is_empty() {
                            if is_heading {
                                builder.heading(level, &text)?;
                            } else {
                                builder.para(&text)?;
                            }
                        }
                    }
                }
            }
            Event::Text(text) => {
                if skip.is_none() && block.is_some() {
                    buf.push_str(&text.xml10_content());
                }
            }
            Event::CData(data) => {
                if skip.is_none() && block.is_some() {
                    buf.push_str(&data.xml10_content());
                }
            }
            Event::GeneralRef(reference) => {
                if skip.is_none() && block.is_some() {
                    let raw: &str = &reference;
                    match decode_entity(raw) {
                        Some(ch) => buf.push(ch),
                        None => {
                            buf.push('&');
                            buf.push_str(raw);
                            buf.push(';');
                        }
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(builder.blocks)
}

// ---------------------------------------------------------------------------
// EPUB 3 assembly
// ---------------------------------------------------------------------------

struct Chapter {
    /// Label in the navigation document; `None` for continuation chapters.
    nav: Option<String>,
    blocks: Vec<Block>,
}

fn first_heading(blocks: &[Block]) -> Option<String> {
    blocks.iter().find_map(|block| match block {
        Block::Heading(_, text) => Some(text.clone()),
        Block::Para(_) => None,
    })
}

/// Heading levels 1 and 2 start a new chapter; everything else stays in the
/// current chapter.
fn chapterize(blocks: Vec<Block>) -> Vec<(Option<String>, Vec<Block>)> {
    let mut out: Vec<(Option<String>, Vec<Block>)> = Vec::new();
    let mut title: Option<String> = None;
    let mut current: Vec<Block> = Vec::new();
    for block in blocks {
        let starts_chapter = matches!(&block, Block::Heading(level, _) if *level <= 2);
        if starts_chapter {
            if !current.is_empty() {
                out.push((title.take(), std::mem::take(&mut current)));
            }
            if title.is_none() {
                if let Block::Heading(_, text) = &block {
                    title = Some(text.clone());
                }
            }
        }
        current.push(block);
    }
    if !current.is_empty() {
        out.push((title, current));
    }
    out
}

fn split_large_chapter(blocks: Vec<Block>) -> Vec<Vec<Block>> {
    let mut parts: Vec<Vec<Block>> = Vec::new();
    let mut current: Vec<Block> = Vec::new();
    let mut size = 0usize;
    for block in blocks {
        let block_size = block.text().len() + 32;
        if !current.is_empty() && size + block_size > MAX_CHAPTER_BYTES {
            parts.push(std::mem::take(&mut current));
            size = 0;
        }
        size += block_size;
        current.push(block);
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

fn build_epub(doc: Document, source: &[u8], fallback_title: &str) -> Result<Vec<u8>, ReaderError> {
    let Document { meta, blocks } = doc;
    if blocks.is_empty() {
        return Err(unsupported("document contains no readable text"));
    }
    let book_title = clean_label(meta.title.as_deref(), fallback_title);
    let author = meta
        .author
        .map(|author| collapse_ws(&author))
        .filter(|author| !author.is_empty())
        .map(|author| truncate_chars(&author, MAX_TITLE_CHARS));
    let language = valid_language(meta.language.as_deref()).unwrap_or_else(|| "und".to_owned());
    let identifier = {
        let digest = Sha256::digest(source);
        let mut id = String::from("urn:sha256:");
        for byte in digest {
            let _ = write!(id, "{byte:02x}");
        }
        id
    };

    let mut chapters: Vec<Chapter> = Vec::new();
    for (index, (title, blocks)) in chapterize(blocks).into_iter().enumerate() {
        let mut label = title.unwrap_or_default();
        if label.trim().is_empty() {
            label = first_heading(&blocks).unwrap_or_default();
        }
        let mut label = collapse_ws(&label);
        if label.is_empty() {
            label = if index == 0 {
                book_title.clone()
            } else {
                format!("Section {}", index + 1)
            };
        }
        let label = truncate_chars(&label, MAX_TITLE_CHARS);
        for (part_index, part) in split_large_chapter(blocks).into_iter().enumerate() {
            if chapters.len() >= MAX_CHAPTERS {
                return Err(ReaderError::limit(format!("{MAX_CHAPTERS} chapters")));
            }
            let nav = if part_index == 0 {
                Some(label.clone())
            } else {
                None
            };
            chapters.push(Chapter { nav, blocks: part });
        }
    }
    if chapters.is_empty() {
        return Err(unsupported("document contains no readable text"));
    }

    let mut entries: Vec<(String, String, bool)> = Vec::new();
    entries.push((
        "mimetype".to_owned(),
        "application/epub+zip".to_owned(),
        true,
    ));
    entries.push((
        "META-INF/container.xml".to_owned(),
        container_xml().to_owned(),
        false,
    ));
    let mut manifest = String::new();
    let mut spine = String::new();
    let mut nav_items = String::new();
    for (index, chapter) in chapters.iter().enumerate() {
        let href = format!("chapter-{:04}.xhtml", index + 1);
        let id = format!("c{}", index + 1);
        let _ = writeln!(
            manifest,
            "    <item id=\"{id}\" href=\"{href}\" media-type=\"application/xhtml+xml\"/>"
        );
        let _ = writeln!(spine, "    <itemref idref=\"{id}\"/>");
        if let Some(label) = &chapter.nav {
            let _ = writeln!(
                nav_items,
                "<li><a href=\"{href}\">{}</a></li>",
                escape_xml(label)
            );
        }
        let head_title = chapter.nav.as_deref().unwrap_or(&book_title);
        entries.push((
            format!("OEBPS/{href}"),
            chapter_xhtml(head_title, &chapter.blocks, &language),
            false,
        ));
    }
    entries.push((
        "OEBPS/nav.xhtml".to_owned(),
        nav_xhtml(&book_title, &language, &nav_items),
        false,
    ));
    entries.push((
        "OEBPS/content.opf".to_owned(),
        package_opf(
            &identifier,
            &book_title,
            author.as_deref(),
            &language,
            &manifest,
            &spine,
        ),
        false,
    ));

    write_epub(&entries)
}

fn write_epub(entries: &[(String, String, bool)]) -> Result<Vec<u8>, ReaderError> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let mut written = 0usize;
    for (name, data, stored) in entries {
        written = written.saturating_add(data.len());
        if written > MAX_OUTPUT_BYTES {
            return Err(ReaderError::limit(format!(
                "{} MiB output size",
                MAX_OUTPUT_BYTES / (1024 * 1024)
            )));
        }
        let mut options = SimpleFileOptions::default();
        options = if *stored {
            options.compression_method(CompressionMethod::Stored)
        } else {
            options
                .compression_method(CompressionMethod::Deflated)
                .unix_permissions(0o644)
        };
        writer
            .start_file(name.as_str(), options)
            .map_err(|error| ReaderError::io(format!("EPUB could not be written: {error}")))?;
        writer
            .write_all(data.as_bytes())
            .map_err(|error| ReaderError::io(format!("EPUB could not be written: {error}")))?;
    }
    let cursor = writer
        .finish()
        .map_err(|error| ReaderError::io(format!("EPUB could not be written: {error}")))?;
    Ok(cursor.into_inner())
}

fn container_xml() -> &'static str {
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
     <container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">\n\
     \x20 <rootfiles>\n\
     \x20   <rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/>\n\
     \x20 </rootfiles>\n\
     </container>\n"
}

fn chapter_xhtml(title: &str, blocks: &[Block], language: &str) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n\
         <html xmlns=\"http://www.w3.org/1999/xhtml\" xml:lang=\"{language}\" lang=\"{language}\">\n\
         <head>\n<title>{}</title>\n</head>\n<body>",
        escape_xml(title)
    );
    for block in blocks {
        match block {
            Block::Heading(level, text) => {
                let level = (*level).clamp(1, 6);
                let _ = writeln!(out, "<h{level}>{}</h{level}>", escape_xml(text));
            }
            Block::Para(text) => {
                let _ = writeln!(out, "<p>{}</p>", escape_xml(text));
            }
        }
    }
    out.push_str("</body>\n</html>\n");
    out
}

fn nav_xhtml(title: &str, language: &str, items: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n\
         <html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" \
         xml:lang=\"{language}\" lang=\"{language}\">\n\
         <head>\n<title>{}</title>\n</head>\n<body>\n\
         <nav epub:type=\"toc\" id=\"toc\">\n<h1>Contents</h1>\n<ol>\n{items}</ol>\n</nav>\n\
         </body>\n</html>\n",
        escape_xml(title)
    )
}

fn package_opf(
    identifier: &str,
    title: &str,
    author: Option<&str>,
    language: &str,
    manifest: &str,
    spine: &str,
) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = writeln!(
        out,
        "<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"pub-id\" xml:lang=\"{language}\">"
    );
    out.push_str("  <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n");
    let _ = writeln!(
        out,
        "    <dc:identifier id=\"pub-id\">{}</dc:identifier>",
        escape_xml(identifier)
    );
    let _ = writeln!(out, "    <dc:title>{}</dc:title>", escape_xml(title));
    let _ = writeln!(out, "    <dc:language>{language}</dc:language>");
    if let Some(author) = author {
        let _ = writeln!(out, "    <dc:creator>{}</dc:creator>", escape_xml(author));
    }
    out.push_str(
        "    <meta property=\"dcterms:modified\">2000-01-01T00:00:00Z</meta>\n  </metadata>\n  <manifest>\n",
    );
    out.push_str(
        "    <item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n",
    );
    out.push_str(manifest);
    out.push_str("  </manifest>\n  <spine>\n");
    out.push_str(spine);
    out.push_str("  </spine>\n</package>\n");
    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    use crate::epub::EpubBook;

    const OPF: &str = "OEBPS/content.opf";

    fn make_zip(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in entries {
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            writer.start_file(*name, options).unwrap();
            writer.write_all(data.as_bytes()).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    fn zip_entry(epub: &[u8], name: &str) -> String {
        let mut archive = ZipArchive::new(Cursor::new(epub)).unwrap();
        let mut file = archive.by_name(name).unwrap();
        let mut text = String::new();
        file.read_to_string(&mut text).unwrap();
        text
    }

    fn open(epub: Vec<u8>) -> EpubBook {
        EpubBook::open_bytes(epub).expect("generated EPUB must be readable")
    }

    fn toc_labels(book: &EpubBook) -> Vec<String> {
        book.index()
            .toc
            .as_ref()
            .map(|nodes| nodes.iter().map(|node| node.label.clone()).collect())
            .unwrap_or_default()
    }

    fn docx(document: &str, styles: Option<&str>, core: Option<&str>) -> Vec<u8> {
        let mut entries: Vec<(&str, &str)> = vec![("word/document.xml", document)];
        if let Some(styles) = styles {
            entries.push(("word/styles.xml", styles));
        }
        if let Some(core) = core {
            entries.push(("docProps/core.xml", core));
        }
        make_zip(&entries)
    }

    const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

    // --- TXT ---------------------------------------------------------------

    #[test]
    fn txt_paragraphs_unicode_and_title_fallback() {
        let text = "Grüße aus dem Norden.\r\nZweite Zeile.\r\n\r\nZweiter Absatz mit € und ß.\n";
        let epub = convert(Path::new("Mein Text.txt"), text.as_bytes()).unwrap();
        let book = open(epub.clone());
        assert_eq!(book.index().title, "Mein Text");
        assert_eq!(book.index().chapters.len(), 1);
        let labels = toc_labels(&book);
        assert_eq!(labels, vec!["Mein Text".to_owned()]);
        let xhtml = book.chapter(&book.index().chapters[0].path).unwrap().xhtml;
        assert!(xhtml.contains("<p>Grüße aus dem Norden. Zweite Zeile.</p>"));
        assert!(xhtml.contains("<p>Zweiter Absatz mit € und ß.</p>"));

        // mimetype is the first entry, stored and uncompressed.
        let mut archive = ZipArchive::new(Cursor::new(&epub[..])).unwrap();
        let mut first = archive.by_index(0).unwrap();
        assert_eq!(first.compression(), CompressionMethod::Stored);
        let mut mime = String::new();
        first.read_to_string(&mut mime).unwrap();
        assert_eq!(mime, "application/epub+zip");
    }

    #[test]
    fn txt_windows1252_and_utf16_are_decoded() {
        let latin = b"Gr\xfc\xdfe aus K\xf6ln";
        let epub = convert(Path::new("latin.txt"), latin).unwrap();
        let book = open(epub);
        let xhtml = book.chapter(&book.index().chapters[0].path).unwrap().xhtml;
        assert!(xhtml.contains("Grüße aus Köln"));

        let mut utf16 = vec![0xFF, 0xFE];
        for unit in "Hallo Welt".encode_utf16() {
            utf16.extend_from_slice(&unit.to_le_bytes());
        }
        let epub = convert(Path::new("wide.txt"), &utf16).unwrap();
        let book = open(epub);
        let xhtml = book.chapter(&book.index().chapters[0].path).unwrap().xhtml;
        assert!(xhtml.contains("Hallo Welt"));
    }

    // --- Markdown ----------------------------------------------------------

    #[test]
    fn markdown_builds_chapters_toc_and_metadata() {
        let md = "---\ntitle: \"Der Titel\"\nauthor: Erika Muster\n---\n\n\
                  # Alpha\n\nGrüße mit **fett** und [Link](https://example.org) sowie `code`.\n\n\
                  - Punkt eins\n- Punkt zwei\n\n\
                  ## Beta\n\nText unter Beta.\n\n### Unterabschnitt\n\nTiefere Überschrift bleibt im Kapitel.\n";
        let epub = convert(Path::new("buch.md"), md.as_bytes()).unwrap();
        let book = open(epub.clone());
        assert_eq!(book.index().title, "Der Titel");
        assert_eq!(book.index().chapters.len(), 2);
        assert_eq!(
            toc_labels(&book),
            vec!["Alpha".to_owned(), "Beta".to_owned()]
        );

        let opf = zip_entry(&epub, OPF);
        assert!(opf.contains("<dc:creator>Erika Muster</dc:creator>"));
        assert!(opf.contains("<dc:language>und</dc:language>"));
        assert!(opf.contains("properties=\"nav\""));

        let ch1 = book.chapter("OEBPS/chapter-0001.xhtml").unwrap().xhtml;
        assert!(ch1.contains("<h1>Alpha</h1>"));
        assert!(ch1.contains("Grüße mit fett und Link sowie code."));
        assert!(!ch1.contains("example.org"));
        assert!(ch1.contains("<p>• Punkt eins</p>"));

        let ch2 = book.chapter("OEBPS/chapter-0002.xhtml").unwrap().xhtml;
        assert!(ch2.contains("<h2>Beta</h2>"));
        assert!(ch2.contains("<h3>Unterabschnitt</h3>"));
        assert!(ch2.contains("Tiefere Überschrift bleibt im Kapitel."));
    }

    // --- HTML --------------------------------------------------------------

    #[test]
    fn html_parses_headings_entities_and_skips_scripts() {
        let html = "<html><head><title>Seitentitel</title>\
                    <meta name=\"author\" content=\"Autorin\"></head><body>\
                    <h1>Kapitel &amp; eins</h1>\
                    <p>Hello&nbsp;World &#252;ber</p>\
                    <script>var x = \"<p>nope</p>\";</script>\
                    <style>p { color: red; }</style>\
                    <h2>Zweiter Teil</h2>\
                    <p>Text <em>kursiv</em> Ende<br>Neue Zeile\n\
                    </body></html>";
        let epub = convert(Path::new("seite.htm"), html.as_bytes()).unwrap();
        let book = open(epub.clone());
        assert_eq!(book.index().title, "Seitentitel");
        assert_eq!(book.index().chapters.len(), 2);
        assert_eq!(
            toc_labels(&book),
            vec!["Kapitel & eins".to_owned(), "Zweiter Teil".to_owned()]
        );
        let opf = zip_entry(&epub, OPF);
        assert!(opf.contains("<dc:creator>Autorin</dc:creator>"));
        let ch1 = book.chapter("OEBPS/chapter-0001.xhtml").unwrap().xhtml;
        assert!(ch1.contains("<h1>Kapitel &amp; eins</h1>"));
        assert!(ch1.contains("<p>Hello World über</p>"));
        assert!(!ch1.contains("nope"));
        assert!(!ch1.contains("color: red"));
        let ch2 = book.chapter("OEBPS/chapter-0002.xhtml").unwrap().xhtml;
        assert!(ch2.contains("<h2>Zweiter Teil</h2>"));
        assert!(ch2.contains("<p>Text kursiv Ende</p>"));
        assert!(ch2.contains("<p>Neue Zeile</p>"));
    }

    #[test]
    fn html_fragment_without_head_uses_file_stem() {
        let html = "<div>Ein Absatz<p>Noch einer<p>Und Schluss";
        let epub = convert(Path::new("fragment.html"), html.as_bytes()).unwrap();
        let book = open(epub);
        assert_eq!(book.index().title, "fragment");
        assert_eq!(book.index().chapters.len(), 1);
        let xhtml = book.chapter("OEBPS/chapter-0001.xhtml").unwrap().xhtml;
        assert!(xhtml.contains("<p>Ein Absatz</p>"));
        assert!(xhtml.contains("<p>Noch einer</p>"));
        assert!(xhtml.contains("<p>Und Schluss</p>"));
    }

    // --- DOCX --------------------------------------------------------------

    #[test]
    fn docx_headings_styles_and_metadata() {
        let document = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
             <w:document xmlns:w=\"{W_NS}\"><w:body>\
             <w:p><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr><w:r><w:t>Erstes Kapitel</w:t></w:r></w:p>\
             <w:p><w:r><w:t xml:space=\"preserve\">Hallo </w:t></w:r><w:r><w:t>Welt &amp; mehr</w:t></w:r></w:p>\
             <w:p><w:pPr><w:pStyle w:val=\"MyH2\"/></w:pPr><w:r><w:t>Zweites Kapitel</w:t></w:r></w:p>\
             <w:p><w:pPr><w:outlineLvl w:val=\"2\"/></w:pPr><w:r><w:t>Unterabschnitt</w:t></w:r></w:p>\
             <w:p><w:r><w:t>Absatz</w:t><w:tab/><w:t>mit Tab</w:t></w:r></w:p>\
             </w:body></w:document>"
        );
        let styles = format!(
            "<w:styles xmlns:w=\"{W_NS}\">\
             <w:style w:type=\"paragraph\" w:styleId=\"MyH2\"><w:name w:val=\"heading 2\"/></w:style>\
             <w:style w:type=\"paragraph\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style>\
             </w:styles>"
        );
        let core = "<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" \
                    xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\
                    <dc:title>Dokument Titel</dc:title><dc:creator>Erika</dc:creator>\
                    <dc:language>de-DE</dc:language></cp:coreProperties>";
        let bytes = docx(&document, Some(&styles), Some(core));
        let epub = convert(Path::new("bericht.docx"), &bytes).unwrap();
        let book = open(epub.clone());
        assert_eq!(book.index().title, "Dokument Titel");
        assert_eq!(book.index().chapters.len(), 2);
        assert_eq!(
            toc_labels(&book),
            vec!["Erstes Kapitel".to_owned(), "Zweites Kapitel".to_owned()]
        );
        let opf = zip_entry(&epub, OPF);
        assert!(opf.contains("<dc:creator>Erika</dc:creator>"));
        assert!(opf.contains("<dc:language>de-de</dc:language>"));
        let ch1 = book.chapter("OEBPS/chapter-0001.xhtml").unwrap().xhtml;
        assert!(ch1.contains("<h1>Erstes Kapitel</h1>"));
        assert!(ch1.contains("<p>Hallo Welt &amp; mehr</p>"));
        let ch2 = book.chapter("OEBPS/chapter-0002.xhtml").unwrap().xhtml;
        assert!(ch2.contains("<h2>Zweites Kapitel</h2>"));
        assert!(ch2.contains("<h3>Unterabschnitt</h3>"));
        assert!(ch2.contains("<p>Absatz mit Tab</p>"));
    }

    // --- ODT ---------------------------------------------------------------

    #[test]
    fn odt_headings_metadata_and_annotation() {
        let content = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
            <office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
            xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\"><office:body><office:text>\
            <text:h text:outline-level=\"1\">Kapitel Eins</text:h>\
            <text:p>Eins<text:s text:c=\"2\"/>zwei <text:span>drei</text:span>\
            <text:note text:note-class=\"footnote\"><text:note-citation>1</text:note-citation>\
            <text:note-body><text:p>Fussnote</text:p></text:note-body></text:note></text:p>\
            <text:h text:outline-level=\"2\">Kapitel Zwei</text:h>\
            <text:p>Ende &amp; Schluss</text:p>\
            </office:text></office:body></office:document-content>";
        let meta = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
            <office:document-meta xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
            xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
            xmlns:meta=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\"><office:meta>\
            <dc:title>ODT Titel</dc:title><meta:initial-creator>Otto</meta:initial-creator>\
            <dc:language>de</dc:language></office:meta></office:document-meta>";
        let bytes = make_zip(&[("content.xml", content), ("meta.xml", meta)]);
        let epub = convert(Path::new("text.odt"), &bytes).unwrap();
        let book = open(epub.clone());
        assert_eq!(book.index().title, "ODT Titel");
        assert_eq!(book.index().chapters.len(), 2);
        assert_eq!(
            toc_labels(&book),
            vec!["Kapitel Eins".to_owned(), "Kapitel Zwei".to_owned()]
        );
        let opf = zip_entry(&epub, OPF);
        assert!(opf.contains("<dc:creator>Otto</dc:creator>"));
        assert!(opf.contains("<dc:language>de</dc:language>"));
        let ch1 = book.chapter("OEBPS/chapter-0001.xhtml").unwrap().xhtml;
        assert!(ch1.contains("<h1>Kapitel Eins</h1>"));
        assert!(ch1.contains("<p>Eins zwei drei</p>"));
        assert!(!ch1.contains("Fussnote"));
        let ch2 = book.chapter("OEBPS/chapter-0002.xhtml").unwrap().xhtml;
        assert!(ch2.contains("<h2>Kapitel Zwei</h2>"));
        assert!(ch2.contains("<p>Ende &amp; Schluss</p>"));
    }

    // --- PDF ---------------------------------------------------------------

    fn minimal_pdf(text: &str) -> Vec<u8> {
        let content = format!("BT /F1 12 Tf 72 720 Td ({text}) Tj ET");
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
             /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>"
                .to_owned(),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
            format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len()
            ),
        ];
        let mut pdf = String::from("%PDF-1.4\n");
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            let _ = writeln!(pdf, "{} 0 obj\n{object}\nendobj", index + 1);
        }
        let xref = pdf.len();
        pdf.push_str("xref\n0 6\n0000000000 65535 f \n");
        for offset in &offsets {
            let _ = writeln!(pdf, "{offset:010} 00000 n ");
        }
        let _ = writeln!(
            pdf,
            "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF"
        );
        pdf.into_bytes()
    }

    #[test]
    fn pdf_text_is_extracted_into_epub() {
        let bytes = minimal_pdf("Hello PDF world");
        let epub = convert(Path::new("bericht.pdf"), &bytes).unwrap();
        let book = open(epub);
        assert_eq!(book.index().title, "bericht");
        assert_eq!(book.index().chapters.len(), 1);
        let xhtml = book.chapter("OEBPS/chapter-0001.xhtml").unwrap().xhtml;
        assert!(xhtml.contains("Hello PDF"), "extracted: {xhtml}");
        assert!(xhtml.contains("world"));
    }

    #[test]
    fn pdf_signature_is_sniffed_without_extension() {
        let bytes = minimal_pdf("Sniffed");
        let epub = convert(Path::new("download"), &bytes).unwrap();
        let book = open(epub);
        assert_eq!(book.index().title, "download");
        let xhtml = book.chapter("OEBPS/chapter-0001.xhtml").unwrap().xhtml;
        assert!(xhtml.contains("Sniffed"));
    }

    // --- Errors and bounds -------------------------------------------------

    #[test]
    fn rejects_empty_and_unreadable_sources() {
        assert_eq!(
            convert(Path::new("a.txt"), b"").unwrap_err().kind,
            ErrorKind::Io
        );
        assert_eq!(
            convert(Path::new("a.md"), b"  \n\n \t ").unwrap_err().kind,
            ErrorKind::Io
        );
        assert_eq!(
            convert(Path::new("a.html"), b"<html><script>x()</script></html>")
                .unwrap_err()
                .kind,
            ErrorKind::Io
        );
        assert_eq!(
            convert(Path::new("a.bin"), b"plain bytes")
                .unwrap_err()
                .kind,
            ErrorKind::Io
        );
        assert_eq!(
            convert(Path::new("a.pdf"), b"%PDF-1.4 not really a pdf")
                .unwrap_err()
                .kind,
            ErrorKind::Io
        );
        assert_eq!(
            convert(Path::new("a.docx"), b"not a zip").unwrap_err().kind,
            ErrorKind::InvalidArchive
        );
        let zip_without_document = make_zip(&[("word/styles.xml", "<w:styles/>")]);
        assert_eq!(
            convert(Path::new("a.docx"), &zip_without_document)
                .unwrap_err()
                .kind,
            ErrorKind::InvalidArchive
        );
        let zip_without_content = make_zip(&[("mimetype", "x")]);
        assert_eq!(
            convert(Path::new("a.odt"), &zip_without_content)
                .unwrap_err()
                .kind,
            ErrorKind::InvalidArchive
        );
        let broken_xml = docx(
            "<w:document><w:body><w:p></w:body></w:p></w:document>",
            None,
            None,
        );
        assert_eq!(
            convert(Path::new("a.docx"), &broken_xml).unwrap_err().kind,
            ErrorKind::Xml
        );
    }

    #[test]
    fn oversized_chapters_are_split_and_toc_lists_first_part() {
        let mut md = String::from("# Großes Kapitel\n\n");
        md.push_str(&"wort ".repeat(120_000));
        let epub = convert(Path::new("gross.md"), md.as_bytes()).unwrap();
        let book = open(epub);
        assert_eq!(book.index().title, "gross");
        assert!(book.index().chapters.len() >= 2);
        assert_eq!(toc_labels(&book), vec!["Großes Kapitel".to_owned()]);
        assert!(book.index().chapters[1]
            .path
            .ends_with("chapter-0002.xhtml"));
        let ch2 = book.chapter(&book.index().chapters[1].path).unwrap().xhtml;
        assert!(ch2.contains("wort"));
    }

    #[test]
    fn too_many_chapters_is_a_limit_error() {
        let mut md = String::new();
        for index in 0..=MAX_CHAPTERS {
            let _ = writeln!(md, "# Kapitel {index}");
        }
        let error = convert(Path::new("viele.md"), md.as_bytes()).unwrap_err();
        assert_eq!(error.kind, ErrorKind::LimitExceeded);
    }

    #[test]
    fn escape_xml_and_language_helpers() {
        assert_eq!(
            escape_xml("a & b < c > \"d\" 'e'\u{0007}"),
            "a &amp; b &lt; c &gt; &quot;d&quot; &apos;e&apos;"
        );
        assert_eq!(valid_language(Some("de_DE")), Some("de-de".to_owned()));
        assert_eq!(valid_language(Some("en")), Some("en".to_owned()));
        assert_eq!(valid_language(Some("not a lang")), None);
        assert_eq!(valid_language(None), None);
    }

    #[test]
    fn markdown_inline_stripping_and_headings() {
        assert_eq!(
            strip_md_inline("**fett** und _kursiv_ und `code` und [Text](http://x)"),
            "fett und _kursiv_ und code und Text"
        );
        assert_eq!(strip_md_inline("![Alt](bild.png)"), "Alt");
        assert_eq!(atx_heading("## Titel ##"), Some((2, "Titel")));
        assert_eq!(atx_heading("#kein"), None);
        assert_eq!(atx_heading("####### zu tief"), None);
        assert_eq!(list_item("- Punkt"), Some(("\u{2022}".to_owned(), "Punkt")));
        assert_eq!(list_item("3. Dritter"), Some(("3.".to_owned(), "Dritter")));
        assert_eq!(list_item("kein Punkt"), None);
        assert!(is_horizontal_rule("---"));
        assert!(!is_horizontal_rule("--"));
    }
}
