//! Checks the generated EPUB fixtures themselves (independent of the app
//! code): valid ZIP structure, uncompressed first `mimetype`, target
//! sentences and decodable local images.

mod common;

use std::fs;
use std::io::Read;

use common::{fixture, ALL_FIXTURES, VALID_EPUB_FIXTURES};
use image::ImageFormat;

struct Entry {
    name: String,
    method: zip::CompressionMethod,
    declared_size: u64,
    data: Vec<u8>,
}

fn read_zip(name: &str) -> Vec<Entry> {
    let path = fixture(name);
    let file = fs::File::open(&path).unwrap_or_else(|e| panic!("open {name}: {e}"));
    let mut archive =
        zip::ZipArchive::new(file).unwrap_or_else(|e| panic!("{name} is not a ZIP: {e}"));
    let mut entries = Vec::new();
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).expect("zip entry");
        let entry_name = file.name().expect("entry name").into_owned();
        let method = file.compression();
        let declared_size = file.size();
        let mut data = Vec::new();
        file.read_to_end(&mut data).expect("read zip entry");
        entries.push(Entry {
            name: entry_name,
            method,
            declared_size,
            data,
        });
    }
    entries
}

fn entry<'a>(entries: &'a [Entry], name: &str) -> &'a Entry {
    entries
        .iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("entry {name} missing"))
}

fn entry_text(entries: &[Entry], name: &str) -> String {
    String::from_utf8(entry(entries, name).data.clone()).expect("utf-8 entry")
}

