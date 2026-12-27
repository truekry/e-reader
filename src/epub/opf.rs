//! Container, OPF package and TOC indexing.
//!
//! Reads `META-INF/container.xml` to locate the OPF package, extracts title,
//! manifest, spine and table of contents, and returns the shared `BookIndex`
//! plus manifest media types for `resource()`.

use std::collections::HashMap;

use super::archive::ArchiveView;
use super::limits::Limits;
use super::toc;
use super::xml::{collapse_whitespace, decode_text, parse_document, Element};
use crate::model::{
    normalize_archive_path, percent_decode, resolve_href, BookIndex, ChapterRef, ErrorKind, Href,
    ReaderError,
};

const CONTAINER_PATH: &str = "META-INF/container.xml";

struct ManifestItem {
    path: String,
    media_type: String,
    properties: String,
}

pub(super) struct PackageIndex {
    pub index: BookIndex,
    pub language: Option<String>,
    pub media_types: HashMap<String, String>,
}

pub(crate) fn build_index(
    book_id: String,
    bytes: &[u8],
    limits: Limits,
) -> Result<PackageIndex, ReaderError> {
    let mut view = ArchiveView::open(bytes, limits)?;
    if view.has_encryption_xml() {
        return Err(ReaderError::new(ErrorKind::UnsupportedDrm));
    }

    let container_bytes = view
        .read(CONTAINER_PATH)?
        .ok_or_else(|| ReaderError::new(ErrorKind::MissingContainer))?;
    let container_xml = decode_text(&container_bytes);
    let container_root = parse_document(&container_xml, limits)?;
    let opf_path = package_path(&container_root)?;

    let opf_bytes = view
        .read(&opf_path)?
        .ok_or_else(|| ReaderError::new(ErrorKind::MissingPackage))?;
    let opf_xml = decode_text(&opf_bytes);
    let opf_root = parse_document(&opf_xml, limits)?;
    if opf_root.local() != "package" {
        return Err(ReaderError::xml("package document root is not <package>"));
    }

    let title = package_title(&opf_root).unwrap_or_else(|| "Untitled".to_owned());
    let language = package_language(&opf_root);

    let mut manifest_order: Vec<ManifestItem> = Vec::new();
    let mut manifest_by_id: HashMap<String, usize> = HashMap::new();
    let mut media_types: HashMap<String, String> = HashMap::new();
    if let Some(manifest) = opf_root
        .child("manifest")
        .or_else(|| opf_root.find_descendant("manifest"))
    {
        for item in manifest
            .elements()
            .filter(|element| element.local() == "item")
        {
            let Some(id) = item.attr("id").map(str::trim).filter(|id| !id.is_empty()) else {
                continue;
            };
            let Some(href) = item.attr("href") else {
                continue;
            };
            let Href::Internal(target) = resolve_href(&opf_path, href) else {
                continue;
            };
            let media_type = item
                .attr("media-type")
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            let properties = item.attr("properties").unwrap_or("").trim().to_owned();
            let index = manifest_order.len();
            manifest_order.push(ManifestItem {
                path: target.path.clone(),
                media_type: media_type.clone(),
                properties,
            });
            manifest_by_id.entry(id.to_owned()).or_insert(index);
            if !media_type.is_empty() {
                media_types
                    .entry(target.path)
                    .or_insert_with(|| media_type.clone());
            }
        }
    }

    let spine = opf_root
        .child("spine")
        .or_else(|| opf_root.find_descendant("spine"));
    let mut chapters: Vec<ChapterRef> = Vec::new();
    let mut spine_toc: Option<String> = None;
    if let Some(spine) = spine {
        spine_toc = spine
            .attr("toc")
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        for itemref in spine
            .elements()
            .filter(|element| element.local() == "itemref")
        {
            let Some(idref) = itemref
                .attr("idref")
                .map(str::trim)
                .filter(|idref| !idref.is_empty())
            else {
                continue;
            };
            // `linear="no"` items stay in the spine list as well: cover or
            // title pages are often marked non-linear but TOC entries may
            // point at them, and the coordinator needs the path in
            // `chapters` to resolve such targets.
            let Some(&index) = manifest_by_id.get(idref) else {
                continue;
            };
            let item = &manifest_order[index];
            if !is_xhtml_media_type(&item.media_type) {
                continue;
            }
            chapters.push(ChapterRef {
                path: item.path.clone(),
                title: None,
            });
        }
    }
    if chapters.is_empty() {
        return Err(ReaderError::new(ErrorKind::MissingSpine));
    }

    let mut toc_nodes = read_nav_toc(&mut view, &manifest_order, limits)?;
    if toc_nodes.is_none() {
        toc_nodes = read_ncx_toc(
            &mut view,
            &manifest_order,
            &manifest_by_id,
            spine_toc.as_deref(),
            limits,
        )?;
    }
    if let Some(nodes) = &toc_nodes {
        for chapter in &mut chapters {
            if let Some(label) = first_toc_label(nodes, &chapter.path) {
                chapter.title = Some(label);
            }
        }
    }

    let index = BookIndex {
        id: book_id,
        title,
        chapters,
        toc: toc_nodes,
    };
    Ok(PackageIndex {
        index,
        language,
        media_types,
    })
}

