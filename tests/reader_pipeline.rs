//! End-to-end data flow tests: EPUB fixture -> TOC target -> chapter ->
//! `parse_chapter` -> anchors -> sentence in block, plus `ReaderView`
//! start-position handling and `ReadingPosition` serialization.
//!
//! Detailed typography/layout assertions live in `src/reader/` (Subagent 2);
//! here the reader surface is driven headlessly through `egui::Context::run_ui`.

mod common;

use std::collections::HashMap;

use common::{all_blocks_text, blocks_text, fixture, normalize_text, text_at};
use e_reader::epub::EpubBook;
use e_reader::model::{
    BookIndex, ChapterSource, ErrorKind, Preferences, ReadingPosition, ThemeMode, TocNode,
};
use e_reader::platform::Palette;
use e_reader::reader::{
    fonts, parse_chapter, Anchor, Block, BlockKind, ImagePayload, LinkTarget, ParsedChapter,
    ReaderOutput, ReaderTexts, ReaderView, Run, StartPosition,
};
use e_reader::sample::{self, SAMPLE_BOOK_ID, SAMPLE_CHAPTER_1, SAMPLE_CHAPTER_2, SAMPLE_IMAGE};
use eframe::egui;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn parse_book_chapter(book: &EpubBook, path: &str) -> ParsedChapter {
    let source = book
        .chapter(path)
        .unwrap_or_else(|e| panic!("chapter {path}: {e}"));
    parse_chapter(&source)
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

fn run_with<'a>(blocks: &'a [Block], needle: &str) -> &'a Run {
    blocks
        .iter()
        .flat_map(|block| block.runs.iter())
        .find(|run| run.text.contains(needle))
        .unwrap_or_else(|| panic!("no run contains {needle:?}"))
}

fn block_starting_with<'a>(blocks: &'a [Block], prefix: &str) -> (usize, &'a Block) {
    blocks
        .iter()
        .enumerate()
        .find(|(_, block)| block.plain_text.starts_with(prefix))
        .unwrap_or_else(|| panic!("no block starts with {prefix:?}"))
}

/// `(ordered, depth)` of the list item block whose text contains `needle`.
fn list_item(blocks: &[Block], needle: &str) -> Option<(bool, u8)> {
    blocks.iter().find_map(|block| match block.kind {
        BlockKind::ListItem { ordered, depth } if block.plain_text.contains(needle) => {
            Some((ordered, depth))
        }
        _ => None,
    })
}

fn assert_blocks_consistent(parsed: &ParsedChapter) {
    let block_count = parsed.blocks.len();
    for (index, block) in parsed.blocks.iter().enumerate() {
        let joined: String = block.runs.iter().map(|run| run.text.as_str()).collect();
        assert_eq!(
            block.plain_text,
            normalize_text(&joined),
            "block {index} plain_text must be the normalized concatenation of its runs"
        );
        assert!(
            !block
                .plain_text
                .chars()
                .any(|c| c == '\n' || c == '\t' || c == '\r'),
            "block {index} contains raw whitespace"
        );
        assert!(
            !block.plain_text.starts_with(' ') && !block.plain_text.ends_with(' '),
            "block {index} is not trimmed"
        );
    }
    for (name, anchor) in &parsed.anchors {
        assert!(
            anchor.block < block_count,
            "anchor {name:?} points past the last block"
        );
        let len = parsed.blocks[anchor.block].plain_text.chars().count();
        assert!(
            anchor.char_offset <= len,
            "anchor {name:?} offset {} > block chars {len}",
            anchor.char_offset
        );
    }
}

struct ViewHarness {
    ctx: egui::Context,
    view: ReaderView,
    prefs: Preferences,
    palette: Palette,
    texts: ReaderTexts,
    width: f32,
    height: f32,
    time: f64,
}

impl ViewHarness {
    fn new(view: ReaderView) -> Self {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        Self {
            ctx,
            view,
            prefs: Preferences::default(),
            palette: Palette::for_mode(ThemeMode::Light),
            texts: ReaderTexts {
                next_chapter: "Next chapter".into(),
                prev_chapter: "Previous chapter".into(),
                end_of_book: "End of book".into(),
                image_unavailable: "Image unavailable".into(),
            },
            width: 1000.0,
            height: 720.0,
            time: 0.0,
        }
    }

    fn frame(&mut self) -> ReaderOutput {
        self.time += 1.0 / 60.0;
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(self.width, self.height),
            )),
            time: Some(self.time),
            ..Default::default()
        };
        let Self {
            ctx,
            view,
            prefs,
            palette,
            texts,
            ..
        } = self;
        let mut out = ReaderOutput::default();
        let mut full = ctx.run_ui(raw, |ui| {
            out = view.show(ui, prefs, palette, texts, false, false, true);
        });
        // Headless pass: tell epaint the produced texture deltas were handled.
        full.textures_delta.clear();
        out
    }

    fn frames(&mut self, count: usize) -> Vec<ReaderOutput> {
        (0..count).map(|_| self.frame()).collect()
    }

    /// Run one frame with a single key press (e.g. `egui::Key::PageDown`).
    fn press(&mut self, key: egui::Key) -> ReaderOutput {
        self.time += 1.0 / 60.0;
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(self.width, self.height),
            )),
            time: Some(self.time),
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let Self {
            ctx,
            view,
            prefs,
            palette,
            texts,
            ..
        } = self;
        let mut out = ReaderOutput::default();
        let mut full = ctx.run_ui(raw, |ui| {
            out = view.show(ui, prefs, palette, texts, false, false, true);
        });
        full.textures_delta.clear();
        out
    }
}

