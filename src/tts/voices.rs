//! Detection of the bundled engine and manually installed models and voices.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const FIXED_CONFIGS: [(&str, &[u8]); 4] = [
    (
        "english",
        include_bytes!("../../packaging/tts/config/english.yaml"),
    ),
    (
        "german",
        include_bytes!("../../packaging/tts/config/german.yaml"),
    ),
    (
        "french",
        include_bytes!("../../packaging/tts/config/french.yaml"),
    ),
    (
        "spanish",
        include_bytes!("../../packaging/tts/config/spanish.yaml"),
    ),
];

pub(crate) fn languages() -> impl Iterator<Item = &'static str> {
    FIXED_CONFIGS.iter().map(|(name, _)| *name)
}

const ENGINE_FILE: &str = "pocket-tts.exe";
const CONFIG_DIR: &str = "config";
const LANGUAGES_DIR: &str = "languages";
const EMBEDDINGS_DIR: &str = "embeddings";
const SAFETENSORS_EXTENSION: &str = "safetensors";

const LFS_POINTER_PREFIX: &[u8] = b"version https://git-lfs.github.com/spec/v1";
const MAX_SAFETENSORS_HEADER: u64 = 16 * 1024 * 1024;
const MIN_MODEL_BYTES: u64 = 1024 * 1024;
const MIN_VOICE_BYTES: u64 = 64 * 1024;
const MIN_TOKENIZER_BYTES: u64 = 64;
const MAX_TOKENIZER_BYTES: u64 = 32 * 1024 * 1024;

/// Result of scanning a `tts/` folder without loading any model into RAM.
#[derive(Default, Debug)]
pub struct Catalog {
    pub voices: Vec<Voice>,
    pub problems: Vec<(PathBuf, &'static str)>,
    pub unavailable: Option<&'static str>,
    pub root: PathBuf,
}

/// One selectable voice file. `id` has the form `<language>/<file stem>`.
#[derive(Clone, Debug)]
pub struct Voice {
    pub id: String,
    pub language: String,
    pub name: String,
    pub path: PathBuf,
}

struct FixedConfig {
    language: &'static str,
    source: &'static [u8],
    model: PathBuf,
    tokenizer: PathBuf,
}

enum DirState {
    Missing,
    Invalid(&'static str),
    Ready,
}

/// Scan `root` (the `tts/` folder) for the engine, fixed model configurations
/// and installed voices. Missing language files are reported per path; only
/// AVX2 or engine availability is reported through `unavailable`.
pub fn scan(root: &Path) -> Catalog {
    let mut catalog = Catalog {
        root: root.to_path_buf(),
        ..Catalog::default()
    };

    let mut configs = Vec::new();
    for (language, source) in FIXED_CONFIGS {
        match load_fixed(language, source) {
            Some(config) => configs.push(config),
            None => catalog.problems.push((
                root.join(LANGUAGES_DIR).join(language),
                "tts.problem.config_invalid",
            )),
        }
    }

    catalog.unavailable = if !avx2_available() {
        Some("tts.unavailable.avx2")
    } else if !engine_available(root) {
        Some("tts.unavailable.engine")
    } else {
        None
    };

    let Ok(canonical_root) = fs::canonicalize(root) else {
        sort_problems(&mut catalog.problems);
        return catalog;
    };

    let languages_dir = root.join(LANGUAGES_DIR);
    match check_directory(root, &canonical_root, &languages_dir) {
        DirState::Missing => {
            sort_problems(&mut catalog.problems);
            return catalog;
        }
        DirState::Invalid(key) => {
            catalog.problems.push((languages_dir, key));
            sort_problems(&mut catalog.problems);
            return catalog;
        }
        DirState::Ready => {}
    }

    for config in &configs {
        scan_language(root, &canonical_root, config, &mut catalog);
    }
    scan_unknown_entries(root, &configs, &mut catalog);

    catalog.voices.sort_by(|a, b| {
        a.language
            .cmp(&b.language)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    });
    sort_problems(&mut catalog.problems);
    catalog
}

fn scan_language(root: &Path, canonical_root: &Path, config: &FixedConfig, catalog: &mut Catalog) {
    let language_dir = root.join(LANGUAGES_DIR).join(config.language);
    match check_directory(root, canonical_root, &language_dir) {
        DirState::Missing => return,
        DirState::Invalid(key) => {
            catalog.problems.push((language_dir, key));
            return;
        }
        DirState::Ready => {}
    }

    let config_path = root
        .join(CONFIG_DIR)
        .join(format!("{}.yaml", config.language));
    if let Err(key) = check_config_file(root, canonical_root, &config_path, config.source) {
        catalog.problems.push((config_path, key));
        return;
    }

    let model_path = root.join(&config.model);
    if let Err(key) = check_regular_file(
        root,
        canonical_root,
        &model_path,
        "tts.problem.model_missing",
    )
    .and_then(|()| check_safetensors(&model_path, MIN_MODEL_BYTES))
    {
        catalog.problems.push((model_path, key));
        return;
    }

    let tokenizer_path = root.join(&config.tokenizer);
    if let Err(key) = check_regular_file(
        root,
        canonical_root,
        &tokenizer_path,
        "tts.problem.tokenizer_missing",
    )
    .and_then(|()| check_tokenizer(&tokenizer_path))
    {
        catalog.problems.push((tokenizer_path, key));
        return;
    }

    let embeddings_dir = language_dir.join(EMBEDDINGS_DIR);
    match check_directory(root, canonical_root, &embeddings_dir) {
        DirState::Missing => {
            catalog
                .problems
                .push((embeddings_dir, "tts.problem.embeddings_missing"));
            return;
        }
        DirState::Invalid(key) => {
            catalog.problems.push((embeddings_dir, key));
            return;
        }
        DirState::Ready => {}
    }

    let entries = match read_sorted(&embeddings_dir) {
        Ok(entries) => entries,
        Err(_) => {
            catalog
                .problems
                .push((embeddings_dir, "tts.problem.unreadable"));
            return;
        }
    };

    let voices_before = catalog.voices.len();
    let problems_before = catalog.problems.len();
    for (name, path) in entries {
        let file_name = name.to_string_lossy();
        if file_name.starts_with('.') {
            continue;
        }
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => {
                catalog.problems.push((path, "tts.problem.unreadable"));
                continue;
            }
        };
        if meta.file_type().is_symlink() {
            catalog.problems.push((path, "tts.problem.symlink"));
            continue;
        }
        if !meta.file_type().is_file() {
            catalog.problems.push((path, "tts.problem.not_file"));
            continue;
        }
        let Some(extension) = path.extension().and_then(|ext| ext.to_str()) else {
            catalog
                .problems
                .push((path, "tts.problem.unsupported_file"));
            continue;
        };
        if !extension.eq_ignore_ascii_case(SAFETENSORS_EXTENSION) {
            catalog
                .problems
                .push((path, "tts.problem.unsupported_file"));
            continue;
        }
        let Some(stem) = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|stem| !stem.is_empty())
        else {
            catalog
                .problems
                .push((path, "tts.problem.unsupported_file"));
            continue;
        };
        if let Err(key) = canonical_under(root, canonical_root, &path) {
            catalog.problems.push((path, key));
            continue;
        }
        if let Err(key) = check_safetensors(&path, MIN_VOICE_BYTES) {
            catalog.problems.push((path, key));
            continue;
        }
        let name = stem.to_owned();
        catalog.voices.push(Voice {
            id: format!("{}/{name}", config.language),
            language: config.language.to_owned(),
            name,
            path,
        });
    }

