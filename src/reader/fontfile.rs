//! Minimal, panic-free SFNT (TrueType/OpenType/collection) metadata reader.
//!
//! Enumeration only reads the table directory plus the `name`, `OS/2` and
//! `head` tables so listing installed fonts does not load whole files. Before
//! font bytes are handed to egui the same structure is validated again.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Upper bound for loading a single font file into memory.
pub(crate) const MAX_FONT_FILE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_FACES: u32 = 4096;
const MAX_TABLES: usize = 4096;
const MAX_NAME_TABLE_BYTES: u32 = 4 * 1024 * 1024;
const HEAD_MAGIC: u32 = 0x5F0F_3CF5;

/// Metadata of one font face, derived from the font's own tables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FaceMeta {
    /// Typographic family (name ID 16) or legacy family (ID 1), trimmed.
    pub family: String,
    /// Weight class (`OS/2.usWeightClass`, default 400).
    pub weight: u16,
    /// Width class (`OS/2.usWidthClass`, default 5 = normal).
    pub width: u16,
    /// Italic or oblique face.
    pub italic: bool,
    /// Bold face (weight >= 600, fsSelection bold bit or style name).
    pub bold: bool,
}

const fn tag(bytes: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*bytes)
}

const TAG_TTCF: u32 = tag(b"ttcf");
const TAG_OTTO: u32 = tag(b"OTTO");
const TAG_TRUE: u32 = tag(b"true");
const TAG_TYP1: u32 = tag(b"typ1");
const TAG_HEAD: u32 = tag(b"head");
const TAG_HHEA: u32 = tag(b"hhea");
const TAG_MAXP: u32 = tag(b"maxp");
const TAG_CMAP: u32 = tag(b"cmap");
const TAG_NAME: u32 = tag(b"name");
const TAG_OS2: u32 = tag(b"OS/2");
const TAG_GLYF: u32 = tag(b"glyf");
const TAG_LOCA: u32 = tag(b"loca");
const TAG_CFF: u32 = tag(b"CFF ");
const TAG_CFF2: u32 = tag(b"CFF2");

#[derive(Clone, Copy, Debug)]
struct Table {
    offset: u32,
    len: u32,
}

type Tables = Vec<(u32, Table)>;

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn is_sfnt_version(version: u32) -> bool {
    matches!(version, 0x0001_0000 | TAG_OTTO | TAG_TRUE | TAG_TYP1)
}

fn table(tables: &Tables, tag: u32) -> Option<&Table> {
    tables
        .iter()
        .find(|(table_tag, _)| *table_tag == tag)
        .map(|(_, table)| table)
}

