//! Metadata and plain-text chapter editing for an indexed EPUB.
//!
//! [`inspect`] returns author, description, a small JPEG/PNG cover thumbnail
//! and every spine chapter as plain text (parsed with the reader's XHTML
//! parser). [`rewrite`] stores title, author, description and changed
//! plain-text chapters back into the EPUB: only the OPF package, the TOC
//! document's labels and the changed chapter entries are rewritten; unchanged
//! chapters and all other resources are copied from the source archive
//! unchanged.

use std::collections::HashMap;
use std::io::Cursor;

use crate::epub::{self, EpubBook};
use crate::library::{ChapterEdit, Draft, Entry};
use crate::model::{ErrorKind, ReaderError};
use crate::reader::{parse_chapter, parse_chapter_with_spans, Block};

mod preserve;

/// Longest side of the generated cover thumbnail in pixels.
const THUMBNAIL_MAX_SIDE: u32 = 240;
/// Covers above these bounds are not decoded (same guard as chapter images).
const MAX_COVER_SIDE: u32 = 4096;
const MAX_COVER_PIXELS: u64 = 8_000_000;

type Inspection = (String, String, Option<Vec<u8>>, Vec<ChapterEdit>);

/// Read author, description, a cover thumbnail and the spine chapters as plain text.
pub fn inspect(book: &EpubBook, bytes: &[u8]) -> Result<Inspection, ReaderError> {
    let package = epub::read_package(bytes)?;
    let thumbnail = cover_thumbnail(book, package.cover_path.as_deref());
    let mut chapters = Vec::with_capacity(book.index().chapters.len());
    let mut archive = book.archive()?;
    for (index, chapter_ref) in book.index().chapters.iter().enumerate() {
        let source = archive.chapter(&chapter_ref.path)?;
        chapters.push(editable_chapter(
            book,
            index,
            &source,
            &parse_chapter(&source).blocks,
        ));
    }
    Ok((package.author, package.description, thumbnail, chapters))
}

pub(crate) fn editable_chapter(
    book: &EpubBook,
    index: usize,
    source: &crate::model::ChapterSource,
    blocks: &[Block],
) -> ChapterEdit {
    let title = book.index().chapters[index]
        .title
        .clone()
        .or_else(|| chapter_title(&source.xhtml).map(|(_, title)| title))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("Chapter {}", index + 1));
    ChapterEdit {
        title,
        text: plain_text(blocks),
    }
}

/// Save `draft` into the EPUB bytes. Returns the original bytes untouched
/// when nothing changed.
pub fn rewrite(bytes: Vec<u8>, draft: &Draft) -> Result<Vec<u8>, ReaderError> {
    let book = EpubBook::open_bytes(bytes)?;
    if book.index().chapters.len() != draft.chapters.len() {
        return Err(ReaderError::new(ErrorKind::MissingSpine));
    }
    rewrite_parts(&book, Some(&draft.entry), draft.chapters.iter().enumerate())
}