    if catalog.voices.len() == voices_before && catalog.problems.len() == problems_before {
        catalog
            .problems
            .push((embeddings_dir, "tts.problem.no_voices"));
    }
}

fn scan_unknown_entries(root: &Path, configs: &[FixedConfig], catalog: &mut Catalog) {
    let languages_dir = root.join(LANGUAGES_DIR);
    let Ok(entries) = read_sorted(&languages_dir) else {
        return;
    };
    for (name, path) in entries {
        let file_name = name.to_string_lossy();
        if file_name.starts_with('.')
            || configs
                .iter()
                .any(|config| file_name.eq_ignore_ascii_case(config.language))
        {
            continue;
        }
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => {
                catalog.problems.push((path, "tts.problem.unreadable"));
                continue;
            }
        };
        if meta.file_type().is_symlink() {
            catalog.problems.push((path, "tts.problem.symlink"));
        } else if meta.file_type().is_dir() {
            catalog
                .problems
                .push((path, "tts.problem.unsupported_language"));
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case(SAFETENSORS_EXTENSION))
        {
            catalog
                .problems
                .push((path, "tts.problem.unsupported_file"));
        }
    }
}

fn check_directory(root: &Path, canonical_root: &Path, path: &Path) -> DirState {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return DirState::Missing,
        Err(_) => return DirState::Invalid("tts.problem.unreadable"),
    };
    if meta.file_type().is_symlink() {
        return DirState::Invalid("tts.problem.symlink");
    }
    if !meta.file_type().is_dir() {
        return DirState::Invalid("tts.problem.not_directory");
    }
    match canonical_under(root, canonical_root, path) {
        Ok(_) => DirState::Ready,
        Err(key) => DirState::Invalid(key),
    }
}

fn check_regular_file(
    root: &Path,
    canonical_root: &Path,
    path: &Path,
    missing_key: &'static str,
) -> Result<(), &'static str> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err(missing_key),
        Err(_) => return Err("tts.problem.unreadable"),
    };
    let file_type = meta.file_type();
    if file_type.is_symlink() {
        return Err("tts.problem.symlink");
    }
    if !file_type.is_file() {
        return Err("tts.problem.not_file");
    }
    canonical_under(root, canonical_root, path)?;
    Ok(())
}

/// Resolve `path` without following links and require that it stays inside
/// `root`. Anything redirected to another file or folder is rejected.
fn canonical_under(
    root: &Path,
    canonical_root: &Path,
    path: &Path,
) -> Result<PathBuf, &'static str> {
    let relative = path.strip_prefix(root).map_err(|_| "tts.problem.symlink")?;
    let expected = canonical_root.join(relative);
    let actual = fs::canonicalize(path).map_err(|_| "tts.problem.unreadable")?;
    if !same_path(&actual, &expected) {
        return Err("tts.problem.symlink");
    }
    Ok(actual)
}

fn same_path(left: &Path, right: &Path) -> bool {
    #[cfg(windows)]
    {
        let left = left.as_os_str().to_string_lossy();
        let right = right.as_os_str().to_string_lossy();
        left.eq_ignore_ascii_case(&right)
    }
    #[cfg(not(windows))]
    {
        left == right
    }
}

fn check_config_file(
    root: &Path,
    canonical_root: &Path,
    path: &Path,
    expected: &[u8],
) -> Result<(), &'static str> {
    check_regular_file(root, canonical_root, path, "tts.problem.config_invalid")?;
    let file = File::open(path).map_err(|_| "tts.problem.config_invalid")?;
    let len = file
        .metadata()
        .map_err(|_| "tts.problem.config_invalid")?
        .len();
    if len != expected.len() as u64 {
        return Err("tts.problem.config_invalid");
    }
    let mut bytes = Vec::with_capacity(expected.len());
    file.take(expected.len() as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "tts.problem.config_invalid")?;
    if bytes != expected {
        return Err("tts.problem.config_invalid");
    }
    Ok(())
}