/// Image payload for the archive paths of `book` that exist as resources,
/// mirroring what the coordinator preloads per chapter.
fn image_payload_for(book: &EpubBook, paths: &[&str]) -> ImagePayload {
    let mut images = HashMap::new();
    for path in paths {
        images.insert((*path).to_owned(), book.resource(path).map(|res| res.data));
    }
    images
}

fn sample_image_payload() -> ImagePayload {
    let sample = sample::sample_book();
    let mut images = HashMap::new();
    let resource = sample
        .resource(SAMPLE_IMAGE)
        .expect("sample image resource");
    images.insert(SAMPLE_IMAGE.to_owned(), Ok(resource.data.clone()));
    images
}

/// After a jump the target must not end up above the viewport: either its
/// block is the first visible one, or the chapter is too short below it and
/// the scroll area is already at its very end (PageDown does not move).
fn assert_jump_position(
    harness: &mut ViewHarness,
    parsed: &ParsedChapter,
    target_block: usize,
    expected_sentence: &str,
) {
    let position = harness
        .view
        .current_position()
        .expect("position after layout");
    assert!(
        position.block <= target_block,
        "jump scrolled past the target: first visible block {} > target block {target_block}",
        position.block
    );
    assert!(
        assert_text_contains(parsed, position.block, expected_sentence),
        "sentence {expected_sentence} must be reachable from visible block {}",
        position.block
    );
    if position.block != target_block {
        // Clamped at the end of the chapter: further scrolling must be impossible.
        let before = position;
        let _ = harness.press(egui::Key::PageDown);
        let _ = harness.frames(20);
        let after = harness.view.current_position().expect("position");
        assert_eq!(
            (after.block, after.char_offset),
            (before.block, before.char_offset),
            "target block {target_block} is not at the top although the view is not at the end"
        );
    }
}

fn assert_text_contains(parsed: &ParsedChapter, from_block: usize, needle: &str) -> bool {
    blocks_text(&parsed.blocks, from_block).contains(needle)
}

fn offset_of(haystack: &str, needle: &str) -> usize {
    let byte = haystack
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} not found in {haystack:?}"));
    haystack[..byte].chars().count()
}

// ---------------------------------------------------------------------------
// Fixture books: TOC target -> anchor -> sentence
// ---------------------------------------------------------------------------

#[test]
fn epub2_ncx_targets_reach_expected_sentences() {
    let book = EpubBook::open(&fixture("epub2_nested.epub")).expect("open epub2_nested");
    let index = book.index();
    let toc = index.toc.as_ref().expect("NCX TOC");
    let entries = flatten_toc(toc);

    // Chapter 1 (no fragment): start at top, first sentence is visible there.
    let chapter_1 = entries[0].1;
    assert_eq!(entries[0].0, 0);
    let target = chapter_1.target.as_ref().expect("chapter 1 target");
    let parsed_1 = parse_book_chapter(&book, &target.path);
    let anchor_1 = match &target.fragment {
        Some(fragment) => parsed_1.anchor(fragment),
        None => Some(Anchor {
            block: 0,
            char_offset: 0,
        }),
    }
    .expect("chapter 1 anchor");
    assert_eq!(
        anchor_1,
        Anchor {
            block: 0,
            char_offset: 0
        }
    );
    let text = blocks_text(&parsed_1.blocks, anchor_1.block);
    assert!(text.contains("EPUB2-ZIELSATZ-KAPITEL-1"), "{text}");

    // Nested subchapter with fragment in the same chapter file.
    let sub = entries[1].1;
    assert_eq!(entries[1].0, 1, "subchapter must be nested under chapter 1");
    let sub_target = sub.target.as_ref().expect("subchapter target");
    assert_eq!(
        sub_target.path, target.path,
        "subchapter lives in chapter 1"
    );
    let fragment = sub_target
        .fragment
        .as_deref()
        .expect("subchapter keeps its fragment");
    let sub_anchor = parsed_1.anchor(fragment).expect("fragment anchor exists");
    let sub_block = &parsed_1.blocks[sub_anchor.block];
    assert_eq!(
        sub_block.kind,
        BlockKind::Heading(2),
        "subchapter anchor is the h2"
    );
    assert!(
        sub_block.plain_text.contains("Unterkapitel"),
        "{:?}",
        sub_block.plain_text
    );
    let sub_text = blocks_text(&parsed_1.blocks, sub_anchor.block);
    assert!(
        sub_text.contains("EPUB2-ZIELSATZ-UNTERKAPITEL"),
        "{sub_text}"
    );
    assert!(
        !sub_text.contains("EPUB2-ZIELSATZ-KAPITEL-1"),
        "chapter-1 sentence lies before the subchapter anchor"
    );
    let before_subchapter = blocks_text(&parsed_1.blocks[..sub_anchor.block], 0);
    assert!(
        before_subchapter.contains("EPUB2-ZIELSATZ-KAPITEL-1"),
        "{before_subchapter}"
    );
    assert!(
        !before_subchapter.contains("EPUB2-ZIELSATZ-UNTERKAPITEL"),
        "subchapter sentence must follow its anchor"
    );

    // Chapter 3 (top-level entry after the skipped chapter 2).
    let chapter_3 = entries[2].1;
    assert_eq!(entries[2].0, 0);
    let target_3 = chapter_3.target.as_ref().expect("chapter 3 target");
    let parsed_3 = parse_book_chapter(&book, &target_3.path);
    let text_3 = blocks_text(&parsed_3.blocks, 0);
    assert!(text_3.contains("EPUB2-ZIELSATZ-KAPITEL-3"), "{text_3}");
    assert!(!text_3.contains("EPUB2-ZIELSATZ-KAPITEL-2-NUR-SPINE"));

    assert_blocks_consistent(&parsed_1);
    assert_blocks_consistent(&parsed_3);
}