pub(crate) fn rewrite_parts<'a>(
    book: &EpubBook,
    metadata: Option<&Entry>,
    edits: impl IntoIterator<Item = (usize, &'a ChapterEdit)>,
) -> Result<Vec<u8>, ReaderError> {
    let bytes = book.bytes();
    let package = epub::read_package(bytes)?;
    let mut replacements: HashMap<String, Vec<u8>> = HashMap::new();

    if let Some(entry) = metadata {
        let title = collapse(&entry.title);
        let author = collapse(&entry.author);
        let description = collapse(&entry.description);
        let title_edit =
            (!title.is_empty() && title != collapse(&package.title)).then_some(title.as_str());
        let author_edit = (author != package.author).then_some(author.as_str());
        let description_edit = (description != package.description).then_some(description.as_str());
        if title_edit.is_some() || author_edit.is_some() || description_edit.is_some() {
            let opf_xml = epub::decode_text(&book.resource(&package.opf_path)?.data);
            if let Some(patched) =
                epub::patch_opf(&opf_xml, title_edit, author_edit, description_edit)
            {
                replacements.insert(package.opf_path.clone(), patched.into_bytes());
            }
        }
    }
    let mut toc_edits: Vec<(String, String)> = Vec::new();
    let mut archive = book.archive()?;
    for (index, edit) in edits {
        let chapter_ref = book
            .index()
            .chapters
            .get(index)
            .ok_or_else(|| ReaderError::new(ErrorKind::MissingSpine))?;
        let draft_title = collapse(&edit.title);
        let new_title = if draft_title.is_empty() {
            chapter_ref.title.clone().unwrap_or_default()
        } else {
            draft_title
        };
        let source = archive.chapter(&chapter_ref.path)?;
        let fallback = if chapter_ref.title.is_none() {
            chapter_title(&source.xhtml)
        } else {
            None
        };
        let old_label = chapter_ref
            .title
            .clone()
            .or_else(|| fallback.as_ref().map(|(_, s)| s.clone()))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Chapter {}", index + 1));
        let title_changed = !new_title.is_empty() && new_title != old_label;
        if title_changed && chapter_ref.title.is_some() {
            toc_edits.push((chapter_ref.path.clone(), new_title.clone()));
        }
        let update_head_title = title_changed && chapter_ref.title.is_none();
        let (parsed, spans) = parse_chapter_with_spans(&source);
        let current = plain_text(&parsed.blocks);
        let text_changed =
            edit.text != current && normalize_plain(&edit.text) != normalize_plain(&current);
        let mut xhtml = source.xhtml.clone();
        let mut generated = false;
        if text_changed {
            if package.nav_path.as_ref() == Some(&chapter_ref.path) {
                return Err(ReaderError::xml("EPUB navigation document"));
            }
            if let Some(patched) =
                preserve::preserve_chapter(&xhtml, &parsed.blocks, &spans, &edit.text)
            {
                xhtml = patched;
            } else {
                xhtml = plain_text_to_xhtml(&new_title, &edit.text);
                generated = true;
            }
        }
        if update_head_title && !generated {
            if let Some((range, _)) = chapter_title(&xhtml) {
                xhtml.replace_range(range, &format!("<title>{}</title>", escape_xml(&new_title)));
            }
        }
        if xhtml != source.xhtml {
            replacements.insert(chapter_ref.path.clone(), xhtml.into_bytes());
        }
    }

    if !toc_edits.is_empty() {
        if let Some(nav_path) = &package.nav_path {
            if let Some(xml) = entry_text(book, &replacements, nav_path)? {
                if let Some(patched) = epub::patch_nav_labels(&xml, nav_path, &toc_edits) {
                    replacements.insert(nav_path.clone(), patched.into_bytes());
                }
            }
        }
        if let Some(ncx_path) = &package.ncx_path {
            if let Some(xml) = entry_text(book, &replacements, ncx_path)? {
                if let Some(patched) = epub::patch_ncx_labels(&xml, ncx_path, &toc_edits) {
                    replacements.insert(ncx_path.clone(), patched.into_bytes());
                }
            }
        }
    }

    if replacements.is_empty() {
        return Ok(bytes.to_vec());
    }
    epub::rebuild_zip(bytes, &replacements)
}