fn engine_available(root: &Path) -> bool {
    let Ok(canonical_root) = fs::canonicalize(root) else {
        return false;
    };
    check_regular_file(
        root,
        &canonical_root,
        &root.join(ENGINE_FILE),
        "tts.unavailable.engine",
    )
    .is_ok()
}

fn avx2_available() -> bool {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        std::arch::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        false
    }
}

fn read_sorted(dir: &Path) -> std::io::Result<Vec<(std::ffi::OsString, PathBuf)>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        entries.push((entry.file_name(), entry.path()));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(entries)
}

fn sort_problems(problems: &mut Vec<(PathBuf, &'static str)>) {
    problems.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    problems.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
}

fn load_fixed(language: &'static str, source: &'static [u8]) -> Option<FixedConfig> {
    let text = std::str::from_utf8(source).ok()?;
    let model = parse_local_path(yaml_value(text, "weights_path")?)?;
    let tokenizer = parse_local_path(yaml_value(text, "tokenizer_path")?)?;
    let directory = PathBuf::from(LANGUAGES_DIR).join(language);
    if model.components().count() <= 2
        || tokenizer.components().count() <= 2
        || !model.starts_with(&directory)
        || !tokenizer.starts_with(&directory)
    {
        return None;
    }
    Some(FixedConfig {
        language,
        source,
        model,
        tokenizer,
    })
}

fn yaml_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut found = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.trim() != key {
            continue;
        }
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|inner| inner.strip_suffix('"'))
            .or_else(|| {
                value
                    .strip_prefix('\'')
                    .and_then(|inner| inner.strip_suffix('\''))
            })
            .unwrap_or(value);
        if value.is_empty() || found.is_some() {
            return None;
        }
        found = Some(value);
    }
    found
}

fn parse_local_path(value: &str) -> Option<PathBuf> {
    if value.contains('\\') || value.contains(':') || value.starts_with('/') {
        return None;
    }
    let mut path = PathBuf::new();
    for part in value.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return None;
        }
        path.push(part);
    }
    if path.as_os_str().is_empty() {
        return None;
    }
    Some(path)
}

fn check_safetensors(path: &Path, min_bytes: u64) -> Result<(), &'static str> {
    let mut file = File::open(path).map_err(|_| "tts.problem.unreadable")?;
    let len = file.metadata().map_err(|_| "tts.problem.unreadable")?.len();
    if len == 0 {
        return Err("tts.problem.empty");
    }
    let mut prefix = [0u8; 48];
    let prefix_len = read_up_to(&mut file, &mut prefix).map_err(|_| "tts.problem.unreadable")?;
    if prefix[..prefix_len].starts_with(LFS_POINTER_PREFIX) {
        return Err("tts.problem.lfs_pointer");
    }
    if len < min_bytes {
        return Err("tts.problem.too_small");
    }
    if prefix_len < 8 {
        return Err("tts.problem.invalid_safetensors");
    }
    let mut length_bytes = [0u8; 8];
    length_bytes.copy_from_slice(&prefix[..8]);
    let header_len = u64::from_le_bytes(length_bytes);
    if !(2..=MAX_SAFETENSORS_HEADER).contains(&header_len) {
        return Err("tts.problem.invalid_safetensors");
    }
    let data_start = 8u64
        .checked_add(header_len)
        .ok_or("tts.problem.invalid_safetensors")?;
    if data_start > len {
        return Err("tts.problem.incomplete");
    }
    let header_bytes =
        usize::try_from(header_len).map_err(|_| "tts.problem.invalid_safetensors")?;
    file.seek(SeekFrom::Start(8))
        .map_err(|_| "tts.problem.unreadable")?;
    let mut buffer = vec![0u8; header_bytes];
    file.read_exact(&mut buffer)
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::UnexpectedEof => "tts.problem.incomplete",
            _ => "tts.problem.unreadable",
        })?;
    let header: serde_json::Value =
        serde_json::from_slice(&buffer).map_err(|_| "tts.problem.invalid_safetensors")?;
    let Some(object) = header.as_object() else {
        return Err("tts.problem.invalid_safetensors");
    };
    let mut max_end = 0u64;
    let mut tensors = 0usize;
    for (name, value) in object {
        if name == "__metadata__" {
            continue;
        }
        let Some(tensor) = value.as_object() else {
            return Err("tts.problem.invalid_safetensors");
        };
        if !tensor
            .get("dtype")
            .is_some_and(serde_json::Value::is_string)
            || !tensor.get("shape").is_some_and(serde_json::Value::is_array)
        {
            return Err("tts.problem.invalid_safetensors");
        }
        let Some(offsets) = tensor
            .get("data_offsets")
            .and_then(serde_json::Value::as_array)
        else {
            return Err("tts.problem.invalid_safetensors");
        };
        if offsets.len() != 2 {
            return Err("tts.problem.invalid_safetensors");
        }
        let (Some(start), Some(end)) = (offsets[0].as_u64(), offsets[1].as_u64()) else {
            return Err("tts.problem.invalid_safetensors");
        };
        if start > end {
            return Err("tts.problem.invalid_safetensors");
        }
        max_end = max_end.max(end);
        tensors += 1;
    }
    if tensors == 0 {
        return Err("tts.problem.invalid_safetensors");
    }
    let expected_len = data_start
        .checked_add(max_end)
        .ok_or("tts.problem.invalid_safetensors")?;
    if len < expected_len {
        return Err("tts.problem.incomplete");
    }
    if len > expected_len {
        return Err("tts.problem.invalid_safetensors");
    }
    Ok(())
}

