//! Reading fonts: installed Windows system fonts with the embedded Noto serif
//! as fallback.
//!
//! Eight embedded faces (Serif/Sans x Regular/Bold/Italic/BoldItalic) are
//! registered as separate families so bold and italic runs use real faces. The
//! egui default families stay untouched, so UI text never picks up the reading
//! font or `prefs.font_size`.
//!
//! A selected system font replaces the four `reading-serif*` families; glyphs
//! it does not cover fall back to the matching embedded Noto Serif face, and
//! [`apply_system_font`] with `None` restores the embedded serif completely.
//! System fonts are never added to the UI families.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

use crate::model::ReadingFont;

use super::fontfile;

pub const SERIF_FAMILY: &str = "reading-serif";
pub const SERIF_BOLD_FAMILY: &str = "reading-serif-bold";
pub const SERIF_ITALIC_FAMILY: &str = "reading-serif-italic";
pub const SERIF_BOLD_ITALIC_FAMILY: &str = "reading-serif-bold-italic";

pub const SANS_FAMILY: &str = "reading-sans";
pub const SANS_BOLD_FAMILY: &str = "reading-sans-bold";
pub const SANS_ITALIC_FAMILY: &str = "reading-sans-italic";
pub const SANS_BOLD_ITALIC_FAMILY: &str = "reading-sans-bold-italic";

const EMBEDDED_SERIF_KEYS: [&str; 4] = [
    "noto-serif-regular",
    "noto-serif-bold",
    "noto-serif-italic",
    "noto-serif-bold-italic",
];
const EMBEDDED_SANS_KEYS: [&str; 4] = [
    "noto-sans-regular",
    "noto-sans-bold",
    "noto-sans-italic",
    "noto-sans-bold-italic",
];
const EMBEDDED_SERIF_FAMILIES: [&str; 4] = [
    SERIF_FAMILY,
    SERIF_BOLD_FAMILY,
    SERIF_ITALIC_FAMILY,
    SERIF_BOLD_ITALIC_FAMILY,
];
const EMBEDDED_SANS_FAMILIES: [&str; 4] = [
    SANS_FAMILY,
    SANS_BOLD_FAMILY,
    SANS_ITALIC_FAMILY,
    SANS_BOLD_ITALIC_FAMILY,
];
const EMBEDDED_SERIF_BYTES: [&[u8]; 4] = [
    include_bytes!("../../assets/fonts/NotoSerif-Regular.ttf"),
    include_bytes!("../../assets/fonts/NotoSerif-Bold.ttf"),
    include_bytes!("../../assets/fonts/NotoSerif-Italic.ttf"),
    include_bytes!("../../assets/fonts/NotoSerif-BoldItalic.ttf"),
];
const EMBEDDED_SANS_BYTES: [&[u8]; 4] = [
    include_bytes!("../../assets/fonts/NotoSans-Regular.ttf"),
    include_bytes!("../../assets/fonts/NotoSans-Bold.ttf"),
    include_bytes!("../../assets/fonts/NotoSans-Italic.ttf"),
    include_bytes!("../../assets/fonts/NotoSans-BoldItalic.ttf"),
];

const SYSTEM_FACE_PREFIX: &str = "system-font-";
const FONTS_SUBKEY: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts";

// ---------------------------------------------------------------------------
// Active reading font state (UI thread)
// ---------------------------------------------------------------------------

thread_local! {
    /// True when the applied system font has no real italic face, so italic
    /// runs need egui's synthetic slant instead of a slanted real face.
    static SYNTHETIC_ITALIC: Cell<bool> = const { Cell::new(false) };
    /// Bumped whenever the installed reading font changes; part of the reader
    /// layout key so a font switch reflows and re-anchors the chapter.
    static GENERATION: Cell<u64> = const { Cell::new(0) };
}

fn bump_state(synthetic_italic: bool) {
    SYNTHETIC_ITALIC.with(|flag| flag.set(synthetic_italic));
    GENERATION.with(|generation| generation.set(generation.get().wrapping_add(1)));
}

/// Counter that changes whenever [`install`] or [`apply_system_font`] runs on
/// this thread; used by the reader layout key to detect font switches.
pub fn generation() -> u64 {
    GENERATION.with(Cell::get)
}

/// Whether italic runs need a synthetic slant because the active system font
/// has no real italic/oblique face. Always `false` for the embedded fonts.
pub fn italic_synthetic() -> bool {
    SYNTHETIC_ITALIC.with(Cell::get)
}

// ---------------------------------------------------------------------------
// System font data
// ---------------------------------------------------------------------------

