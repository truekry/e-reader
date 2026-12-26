//! Shared in-memory sample book for UI/reader development and tests.
//!
//! Two chapters, nested TOC entries and two fragments inside the second
//! chapter. Owned by the coordinator.

use std::collections::BTreeMap;

use crate::model::{BookIndex, ChapterRef, ChapterSource, Resource, Target, TocNode};

pub const SAMPLE_BOOK_ID: &str = "sample-book-two-chapters";
pub const SAMPLE_CHAPTER_1: &str = "OEBPS/sample/ch1.xhtml";
pub const SAMPLE_CHAPTER_2: &str = "OEBPS/sample/ch2.xhtml";
pub const SAMPLE_IMAGE: &str = "OEBPS/sample/images/sample.png";

pub struct SampleBook {
    pub index: BookIndex,
    pub chapters: Vec<ChapterSource>,
    pub resources: BTreeMap<String, Resource>,
}

impl SampleBook {
    pub fn chapter(&self, path: &str) -> Option<&ChapterSource> {
        self.chapters.iter().find(|c| c.path == path)
    }

    pub fn resource(&self, path: &str) -> Option<&Resource> {
        self.resources.get(path)
    }
}

fn sample_png() -> Vec<u8> {
    let width = 96u32;
    let height = 48u32;
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let r = (40 + x * 2) as u8;
            let g = (120 + y) as u8;
            let b = (132 + x / 2) as u8;
            pixels.extend_from_slice(&[r, g, b, 255]);
        }
    }
    let image = image::RgbaImage::from_raw(width, height, pixels).expect("sample pixels");
    let mut out = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut out);
    image::ImageEncoder::write_image(
        encoder,
        image.as_raw(),
        width,
        height,
        image::ExtendedColorType::Rgba8,
    )
    .expect("encode sample image");
    out
}

/// Build the shared sample book. Cheap enough to call in tests.
pub fn sample_book() -> SampleBook {
    let chapter_1 = r##"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>Chapter 1</title></head>
<body>
  <h1 id="start">Chapter 1: The Beginning</h1>
  <p>This is the <em>first</em> sentence of the sample book. It introduces the reader and shows <strong>emphasized</strong> text.</p>
  <p>Some paragraphs contain a <a href="#nested">link to the nested section</a> in the same chapter.</p>
  <h2 id="nested">A Nested Section</h2>
  <p id="nested-sentence">This is the unique sentence of the nested section in chapter one.</p>
  <ul>
    <li>First list item</li>
    <li>Second list item with <em>emphasis</em></li>
  </ul>
  <blockquote><p>A short quotation to check quote styling.</p></blockquote>
  <p>Unknown elements keep their readable text: <custom>visible sample text</custom>.</p>
</body>
</html>
"##;

    let chapter_2 = r##"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>Chapter 2</title></head>
<body>
  <h1 id="top">Chapter 2: The Second Chapter</h1>
  <p>This paragraph belongs to the beginning of the second chapter. It should be visible right after the chapter heading.</p>
  <p>A <a href="ch1.xhtml#nested">link back to chapter one</a> and an <a href="https://example.org/">external link</a> must not trigger any network access.</p>
  <h2 id="erster-abschnitt">First Section</h2>
  <p id="satz-eins">First section target sentence: the quick teal fox jumps over the lazy reader.</p>
  <p>More text with <span id="inline-anchor">an anchor inside a paragraph</span> that must resolve to a sentence in the middle of this paragraph.</p>
  <h2 id="zweiter-abschnitt">Second Section</h2>
  <p id="satz-zwei">Second section target sentence: the reader finds the second heading even after the font size changed.</p>
  <p>A paragraph long enough to wrap over several lines on narrow windows. It keeps talking about reading positions, line heights and column widths so that the layout has something real to wrap and scroll. The reader should remain visible at the top of the viewport even when the font size grows, the sidebar collapses or the window becomes narrower than before.</p>
  <img src="images/sample.png" alt="Sample gradient image" />
  <p><img src="../missing/does-not-exist.png" alt="Missing sample image" /></p>
  <p><img src="https://example.org/remote.png" alt="Remote image must stay offline" /></p>
  <ol>
    <li>First ordered item</li>
    <li>Second ordered item</li>
  </ol>
</body>
</html>
"##;

    let toc = vec![
        TocNode {
            label: "Chapter 1: The Beginning".into(),
            target: Some(Target::new(SAMPLE_CHAPTER_1, None)),
            children: vec![TocNode {
                label: "A Nested Section".into(),
                target: Some(Target::new(SAMPLE_CHAPTER_1, Some("nested".into()))),
                children: vec![],
            }],
        },
        TocNode {
            label: "Chapter 2: The Second Chapter".into(),
            target: Some(Target::new(SAMPLE_CHAPTER_2, None)),
            children: vec![
                TocNode {
                    label: "First Section".into(),
                    target: Some(Target::new(
                        SAMPLE_CHAPTER_2,
                        Some("erster-abschnitt".into()),
                    )),
                    children: vec![],
                },
                TocNode {
                    label: "Second Section".into(),
                    target: Some(Target::new(
                        SAMPLE_CHAPTER_2,
                        Some("sweiter-abschnitt".into()),
                    )),
                    children: vec![],
                },
            ],
        },
    ];
    // Fix the deliberate typo guard in one place: keep the fragment in sync with the XHTML.
    let mut toc = toc;
    toc[1].children[1].target = Some(Target::new(
        SAMPLE_CHAPTER_2,
        Some("zweiter-abschnitt".into()),
    ));

    let index = BookIndex {
        id: SAMPLE_BOOK_ID.to_owned(),
        title: "Sample Book: Two Chapters".to_owned(),
        chapters: vec![
            ChapterRef {
                path: SAMPLE_CHAPTER_1.to_owned(),
                title: Some("Chapter 1: The Beginning".into()),
            },
            ChapterRef {
                path: SAMPLE_CHAPTER_2.to_owned(),
                title: Some("Chapter 2: The Second Chapter".into()),
            },
        ],
        toc: Some(toc),
    };

    let mut resources = BTreeMap::new();
    resources.insert(
        SAMPLE_IMAGE.to_owned(),
        Resource {
            path: SAMPLE_IMAGE.to_owned(),
            media_type: "image/png".into(),
            data: sample_png(),
        },
    );

    SampleBook {
        index,
        chapters: vec![
            ChapterSource {
                path: SAMPLE_CHAPTER_1.to_owned(),
                xhtml: chapter_1.to_owned(),
            },
            ChapterSource {
                path: SAMPLE_CHAPTER_2.to_owned(),
                xhtml: chapter_2.to_owned(),
            },
        ],
        resources,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_book_is_consistent() {
        let book = sample_book();
        assert_eq!(book.index.chapters.len(), 2);
        assert!(book.index.has_toc());
        assert!(book.chapter(SAMPLE_CHAPTER_1).is_some());
        assert!(book.chapter(SAMPLE_CHAPTER_2).is_some());
        assert!(book.resource(SAMPLE_IMAGE).is_some());
        assert!(book.chapters[1].xhtml.contains("id=\"zweiter-abschnitt\""));
        let toc = book.index.toc.as_ref().unwrap();
        assert_eq!(
            toc[1].children[1]
                .target
                .as_ref()
                .unwrap()
                .fragment
                .as_deref(),
            Some("zweiter-abschnitt")
        );
    }
}
