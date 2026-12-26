//! Bounded access to the ZIP/OCF container.
//!
//! Every operation reopens the archive from the in-memory file bytes; no
//! filesystem path is ever derived from archive content. Entry names are
//! normalized and unsafe names (absolute, `..` components) are ignored.
//! Reads enforce both the declared size and the actually produced bytes via
//! `Read::take` so decompression bombs fail with `LimitExceeded`.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use zip::result::ZipError;
use zip::ZipArchive;

use super::limits::{limit_error, LimitKind, Limits};
use crate::model::normalize_archive_path;
use crate::model::{ErrorKind, ReaderError};

pub(crate) struct ArchiveView<'a> {
    zip: ZipArchive<Cursor<&'a [u8]>>,
    /// Normalized safe entry name -> central directory index (first wins).
    entries: HashMap<String, usize>,
    limits: Limits,
    /// Remaining uncompressed bytes allowed in this operation.
    budget: u64,
}

impl<'a> ArchiveView<'a> {
    pub(crate) fn open(bytes: &'a [u8], limits: Limits) -> Result<Self, ReaderError> {
        if let Some(count) = declared_entry_count(bytes) {
            if count > limits.max_entries {
                return Err(limit_error(&limits, LimitKind::Entries));
            }
        }
        let zip = match ZipArchive::new(Cursor::new(bytes)) {
            Ok(zip) => zip,
            Err(error) => return Err(map_open_error(bytes, error)),
        };
        if zip.len() > limits.max_entries {
            return Err(limit_error(&limits, LimitKind::Entries));
        }

        let mut entries = HashMap::new();
        for index in 0..zip.len() {
            let entry = match zip.by_index_data(index) {
                Ok(entry) => entry,
                Err(error) => return Err(map_zip_error(error)),
            };
            if entry.encrypted() {
                return Err(ReaderError::new(ErrorKind::UnsupportedDrm));
            }
            if entry.is_dir() {
                continue;
            }
            let Ok(name) = entry.name() else {
                continue;
            };
            let Some(path) = safe_entry_path(&name) else {
                continue;
            };
            entries.entry(path).or_insert(index);
        }

        Ok(Self {
            zip,
            entries,
            limits,
            budget: limits.max_total_bytes,
        })
    }

    /// Whether the archive carries an OCF encryption descriptor.
    pub(crate) fn has_encryption_xml(&self) -> bool {
        self.entries
            .keys()
            .any(|path| path.eq_ignore_ascii_case("META-INF/encryption.xml"))
    }

    /// Read one normalized archive entry. Returns `Ok(None)` when the entry
    /// does not exist. Size limits are checked against the header and
    /// enforced again while decompressing.
    pub(crate) fn read(&mut self, path: &str) -> Result<Option<Vec<u8>>, ReaderError> {
        let Some(&index) = self.entries.get(path) else {
            return Ok(None);
        };
        let mut file = match self.zip.by_index(index) {
            Ok(file) => file,
            Err(ZipError::FileNotFound) => return Ok(None),
            Err(error) => return Err(map_zip_error(error)),
        };
        if file.encrypted() {
            return Err(ReaderError::new(ErrorKind::UnsupportedDrm));
        }

        let declared = file.size();
        if declared > self.limits.max_entry_bytes {
            return Err(limit_error(&self.limits, LimitKind::EntryBytes));
        }
        if declared > self.budget {
            return Err(limit_error(&self.limits, LimitKind::TotalBytes));
        }

        let allowed = self.limits.max_entry_bytes.min(self.budget);
        let capacity = usize::try_from(declared.min(allowed)).unwrap_or(0);
        let mut data = Vec::with_capacity(capacity);
        let read_result = {
            // `+ 1` distinguishes "exactly at the limit" from "over the limit".
            let mut limited = (&mut file).take(allowed.saturating_add(1));
            limited.read_to_end(&mut data)
        };
        if let Err(error) = read_result {
            return Err(map_read_error(error));
        }
        if data.len() as u64 > allowed {
            let kind = if allowed == self.limits.max_entry_bytes {
                LimitKind::EntryBytes
            } else {
                LimitKind::TotalBytes
            };
            return Err(limit_error(&self.limits, kind));
        }
        self.budget -= data.len() as u64;
        Ok(Some(data))
    }
}