/// Loaded, validated faces of one installed system font family.
///
/// Produced by [`load_system_font`] (safe to call on a background thread) and
/// installed with [`apply_system_font`] on the UI thread. Missing styles fall
/// back to the closest available face of the same family.
#[derive(Clone, Debug)]
pub struct SystemFont {
    name: String,
    /// Regular, bold, italic, bold-italic.
    faces: [Arc<FontData>; 4],
    synthetic_italic: bool,
}

impl SystemFont {
    /// Family name as listed by [`system_fonts`].
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// Installed system font family names, sorted case-insensitively and unique.
///
/// Does file/registry I/O; call from a background thread.
pub fn system_fonts() -> Vec<String> {
    font_index().names.clone()
}

/// Load and validate the installed system font family `name`.
///
/// Returns `None` when the family is unknown or no regular face can be read
/// and validated; callers then fall back to the embedded serif. Does file I/O,
/// so call from a background thread.
pub fn load_system_font(name: &str) -> Option<SystemFont> {
    let name = name.trim();
    if !is_valid_font_name(name) {
        return None;
    }
    let index = font_index();
    let faces = index.by_name.get(name).or_else(|| {
        index
            .names
            .iter()
            .find(|listed| listed.eq_ignore_ascii_case(name))
            .and_then(|listed| index.by_name.get(listed))
    })?;
    load_family(name, faces)
}

/// Use only validated, local, unobfuscated faces of a single family.
pub(crate) fn book_font(book: &crate::epub::EpubBook) -> Option<SystemFont> {
    let mut faces = Vec::new();
    let mut budget = 16 * 1024 * 1024;
    for path in book.font_paths().into_iter().take(8) {
        let Ok(resource) = book.resource(path) else {
            continue;
        };
        if resource.data.len() > budget {
            break;
        }
        budget -= resource.data.len();
        if let Some(meta) = fontfile::validate_face(&resource.data, 0) {
            faces.push((meta, Arc::new(FontData::from_owned(resource.data))));
        }
    }
    let (meta, regular) = faces.iter().find(|(m, _)| !m.bold && !m.italic)?;
    let find = |bold, italic| {
        faces
            .iter()
            .find(|(m, _)| m.family == meta.family && m.bold == bold && m.italic == italic)
            .map(|(_, f)| f.clone())
    };
    let italic = find(false, true);
    Some(SystemFont {
        name: meta.family.clone(),
        synthetic_italic: italic.is_none(),
        faces: [
            regular.clone(),
            find(true, false).unwrap_or_else(|| regular.clone()),
            italic.clone().unwrap_or_else(|| regular.clone()),
            find(true, true)
                .or(italic)
                .unwrap_or_else(|| regular.clone()),
        ],
    })
}

/// Apply a loaded system font on the UI thread (`Some`), or restore the
/// embedded serif fallback (`None`).
///
/// Rebuilds the complete egui font definitions (UI defaults, embedded Noto
/// faces, system faces under the `reading-serif*` families) and installs them.
/// Call only when the selection changes; the reader rebuilds its layout on its
/// next frame because [`generation`] changes.
pub fn apply_system_font(ctx: &egui::Context, font: Option<SystemFont>) {
    let definitions = build_definitions(font.as_ref());
    bump_state(font.as_ref().is_some_and(|font| font.synthetic_italic));
    ctx.set_fonts(definitions);
}

/// Register the embedded Noto fonts and reset the reading font to the embedded
/// serif fallback.
pub fn install(ctx: &egui::Context) {
    let definitions = build_definitions(None);
    bump_state(false);
    ctx.set_fonts(definitions);
}

fn build_definitions(active: Option<&SystemFont>) -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    // Fallback chain for glyphs Noto does not cover (emoji, symbols, ...).
    let fallback: Vec<String> = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let add_family = |defs: &mut FontDefinitions, family: &str, chain: Vec<String>| {
        defs.families.insert(FontFamily::Name(family.into()), chain);
    };
    let embedded_chain = |key: &str| {
        let mut chain = Vec::with_capacity(1 + fallback.len());
        chain.push(key.to_owned());
        chain.extend(fallback.iter().cloned());
        chain
    };

    for i in 0..4 {
        defs.font_data.insert(
            EMBEDDED_SERIF_KEYS[i].to_owned(),
            Arc::new(FontData::from_static(EMBEDDED_SERIF_BYTES[i])),
        );
        add_family(
            &mut defs,
            EMBEDDED_SERIF_FAMILIES[i],
            embedded_chain(EMBEDDED_SERIF_KEYS[i]),
        );

        defs.font_data.insert(
            EMBEDDED_SANS_KEYS[i].to_owned(),
            Arc::new(FontData::from_static(EMBEDDED_SANS_BYTES[i])),
        );
        add_family(
            &mut defs,
            EMBEDDED_SANS_FAMILIES[i],
            embedded_chain(EMBEDDED_SANS_KEYS[i]),
        );
    }

