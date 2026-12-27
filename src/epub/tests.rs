//! Unit tests for the EPUB indexing and archive layer.

use std::io::{Cursor, Write};
use std::path::PathBuf;

use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use super::limits::{LimitKind, Limits};
use super::xml;
use super::*;
use crate::model::{ErrorKind, ReaderError, Target};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn zip_owned(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut cursor);
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .last_modified_time(
                DateTime::from_date_and_time(2024, 1, 1, 0, 0, 0).expect("valid fixed timestamp"),
            );
        for (name, data) in entries {
            writer
                .start_file(name.as_str(), options)
                .expect("start file");
            writer.write_all(data).expect("write file");
        }
        writer.finish().expect("finish zip");
    }
    cursor.into_inner()
}

fn z(entries: &[(&str, &str)]) -> Vec<u8> {
    let owned: Vec<(String, Vec<u8>)> = entries
        .iter()
        .map(|(name, content)| ((*name).to_owned(), content.as_bytes().to_vec()))
        .collect();
    zip_owned(&owned)
}

fn container_xml(opf_path: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="{opf_path}" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#
    )
}

fn package_xml(
    version: &str,
    title: &str,
    manifest: &str,
    spine_attrs: &str,
    spine: &str,
) -> String {
    let title_element = if title.is_empty() {
        String::new()
    } else {
        format!("<dc:title>{title}</dc:title>")
    };
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="{version}" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="bookid">urn:uuid:test</dc:identifier>
    {title_element}
    <dc:language>de</dc:language>
  </metadata>
  <manifest>{manifest}</manifest>
  <spine{spine_attrs}>{spine}</spine>
</package>"#
    )
}

fn xhtml(title: &str, body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
<head><title>{title}</title></head>
<body>{body}</body>
</html>"#
    )
}

fn base_entries(opf: String) -> Vec<(String, Vec<u8>)> {
    vec![
        ("mimetype".into(), b"application/epub+zip".to_vec()),
        (
            "META-INF/container.xml".into(),
            container_xml("OEBPS/content.opf").into_bytes(),
        ),
        ("OEBPS/content.opf".into(), opf.into_bytes()),
    ]
}

fn epub_with(opf: String, extra: &[(&str, &str)]) -> Vec<u8> {
    let mut entries = base_entries(opf);
    for (name, content) in extra {
        entries.push(((*name).to_owned(), content.as_bytes().to_vec()));
    }
    zip_owned(&entries)
}

fn simple_book() -> Vec<u8> {
    let opf = package_xml(
        "3.0",
        "Einfaches Buch",
        r#"<item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>"#,
        "",
        r#"<itemref idref="ch1"/>"#,
    );
    epub_with(
        opf,
        &[(
            "OEBPS/text/ch1.xhtml",
            &xhtml("Kapitel 1", "<p>MARKER-KAPITEL-EINS</p>"),
        )],
    )
}

fn assert_error(result: Result<EpubBook, ReaderError>, kind: ErrorKind) -> ReaderError {
    match result {
        Ok(_) => panic!("expected error {kind:?}, got Ok"),
        Err(error) => {
            assert_eq!(error.kind, kind, "unexpected error: {error:?}");
            error
        }
    }
}

fn assert_limit(error: &ReaderError, needle: &str) {
    assert_eq!(error.kind, ErrorKind::LimitExceeded);
    let limit = error
        .params
        .get("limit")
        .unwrap_or_else(|| panic!("missing limit param: {error:?}"));
    assert!(
        limit.contains(needle),
        "limit param {limit:?} should contain {needle:?}"
    );
}

// ---------------------------------------------------------------------------
// EPUB 3 navigation, nested paths, fragments, resources
// ---------------------------------------------------------------------------

