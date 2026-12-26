//! Surgical XML edits (OPF metadata, TOC labels) and the archive rebuild used
//! by `edition::rewrite`.
//!
//! Patches work on byte offsets of the decoded document and only replace the
//! spans that actually change, so all other markup, attributes and formatting
//! stay as they were. When a document cannot be walked the patch returns
//! `None` and the caller keeps the original entry.

use std::collections::HashMap;
use std::io::{Cursor, Write};

use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::archive::{safe_entry_path, ArchiveView};
use super::limits::Limits;
use super::xml::{decode_attr_entities, local_name};
use crate::model::{resolve_href, ErrorKind, Href, ReaderError};

const DC_NAMESPACE: &str = "http://purl.org/dc/elements/1.1/";

// ---------------------------------------------------------------------------
// Shared event walking
// ---------------------------------------------------------------------------

enum Tag {
    Start {
        local: String,
        attrs: Vec<(String, String)>,
    },
    Empty {
        qname: String,
        local: String,
        attrs: Vec<(String, String)>,
    },
    End {
        local: String,
    },
    Other,
    Eof,
}

fn configure(reader: &mut Reader<&[u8]>) {
    let config = reader.config_mut();
    // Tolerate bare ampersands like the indexing parser does.
    config.allow_dangling_amp = true;
    config.expand_empty_elements = false;
    config.check_end_names = false;
}

fn owned_start(start: &BytesStart<'_>) -> (String, String, Vec<(String, String)>) {
    let qname = start.name().0.to_owned();
    let local = local_name(&qname).to_owned();
    let attrs = start
        .attributes()
        .flatten()
        .map(|attribute| {
            (
                attribute.key.0.to_owned(),
                decode_attr_entities(attribute.value.as_ref()),
            )
        })
        .collect();
    (qname, local, attrs)
}

fn classify(event: &Event<'_>) -> Tag {
    match event {
        Event::Start(start) => {
            let (_, local, attrs) = owned_start(start);
            Tag::Start { local, attrs }
        }
        Event::Empty(start) => {
            let (qname, local, attrs) = owned_start(start);
            Tag::Empty {
                qname,
                local,
                attrs,
            }
        }
        Event::End(end) => {
            let qname = end.name().0.to_owned();
            Tag::End {
                local: local_name(&qname).to_owned(),
            }
        }
        Event::Eof => Tag::Eof,
        _ => Tag::Other,
    }
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// Escape text for XML content (quotes are escaped too so the same helper is
/// safe for attribute-free element bodies and generated attributes).
fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            ch if ch == '\t'
                || ch == '\n'
                || ch == '\r'
                || (ch >= ' ' && ch != '\u{FFFE}' && ch != '\u{FFFF}') =>
            {
                out.push(ch);
            }
            _ => {}
        }
    }
    out
}