#[test]
fn epub2_spine_next_reaches_chapter_skipped_by_ncx() {
    let book = EpubBook::open(&fixture("epub2_nested.epub")).expect("open");
    let index = book.index();
    let toc = index.toc.as_ref().expect("NCX TOC");
    let toc_paths: Vec<&str> = flatten_toc(toc)
        .iter()
        .filter_map(|(_, node)| node.target.as_ref().map(|t| t.path.as_str()))
        .collect();
    assert!(
        !toc_paths.contains(&"OEBPS/text/ch2.xhtml"),
        "NCX must skip chapter 2"
    );

    // Reading order still comes from the spine: 0 -> 1 (skipped chapter) -> 2.
    let ch1 = index
        .chapter_index("OEBPS/text/ch1.xhtml")
        .expect("ch1 in spine");
    let ch2 = index
        .chapter_index("OEBPS/text/ch2.xhtml")
        .expect("ch2 in spine");
    let ch3 = index
        .chapter_index("OEBPS/text/ch3.xhtml")
        .expect("ch3 in spine");
    assert_eq!((ch1, ch2, ch3), (0, 1, 2));

    // "Next" from chapter 1 lands on the chapter the NCX skipped.
    let next = index.chapters[ch1 + 1].path.as_str();
    assert_eq!(next, "OEBPS/text/ch2.xhtml");
    let parsed_2 = parse_book_chapter(&book, next);
    let text_2 = all_blocks_text(&parsed_2.blocks);
    assert!(
        text_2.contains("EPUB2-ZIELSATZ-KAPITEL-2-NUR-SPINE"),
        "{text_2}"
    );
    assert!(!text_2.contains("EPUB2-ZIELSATZ-KAPITEL-3"));

    // And from there the next step reaches chapter 3.
    let next_again = index.chapters[ch2 + 1].path.as_str();
    assert_eq!(next_again, "OEBPS/text/ch3.xhtml");
    let parsed_3 = parse_book_chapter(&book, next_again);
    assert!(all_blocks_text(&parsed_3.blocks).contains("EPUB2-ZIELSATZ-KAPITEL-3"));

    // Previous steps back the same way.
    assert_eq!(index.chapters[ch2 - 1].path, "OEBPS/text/ch1.xhtml");
    assert_blocks_consistent(&parsed_2);
}

#[test]
fn epub3_two_ids_in_same_file_reach_different_blocks_and_sentences() {
    let book = EpubBook::open(&fixture("epub3_two_ids.epub")).expect("open epub3_two_ids");
    let index = book.index();
    let toc = index.toc.as_ref().expect("EPUB 3 nav TOC");
    let a = toc[0].target.as_ref().expect("target A");
    let b = toc[1].target.as_ref().expect("target B");
    let ende = toc[1].children[0]
        .target
        .as_ref()
        .expect("nested target Ende");
    assert_eq!(
        a.path, b.path,
        "both TOC entries point into the same XHTML file"
    );
    assert_eq!(b.path, ende.path);
    assert_eq!(index.chapters.len(), 1, "single spine chapter");

    let parsed = parse_book_chapter(&book, &a.path);
    let anchor_a = parsed
        .anchor(a.fragment.as_deref().expect("fragment A"))
        .expect("anchor A");
    let anchor_b = parsed
        .anchor(b.fragment.as_deref().expect("fragment B"))
        .expect("anchor B");
    let anchor_ende = parsed
        .anchor(ende.fragment.as_deref().expect("fragment Ende"))
        .expect("anchor Ende");
    assert_ne!(
        anchor_a.block, anchor_b.block,
        "the two IDs must map to different blocks"
    );
    assert!(anchor_a.block < anchor_b.block && anchor_b.block < anchor_ende.block);
    assert_eq!(parsed.blocks[anchor_a.block].kind, BlockKind::Heading(2));
    assert_eq!(parsed.blocks[anchor_b.block].kind, BlockKind::Heading(2));

    // Text between the two anchors: section A's sentence appears after anchor
    // A but before anchor B; section B's sentence only after anchor B.
    let between_a_and_b = blocks_text(&parsed.blocks[anchor_a.block..anchor_b.block], 0);
    assert!(
        between_a_and_b.contains("EPUB3-ZIELSATZ-A"),
        "{between_a_and_b}"
    );
    assert!(
        !between_a_and_b.contains("EPUB3-ZIELSATZ-B"),
        "{between_a_and_b}"
    );
    assert!(
        !between_a_and_b.contains("EPUB3-ZIELSATZ-ENDE"),
        "{between_a_and_b}"
    );

    let between_b_and_ende = blocks_text(&parsed.blocks[anchor_b.block..anchor_ende.block], 0);
    assert!(
        between_b_and_ende.contains("EPUB3-ZIELSATZ-B"),
        "{between_b_and_ende}"
    );
    assert!(
        !between_b_and_ende.contains("EPUB3-ZIELSATZ-A"),
        "{between_b_and_ende}"
    );
    assert!(
        !between_b_and_ende.contains("EPUB3-ZIELSATZ-ENDE"),
        "{between_b_and_ende}"
    );

    let from_ende = blocks_text(&parsed.blocks, anchor_ende.block);
    assert!(from_ende.contains("EPUB3-ZIELSATZ-ENDE"), "{from_ende}");
    assert!(!from_ende.contains("EPUB3-ZIELSATZ-B"));
    assert!(!from_ende.contains("EPUB3-ZIELSATZ-A"));

    // The anchors sit at the start of their heading blocks.
    for anchor in [anchor_a, anchor_b, anchor_ende] {
        assert_eq!(
            anchor.char_offset, 0,
            "block-level id anchors point to the block start"
        );
    }
    assert_blocks_consistent(&parsed);
}