    if let Some(font) = active {
        // Share one egui font entry per distinct face; fallback styles reuse
        // the regular face.
        let mut distinct: Vec<Arc<FontData>> = Vec::with_capacity(4);
        let mut style_keys: Vec<String> = Vec::with_capacity(4);
        for face in &font.faces {
            let index = match distinct.iter().position(|known| Arc::ptr_eq(known, face)) {
                Some(index) => index,
                None => {
                    let key = format!("{SYSTEM_FACE_PREFIX}{}", distinct.len());
                    defs.font_data.insert(key, Arc::clone(face));
                    distinct.push(Arc::clone(face));
                    distinct.len() - 1
                }
            };
            style_keys.push(format!("{SYSTEM_FACE_PREFIX}{index}"));
        }
        for i in 0..4 {
            let mut chain = Vec::with_capacity(2 + fallback.len());
            chain.push(style_keys[i].clone());
            chain.push(EMBEDDED_SERIF_KEYS[i].to_owned());
            chain.extend(fallback.iter().cloned());
            add_family(&mut defs, EMBEDDED_SERIF_FAMILIES[i], chain);
        }
    }

    defs
}

/// Primary family for the selected reading font.
///
/// `ReadingFont::Serif` is the reading family: it resolves to the applied
/// system font, or to the embedded serif when none is applied. `ReadingFont::Sans`
/// is kept for legacy callers (embedded Noto Sans).
pub fn family(font: ReadingFont) -> FontFamily {
    FontFamily::Name(
        match font {
            ReadingFont::Serif => SERIF_FAMILY,
            ReadingFont::Sans => SANS_FAMILY,
        }
        .into(),
    )
}

/// Family for a run with the given weight and slant (real faces where the
/// active reading font provides them).
pub fn family_for(font: ReadingFont, bold: bool, italic: bool) -> FontFamily {
    let name = match (font, bold, italic) {
        (ReadingFont::Serif, false, false) => SERIF_FAMILY,
        (ReadingFont::Serif, true, false) => SERIF_BOLD_FAMILY,
        (ReadingFont::Serif, false, true) => SERIF_ITALIC_FAMILY,
        (ReadingFont::Serif, true, true) => SERIF_BOLD_ITALIC_FAMILY,
        (ReadingFont::Sans, false, false) => SANS_FAMILY,
        (ReadingFont::Sans, true, false) => SANS_BOLD_FAMILY,
        (ReadingFont::Sans, false, true) => SANS_ITALIC_FAMILY,
        (ReadingFont::Sans, true, true) => SANS_BOLD_ITALIC_FAMILY,
    };
    FontFamily::Name(name.into())
}

/// Family for reading text with the requested weight and slant: the applied
/// system font, with the embedded serif as fallback.
pub fn reading_family(bold: bool, italic: bool) -> FontFamily {
    family_for(ReadingFont::Serif, bold, italic)
}

// ---------------------------------------------------------------------------
// Installed system fonts: index and loading
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct FaceRecord {
    path: PathBuf,
    index: u32,
    weight: u16,
    width: u16,
    italic: bool,
    bold: bool,
}

struct FontIndex {
    names: Vec<String>,
    by_name: BTreeMap<String, Vec<FaceRecord>>,
}

fn font_index() -> &'static FontIndex {
    static INDEX: OnceLock<FontIndex> = OnceLock::new();
    INDEX.get_or_init(build_index)
}

fn build_index() -> FontIndex {
    let mut files: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    files.extend(registry_font_files());
    files.extend(dir_font_files());

    let mut by_name: BTreeMap<String, Vec<FaceRecord>> = BTreeMap::new();
    files.sort_by(|a, b| {
        let (a_lower, b_lower) = (
            a.to_string_lossy().to_lowercase(),
            b.to_string_lossy().to_lowercase(),
        );
        a_lower.cmp(&b_lower).then_with(|| a.cmp(b))
    });
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for path in files {
        let key = path.to_string_lossy().to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        if !matches!(
            path.extension()
                .and_then(|ext| ext.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("ttf" | "otf" | "ttc" | "otc")
        ) {
            continue;
        }
        for (index, meta) in fontfile::read_faces(&path) {
            by_name.entry(meta.family).or_default().push(FaceRecord {
                path: path.clone(),
                index,
                weight: meta.weight,
                width: meta.width,
                italic: meta.italic,
                bold: meta.bold,
            });
        }
    }

    let mut names: Vec<String> = by_name.keys().cloned().collect();
    names.sort_by(|a, b| {
        a.to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b))
    });
    FontIndex { names, by_name }
}