/// Apply `(start, end, replacement)` byte-range edits to `xml`. Ranges must
/// not overlap; a zero-width range is an insertion.
fn apply_replacements(xml: &str, mut replacements: Vec<(usize, usize, String)>) -> Option<String> {
    replacements.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    let mut out = xml.to_owned();
    let mut previous_start = usize::MAX;
    for (start, end, text) in replacements {
        if start > end
            || end > previous_start
            || end > out.len()
            || !out.is_char_boundary(start)
            || !out.is_char_boundary(end)
        {
            return None;
        }
        out.replace_range(start..end, &text);
        previous_start = start;
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// OPF metadata
// ---------------------------------------------------------------------------

fn dc_element(local: &str, value: &str) -> String {
    format!(
        "<dc:{local} xmlns:dc=\"{DC_NAMESPACE}\">{}</dc:{local}>",
        escape_text(value)
    )
}

/// Set `dc:title`, `dc:creator` and `dc:description` in an OPF package.
/// `None` means "leave as is"; `Some("")` for author/description clears the
/// value. Existing elements keep their attributes and only their text is
/// replaced; missing elements are inserted into `<metadata>`.
pub(crate) fn patch_opf(
    xml: &str,
    title: Option<&str>,
    author: Option<&str>,
    description: Option<&str>,
) -> Option<String> {
    let values = [title, author, description];
    if values.iter().all(Option::is_none) {
        return None;
    }
    let locals = ["title", "creator", "description"];
    let mut reader = Reader::from_str(xml);
    configure(&mut reader);
    let mut depth = 0usize;
    let mut metadata_depth: Option<usize> = None;
    let mut metadata_close: Option<usize> = None;
    // Self-closing `<metadata/>`: (tag start, tag end, qualified name).
    let mut metadata_empty: Option<(usize, usize, String)> = None;
    // Open metadata value elements: (local name, depth, content start).
    let mut open: Vec<(String, usize, usize)> = Vec::new();
    let mut replacements: Vec<(usize, usize, String)> = Vec::new();
    let mut replaced = [false; 3];
    let mut changed = false;

    loop {
        let before = reader.buffer_position() as usize;
        let event = match reader.read_event() {
            Ok(event) => event,
            Err(_) => return None,
        };
        let tag = classify(&event);
        drop(event);
        let after = reader.buffer_position() as usize;
        match tag {
            Tag::Start { local, .. } => {
                depth += 1;
                if local == "metadata" && metadata_depth.is_none() {
                    metadata_depth = Some(depth);
                } else if metadata_depth.is_some() && !open.iter().any(|(l, _, _)| *l == local) {
                    if let Some(slot) = locals.iter().position(|name| *name == local) {
                        if !replaced[slot] && values[slot].is_some() {
                            open.push((local, depth, after));
                        }
                    }
                }
            }
            Tag::Empty {
                qname,
                local,
                attrs: _,
            } => {
                if local == "metadata" && metadata_depth.is_none() {
                    metadata_empty = Some((before, after, qname));
                } else if metadata_depth.is_some() {
                    if let Some(slot) = locals.iter().position(|name| *name == local) {
                        if !replaced[slot] {
                            if let Some(value) = values[slot] {
                                replacements.push((before, after, dc_element(&local, value)));
                                replaced[slot] = true;
                                changed = true;
                            }
                        }
                    }
                }
            }
            Tag::End { local } => {
                if local == "metadata" && metadata_depth == Some(depth) {
                    metadata_close = Some(before);
                    metadata_depth = None;
                } else if let Some((open_local, open_depth, content_start)) = open.last().cloned() {
                    if open_depth == depth && open_local == local {
                        open.pop();
                        if let Some(slot) = locals.iter().position(|name| *name == local) {
                            if !replaced[slot] {
                                if let Some(value) = values[slot] {
                                    replacements.push((content_start, before, escape_text(value)));
                                    replaced[slot] = true;
                                    changed = true;
                                }
                            }
                        }
                    }
                }
                depth = depth.saturating_sub(1);
            }
            Tag::Other => {}
            Tag::Eof => break,
        }
    }

    let mut insertions = String::new();
    for (slot, local) in locals.iter().enumerate() {
        if let Some(value) = values[slot] {
            if !replaced[slot] {
                insertions.push_str(&dc_element(local, value));
            }
        }
    }
    if !insertions.is_empty() {
        if let Some((start, end, qname)) = metadata_empty {
            let tag = xml.get(start..end)?.trim_end();
            let open_tag = tag.strip_suffix("/>")?.trim_end();
            replacements.push((start, end, format!("{open_tag}>{insertions}</{qname}>")));
            changed = true;
        } else if let Some(position) = metadata_close {
            replacements.push((position, position, insertions));
            changed = true;
        }
    }

    if !changed {
        return None;
    }
    apply_replacements(xml, replacements)
}

// ---------------------------------------------------------------------------
// TOC labels
// ---------------------------------------------------------------------------

fn is_toc_nav(attrs: &[(String, String)]) -> bool {
    let epub_toc = attrs.iter().any(|(key, value)| {
        let (prefix, local) = match key.rsplit_once(':') {
            Some((prefix, local)) => (Some(prefix), local),
            None => (None, key.as_str()),
        };
        local == "type"
            && prefix.is_some_and(|prefix| prefix.eq_ignore_ascii_case("epub"))
            && value.split_whitespace().any(|token| token == "toc")
    });
    epub_toc
        || attr(attrs, "role").is_some_and(|value| {
            value
                .split_whitespace()
                .any(|token| token.eq_ignore_ascii_case("doc-toc"))
        })
}

/// Candidate labels in document order: (chapter path, content start, content
/// end, has visible text).
type LabelCandidate = (String, usize, usize, bool);

fn pick_label_replacements(
    xml: &str,
    candidates: Vec<LabelCandidate>,
    edits: &[(String, String)],
) -> Option<String> {
    let wanted: HashMap<&str, &str> = edits
        .iter()
        .map(|(path, label)| (path.as_str(), label.as_str()))
        .collect();
    let mut applied: Vec<String> = Vec::new();
    let mut replacements = Vec::new();
    for (path, start, end, non_empty) in candidates {
        if !non_empty || applied.iter().any(|done| done == &path) {
            continue;
        }
        let Some(label) = wanted.get(path.as_str()).map(|label| label.trim()) else {
            continue;
        };
        if label.is_empty() {
            continue;
        }
        replacements.push((start, end, escape_text(label)));
        applied.push(path);
    }
    if replacements.is_empty() {
        None
    } else {
        apply_replacements(xml, replacements)
    }
}

/// Rename anchor labels in an EPUB 3 navigation document. Only the first
/// non-empty anchor per edited chapter path is changed; other anchors,
/// nested lists and the rest of the document stay untouched.
pub(crate) fn patch_nav_labels(
    xml: &str,
    doc_path: &str,
    edits: &[(String, String)],
) -> Option<String> {
    if edits.is_empty() {
        return None;
    }
    let mut reader = Reader::from_str(xml);
    configure(&mut reader);
    let mut depth = 0usize;
    let mut nav_depth: Option<usize> = None;
    // (depth, content start, href)
    let mut anchor: Option<(usize, usize, Option<String>)> = None;
    let mut candidates: Vec<LabelCandidate> = Vec::new();
    loop {
        let before = reader.buffer_position() as usize;
        let event = match reader.read_event() {
            Ok(event) => event,
            Err(_) => return None,
        };
        let tag = classify(&event);
        drop(event);
        let after = reader.buffer_position() as usize;
        match tag {
            Tag::Start { local, attrs, .. } => {
                depth += 1;
                if local == "nav" && nav_depth.is_none() && is_toc_nav(&attrs) {
                    nav_depth = Some(depth);
                } else if nav_depth.is_some() && local == "a" && anchor.is_none() {
                    anchor = Some((depth, after, attr(&attrs, "href").map(str::to_owned)));
                }
            }
            Tag::End { local } => {
                if local == "a" {
                    if let Some((anchor_depth, content_start, href)) = anchor.take() {
                        if anchor_depth == depth && nav_depth.is_some() {
                            if let Some(href) = href {
                                if let Href::Internal(target) = resolve_href(doc_path, &href) {
                                    let non_empty = xml
                                        .get(content_start..before)
                                        .is_some_and(|inner| !inner.trim().is_empty());
                                    candidates.push((
                                        target.path,
                                        content_start,
                                        before,
                                        non_empty,
                                    ));
                                }
                            }
                        }
                    }
                }
                if nav_depth == Some(depth) && local == "nav" {
                    nav_depth = None;
                }
                depth = depth.saturating_sub(1);
            }
            Tag::Empty { .. } | Tag::Other => {}
            Tag::Eof => break,
        }
    }
    pick_label_replacements(xml, candidates, edits)
}

struct NavPoint {
    sequence: usize,
    text: Option<(usize, usize)>,
    src: Option<String>,
}

/// Rename `<navLabel><text>` entries in an EPUB 2 NCX document. Only the
/// first non-empty navPoint per edited chapter path is changed.
pub(crate) fn patch_ncx_labels(
    xml: &str,
    doc_path: &str,
    edits: &[(String, String)],
) -> Option<String> {
    if edits.is_empty() {
        return None;
    }
    let mut reader = Reader::from_str(xml);
    configure(&mut reader);
    let mut depth = 0usize;
    let mut next_sequence = 0usize;
    let mut points: Vec<NavPoint> = Vec::new();
    let mut label_depth: Option<usize> = None;
    // (depth, content start) of an open `<text>` inside the current navLabel.
    let mut text_start: Option<(usize, usize)> = None;
    // (sequence, path, start, end, non-empty)
    let mut found: Vec<(usize, LabelCandidate)> = Vec::new();
    loop {
        let before = reader.buffer_position() as usize;
        let event = match reader.read_event() {
            Ok(event) => event,
            Err(_) => return None,
        };
        let tag = classify(&event);
        drop(event);
        let after = reader.buffer_position() as usize;
        match tag {
            Tag::Start { local, attrs, .. } => {
                depth += 1;
                match local.as_str() {
                    "navPoint" => {
                        points.push(NavPoint {
                            sequence: next_sequence,
                            text: None,
                            src: None,
                        });
                        next_sequence += 1;
                    }
                    "navLabel" if !points.is_empty() => label_depth = Some(depth),
                    "text" if label_depth.is_some() && !points.is_empty() => {
                        text_start = Some((depth, after));
                    }
                    "content" => {
                        if let Some(point) = points.last_mut() {
                            point.src = attr(&attrs, "src").map(str::to_owned);
                        }
                    }
                    _ => {}
                }
            }
            Tag::Empty { local, attrs, .. } => {
                if local == "content" {
                    if let Some(point) = points.last_mut() {
                        point.src = attr(&attrs, "src").map(str::to_owned);
                    }
                }
            }
            Tag::End { local } => {
                match local.as_str() {
                    "text" => {
                        if let Some((start_depth, content_start)) = text_start.take() {
                            if start_depth == depth {
                                if let Some(point) = points.last_mut() {
                                    if point.text.is_none() {
                                        point.text = Some((content_start, before));
                                    }
                                }
                            }
                        }
                    }
                    "navLabel" if label_depth == Some(depth) => label_depth = None,
                    "navPoint" => {
                        if let Some(point) = points.pop() {
                            if let (Some(src), Some((start, end))) = (point.src, point.text) {
                                if let Href::Internal(target) = resolve_href(doc_path, &src) {
                                    let non_empty = xml
                                        .get(start..end)
                                        .is_some_and(|inner| !inner.trim().is_empty());
                                    found.push((
                                        point.sequence,
                                        (target.path, start, end, non_empty),
                                    ));
                                }
                            }
                        }
                    }
                    _ => {}
                }
                depth = depth.saturating_sub(1);
            }
            Tag::Other => {}
            Tag::Eof => break,
        }
    }
    found.sort_by_key(|(sequence, _)| *sequence);
    let candidates = found.into_iter().map(|(_, candidate)| candidate).collect();
    pick_label_replacements(xml, candidates, edits)
}

// ---------------------------------------------------------------------------
// Archive rebuild
// ---------------------------------------------------------------------------

fn zip_error(error: zip::result::ZipError) -> ReaderError {
    ReaderError::new(ErrorKind::InvalidArchive).with_param("detail", error.to_string())
}

/// Copy the archive entry by entry, replacing entries whose normalized path
/// is in `replacements` (normalized path -> new bytes). All other entries are
/// raw-copied so their compressed data, metadata and order are preserved
/// (including the uncompressed `mimetype` entry first).
pub(crate) fn rebuild_zip(
    bytes: &[u8],
    replacements: &HashMap<String, Vec<u8>>,
) -> Result<Vec<u8>, ReaderError> {
    // Enforces the entry-count, encryption and EOCD consistency checks.
    let _ = ArchiveView::open(bytes, Limits::default())?;
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(zip_error)?;
    let comment = archive.comment().to_vec();
    let mut out = Cursor::new(Vec::with_capacity(bytes.len() + 64 * 1024));
    {
        let mut writer = ZipWriter::new(&mut out);
        if !comment.is_empty() {
            writer
                .set_raw_comment(comment.into_boxed_slice())
                .map_err(zip_error)?;
        }
        for index in 0..archive.len() {
            let file = archive.by_index_raw(index).map_err(zip_error)?;
            if file.encrypted() {
                return Err(ReaderError::new(ErrorKind::UnsupportedDrm));
            }
            let decoded_name = file.name().ok().map(|name| name.into_owned());
            let path = decoded_name.as_deref().and_then(safe_entry_path);
            let replacement = path.as_deref().and_then(|path| replacements.get(path));
            match (replacement, decoded_name) {
                (Some(data), Some(name)) if !file.is_dir() => {
                    let modified = file.last_modified().unwrap_or_default();
                    drop(file);
                    let options = SimpleFileOptions::default()
                        .compression_method(CompressionMethod::Deflated)
                        .last_modified_time(modified);
                    writer.start_file(name, options).map_err(zip_error)?;
                    writer
                        .write_all(data)
                        .map_err(|error| ReaderError::io(error.to_string()))?;
                }
                _ => {
                    writer.raw_copy_file(file).map_err(zip_error)?;
                }
            }
        }
        writer.finish().map_err(zip_error)?;
    }
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opf_patch_replaces_only_text_and_keeps_attributes() {
        let xml = r#"<package><metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
  <dc:title id="t">Old &amp; Title</dc:title>
  <dc:creator opf:role="aut">A</dc:creator>
</metadata><manifest/></package>"#;
        let out = patch_opf(xml, Some("New & Title"), Some("B"), Some("Desc")).expect("patched");
        assert!(out.contains(r#"<dc:title id="t">New &amp; Title</dc:title>"#));
        assert!(out.contains(r#"<dc:creator opf:role="aut">B</dc:creator>"#));
        assert!(out.contains(
            r#"<dc:description xmlns:dc="http://purl.org/dc/elements/1.1/">Desc</dc:description></metadata>"#
        ));
        assert!(out.contains("<manifest/>"));
    }

    #[test]
    fn opf_patch_handles_empty_elements_and_self_closing_metadata() {
        let xml = r#"<package><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title/><dc:creator>Old</dc:creator></metadata></package>"#;
        let out = patch_opf(xml, Some("T"), Some(""), None).expect("patched");
        assert!(
            out.contains(r#"<dc:title xmlns:dc="http://purl.org/dc/elements/1.1/">T</dc:title>"#)
        );
        assert!(out.contains("<dc:creator></dc:creator>"));

        let empty =
            r#"<package><metadata xmlns:dc="http://purl.org/dc/elements/1.1/" /></package>"#;
        let out = patch_opf(empty, None, Some("Writer"), None).expect("patched");
        assert!(out.contains(
            r#"<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:creator xmlns:dc="http://purl.org/dc/elements/1.1/">Writer</dc:creator></metadata></package>"#
        ));

        assert!(patch_opf(xml, None, None, None).is_none());
    }

    #[test]
    fn nav_patch_renames_only_first_toc_anchor() {
        let xml = r#"<html xmlns:epub="http://www.idpf.org/2007/ops"><body>
<nav epub:type="landmarks"><ol><li><a href="ch1.xhtml">Start</a></li></ol></nav>
<nav epub:type="toc"><ol>
<li><a href="ch1.xhtml">Old One</a></li>
<li><a href="ch1.xhtml#s1">Section</a></li>
<li><a href="ch2.xhtml">Old Two</a></li>
</ol></nav></body></html>"#;
        let edits = vec![("OEBPS/ch1.xhtml".to_owned(), "New & One".to_owned())];
        let out = patch_nav_labels(xml, "OEBPS/nav.xhtml", &edits).expect("patched");
        assert!(out.contains(
            r#"<nav epub:type="landmarks"><ol><li><a href="ch1.xhtml">Start</a></li></ol></nav>"#
        ));
        assert!(out.contains(r#"<li><a href="ch1.xhtml">New &amp; One</a></li>"#));
        assert!(out.contains(r#"<li><a href="ch1.xhtml#s1">Section</a></li>"#));
        assert!(out.contains(r#"<a href="ch2.xhtml">Old Two</a>"#));
    }

    #[test]
    fn ncx_patch_renames_matching_nested_nav_points() {
        let xml = r#"<ncx><navMap>
<navPoint id="p1"><navLabel><text>Old One</text></navLabel><content src="ch1.xhtml"/>
  <navPoint id="p1a"><navLabel><text>Sub</text></navLabel><content src="ch1.xhtml#s1"/></navPoint>
</navPoint>
<navPoint id="p2"><navLabel><text>Old Two</text></navLabel><content src="ch2.xhtml"/></navPoint>
</navMap></ncx>"#;
        let edits = vec![
            ("OEBPS/ch1.xhtml".to_owned(), "New One".to_owned()),
            ("OEBPS/ch2.xhtml".to_owned(), "New Two".to_owned()),
        ];
        let out = patch_ncx_labels(xml, "OEBPS/toc.ncx", &edits).expect("patched");
        assert!(out.contains("<text>New One</text></navLabel><content src=\"ch1.xhtml\"/>"));
        assert!(out.contains("<text>Sub</text></navLabel><content src=\"ch1.xhtml#s1\"/>"));
        assert!(out.contains("<text>New Two</text>"));
        assert!(!out.contains("Old One"));
        assert!(!out.contains("Old Two"));
    }
}