#[test]
fn epub3_parsing_covers_formatting_lists_quotes_links_and_images() {
    let book = EpubBook::open(&fixture("epub3_two_ids.epub")).expect("open");
    let parsed = parse_book_chapter(&book, "OEBPS/text/kapitel.xhtml");
    let blocks = &parsed.blocks;

    // Headings: title + the three anchor sections.
    let h1_titles: Vec<&str> = blocks
        .iter()
        .filter(|b| b.kind == BlockKind::Heading(1))
        .map(|b| b.plain_text.as_str())
        .collect();
    assert_eq!(h1_titles, ["Ein Kapitel mit zwei Ankern"]);
    let h2_titles: Vec<&str> = blocks
        .iter()
        .filter(|b| b.kind == BlockKind::Heading(2))
        .map(|b| b.plain_text.as_str())
        .collect();
    assert_eq!(h2_titles, ["Abschnitt A", "Abschnitt B", "Ende"]);

    // Emphasis runs.
    let ital = run_with(blocks, "Kursivschrift");
    assert!(ital.italic && !ital.bold, "{ital:?}");
    let bold = run_with(blocks, "fettem");
    assert!(bold.bold && !bold.italic, "{bold:?}");
    let both = run_with(blocks, "fett-kursivem");
    assert!(both.bold && both.italic, "{both:?}");
    // Plain text around emphasis stays a normal run.
    let plain = run_with(blocks, "Vorwort");
    assert!(
        !plain.bold && !plain.italic && plain.link.is_none(),
        "{plain:?}"
    );

    // Nested unordered and ordered lists. Depth numbering is internal; only
    // relative nesting and the ordered flag are part of the contract.
    let (ordered, top_depth) =
        list_item(blocks, "Erster Listenpunkt").expect("top-level unordered item");
    assert!(!ordered, "first list must be unordered");
    let (ordered, nested_depth) =
        list_item(blocks, "Verschachtelter Listenpunkt").expect("nested unordered item");
    assert!(!ordered);
    assert!(
        nested_depth > top_depth,
        "nested item depth {nested_depth} must exceed top-level depth {top_depth}"
    );
    let (ordered, second_depth) =
        list_item(blocks, "Zweiter Listenpunkt").expect("second unordered item");
    assert!(!ordered);
    assert_eq!(
        second_depth, top_depth,
        "sibling items share the same depth"
    );
    let (ordered, _) = list_item(blocks, "Erster nummerierter Punkt").expect("ordered item 1");
    assert!(ordered, "ol items must be marked ordered");
    let (ordered, _) = list_item(blocks, "Zweiter nummerierter Punkt").expect("ordered item 2");
    assert!(ordered);
    assert_eq!(
        blocks
            .iter()
            .filter(|b| matches!(b.kind, BlockKind::ListItem { ordered: true, .. }))
            .count(),
        2,
        "exactly the two ordered items belong to the ordered list"
    );

    // Quote.
    assert!(
        blocks
            .iter()
            .any(|b| b.kind == BlockKind::Quote && b.plain_text.contains("Ein kurzes Zitat")),
        "blockquote missing"
    );

    // Images: two local ones with normalized archive paths, one external (no src).
    let png = blocks
        .iter()
        .filter_map(|b| b.image.as_ref())
        .find(|img| img.alt == "Lokales PNG-Bild")
        .expect("PNG image block");
    assert_eq!(png.src.as_deref(), Some("OEBPS/images/bild.png"));
    let jpeg = blocks
        .iter()
        .filter_map(|b| b.image.as_ref())
        .find(|img| img.alt == "Lokales JPEG-Bild")
        .expect("JPEG image block");
    assert_eq!(jpeg.src.as_deref(), Some("OEBPS/images/bild.jpg"));
    let external = blocks
        .iter()
        .filter_map(|b| b.image.as_ref())
        .find(|img| img.alt == "Externes Bild")
        .expect("external image block");
    assert_eq!(
        external.src, None,
        "external images are never resolved to an archive path"
    );
    assert!(
        blocks.iter().any(|b| b.kind == BlockKind::Image
            && b.image
                .as_ref()
                .is_some_and(|i| i.alt == "Lokales PNG-Bild")),
        "image blocks use BlockKind::Image"
    );

    // External link: recognized as external, never as an internal target.
    let link = run_with(blocks, "externer");
    assert_eq!(
        link.link,
        Some(LinkTarget::External("https://example.org/".into()))
    );
    assert!(
        blocks.iter().flat_map(|b| b.runs.iter()).all(|run| !matches!(run.link, Some(LinkTarget::External(ref url)) if url.contains("fremd.png"))),
        "image URL must not become a link"
    );

    // The archive itself has real bytes for both local images.
    assert!(book.resource("OEBPS/images/bild.png").is_ok());
    assert!(book.resource("OEBPS/images/bild.jpg").is_ok());
    assert!(book.resource("https://example.org/fremd.png").is_err());

    assert_blocks_consistent(&parsed);
}