fn package_path(container_root: &Element) -> Result<String, ReaderError> {
    let mut saw_rootfile = false;
    let mut fallback: Option<String> = None;
    for element in container_root.all_elements() {
        if element.local() != "rootfile" {
            continue;
        }
        let Some(raw) = element.attr("full-path") else {
            continue;
        };
        let raw = raw.trim();
        if raw.is_empty() {
            continue;
        }
        saw_rootfile = true;
        let Some(path) = normalize_full_path(raw) else {
            continue;
        };
        let media_type = element.attr("media-type").unwrap_or("").trim();
        if media_type.eq_ignore_ascii_case("application/oebps-package+xml") {
            return Ok(path);
        }
        fallback.get_or_insert(path);
    }
    if let Some(path) = fallback {
        Ok(path)
    } else if saw_rootfile {
        // A rootfile was listed but its path escapes the archive or is empty.
        Err(ReaderError::new(ErrorKind::MissingPackage))
    } else {
        Err(ReaderError::new(ErrorKind::MissingContainer))
    }
}

fn normalize_full_path(raw: &str) -> Option<String> {
    let decoded = percent_decode(raw).unwrap_or_else(|| raw.to_owned());
    normalize_archive_path(&decoded)
}

fn package_title(opf_root: &Element) -> Option<String> {
    let metadata = opf_root
        .child("metadata")
        .or_else(|| opf_root.find_descendant("metadata"))?;
    for element in metadata.all_elements() {
        if element.local() != "title" {
            continue;
        }
        let title = collapse_whitespace(&element.all_text());
        if !title.is_empty() {
            return Some(title);
        }
    }
    None
}

fn package_language(opf_root: &Element) -> Option<String> {
    let metadata = opf_root
        .child("metadata")
        .or_else(|| opf_root.find_descendant("metadata"))?;
    for element in metadata.all_elements() {
        if element.local() != "language" {
            continue;
        }
        let language = collapse_whitespace(&element.all_text());
        if !language.is_empty() {
            return Some(language);
        }
    }
    None
}

fn is_xhtml_media_type(media_type: &str) -> bool {
    let base = media_type.split(';').next().unwrap_or("").trim();
    base.eq_ignore_ascii_case("application/xhtml+xml")
        || base.eq_ignore_ascii_case("text/html")
        || base.eq_ignore_ascii_case("application/xhtml")
}

fn is_ncx_media_type(media_type: &str) -> bool {
    let base = media_type.split(';').next().unwrap_or("").trim();
    base.eq_ignore_ascii_case("application/x-dtbncx+xml")
}