fn read_file_exact(file: &mut File, offset: u64, len: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = vec![0u8; len];
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn directory_from_bytes(data: &[u8], face_offset: u32) -> Option<Tables> {
    let off = usize::try_from(face_offset).ok()?;
    let version = u32_at(data, off)?;
    if !is_sfnt_version(version) {
        return None;
    }
    let num_tables = usize::from(u16_at(data, off.checked_add(4)?)?);
    if num_tables == 0 || num_tables > MAX_TABLES {
        return None;
    }
    let dir_end = off
        .checked_add(12)?
        .checked_add(num_tables.checked_mul(16)?)?;
    if dir_end > data.len() {
        return None;
    }
    let file_len = data.len() as u64;
    let mut tables = Vec::with_capacity(num_tables);
    for i in 0..num_tables {
        let rec = off + 12 + i * 16;
        let table_tag = u32_at(data, rec)?;
        let offset = u32_at(data, rec + 8)?;
        let len = u32_at(data, rec + 12)?;
        if u64::from(offset).checked_add(u64::from(len))? > file_len {
            return None;
        }
        tables.push((table_tag, Table { offset, len }));
    }
    Some(tables)
}

fn directory_from_file(file: &mut File, file_len: u64, face_offset: u32) -> Option<Tables> {
    let off = u64::from(face_offset);
    if off.checked_add(12)? > file_len {
        return None;
    }
    let header = read_file_exact(file, off, 12)?;
    let version = u32_at(&header, 0)?;
    if !is_sfnt_version(version) {
        return None;
    }
    let num_tables = usize::from(u16_at(&header, 4)?);
    if num_tables == 0 || num_tables > MAX_TABLES {
        return None;
    }
    let dir_len = num_tables.checked_mul(16)?;
    let dir_start = off.checked_add(12)?;
    if dir_start.checked_add(dir_len as u64)? > file_len {
        return None;
    }
    let dir = read_file_exact(file, dir_start, dir_len)?;
    let mut tables = Vec::with_capacity(num_tables);
    for i in 0..num_tables {
        let rec = i * 16;
        let table_tag = u32_at(&dir, rec)?;
        let offset = u32_at(&dir, rec + 8)?;
        let len = u32_at(&dir, rec + 12)?;
        if u64::from(offset).checked_add(u64::from(len))? > file_len {
            return None;
        }
        tables.push((table_tag, Table { offset, len }));
    }
    Some(tables)
}

fn face_offsets_from_bytes(data: &[u8]) -> Option<Vec<u32>> {
    if data.len() < 12 {
        return None;
    }
    if u32_at(data, 0)? != TAG_TTCF {
        return Some(vec![0]);
    }
    let count = u32_at(data, 8)?;
    if count == 0 || count > MAX_FACES {
        return None;
    }
    let bytes = usize::try_from(count).ok()?.checked_mul(4)?;
    if 12usize.checked_add(bytes)? > data.len() {
        return None;
    }
    let mut out = Vec::with_capacity(count as usize);
    for i in 0..count as usize {
        out.push(u32_at(data, 12 + i * 4)?);
    }
    Some(out)
}

fn face_offsets_from_file(file: &mut File, file_len: u64) -> Vec<u32> {
    if file_len < 12 {
        return Vec::new();
    }
    let Some(header) = read_file_exact(file, 0, 12) else {
        return Vec::new();
    };
    let Some(first) = u32_at(&header, 0) else {
        return Vec::new();
    };
    if first != TAG_TTCF {
        return vec![0];
    }
    let Some(count) = u32_at(&header, 8) else {
        return Vec::new();
    };
    if count == 0 || count > MAX_FACES {
        return Vec::new();
    }
    let bytes = u64::from(count) * 4;
    if 12u64.checked_add(bytes).is_none_or(|end| end > file_len) {
        return Vec::new();
    }
    let Some(raw) = read_file_exact(file, 12, bytes as usize) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(count as usize);
    for i in 0..count as usize {
        let Some(offset) = u32_at(&raw, i * 4) else {
            return Vec::new();
        };
        out.push(offset);
    }
    out
}

fn name_rank(platform: u16, language: u16) -> Option<u8> {
    match platform {
        3 if language == 0x0409 => Some(0),
        3 if language & 0x03ff == 0x0009 => Some(1),
        3 => Some(2),
        0 => Some(3),
        1 if language == 0 => Some(4),
        1 => Some(5),
        _ => None,
    }
}

fn decode_name(raw: &[u8], platform: u16, encoding: u16) -> Option<String> {
    match platform {
        0 | 3 => {
            if !raw.len().is_multiple_of(2) {
                return None;
            }
            let units = raw
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_be_bytes(*pair));
            let mut out = String::new();
            for decoded in char::decode_utf16(units) {
                out.push(decoded.ok()?);
            }
            Some(out)
        }
        1 if encoding == 0 => Some(raw.iter().map(|&byte| char::from(byte)).collect()),
        _ => None,
    }
}

fn clean_text(text: &str, family: bool) -> Option<String> {
    let text = text.trim();
    if text.is_empty()
        || text.len() > 256
        || text.chars().any(char::is_control)
        || (family && text.contains(['/', '\\']))
    {
        return None;
    }
    Some(text.to_owned())
}

#[derive(Default)]
struct NameSet {
    family: Option<(u8, String)>,
    subfamily: Option<(u8, String)>,
    typo_family: Option<(u8, String)>,
    typo_subfamily: Option<(u8, String)>,
}