// Spine items absent from the TOC use their XHTML head title instead.
fn chapter_title(xml: &str) -> Option<(std::ops::Range<usize>, String)> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut head = None;
    loop {
        let start = reader.buffer_position() as usize;
        match reader.read_event().ok()? {
            Event::Start(tag) if tag.local_name().as_ref() == "head" => {
                head = Some(reader.buffer_position() as usize)
            }
            Event::Start(tag) if head.is_some() && tag.local_name().as_ref() == "title" => {
                let text = reader.read_text(tag.name()).ok()?;
                let text = text.xml10_content();
                let label = quick_xml::escape::unescape(&text).unwrap_or_else(|_| text.clone());
                return Some((start..reader.buffer_position() as usize, collapse(&label)));
            }
            Event::End(tag) if tag.local_name().as_ref() == "head" => {
                return head.map(|pos| (pos..pos, String::new()))
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Plain text <-> XHTML
// ---------------------------------------------------------------------------

fn plain_text(blocks: &[Block]) -> String {
    let mut out = String::new();
    for block in blocks {
        let text = block.plain_text.trim();
        if text.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(text);
    }
    out
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Split plain text into paragraphs on blank lines; soft line breaks inside a
/// paragraph become spaces.
fn paragraphs(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let flush = |current: &mut Vec<&str>, out: &mut Vec<String>| {
        if current.is_empty() {
            return;
        }
        let paragraph = collapse(&current.join(" "));
        current.clear();
        if !paragraph.is_empty() {
            out.push(paragraph);
        }
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            flush(&mut current, &mut out);
        } else {
            current.push(line);
        }
    }
    flush(&mut current, &mut out);
    out
}

fn normalize_plain(text: &str) -> String {
    paragraphs(text).join("\n\n")
}

fn plain_text_to_xhtml(title: &str, text: &str) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n\
         <html xmlns=\"http://www.w3.org/1999/xhtml\">\n<head><title>",
    );
    out.push_str(&escape_xml(title.trim()));
    out.push_str("</title></head>\n<body>\n");
    for paragraph in paragraphs(text) {
        out.push_str("<p>");
        out.push_str(&escape_xml(&paragraph));
        out.push_str("</p>\n");
    }
    out.push_str("</body>\n</html>\n");
    out
}

fn escape_xml(text: &str) -> String {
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

// ---------------------------------------------------------------------------
// Cover thumbnail
// ---------------------------------------------------------------------------

fn cover_thumbnail(book: &EpubBook, cover_path: Option<&str>) -> Option<Vec<u8>> {
    let path = cover_path?;
    let resource = book.resource(path).ok()?;
    let data = resource.data.as_slice();
    let (width, height) = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    if width == 0
        || height == 0
        || width > MAX_COVER_SIDE
        || height > MAX_COVER_SIDE
        || u64::from(width) * u64::from(height) > MAX_COVER_PIXELS
    {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_COVER_SIDE);
    limits.max_image_height = Some(MAX_COVER_SIDE);
    limits.max_alloc = Some(MAX_COVER_PIXELS * 4 + 4 * 1024 * 1024);
    let mut reader = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let has_alpha = decoded.color().has_alpha();
    let thumbnail = decoded.thumbnail(THUMBNAIL_MAX_SIDE, THUMBNAIL_MAX_SIDE);
    let mut out = Vec::new();
    if has_alpha {
        let mut cursor = Cursor::new(&mut out);
        thumbnail
            .write_to(&mut cursor, image::ImageFormat::Png)
            .ok()?;
    } else {
        let rgb = thumbnail.to_rgb8();
        let mut cursor = Cursor::new(&mut out);
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut cursor, 80);
        encoder.encode_image(&rgb).ok()?;
    }
    (!out.is_empty()).then_some(out)
}

fn entry_text(
    book: &EpubBook,
    replacements: &HashMap<String, Vec<u8>>,
    path: &str,
) -> Result<Option<String>, ReaderError> {
    if let Some(bytes) = replacements.get(path) {
        return Ok(Some(epub::decode_text(bytes)));
    }
    match book.resource(path) {
        Ok(resource) => Ok(Some(epub::decode_text(&resource.data))),
        // A TOC entry that is missing in the archive is simply left alone;
        // limit and DRM errors still propagate.
        Err(error)
            if error.kind == ErrorKind::InvalidImage || error.kind == ErrorKind::MissingChapter =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Read, Write};

    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipArchive, ZipWriter};

    use super::*;
    use crate::library::Entry;

    const NAV: &str = "OEBPS/nav.xhtml";
    const OPF: &str = "OEBPS/content.opf";
    const CH1: &str = "OEBPS/ch1.xhtml";
    const CH2: &str = "OEBPS/ch2.xhtml";
    const COVER: &str = "OEBPS/cover.png";
    const CSS: &str = "OEBPS/style.css";

    fn png_cover() -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(600, 800, image::Rgba([200, 40, 40, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .expect("encode png");
        bytes
    }

    fn xhtml(title: &str, body: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
             <html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>{title}</title>\
             <link rel=\"stylesheet\" href=\"style.css\"/></head><body>{body}</body></html>"
        )
    }

    fn epub() -> Vec<u8> {
        let container = r#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;
        let opf = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="bookid">urn:uuid:test</dc:identifier>
    <dc:title>Old Title</dc:title>
    <dc:creator id="creator">Jane Doe</dc:creator>
    <dc:description>A  short description.</dc:description>
    <dc:language>en</dc:language>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch2" href="ch2.xhtml" media-type="application/xhtml+xml"/>
    <item id="cover" href="cover.png" media-type="image/png" properties="cover-image"/>
    <item id="css" href="style.css" media-type="text/css"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
    <itemref idref="ch2"/>
  </spine>
</package>"#;
        let nav = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
<head><title>Contents</title></head>
<body><nav epub:type="toc"><ol>
<li><a href="ch1.xhtml">First Chapter</a></li>
<li><a href="ch2.xhtml">Second Chapter</a></li>
</ol></nav></body></html>"#;
        let ch1 = xhtml(
            "First Chapter",
            "<h1 id=\"top\">First Chapter</h1><p>First <em>paragraph</em>.</p><p>Second paragraph.</p>",
        );
        let ch2 = xhtml("Second Chapter", "<p>Unchanged chapter.</p>");
        let entries: Vec<(&str, Vec<u8>)> = vec![
            ("mimetype", b"application/epub+zip".to_vec()),
            ("META-INF/container.xml", container.as_bytes().to_vec()),
            (OPF, opf.as_bytes().to_vec()),
            (NAV, nav.as_bytes().to_vec()),
            (CH1, ch1.into_bytes()),
            (CH2, ch2.into_bytes()),
            (COVER, png_cover()),
            (CSS, b"body { font-family: serif; }".to_vec()),
        ];
        let mut out = Cursor::new(Vec::new());
        {
            let mut writer = ZipWriter::new(&mut out);
            for (index, (name, data)) in entries.iter().enumerate() {
                let method = if index == 0 {
                    CompressionMethod::Stored
                } else {
                    CompressionMethod::Deflated
                };
                let options = SimpleFileOptions::default().compression_method(method);
                writer.start_file(*name, options).expect("start file");
                writer.write_all(data).expect("write file");
            }
            writer.finish().expect("finish zip");
        }
        out.into_inner()
    }

    fn draft_from(bytes: &[u8]) -> Draft {
        let book = EpubBook::open_bytes(bytes.to_vec()).expect("open");
        let (author, description, cover, chapters) = inspect(&book, bytes).expect("inspect");
        Draft {
            entry: Entry {
                id: "library-id".to_owned(),
                title: book.index().title.clone(),
                author,
                description,
                format: "epub".to_owned(),
                words: 0,
                added: 0,
                last_read: 0,
                cover,
            },
            chapters,
        }
    }

    fn entry_bytes(bytes: &[u8], name: &str) -> Vec<u8> {
        let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("zip");
        let mut file = archive.by_name(name).expect("entry");
        let mut data = Vec::new();
        file.read_to_end(&mut data).expect("read");
        data
    }

    fn compressed_size(bytes: &[u8], name: &str) -> u64 {
        let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("zip");
        let index = (0..archive.len())
            .find(|index| {
                archive
                    .name_for_index(*index)
                    .and_then(Result::ok)
                    .as_deref()
                    == Some(name)
            })
            .expect("entry name");
        let file = archive.by_index_raw(index).expect("raw");
        file.compressed_size()
    }

    #[test]
    fn inspect_reads_metadata_thumbnail_and_plain_chapters() {
        let bytes = epub();
        let mut book = EpubBook::open_bytes(bytes.clone()).expect("open");
        book.set_id("library-id".to_owned());
        assert_eq!(book.index().id, "library-id");

        let (author, description, thumbnail, chapters) = inspect(&book, &bytes).expect("inspect");
        assert_eq!(author, "Jane Doe");
        assert_eq!(description, "A short description.");
        let thumbnail = thumbnail.expect("thumbnail");
        let decoded = image::load_from_memory(&thumbnail).expect("thumbnail decodes");
        assert_eq!(decoded.width(), 180);
        assert_eq!(decoded.height(), 240);
        assert!(thumbnail.len() < 32 * 1024);
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].title, "First Chapter");
        assert_eq!(
            chapters[0].text,
            "First Chapter\n\nFirst paragraph.\n\nSecond paragraph."
        );
        assert_eq!(chapters[1].title, "Second Chapter");
        assert_eq!(chapters[1].text, "Unchanged chapter.");
    }

    #[test]
    fn rewrite_saves_metadata_text_and_toc_labels() {
        let bytes = epub();
        let mut draft = draft_from(&bytes);
        draft.entry.title = "New Title".to_owned();
        draft.entry.author = "John Roe".to_owned();
        draft.entry.description = "New description.".to_owned();
        draft.chapters[0].title = "Renamed First".to_owned();
        draft.chapters[0].text = "Fresh text.\n\nSecond <paragraph> & more.".to_owned();

        let rewritten = rewrite(bytes.clone(), &draft).expect("rewrite");
        let book = EpubBook::open_bytes(rewritten.clone()).expect("reopen");
        assert_eq!(book.index().title, "New Title");
        assert_eq!(
            book.index().chapters[0].title.as_deref(),
            Some("Renamed First")
        );
        assert_eq!(
            book.index().chapters[1].title.as_deref(),
            Some("Second Chapter")
        );
        let toc = book.index().toc.as_ref().expect("toc");
        assert_eq!(toc[0].label, "Renamed First");
        assert_eq!(toc[1].label, "Second Chapter");

        let (author, description, cover, chapters) =
            inspect(&book, &rewritten).expect("inspect rewritten");
        assert_eq!(author, "John Roe");
        assert_eq!(description, "New description.");
        assert!(cover.is_some());
        assert_eq!(chapters[0].title, "Renamed First");
        assert_eq!(
            chapters[0].text,
            "Fresh text.\n\nSecond <paragraph> & more."
        );
        assert_eq!(chapters[1].text, "Unchanged chapter.");

        let opf = String::from_utf8(entry_bytes(&rewritten, OPF)).expect("opf utf8");
        assert!(opf.contains("<dc:title>New Title</dc:title>"));
        assert!(opf.contains("<dc:creator id=\"creator\">John Roe</dc:creator>"));
        assert!(opf.contains("<dc:description>New description.</dc:description>"));
        assert_eq!(entry_bytes(&rewritten, CH2), entry_bytes(&bytes, CH2));
        assert_eq!(
            compressed_size(&rewritten, CH2),
            compressed_size(&bytes, CH2)
        );
        assert_eq!(entry_bytes(&rewritten, COVER), entry_bytes(&bytes, COVER));
        assert_eq!(
            compressed_size(&rewritten, CSS),
            compressed_size(&bytes, CSS)
        );
        assert_eq!(entry_bytes(&rewritten, "mimetype"), b"application/epub+zip");

        // A second save of the unchanged draft is a no-op.
        let again = rewrite(rewritten.clone(), &draft).expect("rewrite again");
        assert_eq!(again, rewritten);
    }

    #[test]
    fn rewrite_chapter_text_keeps_heading_and_inline_markup() {
        let bytes = epub();
        let mut draft = draft_from(&bytes);
        draft.chapters[0].text =
            "First Chapter\n\nFirst changed paragraph.\n\nSecond paragraph updated.".to_owned();
        let rewritten = rewrite(bytes.clone(), &draft).expect("rewrite");
        let ch1 = String::from_utf8(entry_bytes(&rewritten, CH1)).expect("xhtml");
        assert!(ch1.contains("<h1 id=\"top\">First Chapter</h1>"), "{ch1}");
        assert!(ch1.contains("<em>"), "italic markup kept: {ch1}");
        assert!(ch1.contains("changed"), "{ch1}");
        let book = EpubBook::open_bytes(rewritten.clone()).expect("reopen");
        let (_, _, _, chapters) = inspect(&book, &rewritten).expect("inspect");
        assert_eq!(
            chapters[0].text,
            "First Chapter\n\nFirst changed paragraph.\n\nSecond paragraph updated."
        );
        assert_eq!(entry_bytes(&rewritten, CH2), entry_bytes(&bytes, CH2));
    }

    #[test]
    fn rewrite_title_only_keeps_chapter_markup() {
        let bytes = epub();
        let mut draft = draft_from(&bytes);
        draft.chapters[1].title = "Renamed Second".to_owned();
        let rewritten = rewrite(bytes.clone(), &draft).expect("rewrite");
        assert_eq!(entry_bytes(&rewritten, CH1), entry_bytes(&bytes, CH1));
        assert_eq!(entry_bytes(&rewritten, CH2), entry_bytes(&bytes, CH2));
        let book = EpubBook::open_bytes(rewritten.clone()).expect("reopen");
        let toc = book.index().toc.as_ref().expect("toc");
        assert_eq!(toc[0].label, "First Chapter");
        assert_eq!(toc[1].label, "Renamed Second");
    }

    #[test]
    fn rewrite_unchanged_draft_returns_original_bytes() {
        let bytes = epub();
        let draft = draft_from(&bytes);
        let rewritten = rewrite(bytes.clone(), &draft).expect("rewrite");
        assert_eq!(rewritten, bytes);
    }

    #[test]
    fn rewrite_clears_author_and_description() {
        let bytes = epub();
        let mut draft = draft_from(&bytes);
        draft.entry.author.clear();
        draft.entry.description.clear();
        let rewritten = rewrite(bytes.clone(), &draft).expect("rewrite");
        let (author, description, _, _) = inspect(
            &EpubBook::open_bytes(rewritten.clone()).expect("reopen"),
            &rewritten,
        )
        .expect("inspect");
        assert_eq!(author, "");
        assert_eq!(description, "");
    }
}