#[test]
fn epub3_nav_nested_fragments_and_resources() {
    let manifest = r#"
        <item id="nav" href="nav/nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
        <item id="ch1" href="text/chapter%201.xhtml" media-type="application/xhtml+xml"/>
        <item id="img" href="images/pic.png" media-type="image/png"/>
        <item id="ext" href="https://example.org/remote.png" media-type="image/png"/>
    "#;
    let spine = r#"<itemref idref="ch1"/>"#;
    let opf = package_xml("3.0", "Titel &amp; Untertitel", manifest, "", spine);
    let nav_body = r#"
        <nav epub:type="landmarks"><ol><li><a href="../text/chapter%201.xhtml">Start</a></li></ol></nav>
        <nav epub:type="toc">
          <ol>
            <li>
              <a href="../text/chapter%201.xhtml#abschnitt-a">  Kapitel <em>Eins</em> &amp;  A </a>
              <ol>
                <li><a href="../text/chapter%201.xhtml?x=1#abschnitt-b">Abschnitt B</a></li>
                <li>
                  <span>Nur Struktur</span>
                  <ol>
                    <li><a href="../text/chapter 1.xhtml#abschnitt-c">Abschnitt C</a></li>
                  </ol>
                </li>
              </ol>
            </li>
            <li><a href="https://example.org/external">Extern</a></li>
            <li><span>Leer</span></li>
            <li>
              <span>Teil</span>
              <ol><li><a href="../text/chapter%201.xhtml#abschnitt-b">B im Teil</a></li></ol>
            </li>
          </ol>
        </nav>
    "#;
    let chapter_body = "<p>EPUB3-ZIELSATZ-A</p><p id=\"abschnitt-b\">EPUB3-ZIELSATZ-B</p>";
    let mut entries = base_entries(opf);
    entries.push((
        "OEBPS/nav/nav.xhtml".into(),
        xhtml("Navigation", nav_body).into_bytes(),
    ));
    entries.push((
        "OEBPS/text/chapter 1.xhtml".into(),
        xhtml("Kapitel 1", chapter_body).into_bytes(),
    ));
    entries.push(("OEBPS/images/pic.png".into(), vec![0x89, b'P', b'N', b'G']));
    entries.push(("OEBPS/images/photo.JPG".into(), vec![0xFF, 0xD8, 0xFF]));
    entries.push(("OEBPS/images/data.bin".into(), vec![1, 2, 3, 4]));
    let bytes = zip_owned(&entries);

    let book = EpubBook::open_bytes(bytes.clone()).expect("open book");
    let index = book.index();
    assert_eq!(index.title, "Titel & Untertitel");

    let expected_id: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(index.id, expected_id);
    assert_eq!(index.id.len(), 64);
    assert!(index.has_toc());

    assert_eq!(index.chapters.len(), 1);
    assert_eq!(index.chapters[0].path, "OEBPS/text/chapter 1.xhtml");
    assert_eq!(index.chapters[0].title.as_deref(), Some("Kapitel Eins & A"));

    let toc = index.toc.as_ref().expect("toc");
    assert_eq!(toc.len(), 2);

    // First top-level entry and its nested children.
    assert_eq!(toc[0].label, "Kapitel Eins & A");
    assert_eq!(
        toc[0].target,
        Some(Target::new(
            "OEBPS/text/chapter 1.xhtml",
            Some("abschnitt-a".into())
        ))
    );
    assert_eq!(toc[0].children.len(), 2);
    assert_eq!(toc[0].children[0].label, "Abschnitt B");
    assert_eq!(
        toc[0].children[0].target,
        Some(Target::new(
            "OEBPS/text/chapter 1.xhtml",
            Some("abschnitt-b".into())
        ))
    );
    assert_eq!(toc[0].children[1].label, "Nur Struktur");
    assert_eq!(toc[0].children[1].target, None);
    assert_eq!(toc[0].children[1].children.len(), 1);
    assert_eq!(toc[0].children[1].children[0].label, "Abschnitt C");
    assert_eq!(
        toc[0].children[1].children[0].target,
        Some(Target::new(
            "OEBPS/text/chapter 1.xhtml",
            Some("abschnitt-c".into())
        ))
    );

    // Structural parent without target is kept; external and empty leaves are gone.
    assert_eq!(toc[1].label, "Teil");
    assert_eq!(toc[1].target, None);
    assert_eq!(toc[1].children.len(), 1);
    assert_eq!(toc[1].children[0].label, "B im Teil");
    assert_eq!(
        toc[1].children[0].target,
        Some(Target::new(
            "OEBPS/text/chapter 1.xhtml",
            Some("abschnitt-b".into())
        ))
    );

    // Chapter access, including path normalization.
    let chapter = book.chapter("OEBPS/text/chapter 1.xhtml").expect("chapter");
    assert_eq!(chapter.path, "OEBPS/text/chapter 1.xhtml");
    assert!(chapter.xhtml.contains("EPUB3-ZIELSATZ-A"));
    assert!(chapter.xhtml.contains("EPUB3-ZIELSATZ-B"));
    let normalized = book
        .chapter("./OEBPS/text/../text/chapter 1.xhtml")
        .expect("normalized chapter path");
    assert_eq!(normalized, chapter);
    let backslash = book
        .chapter("OEBPS\\text\\chapter 1.xhtml")
        .expect("backslash path");
    assert_eq!(backslash, chapter);

    // Resource media types: manifest first, extension guess otherwise.
    let image = book.resource("OEBPS/images/pic.png").expect("image");
    assert_eq!(image.path, "OEBPS/images/pic.png");
    assert_eq!(image.media_type, "image/png");
    assert_eq!(image.data, vec![0x89, b'P', b'N', b'G']);
    let photo = book.resource("OEBPS/images/photo.JPG").expect("photo");
    assert_eq!(photo.media_type, "image/jpeg");
    let data = book.resource("OEBPS/images/data.bin").expect("data");
    assert_eq!(data.media_type, "application/octet-stream");
    let normalized_image = book
        .resource("OEBPS/images/../images/pic.png")
        .expect("normalized resource");
    assert_eq!(normalized_image.path, "OEBPS/images/pic.png");

    let missing_image = book.resource("OEBPS/images/none.png").unwrap_err();
    assert_eq!(missing_image.kind, ErrorKind::InvalidImage);
    assert_eq!(
        missing_image.params.get("path").map(String::as_str),
        Some("OEBPS/images/none.png")
    );

    let missing_chapter = book.chapter("OEBPS/text/missing.xhtml").unwrap_err();
    assert_eq!(missing_chapter.kind, ErrorKind::MissingChapter);
    assert_eq!(
        missing_chapter.params.get("path").map(String::as_str),
        Some("OEBPS/text/missing.xhtml")
    );
}

#[test]
fn nav_preferred_over_ncx_and_fragment_only_links() {
    let manifest = r#"
        <item id="nav" href="nav/nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
        <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
        <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    "#;
    let opf = package_xml(
        "3.0",
        "Beide",
        manifest,
        r#" toc="ncx""#,
        r#"<itemref idref="ch1"/>"#,
    );
    let nav_body = r##"
        <nav epub:type="toc"><ol>
          <li><a href="#lokal">Lokales Ziel</a></li>
          <li><a href="../text/ch1.xhtml">Aus dem Nav</a></li>
        </ol></nav>
    "##;
    let ncx = r#"<?xml version="1.0" encoding="UTF-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <navMap><navPoint id="n1"><navLabel><text>Aus dem NCX</text></navLabel>
  <content src="text/ch1.xhtml"/></navPoint></navMap>
</ncx>"#;
    let bytes = epub_with(
        opf,
        &[
            ("OEBPS/nav/nav.xhtml", &xhtml("Nav", nav_body)),
            ("OEBPS/toc.ncx", ncx),
            ("OEBPS/text/ch1.xhtml", &xhtml("K1", "<p>Text</p>")),
        ],
    );
    let book = EpubBook::open_bytes(bytes).expect("open");
    let toc = book.index().toc.as_ref().expect("nav toc");
    assert_eq!(toc.len(), 2);
    assert_eq!(toc[0].label, "Lokales Ziel");
    assert_eq!(
        toc[0].target,
        Some(Target::new("OEBPS/nav/nav.xhtml", Some("lokal".into())))
    );
    assert_eq!(toc[1].label, "Aus dem Nav");
    assert_eq!(
        toc[1].target,
        Some(Target::new("OEBPS/text/ch1.xhtml", None))
    );
    assert_eq!(
        book.index().chapters[0].title.as_deref(),
        Some("Aus dem Nav")
    );
}