fn parse_name_table(bytes: &[u8]) -> Option<NameSet> {
    let format = u16_at(bytes, 0)?;
    if format > 1 {
        return None;
    }
    let count = usize::from(u16_at(bytes, 2)?);
    let string_offset = usize::from(u16_at(bytes, 4)?);
    let records_end = 6usize.checked_add(count.checked_mul(12)?)?;
    if records_end > bytes.len() || string_offset > bytes.len() {
        return None;
    }
    let mut names = NameSet::default();
    for i in 0..count {
        let rec = 6 + i * 12;
        let platform = u16_at(bytes, rec)?;
        let encoding = u16_at(bytes, rec + 2)?;
        let language = u16_at(bytes, rec + 4)?;
        let name_id = u16_at(bytes, rec + 6)?;
        let len = usize::from(u16_at(bytes, rec + 8)?);
        let offset = usize::from(u16_at(bytes, rec + 10)?);
        let slot = match name_id {
            1 => 0,
            2 => 1,
            16 => 2,
            17 => 3,
            _ => continue,
        };
        let Some(rank) = name_rank(platform, language) else {
            continue;
        };
        let Some(start) = string_offset.checked_add(offset) else {
            continue;
        };
        let Some(end) = start.checked_add(len) else {
            continue;
        };
        let Some(raw) = bytes.get(start..end) else {
            continue;
        };
        let Some(text) = decode_name(raw, platform, encoding) else {
            continue;
        };
        let Some(text) = clean_text(&text, matches!(slot, 0 | 2)) else {
            continue;
        };
        let target = match slot {
            0 => &mut names.family,
            1 => &mut names.subfamily,
            2 => &mut names.typo_family,
            _ => &mut names.typo_subfamily,
        };
        if target.as_ref().is_none_or(|(best, _)| rank < *best) {
            *target = Some((rank, text));
        }
    }
    Some(names)
}

fn pick_best(typo: &Option<(u8, String)>, legacy: &Option<(u8, String)>) -> Option<String> {
    match (typo, legacy) {
        (Some((typo_rank, typo_name)), Some((legacy_rank, legacy_name))) => {
            Some(if legacy_rank < typo_rank {
                legacy_name.clone()
            } else {
                typo_name.clone()
            })
        }
        (Some((_, typo_name)), None) => Some(typo_name.clone()),
        (None, Some((_, legacy_name))) => Some(legacy_name.clone()),
        (None, None) => None,
    }
}

fn face_meta(
    tables: &Tables,
    mut read_table: impl FnMut(Table, usize) -> Option<Vec<u8>>,
) -> Option<FaceMeta> {
    for (required, min_len) in [
        (TAG_HEAD, 54),
        (TAG_HHEA, 36),
        (TAG_MAXP, 6),
        (TAG_CMAP, 4),
        (TAG_NAME, 6),
    ] {
        let entry = table(tables, required)?;
        if entry.len < min_len {
            return None;
        }
    }
    let has_outlines = match (table(tables, TAG_GLYF), table(tables, TAG_LOCA)) {
        (Some(_), Some(loca)) => loca.len >= 2,
        _ => false,
    } || table(tables, TAG_CFF).is_some()
        || table(tables, TAG_CFF2).is_some();
    if !has_outlines {
        return None;
    }

    let head_entry = *table(tables, TAG_HEAD)?;
    let head = read_table(head_entry, 54)?;
    if u32_at(&head, 12)? != HEAD_MAGIC {
        return None;
    }
    let units_per_em = u16_at(&head, 18)?;
    if !(16..=16384).contains(&units_per_em) {
        return None;
    }

    let name_entry = *table(tables, TAG_NAME)?;
    if name_entry.len > MAX_NAME_TABLE_BYTES {
        return None;
    }
    let name_bytes = read_table(name_entry, name_entry.len as usize)?;
    let names = parse_name_table(&name_bytes)?;
    let family = pick_best(&names.typo_family, &names.family)?;
    let style = pick_best(&names.typo_subfamily, &names.subfamily).unwrap_or_default();

    let mut weight = 400u16;
    let mut width = 5u16;
    let mut selection = 0u16;
    if let Some(os2) = table(tables, TAG_OS2).copied() {
        if os2.len >= 64 {
            if let Some(bytes) = read_table(os2, 64) {
                weight = u16_at(&bytes, 4)?;
                width = u16_at(&bytes, 6)?;
                selection = u16_at(&bytes, 62)?;
            }
        }
    }
    weight = if weight == 0 { 400 } else { weight.min(1000) };
    if !(1..=9).contains(&width) {
        width = 5;
    }
    let style_lower = style.to_ascii_lowercase();
    let italic = selection & (0x0001 | 0x0200) != 0
        || style_lower.contains("italic")
        || style_lower.contains("oblique");
    let bold = selection & 0x0020 != 0
        || weight >= 600
        || style_lower.contains("bold")
        || style_lower.contains("black")
        || style_lower.contains("heavy");

    Some(FaceMeta {
        family,
        weight,
        width,
        italic,
        bold,
    })
}