#[test]
fn parse_chapter_handles_entities_inline_ids_breaks_and_hidden_content() {
    let source = ChapterSource {
        path: "OEBPS/text/probe.xhtml".into(),
        xhtml: r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>Ignored title</title><style>p { color: red; }</style><script>var secret = 1;</script></head>
<body>
<h1 id="oben">Kapitel mit Entities</h1>
<p>Vor <em>Kursiv</em> und <strong>Fett</strong> sowie <em><strong>Beidem</strong></em>.</p>
<p>Entities: &amp; &lt; &gt; &quot; &apos; &mdash; &hellip; &auml; &ouml; &uuml; &szlig; &#228; &#x20AC; &nbsp; &unknownentity; Ende.</p>
<p id="p-id">Absatz mit <span id="inline-id">Anker im Absatz</span> und danach Text.</p>
<p>Zeile 1<br/>Zeile 2</p>
<p>Vor<script>alert('x')</script> und <style>p{color:blue}</style>nach dem Skript.</p>
<ul><li>Eins<ul><li>Eins-A</li></ul></li><li>Zwei</li></ul>
<blockquote><p>Zitat im Block.</p></blockquote>
</body>
</html>"#.into(),
    };
    let parsed = parse_chapter(&source);
    let blocks = &parsed.blocks;
    let all = all_blocks_text(blocks);

    // Entities: XML entities, common HTML named entities and numeric ones.
    assert!(all.contains("Entities: & < > \" ' "), "{all}");
    assert!(all.contains('—'), "&mdash; must become an em dash: {all}");
    assert!(all.contains('…'), "&hellip; must become an ellipsis: {all}");
    for ch in ['ä', 'ö', 'ü', 'ß'] {
        assert!(
            all.contains(ch),
            "named umlaut entity for {ch} missing: {all}"
        );
    }
    assert!(all.contains('€'), "&#x20AC; must become a euro sign: {all}");
    assert!(
        all.contains("Ende."),
        "unknown entity must not abort the paragraph: {all}"
    );

    // Hidden head/script/style text never shows up.
    for hidden in [
        "Ignored title",
        "color: red",
        "var secret",
        "alert",
        "color:blue",
    ] {
        assert!(
            !all.contains(hidden),
            "hidden content {hidden:?} leaked into {all}"
        );
    }
    assert!(
        all.contains("Vor und nach dem Skript."),
        "inline surrounding text kept: {all}"
    );

    // Emphasis still tracked alongside entity decoding.
    let ital = run_with(blocks, "Kursiv");
    assert!(ital.italic && !ital.bold);
    let both = run_with(blocks, "Beidem");
    assert!(both.bold && both.italic);

    // Anchors: heading start, paragraph id at block start, in-paragraph id at its char offset.
    assert_eq!(
        parsed.anchor("oben"),
        Some(Anchor {
            block: 0,
            char_offset: 0
        })
    );
    assert_eq!(blocks[0].kind, BlockKind::Heading(1));

    let (p_index, p_block) = block_starting_with(blocks, "Absatz mit ");
    assert_eq!(
        parsed.anchor("p-id"),
        Some(Anchor {
            block: p_index,
            char_offset: 0
        }),
        "block-level id points to the block start"
    );
    let inline = parsed.anchor("inline-id").expect("in-paragraph id anchor");
    assert_eq!(inline.block, p_index);
    let expected_offset = offset_of(
        "Absatz mit Anker im Absatz und danach Text.",
        "Anker im Absatz",
    );
    assert_eq!(
        inline.char_offset, expected_offset,
        "offset counts Unicode scalars into plain_text"
    );
    assert!(text_at(p_block, inline.char_offset).starts_with("Anker im Absatz und danach Text."));
    assert_eq!(
        p_block.plain_text,
        "Absatz mit Anker im Absatz und danach Text."
    );

    // <br> keeps both parts in the same block.
    assert!(
        blocks
            .iter()
            .any(|b| b.plain_text.contains("Zeile 1") && b.plain_text.contains("Zeile 2")),
        "line break text must be readable in one block"
    );
    let (ordered, top_depth) = list_item(blocks, "Eins").expect("outer list item");
    assert!(!ordered);
    let (ordered, nested_depth) = list_item(blocks, "Eins-A").expect("nested list item");
    assert!(!ordered);
    assert!(
        nested_depth > top_depth,
        "inline nested list depth {nested_depth} vs {top_depth}"
    );
    assert!(blocks
        .iter()
        .any(|b| b.kind == BlockKind::Quote && b.plain_text.contains("Zitat im Block.")));

    assert_blocks_consistent(&parsed);
}