fn font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let windir = std::env::var_os("WINDIR")
        .or_else(|| std::env::var_os("SystemRoot"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    dirs.push(windir.join("Fonts"));
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(
            PathBuf::from(local)
                .join("Microsoft")
                .join("Windows")
                .join("Fonts"),
        );
    }
    dirs
}

fn dir_font_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in font_dirs() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let is_font = matches!(
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .map(str::to_ascii_lowercase)
                    .as_deref(),
                Some("ttf" | "otf" | "ttc" | "otc")
            );
            if is_font && path.is_file() {
                out.push(path);
            }
        }
    }
    out
}

#[cfg(windows)]
fn wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn expand_env(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let name = &after[..end];
        match std::env::var(name) {
            Ok(value) if !name.is_empty() => out.push_str(&value),
            _ => {
                out.push('%');
                out.push_str(name);
                out.push('%');
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(windows)]
fn resolve_font_path(raw: &str, fonts_dir: &Path) -> PathBuf {
    let raw = raw.trim().trim_matches('"');
    let path = Path::new(raw);
    if path.is_absolute() || raw.contains(':') {
        return path.to_path_buf();
    }
    // Values such as "arial.ttf" are relative to the Fonts directory.
    let normal = raw.replace('/', "\\");
    if normal.len() >= 6 && normal[..6].eq_ignore_ascii_case("fonts\\") {
        if let Some(windows_dir) = fonts_dir.parent() {
            return windows_dir.join(normal);
        }
    }
    fonts_dir.join(normal)
}

#[cfg(windows)]
fn registry_font_files() -> Vec<PathBuf> {
    use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
        KEY_READ, KEY_WOW64_64KEY, REG_EXPAND_SZ, REG_SZ,
    };

    let subkey = wide_null(FONTS_SUBKEY);
    let fonts_dir = font_dirs()
        .into_iter()
        .next()
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Fonts"));
    let mut out = Vec::new();
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let mut hkey: HKEY = std::ptr::null_mut();
        // SAFETY: `subkey` is null-terminated UTF-16 and `hkey` is a valid
        // out-pointer for the opened key handle.
        let status = unsafe {
            RegOpenKeyExW(
                root,
                subkey.as_ptr(),
                0,
                KEY_READ | KEY_WOW64_64KEY,
                &mut hkey,
            )
        };
        if status != ERROR_SUCCESS {
            continue;
        }

        let mut index = 0u32;
        loop {
            let mut name_buf = [0u16; 512];
            let mut name_len = name_buf.len() as u32;
            let mut value_type: u32 = 0;
            let mut data = vec![0u8; 2048];
            let mut data_len = data.len() as u32;
            // SAFETY: all buffers are valid for the sizes passed; `name_buf`,
            // `data` and the length/type out-parameters are writable.
            let mut status = unsafe {
                RegEnumValueW(
                    hkey,
                    index,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null(),
                    &mut value_type,
                    data.as_mut_ptr(),
                    &mut data_len,
                )
            };
            if status == ERROR_MORE_DATA {
                if data_len as usize > 128 * 1024 {
                    index += 1;
                    continue;
                }
                let name_cap = (name_len as usize).max(name_buf.len()).saturating_add(1);
                let mut name_buf = vec![0u16; name_cap];
                let mut name_len = name_cap as u32;
                let mut bigger = vec![0u8; data_len as usize];
                let mut bigger_len = data_len;
                // SAFETY: retry with buffers sized from the required lengths.
                status = unsafe {
                    RegEnumValueW(
                        hkey,
                        index,
                        name_buf.as_mut_ptr(),
                        &mut name_len,
                        std::ptr::null(),
                        &mut value_type,
                        bigger.as_mut_ptr(),
                        &mut bigger_len,
                    )
                };
                if status == ERROR_SUCCESS {
                    data = bigger;
                    data_len = bigger_len;
                }
            }
            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            if status == ERROR_SUCCESS && (value_type == REG_SZ || value_type == REG_EXPAND_SZ) {
                let len = (data_len as usize).min(data.len()) & !1;
                let units: Vec<u16> = data[..len]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| u16::from_le_bytes(*pair))
                    .collect();
                let end = units
                    .iter()
                    .position(|&unit| unit == 0)
                    .unwrap_or(units.len());
                let value = String::from_utf16_lossy(&units[..end]);
                let value = value.trim();
                if !value.is_empty() {
                    let value = if value_type == REG_EXPAND_SZ {
                        expand_env(value)
                    } else {
                        value.to_owned()
                    };
                    out.push(resolve_font_path(&value, &fonts_dir));
                }
            }
            index += 1;
        }
        // SAFETY: `hkey` was opened above and is closed exactly once.
        let _ = unsafe { RegCloseKey(hkey) };
    }
    out
}