#[test]
fn nav_falls_back_to_ncx_when_nav_unusable_or_broken() {
    let manifest = r#"
        <item id="nav" href="nav/nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
        <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
        <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    "#;
    let opf = package_xml("3.0", "Fallback", manifest, "", r#"<itemref idref="ch1"/>"#);
    let ncx = r#"<?xml version="1.0" encoding="UTF-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <navMap><navPoint id="n1"><navLabel><text>NCX Label</text></navLabel>
  <content src="text/ch1.xhtml#s"/></navPoint></navMap>
</ncx>"#;

    // Nav document only contains structural labels without targets.
    let empty_nav = r#"<nav epub:type="toc"><ol><li><span>Ohne Link</span></li></ol></nav>"#;
    let bytes = epub_with(
        opf.clone(),
        &[
            ("OEBPS/nav/nav.xhtml", &xhtml("Nav", empty_nav)),
            ("OEBPS/toc.ncx", ncx),
            ("OEBPS/text/ch1.xhtml", &xhtml("K1", "<p>Text</p>")),
        ],
    );
    let book = EpubBook::open_bytes(bytes).expect("open with fallback ncx");
    let toc = book.index().toc.as_ref().expect("ncx toc");
    assert_eq!(toc.len(), 1);
    assert_eq!(toc[0].label, "NCX Label");
    assert_eq!(
        toc[0].target,
        Some(Target::new("OEBPS/text/ch1.xhtml", Some("s".into())))
    );

    // Broken nav XML falls back to NCX instead of failing the open.
    let broken_nav = r#"<nav epub:type="toc"><ol><li><a href="x">kaputt</ol></nav>"#;
    let bytes = epub_with(
        opf.clone(),
        &[
            ("OEBPS/nav/nav.xhtml", broken_nav),
            ("OEBPS/toc.ncx", ncx),
            ("OEBPS/text/ch1.xhtml", &xhtml("K1", "<p>Text</p>")),
        ],
    );
    let book = EpubBook::open_bytes(bytes).expect("open with broken nav");
    assert_eq!(
        book.index().toc.as_ref().expect("ncx").len(),
        1,
        "ncx should be used when nav XML is malformed"
    );

    // Broken nav & no usable NCX -> toc None.
    let bytes = epub_with(
        opf,
        &[
            ("OEBPS/nav/nav.xhtml", broken_nav),
            ("OEBPS/text/ch1.xhtml", &xhtml("K1", "<p>Text</p>")),
        ],
    );
    let book = EpubBook::open_bytes(bytes).expect("open without toc");
    assert!(book.index().toc.is_none());
    assert!(!book.index().has_toc());
}

#[test]
fn nav_without_toc_type_or_targets_yields_none() {
    let manifest = r#"
        <item id="nav" href="nav/nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
        <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    "#;
    let opf = package_xml("3.0", "Ohne TOC", manifest, "", r#"<itemref idref="ch1"/>"#);
    let nav_body = r#"
        <nav epub:type="landmarks"><ol><li><a href="../text/ch1.xhtml">Start</a></li></ol></nav>
        <nav epub:type="toc"><ol>
          <li><span>Nur Text</span></li>
          <li><a href="https://example.org/">Extern</a></li>
          <li><a href="../../../escape.xhtml">Flucht</a></li>
        </ol></nav>
    "#;
    let bytes = epub_with(
        opf,
        &[
            ("OEBPS/nav/nav.xhtml", &xhtml("Nav", nav_body)),
            ("OEBPS/text/ch1.xhtml", &xhtml("K1", "<p>Text</p>")),
        ],
    );
    let book = EpubBook::open_bytes(bytes).expect("open");
    assert!(book.index().toc.is_none());
    assert!(!book.index().has_toc());
    assert_eq!(book.index().chapters.len(), 1);
}

// ---------------------------------------------------------------------------
// EPUB 2 NCX and spine filtering
// ---------------------------------------------------------------------------

#[test]
fn epub2_ncx_hierarchy_missing_chapter_and_spine_filtering() {
    let manifest = r#"
        <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
        <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
        <item id="css" href="style.css" media-type="text/css"/>
        <item id="ch2" href="text/ch2.xhtml" media-type="application/xhtml+xml"/>
        <item id="ch3" href="text/ch3.xhtml" media-type="application/xhtml+xml"/>
        <item id="missing" href="text/missing.xhtml" media-type="application/xhtml+xml"/>
        <item id="escape" href="../../escape.xhtml" media-type="application/xhtml+xml"/>
    "#;
    let spine = r#"
        <itemref idref="ch1"/>
        <itemref idref="css"/>
        <itemref idref="ch2" linear="no"/>
        <itemref idref="unknown-id"/>
        <itemref idref="escape"/>
        <itemref idref="ch3"/>
        <itemref idref="missing"/>
    "#;
    let opf = package_xml("2.0", "EPUB2 Buch", manifest, r#" toc="ncx""#, spine);
    let ncx = r#"<?xml version="1.0" encoding="UTF-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <head><meta name="dtb:uid" content="x"/></head>
  <docTitle><text>Buch</text></docTitle>
  <navMap>
    <navPoint id="p1" playOrder="1">
      <navLabel><text>Kapitel   Eins
        &amp;  Start</text></navLabel>
      <content src="text/ch1.xhtml#anfang"/>
      <navPoint id="p1a" playOrder="2">
        <navLabel><text>Unterabschnitt &auml;</text></navLabel>
        <content src="text/ch1.xhtml#unter"/>
      </navPoint>
    </navPoint>
    <navPoint id="p2" playOrder="3">
      <navLabel><text>Nur Struktur</text></navLabel>
      <navPoint id="p2a" playOrder="4">
        <navLabel><text>Kapitel Drei</text></navLabel>
        <content src="text/ch3.xhtml"/>
      </navPoint>
    </navPoint>
    <navPoint id="p3" playOrder="5"><navLabel><text>Ohne Ziel</text></navLabel></navPoint>
    <navPoint id="p4" playOrder="6">
      <navLabel><text>Extern</text></navLabel>
      <content src="https://example.org/x"/>
    </navPoint>
  </navMap>
</ncx>"#;
    let bytes = epub_with(
        opf,
        &[
            ("OEBPS/toc.ncx", ncx),
            (
                "OEBPS/text/ch1.xhtml",
                &xhtml("K1", "<p>EPUB2-ZIELSATZ-KAPITEL-1</p>"),
            ),
            (
                "OEBPS/text/ch3.xhtml",
                &xhtml("K3", "<p>EPUB2-ZIELSATZ-KAPITEL-3</p>"),
            ),
            ("OEBPS/style.css", "body { color: black; }"),
        ],
    );
    let book = EpubBook::open_bytes(bytes).expect("open epub2");
    let index = book.index();
    assert_eq!(index.title, "EPUB2 Buch");
    let paths: Vec<&str> = index.chapters.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(
        paths,
        vec![
            "OEBPS/text/ch1.xhtml",
            "OEBPS/text/ch2.xhtml",
            "OEBPS/text/ch3.xhtml",
            "OEBPS/text/missing.xhtml"
        ],
        "non-XHTML, unknown and escaping items are skipped; linear=no and missing entries stay"
    );
    assert_eq!(
        index.chapters[0].title.as_deref(),
        Some("Kapitel Eins & Start")
    );
    assert_eq!(index.chapters[1].title, None);
    assert_eq!(index.chapters[2].title.as_deref(), Some("Kapitel Drei"));
    assert_eq!(index.chapters[3].title, None);

    let missing = book.chapter("OEBPS/text/missing.xhtml").unwrap_err();
    assert_eq!(missing.kind, ErrorKind::MissingChapter);
    assert_eq!(
        missing.params.get("path").map(String::as_str),
        Some("OEBPS/text/missing.xhtml")
    );
    assert!(book
        .chapter("OEBPS/text/ch1.xhtml")
        .expect("ch1")
        .xhtml
        .contains("EPUB2-ZIELSATZ-KAPITEL-1"));

    let toc = index.toc.as_ref().expect("ncx toc");
    assert_eq!(toc.len(), 2);
    assert_eq!(toc[0].label, "Kapitel Eins & Start");
    assert_eq!(
        toc[0].target,
        Some(Target::new("OEBPS/text/ch1.xhtml", Some("anfang".into())))
    );
    assert_eq!(toc[0].children.len(), 1);
    assert_eq!(toc[0].children[0].label, "Unterabschnitt ä");
    assert_eq!(
        toc[0].children[0].target,
        Some(Target::new("OEBPS/text/ch1.xhtml", Some("unter".into())))
    );
    assert_eq!(toc[1].label, "Nur Struktur");
    assert_eq!(toc[1].target, None);
    assert_eq!(toc[1].children.len(), 1);
    assert_eq!(toc[1].children[0].label, "Kapitel Drei");
    assert_eq!(
        toc[1].children[0].target,
        Some(Target::new("OEBPS/text/ch3.xhtml", None))
    );
}

#[test]
fn ncx_selected_by_manifest_media_type_when_spine_has_no_toc() {
    // HTML5-ish spine without `toc` attribute; NCX discovered via media type.
    let manifest = r#"
        <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
        <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    "#;
    let opf = package_xml(
        "2.0",
        "NCX per Typ",
        manifest,
        "",
        r#"<itemref idref="ch1"/>"#,
    );
    let ncx = r#"<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/"><navMap>
      <navPoint id="a"><navLabel><text>Eins</text></navLabel><content src="text/ch1.xhtml#f"/></navPoint>
    </navMap></ncx>"#;
    let bytes = epub_with(
        opf,
        &[
            ("OEBPS/toc.ncx", ncx),
            ("OEBPS/text/ch1.xhtml", &xhtml("K1", "<p>x</p>")),
        ],
    );
    let book = EpubBook::open_bytes(bytes).expect("open");
    let toc = book.index().toc.as_ref().expect("toc");
    assert_eq!(toc[0].label, "Eins");
    assert_eq!(
        toc[0].target,
        Some(Target::new("OEBPS/text/ch1.xhtml", Some("f".into())))
    );
}

// ---------------------------------------------------------------------------
// Container, package and spine errors
// ---------------------------------------------------------------------------

#[test]
fn container_and_package_errors() {
    // Missing container.xml.
    let error = assert_error(
        EpubBook::open_bytes(z(&[("mimetype", "application/epub+zip")])),
        ErrorKind::MissingContainer,
    );
    assert_eq!(error.kind, ErrorKind::MissingContainer);

    // Container without rootfile.
    let container = r#"<container><rootfiles></rootfiles></container>"#;
    assert_error(
        EpubBook::open_bytes(z(&[("META-INF/container.xml", container)])),
        ErrorKind::MissingContainer,
    );

    // Container with rootfile lacking full-path.
    let container = r#"<container><rootfiles><rootfile media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    assert_error(
        EpubBook::open_bytes(z(&[("META-INF/container.xml", container)])),
        ErrorKind::MissingContainer,
    );

    // Malformed container XML.
    let container = r#"<container><rootfiles><rootfile full-path="a.opf""#;
    assert_error(
        EpubBook::open_bytes(z(&[("META-INF/container.xml", container)])),
        ErrorKind::Xml,
    );

    // Rootfile points to a missing package.
    let container = container_xml("OEBPS/missing.opf");
    assert_error(
        EpubBook::open_bytes(z(&[
            ("mimetype", "application/epub+zip"),
            ("META-INF/container.xml", &container),
        ])),
        ErrorKind::MissingPackage,
    );

    // Rootfile escapes the archive.
    let container = container_xml("../evil.opf");
    assert_error(
        EpubBook::open_bytes(z(&[
            ("mimetype", "application/epub+zip"),
            ("META-INF/container.xml", &container),
        ])),
        ErrorKind::MissingPackage,
    );

    // Percent-encoded full-path is decoded.
    let opf = package_xml(
        "3.0",
        "Encoded Path",
        r#"<item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>"#,
        "",
        r#"<itemref idref="ch1"/>"#,
    );
    let encoded_container = container_xml("OEBPS%2Fcontent.opf");
    let bytes = z(&[
        ("mimetype", "application/epub+zip"),
        ("META-INF/container.xml", &encoded_container),
        ("OEBPS/content.opf", &opf),
        ("OEBPS/text/ch1.xhtml", &xhtml("K1", "<p>x</p>")),
    ]);
    let book = EpubBook::open_bytes(bytes).expect("percent-encoded container path");
    assert_eq!(book.index().chapters[0].path, "OEBPS/text/ch1.xhtml");

    // Rootfile without media-type still works as fallback.
    let container = r#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#;
    let bytes = z(&[
        ("mimetype", "application/epub+zip"),
        ("META-INF/container.xml", container),
        ("OEBPS/content.opf", &opf),
        ("OEBPS/text/ch1.xhtml", &xhtml("K1", "<p>x</p>")),
    ]);
    assert!(EpubBook::open_bytes(bytes).is_ok());

    // Malformed OPF XML.
    let bytes = epub_with("<package><manifest>".to_owned(), &[]);
    assert_error(EpubBook::open_bytes(bytes), ErrorKind::Xml);

    // OPF root is not <package>.
    let bytes = epub_with("<notpackage><manifest/></notpackage>".to_owned(), &[]);
    assert_error(EpubBook::open_bytes(bytes), ErrorKind::Xml);

    // OPF without spine.
    let opf = r#"<package xmlns="http://www.idpf.org/2007/opf"><metadata/><manifest/></package>"#;
    assert_error(
        EpubBook::open_bytes(epub_with(opf.to_owned(), &[])),
        ErrorKind::MissingSpine,
    );

    // Spine with only non-XHTML items.
    let opf = package_xml(
        "3.0",
        "Kein Text",
        r#"<item id="css" href="style.css" media-type="text/css"/>"#,
        "",
        r#"<itemref idref="css"/>"#,
    );
    assert_error(
        EpubBook::open_bytes(epub_with(opf, &[("OEBPS/style.css", "a{}")])),
        ErrorKind::MissingSpine,
    );

    // Spine items with linear="no" are included in spine order.
    let opf = package_xml(
        "3.0",
        "Nicht linear",
        r#"<item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>"#,
        "",
        r#"<itemref idref="ch1" linear="no"/>"#,
    );
    let book = EpubBook::open_bytes(epub_with(
        opf,
        &[("OEBPS/text/ch1.xhtml", &xhtml("K1", "<p>x</p>"))],
    ))
    .expect("linear=no item must remain addressable");
    assert_eq!(book.index().chapters.len(), 1);
    assert_eq!(book.index().chapters[0].path, "OEBPS/text/ch1.xhtml");

    // Spine referencing unknown manifest ids.
    let opf = package_xml("3.0", "Leer", "", "", r#"<itemref idref="nope"/>"#);
    assert_error(
        EpubBook::open_bytes(epub_with(opf, &[])),
        ErrorKind::MissingSpine,
    );
}

#[test]
fn title_fallback_and_metadata_decoding() {
    // Missing dc:title -> Untitled.
    let opf = package_xml(
        "3.0",
        "",
        r#"<item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>"#,
        "",
        r#"<itemref idref="ch1"/>"#,
    );
    let bytes = epub_with(opf, &[("OEBPS/text/ch1.xhtml", &xhtml("K1", "<p>x</p>"))]);
    let book = EpubBook::open_bytes(bytes).expect("open without title");
    assert_eq!(book.index().title, "Untitled");

    // Whitespace-only title -> Untitled.
    let opf = package_xml(
        "3.0",
        "  \n\t ",
        r#"<item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>"#,
        "",
        r#"<itemref idref="ch1"/>"#,
    );
    let bytes = epub_with(opf, &[("OEBPS/text/ch1.xhtml", &xhtml("K1", "<p>x</p>"))]);
    let book = EpubBook::open_bytes(bytes).expect("open with blank title");
    assert_eq!(book.index().title, "Untitled");

    // Entities, numeric references and whitespace collapse in titles.
    let manifest = r#"<item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>"#;
    let spine = r#"<itemref idref="ch1"/>"#;
    let opf = package_xml(
        "3.0",
        "Gr&auml;&szlig;e&nbsp;&#x20AC;  &amp;  &#8364; &unbekannt;",
        manifest,
        "",
        spine,
    );
    let bytes = epub_with(opf, &[("OEBPS/text/ch1.xhtml", &xhtml("K1", "<p>x</p>"))]);
    let book = EpubBook::open_bytes(bytes).expect("open with entities");
    assert_eq!(book.index().title, "Gräße € & € &unbekannt;");
}

// ---------------------------------------------------------------------------
// Broken archives and I/O mapping
// ---------------------------------------------------------------------------

#[test]
fn broken_archives_are_typed() {
    assert_error(EpubBook::open_bytes(Vec::new()), ErrorKind::NotEpub);
    assert_error(
        EpubBook::open_bytes(b"this is definitely not a zip file".to_vec()),
        ErrorKind::NotEpub,
    );

    let valid = simple_book();
    for cut in [12usize, valid.len() / 2, valid.len() - 4] {
        let error = assert_error(
            EpubBook::open_bytes(valid[..cut].to_vec()),
            ErrorKind::InvalidArchive,
        );
        assert_eq!(error.kind, ErrorKind::InvalidArchive);
    }

    // A bare ZIP that is not an EPUB -> missing container.
    let empty_zip = z(&[("readme.txt", "hello")]);
    assert_error(EpubBook::open_bytes(empty_zip), ErrorKind::MissingContainer);
}

#[test]
fn open_from_disk_and_io_errors() {
    let missing_path = PathBuf::from("Z:\\definitely\\missing\\e-reader-test.epub");
    let error = match EpubBook::open(&missing_path) {
        Ok(_) => panic!("expected error"),
        Err(error) => error,
    };
    assert_eq!(error.kind, ErrorKind::FileNotFound);
    assert_eq!(
        error.params.get("path").map(String::as_str),
        Some(missing_path.display().to_string().as_str())
    );

    let dir = std::env::temp_dir();
    let file_path = dir.join(format!(
        "e-reader-epub-test-{}-{}.epub",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let bytes = simple_book();
    std::fs::write(&file_path, &bytes).expect("write temp epub");
    let opened = EpubBook::open(&file_path);
    let _ = std::fs::remove_file(&file_path);
    let book = opened.expect("open temp file");
    assert_eq!(book.index().title, "Einfaches Buch");
    assert!(book
        .chapter("OEBPS/text/ch1.xhtml")
        .expect("chapter from disk")
        .xhtml
        .contains("MARKER-KAPITEL-EINS"));
}

// ---------------------------------------------------------------------------
// DRM / encryption
// ---------------------------------------------------------------------------

#[test]
fn encryption_descriptor_and_encrypted_entries_are_rejected() {
    let mut entries = base_entries(package_xml(
        "3.0",
        "Verschlüsselt",
        r#"<item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>"#,
        "",
        r#"<itemref idref="ch1"/>"#,
    ));
    entries.push((
        "META-INF/encryption.xml".into(),
        b"<encryption xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"/>".to_vec(),
    ));
    entries.push((
        "OEBPS/text/ch1.xhtml".into(),
        xhtml("K1", "<p>x</p>").into_bytes(),
    ));
    assert_error(
        EpubBook::open_bytes(zip_owned(&entries)),
        ErrorKind::UnsupportedDrm,
    );

    // Case-insensitive descriptor name.
    let entries = vec![
        ("mimetype".to_owned(), b"application/epub+zip".to_vec()),
        (
            "meta-inf/ENCRYPTION.xml".to_owned(),
            b"<encryption/>".to_vec(),
        ),
    ];
    assert_error(
        EpubBook::open_bytes(zip_owned(&entries)),
        ErrorKind::UnsupportedDrm,
    );

    // Encrypted ZIP entry flag (CRC/encryption bit in local + central header).
    let mut bytes = z(&[("mimetype", "application/epub+zip")]);
    assert_eq!(&bytes[0..4], b"PK\x03\x04");
    bytes[6] |= 1;
    let central = bytes
        .windows(4)
        .position(|window| window == b"PK\x01\x02")
        .expect("central directory header");
    bytes[central + 8] |= 1;
    assert_error(EpubBook::open_bytes(bytes), ErrorKind::UnsupportedDrm);
}

// ---------------------------------------------------------------------------
// Limits
// ---------------------------------------------------------------------------

#[test]
fn entry_count_entry_size_total_and_xml_depth_limits() {
    // Entry count limit.
    let bytes = z(&[
        ("mimetype", "application/epub+zip"),
        (
            "META-INF/container.xml",
            &container_xml("OEBPS/content.opf"),
        ),
        ("OEBPS/content.opf", "<package/>"),
    ]);
    let error = EpubBook::open_bytes_with_limits(
        bytes,
        Limits {
            max_entries: 2,
            ..Limits::default()
        },
    )
    .err()
    .expect("entry count limit");
    assert_limit(&error, "2 ZIP entries");
    assert_eq!(error.kind, ErrorKind::LimitExceeded);

    // XML nesting depth limit hit in container.xml (container>rootfiles>rootfile).
    let book_bytes = simple_book();
    let error = EpubBook::open_bytes_with_limits(
        book_bytes.clone(),
        Limits {
            max_xml_depth: 2,
            ..Limits::default()
        },
    )
    .err()
    .expect("xml depth limit");
    assert_limit(&error, "XML nesting depth 2");

    // Per-entry size limit: container and OPF fit, chapter does not.
    let opf = package_xml(
        "3.0",
        "Limit",
        r#"<item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>"#,
        "",
        r#"<itemref idref="ch1"/>"#,
    );
    let chapter = format!("<html><body><p>{}</p></body></html>", "A".repeat(4000));
    let entries = base_entries(opf);
    let container_len = entries[1].1.len();
    let opf_len = entries[2].1.len();
    let mut entries2 = entries.clone();
    entries2.push(("OEBPS/text/ch1.xhtml".into(), chapter.into_bytes()));
    let size_bytes = zip_owned(&entries2);
    let max_entry = (container_len.max(opf_len) + 20) as u64;
    assert!(max_entry < 4000);
    let limits = Limits {
        max_entry_bytes: max_entry,
        ..Limits::default()
    };
    let book =
        EpubBook::open_bytes_with_limits(size_bytes.clone(), limits).expect("open within limits");
    let error = book.chapter("OEBPS/text/ch1.xhtml").unwrap_err();
    assert_limit(&error, &max_entry.to_string());
    assert_eq!(error.kind, ErrorKind::LimitExceeded);

    // Total extracted-bytes limit hit while reading the OPF.
    let total = (container_len + opf_len) as u64 - 1;
    let limits = Limits {
        max_total_bytes: total,
        ..Limits::default()
    };
    let error = EpubBook::open_bytes_with_limits(size_bytes.clone(), limits)
        .err()
        .expect("total budget exceeded");
    assert_limit(&error, &total.to_string());

    // Total budget resets per chapter call and rejects an oversized chapter.
    let small_budget = (container_len + opf_len + 10) as u64;
    let limits = Limits {
        max_total_bytes: small_budget,
        ..Limits::default()
    };
    let book =
        EpubBook::open_bytes_with_limits(size_bytes.clone(), limits).expect("open small budget");
    let error = book.chapter("OEBPS/text/ch1.xhtml").unwrap_err();
    assert_limit(&error, &small_budget.to_string());

    // The unmodified simple book still opens with default limits.
    assert!(EpubBook::open_bytes(book_bytes).is_ok());
}

#[test]
fn resource_size_limit_is_enforced() {
    let opf = package_xml(
        "3.0",
        "Bildlimit",
        r#"<item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>"#,
        "",
        r#"<itemref idref="ch1"/>"#,
    );
    let mut entries = base_entries(opf);
    let container_len = entries[1].1.len();
    let opf_len = entries[2].1.len();
    entries.push((
        "OEBPS/text/ch1.xhtml".into(),
        xhtml("K1", "<p>x</p>").into_bytes(),
    ));
    entries.push(("OEBPS/images/big.png".into(), vec![7u8; 5000]));
    let bytes = zip_owned(&entries);
    let max_entry = (container_len.max(opf_len) + 20) as u64;
    assert!(max_entry < 5000);
    let book = EpubBook::open_bytes_with_limits(
        bytes,
        Limits {
            max_entry_bytes: max_entry,
            ..Limits::default()
        },
    )
    .expect("open");
    let error = book.resource("OEBPS/images/big.png").unwrap_err();
    assert_limit(&error, &max_entry.to_string());
}

#[test]
fn xml_depth_limit_direct_and_nested_container() {
    let deep = format!("{}x{}", "<a>".repeat(5), "</a>".repeat(5));
    let limits = Limits {
        max_xml_depth: 4,
        ..Limits::default()
    };
    let error = xml::parse_document(&deep, limits).unwrap_err();
    assert_limit(&error, "XML nesting depth 4");

    let ok = "<a><b><c><d>x</d></c></b></a>";
    let limits = Limits {
        max_xml_depth: 4,
        ..Limits::default()
    };
    assert!(xml::parse_document(ok, limits).is_ok());

    // Deeply nested element inside the OPF metadata propagates LimitExceeded.
    let nested = format!("{}x{}", "<div>".repeat(120), "</div>".repeat(120));
    let manifest = r#"<item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>"#;
    let opf = format!(
        r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0">
        <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{nested}</dc:title></metadata>
        <manifest>{manifest}</manifest><spine><itemref idref="ch1"/></spine></package>"#
    );
    let bytes = epub_with(opf, &[("OEBPS/text/ch1.xhtml", &xhtml("K1", "<p>x</p>"))]);
    let error = EpubBook::open_bytes(bytes).err().expect("depth limit");
    assert_limit(&error, "XML nesting depth 100");
}

// ---------------------------------------------------------------------------
// Traversal and unsafe paths
// ---------------------------------------------------------------------------

#[test]
fn traversal_absolute_paths_and_unsafe_entries_are_rejected() {
    let manifest = r#"
        <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
        <item id="bad1" href="../../outside.xhtml" media-type="application/xhtml+xml"/>
        <item id="bad2" href="%2e%2e/%2e%2e/outside2.xhtml" media-type="application/xhtml+xml"/>
        <item id="img" href="images/pic.png" media-type="image/png"/>
        <item id="abs" href="/OEBPS/text/abs.xhtml" media-type="application/xhtml+xml"/>
    "#;
    let spine = r#"
        <itemref idref="ch1"/>
        <itemref idref="bad1"/>
        <itemref idref="bad2"/>
        <itemref idref="abs"/>
    "#;
    let opf = package_xml("3.0", "Traversal", manifest, "", spine);
    let mut entries = base_entries(opf);
    entries.push((
        "OEBPS/text/ch1.xhtml".into(),
        xhtml("K1", "<p>ok</p>").into_bytes(),
    ));
    entries.push((
        "OEBPS/text/abs.xhtml".into(),
        xhtml("Abs", "<p>abs</p>").into_bytes(),
    ));
    entries.push(("OEBPS/images/pic.png".into(), vec![1, 2, 3]));
    entries.push(("../evil.xhtml".into(), b"evil".to_vec()));
    entries.push(("/absolute.xhtml".into(), b"absolute".to_vec()));
    entries.push(("OEBPS/../sneaky.xhtml".into(), b"sneaky".to_vec()));
    entries.push(("C:/drive.xhtml".into(), b"drive".to_vec()));
    entries.push(("inside-evil.xhtml".into(), b"inside".to_vec()));
    let bytes = zip_owned(&entries);

    let book = EpubBook::open_bytes(bytes).expect("open with unsafe entries present");
    let paths: Vec<&str> = book
        .index()
        .chapters
        .iter()
        .map(|chapter| chapter.path.as_str())
        .collect();
    assert_eq!(
        paths,
        vec!["OEBPS/text/ch1.xhtml", "OEBPS/text/abs.xhtml"],
        "escaping spine items are skipped; root-relative href stays inside the archive"
    );

    for bad in [
        "../evil.xhtml",
        "/absolute.xhtml",
        "absolute.xhtml",
        "OEBPS/../sneaky.xhtml",
        "sneaky.xhtml",
        "C:/drive.xhtml",
        "../../etc/passwd",
        "",
    ] {
        let error = book.chapter(bad).unwrap_err();
        assert_eq!(error.kind, ErrorKind::MissingChapter, "chapter({bad:?})");
        let error = book.resource(bad).unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidImage, "resource({bad:?})");
    }

    // Root-relative reference resolves inside the archive root.
    assert!(book.chapter("OEBPS/text/abs.xhtml").is_ok());
    let image = book.resource("OEBPS/images/pic.png").expect("image");
    assert_eq!(image.data, vec![1, 2, 3]);
    // Leading slash on lookup stays inside the archive as well.
    assert_eq!(
        book.resource("/OEBPS/images/pic.png")
            .expect("leading slash lookup")
            .path,
        "OEBPS/images/pic.png"
    );
}

#[test]
fn duplicate_entries_use_first_and_percent_paths_resolve() {
    let manifest = r#"
        <item id="ch1" href="text/ch%201.xhtml" media-type="application/xhtml+xml"/>
        <item id="ch2" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    "#;
    let opf = package_xml(
        "3.0",
        "Relativ",
        manifest,
        "",
        r#"<itemref idref="ch1"/><itemref idref="ch2"/>"#,
    );
    let mut entries = base_entries(opf);
    entries.push((
        "OEBPS/text/ch 1.xhtml".into(),
        xhtml("Erste", "<p>FIRST</p>").into_bytes(),
    ));
    entries.push((
        "OEBPS/text/ch1.xhtml".into(),
        xhtml("Zweite", "<p>SECOND</p>").into_bytes(),
    ));
    entries.push((
        "OEBPS/text/./ch1.xhtml".into(),
        xhtml("Duplikat", "<p>DUPLICATE</p>").into_bytes(),
    ));
    let bytes = zip_owned(&entries);
    let book = EpubBook::open_bytes(bytes).expect("open");
    assert_eq!(book.index().chapters[0].path, "OEBPS/text/ch 1.xhtml");
    assert_eq!(book.index().chapters[1].path, "OEBPS/text/ch1.xhtml");
    assert!(book
        .chapter("OEBPS/text/ch 1.xhtml")
        .expect("percent decoded manifest path")
        .xhtml
        .contains("FIRST"));
    let second = book
        .chapter("OEBPS/text/ch1.xhtml")
        .expect("second chapter");
    assert!(
        second.xhtml.contains("SECOND"),
        "first matching entry must win"
    );
}

// ---------------------------------------------------------------------------
// Encoding, entities and XML hardening
// ---------------------------------------------------------------------------

#[test]
fn chapter_encoding_handling() {
    let manifest = r#"
        <item id="utf8" href="text/utf8.xhtml" media-type="application/xhtml+xml"/>
        <item id="utf16" href="text/utf16.xhtml" media-type="application/xhtml+xml"/>
        <item id="invalid" href="text/invalid.xhtml" media-type="application/xhtml+xml"/>
    "#;
    let spine = r#"<itemref idref="utf8"/><itemref idref="utf16"/><itemref idref="invalid"/>"#;
    let opf = package_xml("3.0", "Kodierung", manifest, "", spine);
    let mut entries = base_entries(opf);

    let utf8 = "<html><body><p>Grüße €</p></body></html>";
    entries.push(("OEBPS/text/utf8.xhtml".into(), utf8.as_bytes().to_vec()));

    let utf16_source = "<html><body><p>UTF16-ZIELSATZ</p></body></html>";
    let mut utf16_bytes = vec![0xFF, 0xFE];
    for unit in utf16_source.encode_utf16() {
        utf16_bytes.extend_from_slice(&unit.to_le_bytes());
    }
    entries.push(("OEBPS/text/utf16.xhtml".into(), utf16_bytes));

    let mut invalid = b"<html><body><p>bad ".to_vec();
    invalid.push(0xFF);
    invalid.extend_from_slice(b" byte</p></body></html>");
    entries.push(("OEBPS/text/invalid.xhtml".into(), invalid));

    let book = EpubBook::open_bytes(zip_owned(&entries)).expect("open");
    let utf8_chapter = book.chapter("OEBPS/text/utf8.xhtml").expect("utf8");
    assert!(utf8_chapter.xhtml.contains("Grüße €"));
    let utf16_chapter = book.chapter("OEBPS/text/utf16.xhtml").expect("utf16");
    assert!(utf16_chapter.xhtml.contains("UTF16-ZIELSATZ"));
    let invalid_chapter = book.chapter("OEBPS/text/invalid.xhtml").expect("invalid");
    assert!(invalid_chapter.xhtml.contains("bad \u{FFFD} byte"));
}

#[test]
fn external_entities_are_never_resolved() {
    let manifest = r#"<item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>"#;
    let opf = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE package [<!ENTITY xxe SYSTEM "file:///C:/Windows/win.ini">]>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Titel &xxe; Ende</dc:title>
  </metadata>
  <manifest>{manifest}</manifest>
  <spine><itemref idref="ch1"/></spine>
</package>"#
    );
    let bytes = epub_with(opf, &[("OEBPS/text/ch1.xhtml", &xhtml("K1", "<p>x</p>"))]);
    let book = EpubBook::open_bytes(bytes).expect("open with external entity reference");
    assert_eq!(book.index().title, "Titel &xxe; Ende");
}

#[test]
fn xml_parser_entities_text_and_errors() {
    let limits = Limits::default();
    let doc = r#"<?xml version="1.0"?>
<!DOCTYPE root>
<root attr="a&amp;b&nbsp;c&unknown;d" other='&#x41;&#66;'>
  <!-- comment -->
  <child>text &lt;tag&gt; &amp; &#x20AC; &unbekannt; <![CDATA[<raw>&x]]></child>
  <empty/>
</root>"#;
    let root = xml::parse_document(doc, limits).expect("parse");
    assert_eq!(root.local(), "root");
    assert_eq!(root.attr("attr"), Some("a&b\u{00A0}c&unknown;d"));
    assert_eq!(root.attr("other"), Some("AB"));
    let child = root.child("child").expect("child");
    assert_eq!(child.all_text(), "text <tag> & € &unbekannt; <raw>&x");
    assert!(root.child("empty").is_some());
    assert_eq!(xml::collapse_whitespace("  a \n\t b\u{00A0}c  "), "a b c");
    assert_eq!(xml::decode_entity("#x20AC"), Some('€'));
    assert_eq!(xml::decode_entity("#8364"), Some('€'));
    assert_eq!(xml::decode_entity("eacute"), Some('é'));
    assert_eq!(xml::decode_entity("unbekannt"), None);
    assert_eq!(xml::decode_entity("#0"), None);
    assert_eq!(xml::local_name("dc:title"), "title");
    assert_eq!(xml::local_name("title"), "title");

    for bad in ["", "<a><b></a>", "<a/><b/>", "\u{0}"] {
        let error = xml::parse_document(bad, limits).err();
        assert!(
            error.is_some(),
            "expected XML error for malformed input {bad:?}"
        );
        if let Some(error) = error {
            assert_eq!(error.kind, ErrorKind::Xml, "input {bad:?}");
        }
    }

    assert_eq!(xml::decode_text(b"\xEF\xBB\xBFabc"), "abc");
    assert_eq!(xml::decode_text(&[0xFF, 0xFE, b'A', 0x00]), "A");
    assert_eq!(xml::decode_text(&[0xFE, 0xFF, 0x00, b'B']), "B");
    assert!(xml::decode_text(&[0x61, 0xFF]).starts_with('a'));
}

#[test]
fn epub2_root_package_indexes_non_linear_cover_and_all_chapters() {
    let chapters = [
        ("CoverPage.html", "Cover"),
        ("title.html", "Title"),
        ("toc.html", "Table of Contents"),
        ("chapter-1.html", "One"),
        ("chapter-2.html", "Two"),
        ("chapter-3.html", "Three"),
        ("chapter-4.html", "Epilogue"),
    ];
    let mut entries = vec![
        ("mimetype".into(), b"application/epub+zip".to_vec()),
        (
            "META-INF/container.xml".into(),
            container_xml("book.opf").into_bytes(),
        ),
    ];
    let mut manifest =
        String::from(r#"<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>"#);
    let mut spine = String::new();
    let mut ncx = String::from(
        r#"<!DOCTYPE ncx SYSTEM "ncx.dtd"><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/"><navMap>"#,
    );
    for (i, (path, title)) in chapters.iter().enumerate() {
        manifest.push_str(&format!(
            r#"<item id="c{i}" href="{path}" media-type="application/xhtml+xml"/>"#
        ));
        let attr = if i == 0 { r#" linear="no""# } else { "" };
        spine.push_str(&format!(r#"<itemref idref="c{i}"{attr}/>"#));
        ncx.push_str(&format!(r#"<navPoint id="p{i}"><navLabel><text>{title}</text></navLabel><content src="{path}"/></navPoint>"#));
        entries.push((path.to_string(), xhtml("Test", "<p>Text</p>").into_bytes()));
    }
    ncx.push_str("</navMap></ncx>");
    let opf = package_xml("2.0", "Testbuch", &manifest, r#" toc="ncx""#, &spine);
    entries.push(("book.opf".into(), opf.into_bytes()));
    entries.push(("toc.ncx".into(), ncx.into_bytes()));
    let book = EpubBook::open_bytes(zip_owned(&entries)).unwrap();
    let index = book.index();
    assert_eq!(index.title, "Testbuch");
    let toc = index.toc.as_ref().expect("NCX toc with DOCTYPE");
    assert_eq!(toc.len(), chapters.len());
    assert_eq!(index.chapters.len(), chapters.len());
    for (i, (path, title)) in chapters.into_iter().enumerate() {
        assert_eq!(index.chapters[i].path, path);
        assert_eq!(index.chapters[i].title.as_deref(), Some(title));
        assert_eq!(toc[i].target, Some(Target::new(path, None)));
        assert_eq!(index.chapter_index(path), Some(i));
        let source = book.chapter(path).unwrap();
        assert_eq!(source.path, path);
        assert!(source.xhtml.contains("<html"));
    }
}

// ---------------------------------------------------------------------------
// Concurrency / trait requirements
// ---------------------------------------------------------------------------

#[test]
fn book_is_clone_send_sync_and_parallel_access_works() {
    fn assert_traits<T: Clone + Send + Sync + 'static>() {}
    assert_traits::<EpubBook>();

    let book = EpubBook::open_bytes(simple_book()).expect("open");
    let book_id = book.index().id.clone();
    let mut handles = Vec::new();
    for _ in 0..4 {
        let cloned = book.clone();
        let expected_id = book_id.clone();
        handles.push(std::thread::spawn(move || {
            assert_eq!(cloned.index().id, expected_id);
            let chapter = cloned.chapter("OEBPS/text/ch1.xhtml").expect("chapter");
            assert!(chapter.xhtml.contains("MARKER-KAPITEL-EINS"));
            let error = cloned.chapter("OEBPS/missing.xhtml").unwrap_err();
            assert_eq!(error.kind, ErrorKind::MissingChapter);
        }));
    }
    for handle in handles {
        handle.join().expect("worker thread");
    }
}

#[test]
fn limit_kind_error_message_and_helpers() {
    let limits = Limits {
        max_entries: 7,
        max_entry_bytes: 11,
        max_total_bytes: 13,
        max_xml_depth: 17,
    };
    for (kind, needle) in [
        (LimitKind::Entries, "7"),
        (LimitKind::EntryBytes, "11"),
        (LimitKind::TotalBytes, "13"),
        (LimitKind::XmlDepth, "17"),
    ] {
        let error = super::limits::limit_error(&limits, kind);
        assert_limit(&error, needle);
    }
}
