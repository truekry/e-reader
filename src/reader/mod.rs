//! XHTML parsing, text layout, images and reading position.
//! Owned by Subagent 2 (`src/reader/`, `assets/fonts/`).

use std::collections::BTreeMap;

use crate::model::Target;

mod fontfile;
mod image;
pub(crate) use image::svg_png;
mod parse;
mod view;

pub mod fonts;

pub use parse::parse_chapter;
pub(crate) use parse::{parse_chapter_with_spans, resolve_reference, BlockSpan};
pub use view::{ImagePayload, ReaderOutput, ReaderTexts, ReaderView, StartPosition};

// ---------------------------------------------------------------------------
// Parsed chapter model
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    Internal(Target),
    Footnote(Target),
    /// External URI; shown as text, never fetched or opened automatically.
    External(String),
}

/// A styled run of text inside a block.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub link: Option<LinkTarget>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageBlock {
    /// Normalized archive path for local images; `None` for external refs.
    pub src: Option<String>,
    pub alt: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Heading(u8),
    Paragraph,
    ListItem { ordered: bool, depth: u8 },
    Quote,
    Image,
}

/// One layout block. `plain_text` is the normalized text (runs concatenated,
/// whitespace collapsed, trimmed) used for `ReadingPosition`.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: BlockKind,
    pub runs: Vec<Run>,
    pub image: Option<ImageBlock>,
    pub plain_text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub block: usize,
    pub char_offset: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedChapter {
    pub blocks: Vec<Block>,
    pub anchors: BTreeMap<String, Anchor>,
}

impl ParsedChapter {
    pub fn anchor(&self, fragment: &str) -> Option<Anchor> {
        self.anchors.get(fragment).copied()
    }
}