/// Number of entries declared by the end-of-central-directory record, checked
/// before `ZipArchive::new` allocates the central directory.
///
/// Returns `None` when no consistent EOCD record is found (the ZIP parser then
/// reports the precise archive error). ZIP64 archives use the 0xFFFF sentinel
/// for "65535 or more", which is always above the entry limit.
fn declared_entry_count(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 22 {
        return None;
    }
    let search_start = bytes.len().saturating_sub(22 + 0xFFFF);
    let window = &bytes[search_start..];
    let position = window.windows(4).rposition(|sig| sig == b"PK\x05\x06")?;
    let eocd = &window[position..];
    if eocd.len() < 22 {
        return None;
    }
    let comment_length = u16::from_le_bytes([eocd[20], eocd[21]]) as usize;
    if position + 22 + comment_length != window.len() {
        return None;
    }
    let total_entries = u16::from_le_bytes([eocd[10], eocd[11]]);
    Some(usize::from(total_entries))
}

/// Normalize an archive entry name, rejecting unsafe names outright.
pub(crate) fn safe_entry_path(raw: &str) -> Option<String> {
    if raw.is_empty() || raw.contains('\0') {
        return None;
    }
    if raw.starts_with('/') || raw.starts_with('\\') {
        return None;
    }
    if raw
        .split(['/', '\\'])
        .any(|component| component == ".." || component.contains(':'))
    {
        return None;
    }
    normalize_archive_path(raw)
}

fn looks_like_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
        || bytes.starts_with(b"PK\x05\x06")
        || bytes.starts_with(b"PK\x07\x08")
        || bytes.starts_with(b"PK\x06\x06")
}

fn invalid_archive(detail: impl Into<String>) -> ReaderError {
    ReaderError::new(ErrorKind::InvalidArchive).with_param("detail", detail)
}

fn map_open_error(bytes: &[u8], error: ZipError) -> ReaderError {
    match error {
        ZipError::InvalidPassword => ReaderError::new(ErrorKind::UnsupportedDrm),
        ZipError::UnsupportedArchive(message) => classify_unsupported(message, bytes),
        ZipError::InvalidArchive(message) => {
            if looks_like_zip(bytes) {
                invalid_archive(message.into_owned())
            } else {
                ReaderError::new(ErrorKind::NotEpub)
            }
        }
        ZipError::Io(io_error) => {
            if looks_like_zip(bytes) {
                invalid_archive(io_error.to_string())
            } else {
                ReaderError::new(ErrorKind::NotEpub)
            }
        }
        other => {
            if looks_like_zip(bytes) {
                invalid_archive(other.to_string())
            } else {
                ReaderError::new(ErrorKind::NotEpub)
            }
        }
    }
}

fn classify_unsupported(message: &'static str, bytes: &[u8]) -> ReaderError {
    if is_encryption_message(message) {
        ReaderError::new(ErrorKind::UnsupportedDrm)
    } else if looks_like_zip(bytes) {
        invalid_archive(message)
    } else {
        ReaderError::new(ErrorKind::NotEpub)
    }
}

fn is_encryption_message(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("password") || lower.contains("encrypt")
}

fn map_zip_error(error: ZipError) -> ReaderError {
    match error {
        ZipError::InvalidPassword => ReaderError::new(ErrorKind::UnsupportedDrm),
        ZipError::UnsupportedArchive(message) if is_encryption_message(message) => {
            ReaderError::new(ErrorKind::UnsupportedDrm)
        }
        ZipError::FileNotFound => invalid_archive("entry disappeared from archive"),
        other => invalid_archive(other.to_string()),
    }
}

fn map_read_error(error: std::io::Error) -> ReaderError {
    if is_encryption_message(&error.to_string()) {
        ReaderError::new(ErrorKind::UnsupportedDrm)
    } else {
        invalid_archive(error.to_string())
    }
}