fn check_tokenizer(path: &Path) -> Result<(), &'static str> {
    let mut file = File::open(path).map_err(|_| "tts.problem.unreadable")?;
    let len = file.metadata().map_err(|_| "tts.problem.unreadable")?.len();
    if len == 0 {
        return Err("tts.problem.empty");
    }
    let mut prefix = [0u8; 48];
    let prefix_len = read_up_to(&mut file, &mut prefix).map_err(|_| "tts.problem.unreadable")?;
    if prefix[..prefix_len].starts_with(LFS_POINTER_PREFIX) {
        return Err("tts.problem.lfs_pointer");
    }
    if len < MIN_TOKENIZER_BYTES {
        return Err("tts.problem.too_small");
    }
    if len > MAX_TOKENIZER_BYTES {
        return Err("tts.problem.invalid_tokenizer");
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|_| "tts.problem.unreadable")?;
    let capacity = usize::try_from(len).map_err(|_| "tts.problem.invalid_tokenizer")?;
    let mut bytes = Vec::with_capacity(capacity);
    file.take(MAX_TOKENIZER_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "tts.problem.unreadable")?;
    if bytes.len() as u64 > MAX_TOKENIZER_BYTES {
        return Err("tts.problem.invalid_tokenizer");
    }
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| "tts.problem.invalid_tokenizer")?;
    if value.as_object().is_none_or(|object| object.is_empty()) {
        return Err("tts.problem.invalid_tokenizer");
    }
    Ok(())
}

