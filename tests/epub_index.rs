//! Integration tests for the EPUB indexing API (`e_reader::epub::EpubBook`)
//! against the generated fixture books.

mod common;

use std::collections::BTreeSet;
use std::fs;

use common::fixture;
use e_reader::epub::EpubBook;
use e_reader::model::{BookIndex, ErrorKind, Target, TocNode};
use image::ImageFormat;
use sha2::{Digest, Sha256};

fn hex_sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn flatten_toc(nodes: &[TocNode]) -> Vec<(usize, &TocNode)> {
    fn walk<'a>(nodes: &'a [TocNode], depth: usize, out: &mut Vec<(usize, &'a TocNode)>) {
        for node in nodes {
            out.push((depth, node));
            walk(&node.children, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(nodes, 0, &mut out);
    out
}

fn toc_targets(index: &BookIndex) -> BTreeSet<(String, Option<String>)> {
    let mut out = BTreeSet::new();
    if let Some(toc) = &index.toc {
        for (_, node) in flatten_toc(toc) {
            if let Some(target) = &node.target {
                out.insert((target.path.clone(), target.fragment.clone()));
            }
        }
    }
    out
}

#[test]
fn epub2_nested_index_toc_spine_and_id() {
    let path = fixture("epub2_nested.epub");
    let bytes = fs::read(&path).expect("read fixture");
    let book = EpubBook::open(&path).expect("epub2_nested opens");

    let index = book.index();
    assert_eq!(index.title, "Verschachteltes Testbuch (EPUB 2)");
    assert_eq!(
        index.id,
        hex_sha256(&bytes),
        "book id must be the SHA-256 of the file bytes"
    );
    assert_eq!(index.id.len(), 64);
    assert_eq!(book.index().id, index.id, "index is stable across calls");

    let chapter_paths: Vec<&str> = index.chapters.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(
        chapter_paths,
        [
            "OEBPS/text/ch1.xhtml",
            "OEBPS/text/ch2.xhtml",
            "OEBPS/text/ch3.xhtml"
        ],
        "spine order must be kept even though the NCX skips chapter 2"
    );
    assert_eq!(index.chapter_index("OEBPS/text/ch2.xhtml"), Some(1));
    assert_eq!(index.chapter_index("OEBPS/text/ch3.xhtml"), Some(2));
    assert_eq!(index.chapter_index("OEBPS/text/missing.xhtml"), None);

    assert!(index.has_toc());
    let toc = index.toc.as_ref().expect("toc present");
    assert_eq!(
        toc.len(),
        2,
        "top level: chapter 1 (with subchapter) and chapter 3"
    );
    let first = &toc[0];
    assert!(
        first.label.contains("Kapitel 1"),
        "label was {:?}",
        first.label
    );
    assert_eq!(
        first.target,
        Some(Target::new("OEBPS/text/ch1.xhtml", None)),
        "chapter 1 target"
    );
    assert_eq!(first.children.len(), 1);
    let sub = &first.children[0];
    assert!(
        sub.label.contains("Unterkapitel"),
        "label was {:?}",
        sub.label
    );
    assert_eq!(
        sub.target,
        Some(Target::new(
            "OEBPS/text/ch1.xhtml",
            Some("unterkapitel".into())
        )),
        "nested subchapter keeps its fragment"
    );
    assert!(sub.children.is_empty());

    let last = &toc[1];
    assert!(
        last.label.contains("Kapitel 3"),
        "label was {:?}",
        last.label
    );
    assert_eq!(last.target, Some(Target::new("OEBPS/text/ch3.xhtml", None)));
    assert!(last.children.is_empty());

    let targets = toc_targets(index);
    assert!(
        !targets
            .iter()
            .any(|(path, _)| path == "OEBPS/text/ch2.xhtml"),
        "NCX skips chapter 2"
    );
    assert_eq!(targets.len(), 3);
}

#[test]
fn epub2_nested_chapters_are_readable() {
    let book = EpubBook::open(&fixture("epub2_nested.epub")).expect("open");
    let ch1 = book.chapter("OEBPS/text/ch1.xhtml").expect("chapter 1");
    assert_eq!(ch1.path, "OEBPS/text/ch1.xhtml");
    assert!(ch1.xhtml.contains("EPUB2-ZIELSATZ-KAPITEL-1"));
    assert!(ch1.xhtml.contains("EPUB2-ZIELSATZ-UNTERKAPITEL"));
    assert!(ch1.xhtml.contains("id=\"unterkapitel\""));

    let ch2 = book
        .chapter("OEBPS/text/ch2.xhtml")
        .expect("chapter 2 (spine only)");
    assert!(ch2.xhtml.contains("EPUB2-ZIELSATZ-KAPITEL-2-NUR-SPINE"));

    let ch3 = book.chapter("OEBPS/text/ch3.xhtml").expect("chapter 3");
    assert!(ch3.xhtml.contains("EPUB2-ZIELSATZ-KAPITEL-3"));

    // A chapter that is not in the archive is a typed error with the path.
    let missing = book.chapter("OEBPS/text/nope.xhtml").unwrap_err();
    assert_eq!(missing.kind, ErrorKind::MissingChapter);
    assert_eq!(
        missing.params.get("path").map(String::as_str),
        Some("OEBPS/text/nope.xhtml")
    );
}

#[test]
fn open_bytes_matches_open() {
    let path = fixture("epub2_nested.epub");
    let bytes = fs::read(&path).expect("read fixture");
    let from_file = EpubBook::open(&path).expect("open path");
    let from_memory = EpubBook::open_bytes(bytes).expect("open bytes");
    assert_eq!(from_file.index(), from_memory.index());
    assert_eq!(
        from_file.chapter("OEBPS/text/ch1.xhtml").unwrap(),
        from_memory.chapter("OEBPS/text/ch1.xhtml").unwrap()
    );
}

#[test]
fn epub3_two_ids_nav_points_to_two_fragments_in_one_file() {
    let book = EpubBook::open(&fixture("epub3_two_ids.epub")).expect("epub3_two_ids opens");
    let index = book.index();
    assert_eq!(index.title, "Zwei Anker, ein Kapitel (EPUB 3)");
    let chapter_paths: Vec<&str> = index.chapters.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(chapter_paths, ["OEBPS/text/kapitel.xhtml"]);

    let toc = index.toc.as_ref().expect("EPUB 3 nav must yield a TOC");
    assert_eq!(toc.len(), 2, "top level: Abschnitt A and Abschnitt B");
    let a = &toc[0];
    let b = &toc[1];
    assert!(a.label.contains("Abschnitt A"), "label was {:?}", a.label);
    assert!(b.label.contains("Abschnitt B"), "label was {:?}", b.label);
    assert_eq!(
        a.target,
        Some(Target::new(
            "OEBPS/text/kapitel.xhtml",
            Some("abschnitt-a".into())
        ))
    );
    assert_eq!(
        b.target,
        Some(Target::new(
            "OEBPS/text/kapitel.xhtml",
            Some("abschnitt-b".into())
        ))
    );
    assert_eq!(
        a.target.as_ref().unwrap().path,
        b.target.as_ref().unwrap().path
    );
    assert_ne!(
        a.target.as_ref().unwrap().fragment,
        b.target.as_ref().unwrap().fragment
    );
    assert!(a.children.is_empty());
    assert_eq!(b.children.len(), 1, "nested nav entry under Abschnitt B");
    let nested = &b.children[0];
    assert!(
        nested.label.contains("Ende"),
        "label was {:?}",
        nested.label
    );
    assert_eq!(
        nested.target,
        Some(Target::new("OEBPS/text/kapitel.xhtml", Some("ende".into())))
    );
    assert!(nested.children.is_empty());

    let chapter = book.chapter("OEBPS/text/kapitel.xhtml").expect("chapter");
    assert!(chapter.xhtml.contains("EPUB3-ZIELSATZ-A"));
    assert!(chapter.xhtml.contains("EPUB3-ZIELSATZ-B"));
    assert!(chapter.xhtml.contains("EPUB3-ZIELSATZ-ENDE"));
}

#[test]
fn epub3_two_ids_local_images_and_missing_resource() {
    let book = EpubBook::open(&fixture("epub3_two_ids.epub")).expect("open");

    let png = book
        .resource("OEBPS/images/bild.png")
        .expect("local PNG resource");
    assert_eq!(png.path, "OEBPS/images/bild.png");
    assert_eq!(png.media_type, "image/png");
    let decoded_png =
        image::load_from_memory_with_format(&png.data, ImageFormat::Png).expect("PNG decodes");
    assert_eq!((decoded_png.width(), decoded_png.height()), (64, 40));

    let jpeg = book
        .resource("OEBPS/images/bild.jpg")
        .expect("local JPEG resource");
    assert_eq!(jpeg.path, "OEBPS/images/bild.jpg");
    assert_eq!(jpeg.media_type, "image/jpeg");
    let decoded_jpeg =
        image::load_from_memory_with_format(&jpeg.data, ImageFormat::Jpeg).expect("JPEG decodes");
    assert_eq!((decoded_jpeg.width(), decoded_jpeg.height()), (8, 8));

    // External references are never fetched by the archive layer.
    let external = book.resource("https://example.org/fremd.png").unwrap_err();
    assert_eq!(external.kind, ErrorKind::InvalidImage);

    let missing = book
        .resource("OEBPS/images/does-not-exist.png")
        .unwrap_err();
    assert_eq!(missing.kind, ErrorKind::InvalidImage);
    assert_eq!(
        missing.params.get("path").map(String::as_str),
        Some("OEBPS/images/does-not-exist.png")
    );
}

#[test]
fn no_toc_book_has_three_spine_chapters_and_no_toc() {
    let book = EpubBook::open(&fixture("no_toc.epub")).expect("no_toc opens");
    let index = book.index();
    assert_eq!(index.title, "Buch ohne Inhaltsverzeichnis");
    assert!(!index.has_toc(), "no nav and no NCX means no TOC");
    assert!(index.toc.as_ref().is_none_or(|toc| toc.is_empty()));
    let chapter_paths: Vec<&str> = index.chapters.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(
        chapter_paths,
        [
            "OEBPS/text/k1.xhtml",
            "OEBPS/text/k2.xhtml",
            "OEBPS/text/k3.xhtml"
        ]
    );
    for (n, path) in chapter_paths.iter().enumerate() {
        let source = book.chapter(path).expect("chapter readable");
        let expected = format!("NOTOC-ZIELSATZ-{}", n + 1);
        assert!(
            source.xhtml.contains(&expected),
            "{path} should contain {expected}"
        );
    }
}

#[test]
fn epub3_with_ncx_only_uses_ncx_fallback() {
    let book = EpubBook::open(&fixture("epub3_nav_fallback_ncx.epub")).expect("fallback opens");
    let index = book.index();
    assert_eq!(index.title, "EPUB 3 mit NCX-Fallback");
    let toc = index.toc.as_ref().expect("NCX fallback must yield a TOC");
    assert_eq!(toc.len(), 2);
    assert_eq!(
        toc[0].target,
        Some(Target::new("OEBPS/text/ch1.xhtml", None))
    );
    assert_eq!(
        toc[1].target,
        Some(Target::new("OEBPS/text/ch2.xhtml", None))
    );
    assert!(
        toc[0].label.contains("Erstes Kapitel"),
        "label was {:?}",
        toc[0].label
    );
    assert!(
        toc[1].label.contains("Zweites Kapitel"),
        "label was {:?}",
        toc[1].label
    );
}

#[test]
fn missing_chapter_opens_but_chapter_two_fails_typed() {
    let book = EpubBook::open(&fixture("missing_chapter.epub")).expect("index still opens");
    let paths: Vec<&str> = book
        .index()
        .chapters
        .iter()
        .map(|c| c.path.as_str())
        .collect();
    assert_eq!(paths, ["OEBPS/text/ch1.xhtml", "OEBPS/text/ch2.xhtml"]);
    assert!(!book.index().has_toc());

    let ch1 = book
        .chapter("OEBPS/text/ch1.xhtml")
        .expect("chapter 1 exists");
    assert!(ch1.xhtml.contains("MISSING-CHAPTER-ZIELSATZ-1"));

    let err = book.chapter("OEBPS/text/ch2.xhtml").unwrap_err();
    assert_eq!(err.kind, ErrorKind::MissingChapter);
    assert_eq!(
        err.params.get("path").map(String::as_str),
        Some("OEBPS/text/ch2.xhtml")
    );
}

#[test]
fn invalid_image_book_is_readable_and_reports_missing_image() {
    let book = EpubBook::open(&fixture("invalid_image.epub")).expect("open");
    let index = book.index();
    assert_eq!(index.title, "Buch mit kaputtem Bild");
    assert_eq!(index.chapters.len(), 1);
    let chapter = book
        .chapter("OEBPS/text/bilder.xhtml")
        .expect("chapter readable");
    assert!(chapter.xhtml.contains("INVALID-IMAGE-ZIELSATZ"));
    assert!(chapter.xhtml.contains("INVALID-IMAGE-ZIELSATZ-ENDE"));

    let missing = book.resource("OEBPS/images/fehlt.png").unwrap_err();
    assert_eq!(missing.kind, ErrorKind::InvalidImage);

    // The broken PNG entry may either be rejected here or handed to the
    // reader as bytes that fail to decode; both paths must be typed/no-panic.
    match book.resource("OEBPS/images/kaputt.png") {
        Err(err) => assert_eq!(err.kind, ErrorKind::InvalidImage),
        Ok(resource) => {
            assert_eq!(resource.media_type, "image/png");
            assert!(
                image::load_from_memory_with_format(&resource.data, ImageFormat::Png).is_err(),
                "fixture kaputt.png must not decode"
            );
        }
    }
}

#[test]
fn encrypted_book_is_rejected_as_unsupported_drm() {
    let err = match EpubBook::open(&fixture("encrypted.epub")) {
        Ok(_) => panic!("encrypted.epub must not open"),
        Err(err) => err,
    };
    assert_eq!(err.kind, ErrorKind::UnsupportedDrm);
}

#[test]
fn corrupt_archive_is_rejected_typed() {
    let err = match EpubBook::open(&fixture("corrupt.epub")) {
        Ok(_) => panic!("corrupt.epub must not open"),
        Err(err) => err,
    };
    assert!(
        matches!(err.kind, ErrorKind::InvalidArchive | ErrorKind::NotEpub),
        "unexpected error kind: {:?}",
        err.kind
    );

    let bytes_err = match EpubBook::open_bytes(fs::read(fixture("corrupt.epub")).unwrap()) {
        Ok(_) => panic!("corrupt bytes must not open"),
        Err(err) => err,
    };
    assert!(matches!(
        bytes_err.kind,
        ErrorKind::InvalidArchive | ErrorKind::NotEpub
    ));
}

#[test]
fn plain_text_file_is_not_an_epub() {
    let err = match EpubBook::open_bytes(b"this is definitely not a zip archive".to_vec()) {
        Ok(_) => panic!("plain text must not open"),
        Err(err) => err,
    };
    assert!(
        matches!(err.kind, ErrorKind::NotEpub | ErrorKind::InvalidArchive),
        "unexpected error kind: {:?}",
        err.kind
    );
}

#[test]
fn missing_container_is_rejected_typed() {
    let err = match EpubBook::open(&fixture("missing_container.epub")) {
        Ok(_) => panic!("missing_container.epub must not open"),
        Err(err) => err,
    };
    assert_eq!(err.kind, ErrorKind::MissingContainer);
}

#[test]
fn nonexistent_file_maps_to_file_not_found() {
    let path = fixture("does-not-exist.epub");
    let err = match EpubBook::open(&path) {
        Ok(_) => panic!("missing file must not open"),
        Err(err) => err,
    };
    assert_eq!(err.kind, ErrorKind::FileNotFound);
    assert_eq!(err.params.get("path").map(String::as_str), path.to_str());
}

#[test]
fn zip_bomb_is_rejected_with_limit_error() {
    let err = match EpubBook::open(&fixture("bomb.epub")) {
        Err(err) => err,
        Ok(book) => {
            // If opening only indexes the metadata, reading the oversized
            // chapter must hit the entry limit instead of allocating 40 MiB.
            let chapter_err = match book.chapter("OEBPS/text/big.xhtml") {
                Ok(_) => panic!("40 MiB entry must be rejected by the size limit"),
                Err(err) => err,
            };
            assert_eq!(chapter_err.kind, ErrorKind::LimitExceeded);
            assert!(
                chapter_err
                    .params
                    .get("limit")
                    .is_some_and(|v| !v.is_empty()),
                "limit errors carry a limit parameter: {:?}",
                chapter_err.params
            );
            return;
        }
    };
    assert_eq!(err.kind, ErrorKind::LimitExceeded);
    assert!(
        err.params.get("limit").is_some_and(|v| !v.is_empty()),
        "limit errors carry a limit parameter"
    );
}