#[test]
fn sample_book_inline_anchor_maps_to_reading_position() {
    let sample = sample::sample_book();
    let chapter_1 = parse_chapter(sample.chapter(SAMPLE_CHAPTER_1).expect("sample chapter 1"));
    let chapter_2 = parse_chapter(sample.chapter(SAMPLE_CHAPTER_2).expect("sample chapter 2"));

    // In-paragraph anchor in the sample book's second chapter.
    let inline = chapter_2.anchor("inline-anchor").expect("inline-anchor");
    let block = &chapter_2.blocks[inline.block];
    assert!(
        inline.char_offset > 0,
        "inline anchor must lie inside the paragraph"
    );
    assert!(text_at(block, inline.char_offset).starts_with("an anchor inside a paragraph"));
    assert!(block
        .plain_text
        .contains("must resolve to a sentence in the middle of this paragraph."));
    let position = ReadingPosition {
        book_id: SAMPLE_BOOK_ID.to_owned(),
        chapter: SAMPLE_CHAPTER_2.to_owned(),
        block: inline.block,
        char_offset: inline.char_offset,
    };

    // Serialize the reading position, parse it back, and resolve the anchor again.
    let json = serde_json::to_string(&position).expect("serialize position");
    let roundtrip: ReadingPosition = serde_json::from_str(&json).expect("deserialize position");
    assert_eq!(roundtrip, position);
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["book_id"], SAMPLE_BOOK_ID);
    assert_eq!(value["chapter"], SAMPLE_CHAPTER_2);
    assert_eq!(value["block"], inline.block);
    assert_eq!(value["char_offset"], inline.char_offset);
    let resolved =
        parse_chapter(sample.chapter(&roundtrip.chapter).unwrap()).anchor("inline-anchor");
    assert_eq!(
        resolved,
        Some(Anchor {
            block: roundtrip.block,
            char_offset: roundtrip.char_offset
        })
    );

    // Paragraph id -> offset 0, heading id -> heading block.
    let paragraph = chapter_2.anchor("satz-eins").expect("satz-eins");
    let paragraph_block = &chapter_2.blocks[paragraph.block];
    assert_eq!(paragraph.char_offset, 0);
    assert!(paragraph_block
        .plain_text
        .starts_with("First section target sentence:"));
    let heading = chapter_2
        .anchor("erster-abschnitt")
        .expect("erster-abschnitt");
    assert_eq!(chapter_2.blocks[heading.block].kind, BlockKind::Heading(2));
    assert_eq!(heading.char_offset, 0);

    let nested_label = chapter_1.anchor("nested").expect("nested heading");
    assert_eq!(
        chapter_1.blocks[nested_label.block].kind,
        BlockKind::Heading(2)
    );
    let sentence = chapter_1
        .anchor("nested-sentence")
        .expect("nested-sentence");
    assert_eq!(sentence.char_offset, 0);
    assert!(chapter_1.blocks[sentence.block]
        .plain_text
        .starts_with("This is the unique sentence"));

    assert_blocks_consistent(&chapter_1);
    assert_blocks_consistent(&chapter_2);
}

