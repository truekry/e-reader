//! Shared helpers for the integration tests (Subagent 5).
#![allow(dead_code)]

use std::path::PathBuf;

use e_reader::reader::Block;

/// Absolute path of a fixture EPUB in `tests/fixtures/`.
pub fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

/// Collapse every Unicode whitespace run to one space and trim, as specified
/// for `Block::plain_text` (written independently from the reader module).
pub fn normalize_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Normalized text of a slice of blocks joined into one string.
pub fn blocks_text(blocks: &[Block], start: usize) -> String {
    blocks
        .iter()
        .skip(start)
        .map(|block| block.plain_text.as_str())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Concatenated normalized text of all blocks.
pub fn all_blocks_text(blocks: &[Block]) -> String {
    blocks_text(blocks, 0)
}

/// Text starting at the first character of `block` and at the given char offset.
pub fn text_at(block: &Block, char_offset: usize) -> String {
    block.plain_text.chars().skip(char_offset).collect()
}

/// All fixture files that are expected to be valid ZIP archives.
pub const VALID_EPUB_FIXTURES: &[&str] = &[
    "epub2_nested.epub",
    "epub3_two_ids.epub",
    "no_toc.epub",
    "missing_chapter.epub",
    "missing_container.epub",
    "invalid_image.epub",
    "encrypted.epub",
    "epub3_nav_fallback_ncx.epub",
    "bomb.epub",
];

/// Every fixture file produced by `generate_fixtures.py`.
pub const ALL_FIXTURES: &[&str] = &[
    "corrupt.epub",
    "epub2_nested.epub",
    "epub3_two_ids.epub",
    "no_toc.epub",
    "missing_chapter.epub",
    "missing_container.epub",
    "invalid_image.epub",
    "encrypted.epub",
    "epub3_nav_fallback_ncx.epub",
    "bomb.epub",
];