/// Metadata of all readable faces of `path`, paired with their face index.
///
/// Missing, unreadable and malformed files yield an empty list.
pub(crate) fn read_faces(path: &Path) -> Vec<(u32, FaceMeta)> {
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let Ok(meta) = file.metadata() else {
        return Vec::new();
    };
    let file_len = meta.len();
    if !(12..=MAX_FONT_FILE_BYTES).contains(&file_len) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (index, offset) in face_offsets_from_file(&mut file, file_len)
        .into_iter()
        .enumerate()
    {
        let Some(tables) = directory_from_file(&mut file, file_len, offset) else {
            continue;
        };
        let read = |entry: Table, len: usize| {
            if len as u32 > entry.len {
                return None;
            }
            read_file_exact(&mut file, u64::from(entry.offset), len)
        };
        if let Some(meta) = face_meta(&tables, read) {
            out.push((index as u32, meta));
        }
    }
    out
}

/// Validate the font face at `index` inside `data` and return its metadata.
pub(crate) fn validate_face(data: &[u8], index: u32) -> Option<FaceMeta> {
    if data.len() < 12 || data.len() as u64 > MAX_FONT_FILE_BYTES {
        return None;
    }
    let offsets = face_offsets_from_bytes(data)?;
    let offset = *offsets.get(usize::try_from(index).ok()?)?;
    let tables = directory_from_bytes(data, offset)?;
    let read = |entry: Table, len: usize| {
        if len as u32 > entry.len {
            return None;
        }
        let start = usize::try_from(entry.offset).ok()?;
        let end = start.checked_add(len)?;
        data.get(start..end).map(|slice| slice.to_vec())
    };
    face_meta(&tables, read)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTO_REGULAR: &[u8] = include_bytes!("../../assets/fonts/NotoSerif-Regular.ttf");
    const NOTO_BOLD_ITALIC: &[u8] = include_bytes!("../../assets/fonts/NotoSerif-BoldItalic.ttf");

    #[test]
    fn reads_embedded_font_metadata() {
        let meta = validate_face(NOTO_REGULAR, 0).expect("embedded serif parses");
        assert_eq!(meta.family, "Noto Serif");
        assert_eq!(meta.weight, 400);
        assert_eq!(meta.width, 5);
        assert!(!meta.italic);
        assert!(!meta.bold);

        let bold_italic = validate_face(NOTO_BOLD_ITALIC, 0).expect("embedded bold italic parses");
        assert_eq!(bold_italic.family, "Noto Serif");
        assert!(bold_italic.bold);
        assert!(bold_italic.italic);

        assert!(validate_face(NOTO_REGULAR, 1).is_none());
    }

    #[test]
    fn rejects_corrupt_and_truncated_data_without_panicking() {
        for data in [
            &b""[..],
            b"not a font",
            &NOTO_REGULAR[..100],
            &[0u8; 64],
            &[0xFFu8; 4096],
        ] {
            assert!(validate_face(data, 0).is_none());
        }

        let mut wrong_magic = NOTO_REGULAR.to_vec();
        wrong_magic[..4].copy_from_slice(&[0xde, 0xad, 0xbe, 0xef]);
        assert!(validate_face(&wrong_magic, 0).is_none());

        let mut ttcf = vec![0xFFu8; 4096];
        ttcf[..4].copy_from_slice(b"ttcf");
        ttcf[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(validate_face(&ttcf, 0).is_none());

        let mut bad_table = NOTO_REGULAR.to_vec();
        // Table directory starts at 12; push the first table offset past EOF.
        bad_table[12 + 8..12 + 12].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(validate_face(&bad_table, 0).is_none());
    }

    #[test]
    fn read_faces_handles_missing_and_corrupt_files() {
        let missing = std::env::temp_dir().join("e-reader-definitely-missing-font.ttf");
        assert!(read_faces(&missing).is_empty());

        let bad =
            std::env::temp_dir().join(format!("e-reader-corrupt-font-{}.ttf", std::process::id()));
        std::fs::write(&bad, b"not a font").unwrap();
        assert!(read_faces(&bad).is_empty());
        let _ = std::fs::remove_file(&bad);
    }
}