#[test]
fn reader_view_anchor_lookup_and_target_position() {
    let book = EpubBook::open(&fixture("epub3_two_ids.epub")).expect("open");
    let index = book.index();
    let path = "OEBPS/text/kapitel.xhtml";
    let parsed = parse_book_chapter(&book, path);
    let target_anchor = parsed.anchor("abschnitt-a").expect("abschnitt-a");
    let images = image_payload_for(&book, &["OEBPS/images/bild.png", "OEBPS/images/bild.jpg"]);

    let mut view = ReaderView::new();
    assert!(!view.is_loaded());
    assert_eq!(view.chapter_path(), None);
    view.set_chapter(
        &index.id,
        path,
        parsed.clone(),
        images.clone(),
        StartPosition::Target {
            fragment: Some("abschnitt-a".into()),
        },
    );
    assert!(view.is_loaded());
    assert_eq!(view.chapter_path(), Some(path));
    assert_eq!(view.anchor("abschnitt-a"), Some(target_anchor));
    assert_eq!(view.anchor("abschnitt-b"), parsed.anchor("abschnitt-b"));

    let mut harness = ViewHarness::new(view);
    let outputs = harness.frames(4);
    assert!(
        outputs.iter().all(|o| !o.anchor_missing),
        "existing fragment must not report anchor_missing"
    );
    let position = harness
        .view
        .current_position()
        .expect("position after layout");
    assert_eq!(position.book_id, index.id);
    assert_eq!(position.chapter, path);
    assert_eq!(
        (position.block, position.char_offset),
        (target_anchor.block, 0),
        "after a TOC jump the target heading is the first visible block"
    );
    assert_eq!(
        harness.view.visible_anchor(),
        Some((position.block, position.char_offset))
    );
    assert!(
        harness.view.visible_text(40).starts_with("Abschnitt A"),
        "visible text was {:?}",
        harness.view.visible_text(40)
    );
    assert!(
        blocks_text(&parsed.blocks, position.block).contains("EPUB3-ZIELSATZ-A"),
        "the sentence of section A is reachable from the visible position"
    );

    // PageDown key handling works in this harness (moves the position down).
    let _ = harness.press(egui::Key::PageDown);
    let _ = harness.frames(20); // short ease-out scroll, then settled
    let moved = harness.view.current_position().expect("position");
    assert!(
        (moved.block, moved.char_offset) > (position.block, position.char_offset),
        "PageDown should scroll down: {position:?} -> {moved:?}"
    );

    // Target near the end of the chapter: either its heading is at the very
    // top, or the remaining chapter is shorter than the viewport and the view
    // rests at the end with the heading on screen (never scrolled past it).
    let target_b = parsed.anchor("abschnitt-b").expect("abschnitt-b");
    let mut view_b = ReaderView::new();
    view_b.set_chapter(
        &index.id,
        path,
        parsed.clone(),
        images,
        StartPosition::Target {
            fragment: Some("abschnitt-b".into()),
        },
    );
    let mut harness_b = ViewHarness::new(view_b);
    let outputs_b = harness_b.frames(4);
    assert!(outputs_b.iter().all(|o| !o.anchor_missing));
    assert_jump_position(&mut harness_b, &parsed, target_b.block, "EPUB3-ZIELSATZ-B");
}

#[test]
fn reader_view_saved_position_keeps_sentence_at_top() {
    let sample = sample::sample_book();
    let parsed = parse_chapter(sample.chapter(SAMPLE_CHAPTER_2).expect("sample chapter 2"));

    // A saved position with enough content below it lands exactly at the top.
    let (reachable_block, _) = block_starting_with(&parsed.blocks, "First section target sentence");
    let mut view = ReaderView::new();
    view.set_chapter(
        SAMPLE_BOOK_ID,
        SAMPLE_CHAPTER_2,
        parsed.clone(),
        sample_image_payload(),
        StartPosition::Saved {
            block: reachable_block,
            char_offset: 0,
        },
    );
    let mut harness = ViewHarness::new(view);
    // Shorter viewport so the saved block has enough content below it to
    // reach the very top without the chapter-end padding.
    harness.height = 480.0;
    let outputs = harness.frames(4);
    assert!(
        outputs.iter().all(|o| !o.position_reset),
        "valid saved position must not reset"
    );
    let position = harness.view.current_position().expect("position");
    assert_eq!((position.block, position.char_offset), (reachable_block, 0));
    assert!(
        harness
            .view
            .visible_text(60)
            .starts_with("First section target sentence:"),
        "visible text was {:?}",
        harness.view.visible_text(60)
    );

    // A saved position near the end of the chapter is either at the top or
    // clamped at the end of the chapter with the sentence still on screen.
    let (near_end_block, _) = block_starting_with(&parsed.blocks, "Second section target sentence");
    let mut view_end = ReaderView::new();
    view_end.set_chapter(
        SAMPLE_BOOK_ID,
        SAMPLE_CHAPTER_2,
        parsed.clone(),
        sample_image_payload(),
        StartPosition::Saved {
            block: near_end_block,
            char_offset: 0,
        },
    );
    let mut harness_end = ViewHarness::new(view_end);
    let outputs_end = harness_end.frames(4);
    assert!(outputs_end.iter().all(|o| !o.position_reset));
    assert_jump_position(
        &mut harness_end,
        &parsed,
        near_end_block,
        "Second section target sentence:",
    );
}

#[test]
fn reader_view_invalid_saved_position_resets_once() {
    let sample = sample::sample_book();
    let parsed = parse_chapter(sample.chapter(SAMPLE_CHAPTER_2).expect("sample chapter 2"));
    let chapter_len = parsed.blocks.len();
    let (valid_block, _) = block_starting_with(&parsed.blocks, "Second section target sentence");

    // 1) block index out of range
    let mut view = ReaderView::new();
    view.set_chapter(
        SAMPLE_BOOK_ID,
        SAMPLE_CHAPTER_2,
        parsed.clone(),
        HashMap::new(),
        StartPosition::Saved {
            block: chapter_len + 50,
            char_offset: 0,
        },
    );
    let mut harness = ViewHarness::new(view);
    let first = harness.frames(4);
    assert!(
        first.iter().any(|o| o.position_reset),
        "invalid saved block must report position_reset once"
    );
    let position = harness.view.current_position().expect("position");
    assert_eq!(
        (position.block, position.char_offset),
        (0, 0),
        "falls back to chapter start"
    );
    let later = harness.frames(3);
    assert!(
        later.iter().all(|o| !o.position_reset),
        "position_reset is reported only once"
    );

    // 2) char offset beyond the block's text
    harness.view.set_chapter(
        SAMPLE_BOOK_ID,
        SAMPLE_CHAPTER_2,
        parsed.clone(),
        HashMap::new(),
        StartPosition::Saved {
            block: valid_block,
            char_offset: 100_000,
        },
    );
    let second = harness.frames(4);
    assert!(
        second.iter().any(|o| o.position_reset),
        "out-of-range char_offset must report position_reset"
    );
    let position = harness.view.current_position().expect("position");
    assert_eq!((position.block, position.char_offset), (0, 0));
    let later = harness.frames(2);
    assert!(later.iter().all(|o| !o.position_reset));
}