fn read_nav_toc(
    view: &mut ArchiveView<'_>,
    items: &[ManifestItem],
    limits: Limits,
) -> Result<Option<Vec<crate::model::TocNode>>, ReaderError> {
    for item in items {
        if !item
            .properties
            .split_whitespace()
            .any(|token| token == "nav")
        {
            continue;
        }
        let Some(bytes) = view.read(&item.path)? else {
            continue;
        };
        let xml = decode_text(&bytes);
        match toc::parse_nav_document(&item.path, &xml, limits) {
            Ok(Some(nodes)) => return Ok(Some(nodes)),
            Ok(None) => continue,
            // A broken navigation document must not prevent reading; fall
            // back to the NCX or no TOC.
            Err(error) if error.kind == ErrorKind::Xml => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

fn read_ncx_toc(
    view: &mut ArchiveView<'_>,
    items: &[ManifestItem],
    by_id: &HashMap<String, usize>,
    spine_toc: Option<&str>,
    limits: Limits,
) -> Result<Option<Vec<crate::model::TocNode>>, ReaderError> {
    let mut candidates: Vec<usize> = Vec::new();
    if let Some(id) = spine_toc {
        if let Some(&index) = by_id.get(id) {
            candidates.push(index);
        }
    }
    for (index, item) in items.iter().enumerate() {
        if is_ncx_media_type(&item.media_type) && !candidates.contains(&index) {
            candidates.push(index);
        }
    }
    for index in candidates {
        let item = &items[index];
        let Some(bytes) = view.read(&item.path)? else {
            continue;
        };
        let xml = decode_text(&bytes);
        match toc::parse_ncx_document(&item.path, &xml, limits) {
            Ok(Some(nodes)) => return Ok(Some(nodes)),
            Ok(None) => continue,
            Err(error) if error.kind == ErrorKind::Xml => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

fn first_toc_label(nodes: &[crate::model::TocNode], path: &str) -> Option<String> {
    for node in nodes {
        if node
            .target
            .as_ref()
            .is_some_and(|target| target.path == path)
            && !node.label.is_empty()
        {
            return Some(node.label.clone());
        }
        if let Some(label) = first_toc_label(&node.children, path) {
            return Some(label);
        }
    }
    None
}

/// Metadata and document paths read from the OPF package for `edition`.
pub(crate) struct PackageDoc {
    pub opf_path: String,
    pub title: String,
    pub author: String,
    pub description: String,
    /// Cover image path when it is a JPEG or PNG the thumbnailer can decode.
    pub cover_path: Option<String>,
    /// EPUB 3 navigation document path (manifest item with `properties="nav"`).
    pub nav_path: Option<String>,
    /// EPUB 2 NCX path (spine `toc` id or NCX media type).
    pub ncx_path: Option<String>,
}

struct ManifestEntry {
    id: String,
    path: String,
    media_type: String,
    properties: String,
}

/// Re-read author, description, cover and TOC document paths from an archive
/// that has already been validated by `EpubBook::open_bytes`.
pub(crate) fn read_package(bytes: &[u8], limits: Limits) -> Result<PackageDoc, ReaderError> {
    let mut view = ArchiveView::open(bytes, limits)?;
    let container_bytes = view
        .read(CONTAINER_PATH)?
        .ok_or_else(|| ReaderError::new(ErrorKind::MissingContainer))?;
    let container_root = parse_document(&decode_text(&container_bytes), limits)?;
    let opf_path = package_path(&container_root)?;
    let opf_bytes = view
        .read(&opf_path)?
        .ok_or_else(|| ReaderError::new(ErrorKind::MissingPackage))?;
    let opf_root = parse_document(&decode_text(&opf_bytes), limits)?;

    let metadata = opf_root
        .child("metadata")
        .or_else(|| opf_root.find_descendant("metadata"));
    let title = metadata
        .and_then(|metadata| metadata_value(metadata, "title"))
        .unwrap_or_else(|| "Untitled".to_owned());
    let author = metadata
        .and_then(|metadata| metadata_value(metadata, "creator"))
        .unwrap_or_default();
    let description = metadata
        .and_then(|metadata| metadata_value(metadata, "description"))
        .unwrap_or_default();

    let mut items: Vec<ManifestEntry> = Vec::new();
    if let Some(manifest) = opf_root
        .child("manifest")
        .or_else(|| opf_root.find_descendant("manifest"))
    {
        for item in manifest
            .elements()
            .filter(|element| element.local() == "item")
        {
            let Some(href) = item.attr("href") else {
                continue;
            };
            let Href::Internal(target) = resolve_href(&opf_path, href) else {
                continue;
            };
            items.push(ManifestEntry {
                id: item.attr("id").unwrap_or("").trim().to_owned(),
                path: target.path,
                media_type: item
                    .attr("media-type")
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase(),
                properties: item.attr("properties").unwrap_or("").trim().to_owned(),
            });
        }
    }

    let cover_path = find_cover_path(metadata, &items);
    let nav_path = items
        .iter()
        .find(|item| {
            item.properties
                .split_whitespace()
                .any(|token| token == "nav")
        })
        .map(|item| item.path.clone());
    let spine_toc = opf_root
        .child("spine")
        .or_else(|| opf_root.find_descendant("spine"))
        .and_then(|spine| spine.attr("toc"))
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let mut ncx_path = spine_toc.and_then(|id| {
        items
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.path.clone())
    });
    if ncx_path.is_none() {
        ncx_path = items
            .iter()
            .find(|item| is_ncx_media_type(&item.media_type))
            .map(|item| item.path.clone());
    }

    Ok(PackageDoc {
        opf_path,
        title,
        author,
        description,
        cover_path,
        nav_path,
        ncx_path,
    })
}

/// First non-empty value of a metadata element with the given local name,
/// whitespace collapsed.
fn metadata_value(metadata: &Element, local: &str) -> Option<String> {
    metadata
        .all_elements()
        .into_iter()
        .filter(|element| element.local() == local)
        .map(|element| collapse_whitespace(&element.all_text()))
        .find(|text| !text.is_empty())
}

fn find_cover_path(metadata: Option<&Element>, items: &[ManifestEntry]) -> Option<String> {
    let by_property = items
        .iter()
        .find(|item| {
            item.properties
                .split_whitespace()
                .any(|token| token == "cover-image")
        })
        .filter(|item| is_thumbnail_type(item))
        .map(|item| item.path.clone());
    if by_property.is_some() {
        return by_property;
    }
    let cover_id = metadata.and_then(|metadata| {
        metadata
            .elements()
            .filter(|element| element.local() == "meta")
            .find(|element| {
                element
                    .attr("name")
                    .is_some_and(|name| name.trim().eq_ignore_ascii_case("cover"))
            })
            .and_then(|element| element.attr("content"))
            .map(str::trim)
    });
    if let Some(id) = cover_id {
        if let Some(path) = items
            .iter()
            .find(|item| item.id == id)
            .filter(|item| is_thumbnail_type(item))
            .map(|item| item.path.clone())
        {
            return Some(path);
        }
    }
    let by_id = items
        .iter()
        .find(|item| {
            item.id.eq_ignore_ascii_case("cover") || item.id.eq_ignore_ascii_case("cover-image")
        })
        .filter(|item| is_thumbnail_type(item))
        .map(|item| item.path.clone());
    if by_id.is_some() {
        return by_id;
    }
    items
        .iter()
        .find(|item| {
            item.id.to_ascii_lowercase().contains("cover")
                || item.path.to_ascii_lowercase().contains("cover")
        })
        .filter(|item| is_thumbnail_type(item))
        .map(|item| item.path.clone())
}

/// Only JPEG/PNG cover images can be thumbnailed (`image` features png+jpeg).
fn is_thumbnail_type(item: &ManifestEntry) -> bool {
    let base = item
        .media_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if base == "image/png" || base == "image/jpeg" || base == "image/jpg" {
        return true;
    }
    if !base.is_empty() {
        return false;
    }
    item.path
        .rsplit_once('.')
        .map(|(_, extension)| {
            extension.eq_ignore_ascii_case("png")
                || extension.eq_ignore_ascii_case("jpg")
                || extension.eq_ignore_ascii_case("jpeg")
        })
        .unwrap_or(false)
}