fn is_valid_font_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && !name.chars().any(char::is_control)
        && !name.contains(['/', '\\'])
}

fn width_distance(face: &FaceRecord) -> u16 {
    face.width.abs_diff(5)
}

/// Sort key for picking a face for the requested weight/slant.
fn style_rank(face: &FaceRecord, bold: bool, italic: bool) -> (u8, u16, u16, u8) {
    let width = width_distance(face);
    match (bold, italic) {
        (false, false) => (
            u8::from(face.italic),
            width,
            face.weight.abs_diff(400),
            u8::from(face.bold),
        ),
        (true, false) => {
            let group = if !face.italic && face.bold {
                0
            } else if !face.italic {
                1
            } else if face.bold {
                2
            } else {
                3
            };
            (group, width, face.weight.abs_diff(700), 0)
        }
        (false, true) => (
            u8::from(!face.italic),
            width,
            face.weight.abs_diff(400),
            u8::from(face.bold),
        ),
        (true, true) => {
            let group = if face.italic && face.bold {
                0
            } else if face.italic {
                1
            } else if face.bold {
                2
            } else {
                3
            };
            let target = if face.bold { 700 } else { 400 };
            (group, width, face.weight.abs_diff(target), 0)
        }
    }
}

fn candidates(faces: &[FaceRecord], bold: bool, italic: bool) -> Vec<&FaceRecord> {
    let mut out: Vec<&FaceRecord> = faces.iter().collect();
    out.sort_by(|a, b| {
        style_rank(a, bold, italic)
            .cmp(&style_rank(b, bold, italic))
            .then_with(|| a.path.cmp(&b.path))
            .then_with(|| a.index.cmp(&b.index))
    });
    out
}

fn load_face_cached(
    face: &FaceRecord,
    cache: &mut HashMap<(PathBuf, u32), Option<Arc<FontData>>>,
) -> Option<Arc<FontData>> {
    let key = (face.path.clone(), face.index);
    if let Some(loaded) = cache.get(&key) {
        return loaded.clone();
    }
    let loaded = load_face_file(&face.path, face.index);
    cache.insert(key, loaded.clone());
    loaded
}

fn load_face_file(path: &Path, index: u32) -> Option<Arc<FontData>> {
    let file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len == 0 || len > fontfile::MAX_FONT_FILE_BYTES {
        return None;
    }
    let mut data = Vec::with_capacity(len as usize);
    file.take(fontfile::MAX_FONT_FILE_BYTES + 1)
        .read_to_end(&mut data)
        .ok()?;
    if data.len() as u64 != len {
        return None;
    }
    fontfile::validate_face(&data, index)?;
    let mut font = FontData::from_owned(data);
    font.index = index;
    Some(Arc::new(font))
}

fn load_family(name: &str, faces: &[FaceRecord]) -> Option<SystemFont> {
    let mut cache: HashMap<(PathBuf, u32), Option<Arc<FontData>>> = HashMap::new();
    let regular = candidates(faces, false, false)
        .into_iter()
        .find_map(|face| load_face_cached(face, &mut cache))?;
    let bold = candidates(faces, true, false)
        .into_iter()
        .find_map(|face| load_face_cached(face, &mut cache))
        .unwrap_or_else(|| Arc::clone(&regular));
    let italic_face = candidates(faces, false, true)
        .into_iter()
        .filter(|face| face.italic)
        .find_map(|face| load_face_cached(face, &mut cache));
    let synthetic_italic = italic_face.is_none();
    let italic = italic_face.unwrap_or_else(|| Arc::clone(&regular));
    let bold_italic = candidates(faces, true, true)
        .into_iter()
        .find_map(|face| load_face_cached(face, &mut cache))
        .unwrap_or_else(|| Arc::clone(&italic));
    Some(SystemFont {
        name: name.to_owned(),
        faces: [regular, bold, italic, bold_italic],
        synthetic_italic,
    })
}

