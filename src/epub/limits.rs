//! Hard resource limits for archive and XML processing.
//!
//! The defaults match `docs/INTERFACES.md`. Tests construct smaller limits to
//! exercise the checks without allocating large data.

use crate::model::ReaderError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    /// Maximum number of entries in the ZIP central directory.
    pub max_entries: usize,
    /// Maximum uncompressed size of a single archive entry.
    pub max_entry_bytes: u64,
    /// Maximum number of uncompressed bytes read in one open/chapter/resource
    /// operation across all entries.
    pub max_total_bytes: u64,
    /// Maximum element nesting depth in any XML document.
    pub max_xml_depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_entries: 4096,
            max_entry_bytes: 32 * 1024 * 1024,
            max_total_bytes: 128 * 1024 * 1024,
            max_xml_depth: 100,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LimitKind {
    Entries,
    EntryBytes,
    TotalBytes,
    XmlDepth,
}

pub(crate) fn limit_error(limits: &Limits, kind: LimitKind) -> ReaderError {
    let value = match kind {
        LimitKind::Entries => format!("{} ZIP entries", limits.max_entries),
        LimitKind::EntryBytes => format!("{} bytes per entry", limits.max_entry_bytes),
        LimitKind::TotalBytes => format!("{} bytes extracted", limits.max_total_bytes),
        LimitKind::XmlDepth => format!("XML nesting depth {}", limits.max_xml_depth),
    };
    ReaderError::limit(value)
}
