//! EPUB 2 and EPUB 3 indexing and archive access.
//!
//! `EpubBook::open` / `open_bytes` read `META-INF/container.xml`, the OPF
//! package and the table of contents (EPUB 3 nav or EPUB 2 NCX) once and
//! return a `BookIndex`. Chapter and resource bytes are fetched later on
//! demand; every fetch reopens the archive from the in-memory file bytes and
//! never derives a filesystem path from archive content.
//!
//! # Limits and safety
//!
//! - ZIP entry count, per-entry uncompressed size, total uncompressed bytes
//!   read per operation and XML nesting depth are bounded ([`limits::Limits`]);
//!   exceeding any of them yields `ErrorKind::LimitExceeded` with a `limit`
//!   parameter. Size checks use both the declared header size and a
//!   `Read::take` while decompressing.
//! - Encrypted ZIP entries and `META-INF/encryption.xml` yield
//!   `ErrorKind::UnsupportedDrm`.
//! - Unsafe archive entry names (absolute or containing `..`) are ignored and
//!   references resolving outside the archive are rejected via
//!   `model::resolve_href` / `model::normalize_archive_path`.
//! - XML is parsed with `quick-xml` without DTD entity resolution; external
//!   entities are never fetched and unknown entity references stay literal.
//!
//! # Text encoding
//!
//! Chapter XHTML and metadata XML are decoded as UTF-8 (lossy for invalid
//! byte sequences); UTF-16 with a BOM is transcoded. Other declared encodings
//! (e.g. `encoding="iso-8859-1"`) are not transcoded because quick-xml's
//! `encoding` feature is not enabled; those bytes are decoded as UTF-8
//! lossily. Most EPUBs use UTF-8.

mod archive;
mod edit;
mod limits;
mod opf;
mod toc;
mod xml;

#[cfg(test)]
mod tests;

pub(crate) use edit::{patch_nav_labels, patch_ncx_labels, patch_opf, rebuild_zip};
pub(crate) use opf::PackageDoc;

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use sha2::{Digest, Sha256};

use crate::model::{normalize_archive_path, BookIndex, ChapterSource, ReaderError, Resource};

use archive::ArchiveView;
use limits::Limits;
pub(crate) use xml::decode_text;

/// Opened EPUB archive plus its parsed index. Cheap to clone; safe to move
/// between threads. Archive access happens in `chapter`/`resource` on whatever
/// thread calls them.
#[derive(Clone)]
pub struct EpubBook {
    language: Option<String>,
    bytes: Arc<[u8]>,
    index: BookIndex,
    limits: Limits,
    media_types: Arc<HashMap<String, String>>,
}

impl EpubBook {
    /// Read and index an EPUB file from disk.
    pub fn open(path: &Path) -> Result<Self, ReaderError> {
        let bytes = std::fs::read(path).map_err(|error| ReaderError::from_io(path, &error))?;
        Self::open_bytes(bytes)
    }

    /// Index an EPUB from memory.
    pub fn open_bytes(bytes: Vec<u8>) -> Result<Self, ReaderError> {
        Self::open_bytes_with_limits(bytes, Limits::default())
    }

    fn open_bytes_with_limits(bytes: Vec<u8>, limits: Limits) -> Result<Self, ReaderError> {
        let id = sha256_hex(&bytes);
        let opf::PackageIndex {
            index,
            language,
            media_types,
        } = opf::build_index(id, &bytes, limits)?;
        Ok(Self {
            language,
            bytes: Arc::from(bytes),
            index,
            limits,
            media_types: Arc::new(media_types),
        })
    }

    pub fn index(&self) -> &BookIndex {
        &self.index
    }

    /// First language tag declared by the publisher, including regional suffixes.
    pub fn language(&self) -> Option<&str> {
        self.language.as_deref()
    }