/// Build a synthetic regular-only system font from the embedded Noto Serif
/// bytes; used by the layout tests to exercise synthetic italic runs.
#[cfg(test)]
pub(crate) fn test_font_without_italic() -> SystemFont {
    let regular = Arc::new(FontData::from_static(EMBEDDED_SERIF_BYTES[0]));
    SystemFont {
        name: "Test Regular Only".to_owned(),
        faces: [
            Arc::clone(&regular),
            Arc::clone(&regular),
            Arc::clone(&regular),
            regular,
        ],
        synthetic_italic: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{FontId, Pos2, RawInput, Rect, Vec2};

    fn assert_send_sync<T: Send + Sync>() {}

    fn warm(ctx: &egui::Context) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
            max_texture_side: Some(8192),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |_ui| {});
        out.textures_delta.clear();
    }

    fn definitions(ctx: &egui::Context) -> FontDefinitions {
        ctx.fonts(|fonts| fonts.definitions().clone())
    }

    fn family_chain(defs: &FontDefinitions, family: &str) -> Vec<String> {
        defs.families
            .get(&FontFamily::Name(family.into()))
            .cloned()
            .unwrap_or_default()
    }

    fn real_font_name() -> String {
        let names = system_fonts();
        for preferred in ["Arial", "Calibri", "Segoe UI", "Tahoma", "Verdana"] {
            if names.iter().any(|name| name == preferred) {
                return preferred.to_owned();
            }
        }
        assert!(!names.is_empty(), "no installed system fonts were listed");
        names[0].clone()
    }

    fn record(path: &str, weight: u16, width: u16, italic: bool, bold: bool) -> FaceRecord {
        FaceRecord {
            path: PathBuf::from(path),
            index: 0,
            weight,
            width,
            italic,
            bold,
        }
    }

    #[test]
    fn system_font_type_is_send_and_sync() {
        assert_send_sync::<SystemFont>();
    }

    #[test]
    fn system_fonts_lists_sorted_unique_installed_names() {
        let names = system_fonts();
        assert!(!names.is_empty(), "expected installed Windows fonts");
        let mut sorted = names.clone();
        sorted.sort_by(|a, b| {
            a.to_lowercase()
                .cmp(&b.to_lowercase())
                .then_with(|| a.cmp(b))
        });
        assert_eq!(names, sorted, "names must be sorted case-insensitively");
        assert!(
            names.windows(2).all(|pair| pair[0] != pair[1]),
            "duplicate family names"
        );
        for name in &names {
            assert!(is_valid_font_name(name), "unusable name {name:?}");
            assert_eq!(name.trim(), name, "untrimmed name {name:?}");
        }
        assert_eq!(system_fonts(), names, "listing must be stable");
    }

    #[test]
    fn loads_real_windows_font_and_installs_bold_and_italic_faces() {
        let name = real_font_name();
        let font = load_system_font(&name).expect("listed Windows font loads");
        assert_eq!(font.name(), name);

        let ctx = egui::Context::default();
        install(&ctx);
        warm(&ctx);
        let before = definitions(&ctx);
        assert_eq!(
            family_chain(&before, SERIF_FAMILY)
                .first()
                .map(String::as_str),
            Some("noto-serif-regular")
        );
        let before_generation = generation();

        apply_system_font(&ctx, Some(font));
        assert!(generation() > before_generation);
        warm(&ctx);
        let after = definitions(&ctx);

        for (family, noto_key) in [
            (SERIF_FAMILY, "noto-serif-regular"),
            (SERIF_BOLD_FAMILY, "noto-serif-bold"),
            (SERIF_ITALIC_FAMILY, "noto-serif-italic"),
            (SERIF_BOLD_ITALIC_FAMILY, "noto-serif-bold-italic"),
        ] {
            let chain = family_chain(&after, family);
            assert!(
                chain
                    .first()
                    .is_some_and(|key| key.starts_with(SYSTEM_FACE_PREFIX)),
                "{family} does not start with a system face: {chain:?}"
            );
            assert!(after.font_data.contains_key(&chain[0]));
            assert_eq!(
                chain.get(1).map(String::as_str),
                Some(noto_key),
                "{family} loses the embedded serif fallback"
            );
        }

        let regular_key = &family_chain(&after, SERIF_FAMILY)[0];
        assert_ne!(
            after.font_data[regular_key].bytes(),
            EMBEDDED_SERIF_BYTES[0],
            "system face must replace the embedded regular data"
        );

        // UI families stay untouched; no system face is added to them.
        assert_eq!(
            after.families.get(&FontFamily::Proportional),
            before.families.get(&FontFamily::Proportional)
        );
        assert_eq!(
            after.families.get(&FontFamily::Monospace),
            before.families.get(&FontFamily::Monospace)
        );

        // Arial ships all four faces; each style must use its own face.
        if name == "Arial" {
            let regular = family_chain(&after, SERIF_FAMILY)[0].clone();
            let bold = family_chain(&after, SERIF_BOLD_FAMILY)[0].clone();
            let italic = family_chain(&after, SERIF_ITALIC_FAMILY)[0].clone();
            let bold_italic = family_chain(&after, SERIF_BOLD_ITALIC_FAMILY)[0].clone();
            assert_ne!(regular, bold);
            assert_ne!(regular, italic);
            assert_ne!(regular, bold_italic);
            assert_ne!(bold, italic);
            assert!(!italic_synthetic(), "Arial has a real italic face");
        }

        // Every style family can lay out text.
        for family in [
            SERIF_FAMILY,
            SERIF_BOLD_FAMILY,
            SERIF_ITALIC_FAMILY,
            SERIF_BOLD_ITALIC_FAMILY,
        ] {
            let font_id = FontId::new(20.0, FontFamily::Name(family.into()));
            assert!(
                ctx.fonts_mut(|fonts| fonts.has_glyph(&font_id, 'A')),
                "{family} cannot render 'A'"
            );
            let galley = ctx.fonts_mut(|fonts| {
                fonts.layout_no_wrap(
                    "Reading font check".to_owned(),
                    font_id.clone(),
                    egui::Color32::BLACK,
                )
            });
            assert!(galley.size().x > 10.0 && galley.size().y > 5.0);
        }
    }

    #[test]
    fn apply_none_restores_embedded_serif_fallback() {
        let name = real_font_name();
        let font = load_system_font(&name).expect("listed Windows font loads");
        let ctx = egui::Context::default();
        install(&ctx);
        apply_system_font(&ctx, Some(font));
        warm(&ctx);
        let active = definitions(&ctx);
        assert!(family_chain(&active, SERIF_FAMILY)[0].starts_with(SYSTEM_FACE_PREFIX));

        apply_system_font(&ctx, None);
        warm(&ctx);
        let restored = definitions(&ctx);
        for (family, noto_key) in [
            (SERIF_FAMILY, "noto-serif-regular"),
            (SERIF_BOLD_FAMILY, "noto-serif-bold"),
            (SERIF_ITALIC_FAMILY, "noto-serif-italic"),
            (SERIF_BOLD_ITALIC_FAMILY, "noto-serif-bold-italic"),
        ] {
            assert_eq!(
                family_chain(&restored, family).first().map(String::as_str),
                Some(noto_key)
            );
        }
        assert!(
            !restored
                .font_data
                .keys()
                .any(|key| key.starts_with(SYSTEM_FACE_PREFIX)),
            "no system face may remain after the fallback reset"
        );
        assert!(!italic_synthetic());
    }

    #[test]
    fn unknown_and_invalid_font_names_fail_safely() {
        assert!(load_system_font("").is_none());
        assert!(load_system_font("   ").is_none());
        assert!(load_system_font("No Such Reading Font 12345").is_none());
        assert!(load_system_font("Arial/Bold").is_none());
        assert!(load_system_font("Arial\\Bold").is_none());
        assert!(load_system_font(&"x".repeat(300)).is_none());
    }

    #[test]
    fn corrupt_or_missing_face_files_fall_back_safely() {
        let bad_path =
            std::env::temp_dir().join(format!("e-reader-broken-font-{}.ttf", std::process::id()));
        std::fs::write(&bad_path, b"this is not a valid font file").unwrap();

        let broken = vec![FaceRecord {
            path: bad_path.clone(),
            index: 0,
            weight: 400,
            width: 5,
            italic: false,
            bold: false,
        }];
        assert!(
            load_family("Broken", &broken).is_none(),
            "corrupt regular face must fail the whole load"
        );

        // A valid regular face plus a corrupt bold face still loads and reuses
        // the regular face for bold.
        let name = real_font_name();
        let index = font_index();
        let real_faces = index.by_name.get(&name).expect("indexed family");
        let good = (*candidates(real_faces, false, false)
            .first()
            .expect("regular candidate"))
        .clone();
        let broken_bold = FaceRecord {
            path: bad_path.clone(),
            index: 0,
            weight: 700,
            width: 5,
            italic: false,
            bold: true,
        };
        let mixed = vec![good, broken_bold];
        let loaded = load_family(&name, &mixed).expect("regular face still loads");
        assert!(
            Arc::ptr_eq(&loaded.faces[0], &loaded.faces[1]),
            "broken bold face must fall back to the regular face"
        );

        let _ = std::fs::remove_file(&bad_path);
    }

    #[test]
    fn style_selection_prefers_normal_width_and_matching_weight() {
        // Arial-like family: Narrow variants share the typographic family name.
        let faces = vec![
            record("narrow.ttf", 400, 3, false, false),
            record("narrow-bold.ttf", 700, 3, false, true),
            record("regular.ttf", 400, 5, false, false),
            record("bold.ttf", 700, 5, false, true),
            record("black.ttf", 900, 5, false, true),
            record("italic.ttf", 400, 5, true, false),
            record("bold-italic.ttf", 700, 5, true, true),
        ];
        let first = |bold, italic| candidates(&faces, bold, italic)[0].path.clone();
        assert_eq!(first(false, false), PathBuf::from("regular.ttf"));
        assert_eq!(first(true, false), PathBuf::from("bold.ttf"));
        assert_eq!(first(false, true), PathBuf::from("italic.ttf"));
        assert_eq!(first(true, true), PathBuf::from("bold-italic.ttf"));

        // Without bold-italic or italic faces, bold/italic fall back gracefully.
        let regular_only = vec![record("regular.ttf", 400, 5, false, false)];
        assert_eq!(
            candidates(&regular_only, true, false)[0].path,
            PathBuf::from("regular.ttf")
        );
        assert_eq!(
            candidates(&regular_only, false, true)[0].path,
            PathBuf::from("regular.ttf")
        );
        assert_eq!(
            candidates(&regular_only, true, true)[0].path,
            PathBuf::from("regular.ttf")
        );

        // Bold target without bold face prefers the regular face over an italic one.
        let regular_italic = vec![
            record("italic.ttf", 400, 5, true, false),
            record("regular.ttf", 400, 5, false, false),
        ];
        assert_eq!(
            candidates(&regular_italic, true, false)[0].path,
            PathBuf::from("regular.ttf")
        );
    }

    #[test]
    fn synthetic_font_without_italic_sets_flag_and_reuses_regular() {
        let font = test_font_without_italic();
        let ctx = egui::Context::default();
        install(&ctx);
        apply_system_font(&ctx, Some(font));
        warm(&ctx);
        assert!(italic_synthetic());
        let defs = definitions(&ctx);
        let regular = family_chain(&defs, SERIF_FAMILY)[0].clone();
        assert_eq!(family_chain(&defs, SERIF_BOLD_FAMILY)[0], regular);
        assert_eq!(family_chain(&defs, SERIF_ITALIC_FAMILY)[0], regular);
        assert_eq!(family_chain(&defs, SERIF_BOLD_ITALIC_FAMILY)[0], regular);
    }

    fn book_with_fonts(fonts: &[(&str, &[u8])]) -> crate::epub::EpubBook {
        use std::io::{Cursor, Write};
        use zip::write::SimpleFileOptions;
        use zip::ZipWriter;
        let manifest: String = fonts
            .iter()
            .enumerate()
            .map(|(i, (name, _))| {
                format!(r#"<item id="f{i}" href="fonts/{name}" media-type="font/ttf"/>"#)
            })
            .collect();
        let opf = format!(
            r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="id">urn:uuid:test</dc:identifier><dc:title>Fonts</dc:title>
  </metadata>
  <manifest><item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>{manifest}</manifest>
  <spine><itemref idref="ch1"/></spine>
</package>"#
        );
        let container = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut cursor);
            for (name, data) in [
                ("META-INF/container.xml", container.as_bytes()),
                ("content.opf", opf.as_bytes()),
                ("ch1.xhtml", b"<html><body><p>Text</p></body></html>"),
            ] {
                zip.start_file(name, SimpleFileOptions::default()).unwrap();
                zip.write_all(data).unwrap();
            }
            for (name, data) in fonts {
                zip.start_file(format!("fonts/{name}"), SimpleFileOptions::default())
                    .unwrap();
                zip.write_all(data).unwrap();
            }
            zip.finish().unwrap();
        }
        crate::epub::EpubBook::open_bytes(cursor.into_inner()).unwrap()
    }

    #[test]
    fn book_font_uses_valid_local_faces_and_falls_back() {
        let regular = EMBEDDED_SERIF_BYTES[0];
        let bold = EMBEDDED_SERIF_BYTES[1];
        let bad = b"not a font";
        let book = book_with_fonts(&[
            ("Regular.ttf", regular),
            ("Bold.ttf", bold),
            ("Corrupt.otf", bad),
        ]);
        let font = book_font(&book).expect("book font");
        assert_eq!(font.name(), "Noto Serif");
        assert!(font.synthetic_italic);
        assert!(!Arc::ptr_eq(&font.faces[0], &font.faces[1]));
        assert!(Arc::ptr_eq(&font.faces[0], &font.faces[2]));

        let corrupt_only = book_with_fonts(&[("Corrupt.ttf", bad)]);
        assert!(book_font(&corrupt_only).is_none());
    }
}