fn read_up_to(file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
    let mut total = 0;
    while total < buffer.len() {
        match file.read(&mut buffer[total..]) {
            Ok(0) => break,
            Ok(count) => total += count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(total)
}

/// Model language folder for a book language tag (`de-DE` → `german`).
/// Languages without a bundled configuration return `None`.
pub fn language_for_tag(tag: &str) -> Option<&'static str> {
    let primary = tag
        .trim()
        .to_ascii_lowercase()
        .split(['-', '_', '.'])
        .next()
        .unwrap_or("")
        .to_owned();
    match primary.as_str() {
        "de" | "deu" | "ger" | "german" => Some("german"),
        "en" | "eng" | "english" => Some("english"),
        "fr" | "fra" | "fre" | "french" => Some("french"),
        "es" | "spa" | "spanish" => Some("spanish"),
        _ => None,
    }
}

/// Suggested installed voice for a book language. Keeps the current voice when
/// it already speaks the book language; otherwise picks the first matching
/// voice by id. Returns `None` when the book language is unknown or has no
/// installed voice (the current choice stays).
pub fn suggest_voice(
    voices: &[Voice],
    language_tag: Option<&str>,
    current: Option<&str>,
) -> Option<String> {
    let language = language_for_tag(language_tag?)?;
    let mut matching: Vec<&Voice> = voices.iter().filter(|v| v.language == language).collect();
    matching.sort_by(|a, b| a.id.cmp(&b.id));
    if let Some(current) = current {
        if matching.iter().any(|voice| voice.id == current) {
            return None;
        }
    }
    matching.first().map(|voice| voice.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn voice(id: &str, language: &str) -> Voice {
        Voice {
            id: id.into(),
            language: language.into(),
            name: id.split('/').nth(1).unwrap_or(id).into(),
            path: PathBuf::from(id),
        }
    }

    #[test]
    fn book_language_suggests_matching_installed_voice() {
        let voices = vec![
            voice("german/juergen", "german"),
            voice("english/anna", "english"),
            voice("english/alba", "english"),
        ];
        assert_eq!(language_for_tag("de-DE"), Some("german"));
        assert_eq!(language_for_tag(" EN_us "), Some("english"));
        assert_eq!(language_for_tag("fr-FR"), Some("french"));
        assert_eq!(language_for_tag("es_MX"), Some("spanish"));
        assert_eq!(language_for_tag(""), None);
        // First matching voice by id, unless the current voice already fits.
        assert_eq!(
            suggest_voice(&voices, Some("en-GB"), None).as_deref(),
            Some("english/alba")
        );
        assert_eq!(
            suggest_voice(&voices, Some("en-US"), Some("english/anna")),
            None
        );
        assert_eq!(
            suggest_voice(&voices, Some("de"), Some("english/alba")).as_deref(),
            Some("german/juergen")
        );
        // Unknown language or no installed voice for it keeps the current one.
        assert_eq!(suggest_voice(&voices, Some("fr"), None), None);
        assert_eq!(suggest_voice(&[], Some("de"), None), None);
        assert_eq!(suggest_voice(&voices, None, None), None);
        // Only voices of the book language are suggested.
        let only_english = vec![voice("english/alba", "english")];
        assert_eq!(suggest_voice(&only_english, Some("de"), None), None);
    }

    const LFS_POINTER_TEXT: &[u8] =
        b"version https://git-lfs.github.com/spec/v1\noid sha256:deadbeef\nsize 1234\n";

    static NEXT_DIR: AtomicU32 = AtomicU32::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "e-reader-voices-{}-{}-{}",
                std::process::id(),
                NEXT_DIR.fetch_add(1, Ordering::Relaxed),
                label
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn expected_unavailable(engine: bool) -> Option<&'static str> {
        if !avx2_available() {
            Some("tts.unavailable.avx2")
        } else if !engine {
            Some("tts.unavailable.engine")
        } else {
            None
        }
    }

    fn write_engine(root: &Path) {
        fs::write(root.join(ENGINE_FILE), b"stub engine").unwrap();
    }

    fn lang_dir(root: &Path, language: &str) -> PathBuf {
        root.join(LANGUAGES_DIR).join(language)
    }

    fn config_path(root: &Path, language: &str) -> PathBuf {
        root.join(CONFIG_DIR).join(format!("{language}.yaml"))
    }

    fn fixed_source(language: &str) -> &'static [u8] {
        FIXED_CONFIGS
            .iter()
            .find(|(name, _)| *name == language)
            .map(|(_, source)| *source)
            .unwrap()
    }

    fn write_config(root: &Path, language: &str) {
        let path = config_path(root, language);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, fixed_source(language)).unwrap();
    }

    fn write_safetensors(path: &Path, data_bytes: usize) {
        let header = format!(
            r#"{{"tensor":{{"dtype":"F32","shape":[{}],"data_offsets":[0,{}]}}}}"#,
            data_bytes / 4,
            data_bytes
        );
        let header_bytes = header.as_bytes();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut file = File::create(path).unwrap();
        file.write_all(&(header_bytes.len() as u64).to_le_bytes())
            .unwrap();
        file.write_all(header_bytes).unwrap();
        file.set_len((8 + header_bytes.len() + data_bytes) as u64)
            .unwrap();
    }

    fn write_truncated_safetensors(path: &Path) {
        let header = r#"{"tensor":{"dtype":"F32","shape":[75000],"data_offsets":[0,300000]}}"#;
        let mut file = File::create(path).unwrap();
        file.write_all(&(header.len() as u64).to_le_bytes())
            .unwrap();
        file.write_all(header.as_bytes()).unwrap();
        file.set_len(8 + header.len() as u64 + 80_000).unwrap();
    }

    fn write_garbled_safetensors(path: &Path, payload_bytes: usize) {
        let header = b"{not json";
        let mut file = File::create(path).unwrap();
        file.write_all(&(header.len() as u64).to_le_bytes())
            .unwrap();
        file.write_all(header).unwrap();
        file.set_len(8 + header.len() as u64 + payload_bytes as u64)
            .unwrap();
    }

    fn write_tokenizer(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        fs::write(
            dir.join("tokenizer.json"),
            r#"{"version":"1.0","added_tokens":[],"model":{"type":"BPE","vocab":{}}}"#,
        )
        .unwrap();
    }

    fn write_language(root: &Path, language: &str) {
        let dir = lang_dir(root, language);
        write_config(root, language);
        write_safetensors(&dir.join("model.safetensors"), MIN_MODEL_BYTES as usize);
        write_tokenizer(&dir);
        fs::create_dir_all(dir.join(EMBEDDINGS_DIR)).unwrap();
    }

    fn add_voice(root: &Path, language: &str, stem: &str) {
        let path = lang_dir(root, language)
            .join(EMBEDDINGS_DIR)
            .join(format!("{stem}.safetensors"));
        write_safetensors(&path, MIN_VOICE_BYTES as usize);
    }

    #[cfg(windows)]
    fn make_dir_link(link: &Path, target: &Path) -> bool {
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }

    #[cfg(not(windows))]
    fn make_dir_link(link: &Path, target: &Path) -> bool {
        std::os::unix::fs::symlink(target, link).is_ok()
    }

    #[cfg(windows)]
    fn make_file_link(link: &Path, target: &Path) -> bool {
        std::os::windows::fs::symlink_file(target, link).is_ok()
    }

    #[cfg(not(windows))]
    fn make_file_link(link: &Path, target: &Path) -> bool {
        std::os::unix::fs::symlink(target, link).is_ok()
    }

    #[test]
    fn defaults_and_voice_are_plain_public_data() {
        let catalog = Catalog::default();
        assert!(catalog.voices.is_empty());
        assert!(catalog.problems.is_empty());
        assert!(catalog.unavailable.is_none());
        assert_eq!(catalog.root, PathBuf::new());

        let voice = Voice {
            id: "english/alba".into(),
            language: "english".into(),
            name: "alba".into(),
            path: PathBuf::from("voices/alba.safetensors"),
        };
        let copy = voice.clone();
        assert_eq!(copy.id, voice.id);
        assert_eq!(copy.language, voice.language);
        assert_eq!(copy.name, voice.name);
        assert_eq!(copy.path, voice.path);
        assert!(format!("{catalog:?}").contains("Catalog"));
        assert!(format!("{voice:?}").contains("english/alba"));
    }

    #[test]
    fn fixed_configs_are_embedded_local_and_reference_the_language_folder() {
        for (language, source) in FIXED_CONFIGS {
            let text = std::str::from_utf8(source).unwrap();
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                assert!(!line.contains("hf://"), "{language}: remote path in {line}");
                assert!(
                    !line.contains("http://") && !line.contains("https://"),
                    "{language}: URL in {line}"
                );
            }
            let config = load_fixed(language, source).expect("valid fixed config");
            assert_eq!(
                config.model,
                PathBuf::from(LANGUAGES_DIR)
                    .join(language)
                    .join("model.safetensors")
            );
            assert_eq!(
                config.tokenizer,
                PathBuf::from(LANGUAGES_DIR)
                    .join(language)
                    .join("tokenizer.json")
            );
            assert_eq!(config.language, language);
        }

        assert!(load_fixed(
            "english",
            b"weights_path: hf://kyutai/model.safetensors\ntokenizer_path: languages/english/tokenizer.json\n"
        )
        .is_none());
        assert!(load_fixed(
            "english",
            b"weights_path: languages/german/model.safetensors\ntokenizer_path: languages/english/tokenizer.json\n"
        )
        .is_none());
        assert!(load_fixed(
            "english",
            b"weights_path: languages/english/model.safetensors\n"
        )
        .is_none());
        assert!(parse_local_path("hf://kyutai/model").is_none());
        assert!(parse_local_path("https://example.invalid/model.safetensors").is_none());
        assert!(parse_local_path("C:/models/model.safetensors").is_none());
        assert!(parse_local_path("/absolute/model.safetensors").is_none());
        assert!(parse_local_path("languages/english/../../outside.safetensors").is_none());
        assert!(parse_local_path(r"languages\english\model.safetensors").is_none());
        assert_eq!(
            parse_local_path("languages/english/model.safetensors"),
            Some(
                PathBuf::from(LANGUAGES_DIR)
                    .join("english")
                    .join("model.safetensors")
            )
        );
    }

    #[test]
    fn valid_modules_are_sorted_and_have_stable_ids() {
        let temp = TempDir::new("valid");
        let root = temp.path();
        write_engine(root);
        write_language(root, "german");
        add_voice(root, "german", "juergen");
        write_language(root, "english");
        add_voice(root, "english", "anna");
        add_voice(root, "english", "alba");
        for language in ["french", "spanish"] {
            write_language(root, language);
            add_voice(root, language, "alba");
        }

        let catalog = scan(root);
        assert_eq!(catalog.root.as_path(), root);
        assert!(catalog.problems.is_empty(), "{:?}", catalog.problems);
        assert_eq!(catalog.unavailable, expected_unavailable(true));
        let described: Vec<(&str, &str, &str)> = catalog
            .voices
            .iter()
            .map(|voice| {
                (
                    voice.id.as_str(),
                    voice.language.as_str(),
                    voice.name.as_str(),
                )
            })
            .collect();
        assert_eq!(
            described,
            [
                ("english/alba", "english", "alba"),
                ("english/anna", "english", "anna"),
                ("french/alba", "french", "alba"),
                ("german/juergen", "german", "juergen"),
                ("spanish/alba", "spanish", "alba"),
            ]
        );
        assert_eq!(
            catalog.voices[0].path,
            lang_dir(root, "english")
                .join(EMBEDDINGS_DIR)
                .join("alba.safetensors")
        );
    }

    #[test]
    fn unavailable_reports_only_cpu_or_engine() {
        let temp = TempDir::new("unavailable");
        let root = temp.path();

        let missing = scan(&root.join("does-not-exist"));
        assert!(missing.voices.is_empty());
        assert!(missing.problems.is_empty());
        assert_eq!(missing.unavailable, expected_unavailable(false));

        let no_engine = scan(root);
        assert!(no_engine.voices.is_empty());
        assert!(no_engine.problems.is_empty());
        assert_eq!(no_engine.unavailable, expected_unavailable(false));

        write_engine(root);
        let with_engine = scan(root);
        assert!(with_engine.voices.is_empty());
        assert!(with_engine.problems.is_empty());
        assert_eq!(with_engine.unavailable, expected_unavailable(true));

        fs::remove_file(root.join(ENGINE_FILE)).unwrap();
        fs::create_dir_all(root.join(ENGINE_FILE)).unwrap();
        let dir_engine = scan(root);
        assert_eq!(dir_engine.unavailable, expected_unavailable(false));
    }

    #[test]
    fn invalid_voice_files_are_reported_and_valid_voices_remain() {
        let temp = TempDir::new("badvoices");
        let root = temp.path();
        write_engine(root);
        write_language(root, "english");
        add_voice(root, "english", "alba");

        let embeddings = lang_dir(root, "english").join(EMBEDDINGS_DIR);
        fs::write(embeddings.join("empty.safetensors"), b"").unwrap();
        fs::write(embeddings.join("lfs.safetensors"), LFS_POINTER_TEXT).unwrap();
        fs::write(embeddings.join("tiny.safetensors"), b"short").unwrap();
        write_truncated_safetensors(&embeddings.join("cut.safetensors"));
        write_garbled_safetensors(
            &embeddings.join("garbled.safetensors"),
            MIN_VOICE_BYTES as usize,
        );
        fs::write(embeddings.join("alba.wav"), b"RIFF").unwrap();
        fs::create_dir_all(embeddings.join("nested")).unwrap();
        fs::write(embeddings.join(".gitkeep"), b"").unwrap();

        let catalog = scan(root);
        assert_eq!(
            catalog
                .voices
                .iter()
                .map(|voice| voice.id.as_str())
                .collect::<Vec<_>>(),
            ["english/alba"]
        );
        assert_eq!(
            catalog.problems,
            vec![
                (embeddings.join("alba.wav"), "tts.problem.unsupported_file"),
                (embeddings.join("cut.safetensors"), "tts.problem.incomplete"),
                (embeddings.join("empty.safetensors"), "tts.problem.empty"),
                (
                    embeddings.join("garbled.safetensors"),
                    "tts.problem.invalid_safetensors"
                ),
                (
                    embeddings.join("lfs.safetensors"),
                    "tts.problem.lfs_pointer"
                ),
                (embeddings.join("nested"), "tts.problem.not_file"),
                (embeddings.join("tiny.safetensors"), "tts.problem.too_small"),
            ]
        );
    }

    #[test]
    fn actual_config_must_match_embedded_bytes() {
        let temp = TempDir::new("config-missing");
        let root = temp.path();
        write_engine(root);
        write_language(root, "english");
        add_voice(root, "english", "alba");
        let missing = config_path(root, "english");
        fs::remove_file(&missing).unwrap();
        write_language(root, "german");
        add_voice(root, "german", "juergen");
        let catalog = scan(root);
        assert_eq!(
            catalog
                .voices
                .iter()
                .map(|voice| voice.id.as_str())
                .collect::<Vec<_>>(),
            ["german/juergen"]
        );
        assert_eq!(
            catalog.problems,
            vec![(missing, "tts.problem.config_invalid")]
        );

        let temp = TempDir::new("config-manipulated");
        let root = temp.path();
        write_engine(root);
        write_language(root, "english");
        add_voice(root, "english", "alba");
        let path = config_path(root, "english");
        let original = std::str::from_utf8(fixed_source("english")).unwrap();
        let manipulated = original.replace("default_temperature: 0.3", "default_temperature: 0.4");
        assert_eq!(manipulated.len(), original.len());
        assert_ne!(manipulated, original);
        assert!(manipulated.contains("default_temperature: 0.4"));
        fs::write(&path, manipulated).unwrap();
        let catalog = scan(root);
        assert!(catalog.voices.is_empty());
        assert_eq!(catalog.problems, vec![(path, "tts.problem.config_invalid")]);
    }

    #[test]
    fn missing_model_skips_only_that_language() {
        let temp = TempDir::new("missing-model");
        let root = temp.path();
        write_engine(root);
        write_language(root, "english");
        add_voice(root, "english", "alba");
        fs::remove_file(lang_dir(root, "english").join("model.safetensors")).unwrap();
        write_language(root, "german");
        add_voice(root, "german", "juergen");

        let catalog = scan(root);
        assert_eq!(
            catalog
                .voices
                .iter()
                .map(|voice| voice.id.as_str())
                .collect::<Vec<_>>(),
            ["german/juergen"]
        );
        assert_eq!(
            catalog.problems,
            vec![(
                lang_dir(root, "english").join("model.safetensors"),
                "tts.problem.model_missing"
            )]
        );
    }

    #[test]
    fn invalid_model_files_report_concrete_reasons() {
        let temp = TempDir::new("bad-model-lfs");
        let root = temp.path();
        write_engine(root);
        write_language(root, "german");
        add_voice(root, "german", "juergen");
        let model = lang_dir(root, "german").join("model.safetensors");
        fs::write(&model, LFS_POINTER_TEXT).unwrap();
        let catalog = scan(root);
        assert!(catalog.voices.is_empty());
        assert_eq!(catalog.problems, vec![(model, "tts.problem.lfs_pointer")]);

        let temp = TempDir::new("bad-model-header");
        let root = temp.path();
        write_engine(root);
        write_language(root, "english");
        add_voice(root, "english", "alba");
        let model = lang_dir(root, "english").join("model.safetensors");
        write_garbled_safetensors(&model, MIN_MODEL_BYTES as usize);
        let catalog = scan(root);
        assert!(catalog.voices.is_empty());
        assert_eq!(
            catalog.problems,
            vec![(model, "tts.problem.invalid_safetensors")]
        );
    }

    #[test]
    fn missing_or_invalid_tokenizer_skips_the_language() {
        let temp = TempDir::new("missing-tokenizer");
        let root = temp.path();
        write_engine(root);
        write_language(root, "english");
        add_voice(root, "english", "alba");
        let tokenizer = lang_dir(root, "english").join("tokenizer.json");
        fs::remove_file(&tokenizer).unwrap();
        write_language(root, "german");
        add_voice(root, "german", "juergen");
        let catalog = scan(root);
        assert_eq!(
            catalog
                .voices
                .iter()
                .map(|voice| voice.id.as_str())
                .collect::<Vec<_>>(),
            ["german/juergen"]
        );
        assert_eq!(
            catalog.problems,
            vec![(tokenizer, "tts.problem.tokenizer_missing")]
        );

        let temp = TempDir::new("bad-tokenizer");
        let root = temp.path();
        write_engine(root);
        write_language(root, "english");
        add_voice(root, "english", "alba");
        let tokenizer = lang_dir(root, "english").join("tokenizer.json");
        fs::write(&tokenizer, format!("{{\"version\": {}", " ".repeat(64))).unwrap();
        let catalog = scan(root);
        assert!(catalog.voices.is_empty());
        assert_eq!(
            catalog.problems,
            vec![(tokenizer, "tts.problem.invalid_tokenizer")]
        );
    }

    #[test]
    fn embeddings_folder_missing_or_empty_is_reported() {
        let temp = TempDir::new("no-embeddings");
        let root = temp.path();
        write_language(root, "english");
        add_voice(root, "english", "alba");
        let embeddings = lang_dir(root, "english").join(EMBEDDINGS_DIR);
        fs::remove_dir_all(&embeddings).unwrap();
        let catalog = scan(root);
        assert!(catalog.voices.is_empty());
        assert_eq!(
            catalog.problems,
            vec![(embeddings, "tts.problem.embeddings_missing")]
        );

        let temp = TempDir::new("empty-embeddings");
        let root = temp.path();
        write_language(root, "english");
        let embeddings = lang_dir(root, "english").join(EMBEDDINGS_DIR);
        let catalog = scan(root);
        assert!(catalog.voices.is_empty());
        assert_eq!(
            catalog.problems,
            vec![(embeddings, "tts.problem.no_voices")]
        );
    }

    #[test]
    fn unknown_languages_foreign_yaml_and_loose_files_are_not_guessed() {
        let temp = TempDir::new("unknown");
        let root = temp.path();
        write_engine(root);
        write_language(root, "english");
        add_voice(root, "english", "alba");
        fs::write(
            lang_dir(root, "english").join("local.yaml"),
            "weights_path: hf://example.invalid/model.safetensors\n",
        )
        .unwrap();

        let unknown = lang_dir(root, "italian");
        write_safetensors(&unknown.join("model.safetensors"), MIN_MODEL_BYTES as usize);
        write_tokenizer(&unknown);
        write_safetensors(
            &unknown.join(EMBEDDINGS_DIR).join("camille.safetensors"),
            MIN_VOICE_BYTES as usize,
        );

        fs::write(
            root.join(LANGUAGES_DIR).join("loose.safetensors"),
            b"not a model",
        )
        .unwrap();
        fs::write(root.join(LANGUAGES_DIR).join("README.md"), b"# notes").unwrap();
        fs::write(
            root.join(LANGUAGES_DIR).join("foreign.yaml"),
            "weights_path: hf://example.invalid/model.safetensors\n",
        )
        .unwrap();

        let catalog = scan(root);
        assert_eq!(
            catalog
                .voices
                .iter()
                .map(|voice| voice.id.as_str())
                .collect::<Vec<_>>(),
            ["english/alba"]
        );
        assert_eq!(
            catalog.problems,
            vec![
                (unknown, "tts.problem.unsupported_language"),
                (
                    root.join(LANGUAGES_DIR).join("loose.safetensors"),
                    "tts.problem.unsupported_file"
                ),
            ]
        );
        assert_eq!(catalog.unavailable, expected_unavailable(true));
    }

    #[test]
    fn symlinked_language_folder_is_rejected() {
        let temp = TempDir::new("links-dir");
        let root = temp.path();
        write_engine(root);
        write_language(root, "german");
        add_voice(root, "german", "juergen");

        let outside = root.join("elsewhere");
        write_safetensors(&outside.join("model.safetensors"), MIN_MODEL_BYTES as usize);
        write_tokenizer(&outside);
        write_safetensors(
            &outside.join(EMBEDDINGS_DIR).join("alba.safetensors"),
            MIN_VOICE_BYTES as usize,
        );
        let english = lang_dir(root, "english");
        if !make_dir_link(&english, &outside) {
            eprintln!("skipped: cannot create a directory link");
            return;
        }

        let catalog = scan(root);
        assert_eq!(
            catalog
                .voices
                .iter()
                .map(|voice| voice.id.as_str())
                .collect::<Vec<_>>(),
            ["german/juergen"]
        );
        assert_eq!(catalog.problems, vec![(english, "tts.problem.symlink")]);
    }

    #[test]
    fn symlinked_voice_file_is_rejected() {
        let temp = TempDir::new("links-file");
        let root = temp.path();
        write_engine(root);
        write_language(root, "english");
        add_voice(root, "english", "alba");

        let source = root.join("outside.safetensors");
        write_safetensors(&source, MIN_VOICE_BYTES as usize);
        let link = lang_dir(root, "english")
            .join(EMBEDDINGS_DIR)
            .join("linked.safetensors");
        if !make_file_link(&link, &source) {
            eprintln!("skipped: cannot create a file symlink without privileges");
            return;
        }

        let catalog = scan(root);
        assert_eq!(
            catalog
                .voices
                .iter()
                .map(|voice| voice.id.as_str())
                .collect::<Vec<_>>(),
            ["english/alba"]
        );
        assert_eq!(catalog.problems, vec![(link, "tts.problem.symlink")]);
    }

    #[test]
    fn paths_with_spaces_and_umlauts_work() {
        let temp = TempDir::new("Bücher Stimmen");
        let root = temp.path();
        write_engine(root);
        write_language(root, "english");
        add_voice(root, "english", "alba");

        let catalog = scan(root);
        assert!(catalog.problems.is_empty(), "{:?}", catalog.problems);
        assert_eq!(catalog.voices.len(), 1);
        assert_eq!(
            catalog.voices[0].path,
            lang_dir(root, "english")
                .join(EMBEDDINGS_DIR)
                .join("alba.safetensors")
        );
        assert_eq!(catalog.unavailable, expected_unavailable(true));
    }

    #[test]
    fn real_probe_files_are_detected_read_only() {
        let Some(local) = std::env::var_os("LOCALAPPDATA") else {
            eprintln!("skipped: LOCALAPPDATA not set");
            return;
        };
        let probe = PathBuf::from(local)
            .join("Temp")
            .join("opencode")
            .join("reader-tts-probe");
        if !probe.join(LANGUAGES_DIR).is_dir() {
            eprintln!("skipped: probe files not present at {}", probe.display());
            return;
        }

        let engine = probe.join(ENGINE_FILE).is_file();
        let catalog = scan(&probe);
        assert_eq!(catalog.root.as_path(), probe.as_path());
        assert!(catalog.problems.is_empty(), "{:?}", catalog.problems);
        assert_eq!(catalog.unavailable, expected_unavailable(engine));
        let ids: Vec<&str> = catalog
            .voices
            .iter()
            .map(|voice| voice.id.as_str())
            .collect();
        for expected in ["english/alba", "english/anna", "german/juergen"] {
            assert!(ids.contains(&expected), "missing {expected}: {ids:?}");
        }
        let alba = catalog
            .voices
            .iter()
            .find(|voice| voice.id == "english/alba")
            .unwrap();
        assert_eq!(alba.language, "english");
        assert_eq!(alba.name, "alba");
        assert_eq!(
            alba.path,
            probe
                .join(LANGUAGES_DIR)
                .join("english")
                .join(EMBEDDINGS_DIR)
                .join("alba.safetensors")
        );
    }
}