#[test]
fn reader_view_missing_fragment_starts_at_top_and_reports_once() {
    let sample = sample::sample_book();
    let parsed = parse_chapter(sample.chapter(SAMPLE_CHAPTER_1).expect("sample chapter 1"));

    let mut view = ReaderView::new();
    view.set_chapter(
        SAMPLE_BOOK_ID,
        SAMPLE_CHAPTER_1,
        parsed,
        HashMap::new(),
        StartPosition::Target {
            fragment: Some("gibt-es-nicht".into()),
        },
    );
    let mut harness = ViewHarness::new(view);
    let first = harness.frames(4);
    assert!(
        first.iter().any(|o| o.anchor_missing),
        "missing fragment must report anchor_missing"
    );
    let position = harness.view.current_position().expect("position");
    assert_eq!(
        (position.block, position.char_offset),
        (0, 0),
        "missing fragment starts at the top"
    );
    let later = harness.frames(3);
    assert!(
        later.iter().all(|o| !o.anchor_missing),
        "anchor_missing is reported only once"
    );
}

#[test]
fn reader_view_chapter_start_and_clear() {
    let source = ChapterSource {
        path: "OEBPS/text/short.xhtml".into(),
        xhtml: "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><h1 id=\"top\">Kurz</h1><p>Ein Absatz.</p></body></html>".into(),
    };
    let parsed = parse_chapter(&source);

    let mut view = ReaderView::new();
    view.set_chapter(
        "book-short",
        &source.path,
        parsed.clone(),
        HashMap::new(),
        StartPosition::ChapterStart,
    );
    let mut harness = ViewHarness::new(view);
    let _ = harness.frames(3);
    let position = harness.view.current_position().expect("position");
    assert_eq!(position.book_id, "book-short");
    assert_eq!(position.chapter, source.path);
    assert_eq!((position.block, position.char_offset), (0, 0));
    assert!(harness.view.visible_text(20).starts_with("Kurz"));

    harness.view.clear();
    assert!(!harness.view.is_loaded());
    assert_eq!(harness.view.chapter_path(), None);
    assert_eq!(harness.view.current_position(), None);
    assert_eq!(harness.view.visible_anchor(), None);
    assert_eq!(harness.view.visible_text(20), "");
    // Rendering an empty reader must not panic.
    let _ = harness.frames(2);
}

#[test]
fn all_fixture_chapters_parse_consistently() {
    // Encrypted/DRM books are rejected at open time; the "readable fixtures"
    // list below must stay in sync with `tests/epub_index.rs`.
    let drm_error = match EpubBook::open(&fixture("encrypted.epub")) {
        Ok(_) => panic!("encrypted.epub must be rejected as UnsupportedDrm"),
        Err(err) => err,
    };
    assert_eq!(drm_error.kind, ErrorKind::UnsupportedDrm);

    let cases: [(&str, &[&str]); 5] = [
        (
            "epub2_nested.epub",
            &[
                "OEBPS/text/ch1.xhtml",
                "OEBPS/text/ch2.xhtml",
                "OEBPS/text/ch3.xhtml",
            ],
        ),
        ("epub3_two_ids.epub", &["OEBPS/text/kapitel.xhtml"]),
        (
            "no_toc.epub",
            &[
                "OEBPS/text/k1.xhtml",
                "OEBPS/text/k2.xhtml",
                "OEBPS/text/k3.xhtml",
            ],
        ),
        ("invalid_image.epub", &["OEBPS/text/bilder.xhtml"]),
        (
            "epub3_nav_fallback_ncx.epub",
            &["OEBPS/text/ch1.xhtml", "OEBPS/text/ch2.xhtml"],
        ),
    ];

    for (book_name, chapters) in cases {
        let book =
            EpubBook::open(&fixture(book_name)).unwrap_or_else(|e| panic!("{book_name}: {e}"));
        let index: &BookIndex = book.index();
        for chapter in chapters {
            let parsed = parse_book_chapter(&book, chapter);
            assert!(
                !parsed.blocks.is_empty(),
                "{book_name}:{chapter} produced no blocks"
            );
            assert_blocks_consistent(&parsed);
            // At least one text-bearing block besides images.
            assert!(
                parsed.blocks.iter().any(|b| !b.plain_text.is_empty()),
                "{book_name}:{chapter} has no readable text"
            );
            // Anchors can only exist for fragments that parse as valid ids.
            for fragment in parsed.anchors.keys() {
                assert!(
                    !fragment.is_empty(),
                    "{book_name}:{chapter} has an empty fragment key"
                );
                assert!(parsed.anchor(fragment).is_some());
            }
        }
        assert!(!index.id.is_empty());
    }
}