fn joined_texts(entries: &[Entry]) -> String {
    entries
        .iter()
        .filter(|e| {
            e.name.ends_with(".xhtml") || e.name.ends_with(".opf") || e.name.ends_with(".ncx")
        })
        .map(|e| String::from_utf8_lossy(&e.data).into_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn all_fixture_files_exist() {
    for name in ALL_FIXTURES {
        let path = fixture(name);
        let meta = fs::metadata(&path).unwrap_or_else(|e| panic!("missing fixture {name}: {e}"));
        assert!(meta.is_file(), "{name} must be a file");
        assert!(meta.len() > 0, "{name} must not be empty");
    }
}

#[test]
fn valid_archives_start_with_uncompressed_mimetype() {
    for name in VALID_EPUB_FIXTURES {
        let entries = read_zip(name);
        assert!(!entries.is_empty(), "{name}: no entries");
        let first = &entries[0];
        assert_eq!(first.name, "mimetype", "{name}: mimetype must be first");
        assert_eq!(
            first.method,
            zip::CompressionMethod::Stored,
            "{name}: mimetype must be stored uncompressed"
        );
        assert_eq!(
            first.data, b"application/epub+zip",
            "{name}: wrong mimetype"
        );
        assert_eq!(
            entries.iter().filter(|e| e.name == "mimetype").count(),
            1,
            "{name}: duplicate mimetype"
        );

        // Everything except the deliberately empty container fixture carries
        // the standard container and package document.
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert!(
            names.contains(&"OEBPS/content.opf"),
            "{name}: no package document"
        );
        if *name == "missing_container.epub" {
            assert!(
                !names.contains(&"META-INF/container.xml"),
                "{name} must not contain META-INF/container.xml"
            );
        } else {
            assert!(
                names.contains(&"META-INF/container.xml"),
                "{name}: no container.xml"
            );
            let container = entry_text(&entries, "META-INF/container.xml");
            assert!(
                container.contains("OEBPS/content.opf"),
                "{name}: container must point to the OPF"
            );
        }
    }
}

#[test]
fn corrupt_fixture_is_a_truncated_zip() {
    let path = fixture("corrupt.epub");
    let bytes = fs::read(&path).expect("read corrupt.epub");
    assert!(
        bytes.starts_with(b"PK\x03\x04"),
        "corrupt fixture should look like a truncated ZIP"
    );
    let result = zip::ZipArchive::new(std::io::Cursor::new(bytes));
    assert!(
        result.is_err(),
        "corrupt.epub must not open as a ZIP archive"
    );
}

#[test]
fn target_sentences_are_contained_in_the_fixtures() {
    let expectations: &[(&str, &[&str])] = &[
        (
            "epub2_nested.epub",
            &[
                "EPUB2-ZIELSATZ-KAPITEL-1",
                "EPUB2-ZIELSATZ-KAPITEL-2-NUR-SPINE",
                "EPUB2-ZIELSATZ-KAPITEL-3",
                "EPUB2-ZIELSATZ-UNTERKAPITEL",
            ],
        ),
        (
            "epub3_two_ids.epub",
            &[
                "EPUB3-ZIELSATZ-A",
                "EPUB3-ZIELSATZ-B",
                "EPUB3-ZIELSATZ-ENDE",
            ],
        ),
        (
            "no_toc.epub",
            &["NOTOC-ZIELSATZ-1", "NOTOC-ZIELSATZ-2", "NOTOC-ZIELSATZ-3"],
        ),
        ("missing_chapter.epub", &["MISSING-CHAPTER-ZIELSATZ-1"]),
        (
            "invalid_image.epub",
            &[
                "INVALID-IMAGE-ZIELSATZ",
                "INVALID-IMAGE-ZIELSATZ-ENDE",
                "Kaputtes Bild",
                "Fehlendes Bild",
            ],
        ),
        ("encrypted.epub", &["DRM-ZIELSATZ-1"]),
        (
            "epub3_nav_fallback_ncx.epub",
            &["FALLBACK-ZIELSATZ-1", "FALLBACK-ZIELSATZ-2"],
        ),
    ];

    for (name, sentences) in expectations {
        let entries = read_zip(name);
        let text = joined_texts(&entries);
        for sentence in *sentences {
            assert!(text.contains(sentence), "{name}: missing {sentence}");
        }
        // Every unique target sentence must appear exactly once in the book.
        for sentence in sentences.iter().filter(|s| s.contains("ZIELSATZ")) {
            let occurrences = text
                .match_indices(sentence)
                .filter(|(index, _)| {
                    let after = text[index + sentence.len()..].chars().next();
                    !after.is_some_and(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                })
                .count();
            assert_eq!(occurrences, 1, "{name}: {sentence} not unique");
        }
        assert!(
            text.contains("xmlns=\"http://www.w3.org/1999/xhtml\""),
            "{name}: XHTML namespace missing"
        );
    }
}

#[test]
fn epub2_ncx_skips_middle_chapter_and_nests_subchapter() {
    let entries = read_zip("epub2_nested.epub");
    let opf = entry_text(&entries, "OEBPS/content.opf");
    assert!(opf.contains("version=\"2.0\""), "must be EPUB 2");
    assert!(
        opf.contains("<spine toc=\"ncx\">"),
        "EPUB 2 spine must reference the NCX"
    );
    let spine_part = &opf[opf.find("<spine").expect("spine")..];
    let ch1 = spine_part.find("idref=\"ch1\"").expect("ch1 in spine");
    let ch2 = spine_part.find("idref=\"ch2\"").expect("ch2 in spine");
    let ch3 = spine_part.find("idref=\"ch3\"").expect("ch3 in spine");
    assert!(ch1 < ch2 && ch2 < ch3, "spine order must be ch1, ch2, ch3");

    let ncx = entry_text(&entries, "OEBPS/toc.ncx");
    assert!(ncx.contains("src=\"text/ch1.xhtml\""));
    assert!(
        ncx.contains("src=\"text/ch1.xhtml#unterkapitel\""),
        "nested fragment target missing"
    );
    assert!(ncx.contains("src=\"text/ch3.xhtml\""));
    assert!(!ncx.contains("ch2.xhtml"), "NCX must skip chapter 2");
    assert!(ncx.contains("Kapitel 1") && ncx.contains("Kapitel 3") && ncx.contains("Unterkapitel"));

    let ch2_xhtml = entry_text(&entries, "OEBPS/text/ch2.xhtml");
    assert!(ch2_xhtml.contains("EPUB2-ZIELSATZ-KAPITEL-2-NUR-SPINE"));
    let ch1_xhtml = entry_text(&entries, "OEBPS/text/ch1.xhtml");
    assert!(ch1_xhtml.contains("id=\"unterkapitel\""));
}

#[test]
fn epub3_two_ids_nav_formatting_links_and_images() {
    let entries = read_zip("epub3_two_ids.epub");
    let opf = entry_text(&entries, "OEBPS/content.opf");
    assert!(opf.contains("version=\"3.0\""), "must be EPUB 3");
    assert!(
        opf.contains("properties=\"nav\""),
        "nav document must be flagged"
    );
    assert!(opf.contains("images/bild.png") && opf.contains("images/bild.jpg"));

    let nav = entry_text(&entries, "OEBPS/nav.xhtml");
    assert!(
        nav.contains("epub:type=\"toc\""),
        "nav document needs a toc nav"
    );
    assert!(nav.contains("text/kapitel.xhtml#abschnitt-a"));
    assert!(nav.contains("text/kapitel.xhtml#abschnitt-b"));
    assert!(
        nav.contains("text/kapitel.xhtml#ende"),
        "nested nav entry missing"
    );

    let chapter = entry_text(&entries, "OEBPS/text/kapitel.xhtml");
    for fragment in ["id=\"abschnitt-a\"", "id=\"abschnitt-b\"", "id=\"ende\""] {
        assert!(chapter.contains(fragment), "chapter missing {fragment}");
    }
    for markup in ["<em>", "<strong>", "<ul>", "<ol>", "<blockquote>"] {
        assert!(
            chapter.contains(markup),
            "chapter missing formatting {markup}"
        );
    }
    assert!(chapter.contains("src=\"../images/bild.png\""));
    assert!(chapter.contains("src=\"../images/bild.jpg\""));
    assert!(
        chapter.contains("src=\"https://example.org/fremd.png\""),
        "external image reference missing"
    );
    assert!(
        chapter.contains("href=\"https://example.org/\""),
        "external link missing"
    );
}

#[test]
fn local_images_decode_with_the_image_crate() {
    let entries = read_zip("epub3_two_ids.epub");
    let png = entry(&entries, "OEBPS/images/bild.png");
    assert_eq!(png.method, zip::CompressionMethod::Deflated);
    let decoded_png = image::load_from_memory_with_format(&png.data, ImageFormat::Png)
        .expect("fixture PNG must decode");
    assert_eq!((decoded_png.width(), decoded_png.height()), (64, 40));

    let jpeg = entry(&entries, "OEBPS/images/bild.jpg");
    let decoded_jpeg = image::load_from_memory_with_format(&jpeg.data, ImageFormat::Jpeg)
        .expect("fixture JPEG must decode");
    assert_eq!((decoded_jpeg.width(), decoded_jpeg.height()), (8, 8));
}

#[test]
fn invalid_image_fixture_has_broken_and_missing_images() {
    let entries = read_zip("invalid_image.epub");
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert!(
        names.contains(&"OEBPS/images/kaputt.png"),
        "broken image entry missing"
    );
    assert!(
        !names.contains(&"OEBPS/images/fehlt.png"),
        "missing image must really be absent"
    );

    let broken = entry(&entries, "OEBPS/images/kaputt.png");
    assert!(
        image::load_from_memory_with_format(&broken.data, ImageFormat::Png).is_err(),
        "kaputt.png must not decode"
    );

    let chapter = entry_text(&entries, "OEBPS/text/bilder.xhtml");
    assert!(chapter.contains("src=\"../images/kaputt.png\""));
    assert!(chapter.contains("src=\"../images/fehlt.png\""));
    assert!(chapter.contains("alt=\"Kaputtes Bild\""));
    assert!(chapter.contains("alt=\"Fehlendes Bild\""));
}

#[test]
fn encrypted_fixture_contains_encryption_xml() {
    let entries = read_zip("encrypted.epub");
    let encryption = entry_text(&entries, "META-INF/encryption.xml");
    assert!(encryption.contains("EncryptedData") || encryption.contains("enc:EncryptedData"));
    assert!(encryption.contains("OEBPS/text/ch1.xhtml"));
}

#[test]
fn missing_chapter_fixture_omits_the_second_chapter() {
    let entries = read_zip("missing_chapter.epub");
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert!(names.contains(&"OEBPS/text/ch1.xhtml"));
    assert!(
        !names.contains(&"OEBPS/text/ch2.xhtml"),
        "chapter 2 must be absent from the ZIP"
    );
    let opf = entry_text(&entries, "OEBPS/content.opf");
    assert!(opf.contains("<itemref idref=\"ch1\"/>"));
    assert!(opf.contains("<itemref idref=\"ch2\"/>"));
    assert!(opf.contains("href=\"text/ch2.xhtml\""));
}

#[test]
fn no_toc_fixture_has_no_nav_or_ncx() {
    let entries = read_zip("no_toc.epub");
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert!(
        !names
            .iter()
            .any(|n| n.contains("nav") || n.contains("ncx") || n.ends_with(".ncx")),
        "{names:?}"
    );
    let opf = entry_text(&entries, "OEBPS/content.opf");
    assert!(
        !opf.contains("properties=\"nav\""),
        "no nav property expected"
    );
    assert!(!opf.contains("toc="), "no spine toc attribute expected");
    assert!(!opf.contains("dtbncx"), "no NCX manifest item expected");
    for n in 1..=3 {
        assert!(
            opf.contains(&format!("idref=\"k{n}\"")),
            "chapter k{n} missing in spine"
        );
    }
    let chapter2 = entry_text(&entries, "OEBPS/text/k2.xhtml");
    assert!(chapter2.contains("NOTOC-ZIELSATZ-2"));
}

#[test]
fn fallback_fixture_is_epub3_with_ncx_only() {
    let entries = read_zip("epub3_nav_fallback_ncx.epub");
    let opf = entry_text(&entries, "OEBPS/content.opf");
    assert!(opf.contains("version=\"3.0\""));
    assert!(opf.contains("application/x-dtbncx+xml"));
    assert!(opf.contains("toc=\"ncx\""));
    assert!(!opf.contains("properties=\"nav\""));
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert!(!names.iter().any(|n| n.contains("nav")));
    let ncx = entry_text(&entries, "OEBPS/toc.ncx");
    assert!(ncx.contains("src=\"text/ch1.xhtml\"") && ncx.contains("src=\"text/ch2.xhtml\""));
}

#[test]
fn bomb_fixture_is_small_on_disk_with_huge_declared_entry() {
    let path = fixture("bomb.epub");
    let archive_size = fs::metadata(&path).expect("bomb.epub metadata").len();
    assert!(
        archive_size < 1024 * 1024,
        "bomb.epub should stay small on disk ({archive_size} bytes)"
    );
    let entries = read_zip("bomb.epub");
    let big = entry(&entries, "OEBPS/text/big.xhtml");
    assert_eq!(
        big.declared_size,
        40 * 1024 * 1024,
        "declared uncompressed size should be 40 MiB"
    );
    assert!(big.data.len() as u64 == big.declared_size);
}