    pub(crate) fn font_paths(&self) -> Vec<&str> {
        let mut paths: Vec<_> = self
            .media_types
            .keys()
            .map(String::as_str)
            .filter(|p| {
                p.rsplit_once('.').is_some_and(|(_, ext)| {
                    ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf")
                })
            })
            .collect();
        paths.sort_unstable();
        paths
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Replace the book id in the in-memory index (e.g. with the library's
    /// entry id after import; the archive bytes are unchanged).
    pub fn set_id(&mut self, id: String) {
        self.index.id = id;
    }

    /// Fetch and decode one XHTML chapter by normalized archive path.
    pub fn chapter(&self, path: &str) -> Result<ChapterSource, ReaderError> {
        self.archive()?.chapter(path)
    }

    pub(crate) fn archive(&self) -> Result<ArchiveView<'_>, ReaderError> {
        ArchiveView::open(&self.bytes, self.limits)
    }
}

impl ArchiveView<'_> {
    pub(crate) fn chapter(&mut self, path: &str) -> Result<ChapterSource, ReaderError> {
        let Some(normalized) = normalize_archive_path(path) else {
            return Err(ReaderError::missing_chapter(path));
        };
        let Some(data) = self.read(&normalized)? else {
            return Err(ReaderError::missing_chapter(normalized));
        };
        Ok(ChapterSource {
            path: normalized,
            xhtml: decode_text(&data),
        })
    }
}

impl EpubBook {
    /// Fetch one binary resource (image) by normalized archive path.
    pub fn resource(&self, path: &str) -> Result<Resource, ReaderError> {
        let Some(normalized) = normalize_archive_path(path) else {
            return Err(ReaderError::invalid_image(path));
        };
        let mut view = ArchiveView::open(&self.bytes, self.limits)?;
        let Some(data) = view.read(&normalized)? else {
            return Err(ReaderError::invalid_image(normalized));
        };
        let media_type = self
            .media_types
            .get(&normalized)
            .cloned()
            .unwrap_or_else(|| guess_media_type(&normalized).to_owned());
        Ok(Resource {
            path: normalized,
            media_type,
            data,
        })
    }
}

/// Author, description, cover and TOC document paths for an already opened book.
pub(crate) fn read_package(bytes: &[u8]) -> Result<PackageDoc, ReaderError> {
    opf::read_package(bytes, Limits::default())
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn guess_media_type(path: &str) -> &'static str {
    let extension = path
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase());
    match extension.as_deref() {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod language_tests {
    use std::io::{Cursor, Write};

    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    use super::*;

    fn book_with_languages(languages: &[&str]) -> Vec<u8> {
        let elements: String = languages
            .iter()
            .map(|language| format!("<dc:language>{language}</dc:language>"))
            .collect();
        let opf = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="id">urn:uuid:test</dc:identifier>
    <dc:title>Sprache</dc:title>
    {elements}
  </metadata>
  <manifest><item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/></manifest>
  <spine><itemref idref="ch1"/></spine>
</package>"#
        );
        let container = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut cursor);
            for (name, content) in [
                ("mimetype", "application/epub+zip"),
                ("META-INF/container.xml", container),
                ("content.opf", opf.as_str()),
                ("ch1.xhtml", "<html><body><p>Text</p></body></html>"),
            ] {
                zip.start_file(name, SimpleFileOptions::default()).unwrap();
                zip.write_all(content.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        cursor.into_inner()
    }

    #[test]
    fn language_returns_first_non_empty_dc_language_with_region() {
        let book = EpubBook::open_bytes(book_with_languages(&["  ", " de-DE "])).unwrap();
        assert_eq!(book.language(), Some("de-DE"));

        let english = EpubBook::open_bytes(book_with_languages(&["en-US"])).unwrap();
        assert_eq!(english.language(), Some("en-US"));

        let missing = EpubBook::open_bytes(book_with_languages(&[])).unwrap();
        assert_eq!(missing.language(), None);
    }
}
