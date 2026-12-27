//! Model-independent pronunciation dictionary.
//!
//! Rules replace whole words or literal phrases on a copy of the text before
//! synthesis. Matching is literal (no regular expressions from user input) and
//! uses UAX #29 word boundaries. Replacements are never searched again.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

use crate::model::ReaderError;

/// File name inside the data directory.
pub const FILE_NAME: &str = "pronunciation.json";
/// Schema version stored in [`FILE_NAME`].
pub const FILE_VERSION: u32 = 1;
/// Maximum length of the search phrase in Unicode scalar values.
pub const MAX_PHRASE_CHARS: usize = 200;
/// Maximum length of the spoken form in Unicode scalar values.
pub const MAX_SPOKEN_CHARS: usize = 500;
/// Language tag for English voices.
pub const LANGUAGE_ENGLISH: &str = "english";
/// Language tag for German voices.
pub const LANGUAGE_GERMAN: &str = "german";

/// One user-defined replacement rule.
///
/// `language` is a bundled model language or `None` for all
/// languages. `phrase` and `spoken` are trimmed before use.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub language: Option<String>,
    pub phrase: String,
    pub spoken: String,
    pub case_sensitive: bool,
}

/// Why [`load`] or [`save`] failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DictionaryError {
    /// I/O failure; translate the payload with `I18n::error`.
    Io(ReaderError),
    /// The file is not a version 1 dictionary (bad UTF-8, JSON or version).
    Format(String),
    /// A rule failed [`validate`]; carries its i18n key (`dictionary.error.*`).
    Rule(&'static str),
}

impl fmt::Display for DictionaryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Format(detail) => write!(f, "invalid dictionary file: {detail}"),
            Self::Rule(key) => write!(f, "{key}"),
        }
    }
}

impl std::error::Error for DictionaryError {}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    rules: Vec<Rule>,
}

/// Load rules from `<dir>/pronunciation.json`.
///
/// A missing file yields an empty list (fresh installation). Any other
/// problem leaves the file untouched and reports [`DictionaryError`].
pub fn load(dir: &Path) -> Result<Vec<Rule>, DictionaryError> {
    let path = dir.join(FILE_NAME);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(DictionaryError::Io(ReaderError::from_io(&path, &err))),
    };
    let text = String::from_utf8(bytes)
        .map_err(|err| DictionaryError::Format(err.utf8_error().to_string()))?;
    let file: File =
        serde_json::from_str(&text).map_err(|err| DictionaryError::Format(err.to_string()))?;
    if file.version != FILE_VERSION {
        return Err(DictionaryError::Format(format!(
            "unsupported version {}",
            file.version
        )));
    }
    validate(&file.rules).map_err(DictionaryError::Rule)?;
    Ok(file.rules)
}

/// Validate and atomically write `<dir>/pronunciation.json`.
///
/// Invalid rules are rejected before the file is touched.
pub fn save(dir: &Path, rules: &[Rule]) -> Result<(), DictionaryError> {
    validate(rules).map_err(DictionaryError::Rule)?;
    let path = dir.join(FILE_NAME);
    fs::create_dir_all(dir).map_err(|err| DictionaryError::Io(ReaderError::from_io(dir, &err)))?;
    let file = File {
        version: FILE_VERSION,
        rules: rules.to_vec(),
    };
    let mut json =
        serde_json::to_vec_pretty(&file).map_err(|err| DictionaryError::Format(err.to_string()))?;
    json.push(b'\n');
    let tmp = dir.join(format!("{FILE_NAME}.{}.tmp", std::process::id()));
    let mut out = fs::File::create_new(&tmp)
        .map_err(|err| DictionaryError::Io(ReaderError::from_io(&tmp, &err)))?;
    let result = (|| -> std::io::Result<()> {
        out.write_all(&json)?;
        out.sync_all()?;
        drop(out);
        // On Windows `rename` replaces an existing destination file.
        fs::rename(&tmp, &path)?;
        Ok(())
    })();
    if let Err(err) = result {
        let _ = fs::remove_file(&tmp);
        return Err(DictionaryError::Io(ReaderError::from_io(&path, &err)));
    }
    Ok(())
}

/// Check every rule and the whole list.
///
/// On failure returns a translation key for `I18n::tr`:
/// `dictionary.error.phrase_empty`, `dictionary.error.spoken_empty`,
/// `dictionary.error.phrase_too_long`, `dictionary.error.spoken_too_long`,
/// `dictionary.error.language` or `dictionary.error.duplicate`.
///
/// Two rules conflict when they target the same language scope and the same
/// text can match both: identical phrases for two case-sensitive rules, folded
/// equal phrases as soon as one of them ignores case. An all-language rule may
/// coexist with a language-specific rule for the same phrase; the specific one
/// wins on ties during [`Dictionary::apply`].
pub fn validate(rules: &[Rule]) -> Result<(), &'static str> {
    // (language scope, trimmed phrase, folded phrase, case_sensitive)
    let mut seen: Vec<(Option<&str>, &str, Vec<char>, bool)> = Vec::new();
    for rule in rules {
        let phrase = rule.phrase.trim();
        let spoken = rule.spoken.trim();
        if phrase.is_empty() {
            return Err("dictionary.error.phrase_empty");
        }
        if spoken.is_empty() {
            return Err("dictionary.error.spoken_empty");
        }
        if phrase.chars().count() > MAX_PHRASE_CHARS {
            return Err("dictionary.error.phrase_too_long");
        }
        if spoken.chars().count() > MAX_SPOKEN_CHARS {
            return Err("dictionary.error.spoken_too_long");
        }
        let scope = rule.language.as_deref();
        if let Some(language) = scope {
            if !super::voices::languages().any(|code| code == language) {
                return Err("dictionary.error.language");
            }
        }
        let folded: Vec<char> = phrase.chars().map(fold_char).collect();
        let duplicate = seen.iter().any(
            |(other_scope, other_phrase, other_folded, other_sensitive)| {
                *other_scope == scope
                    && if rule.case_sensitive && *other_sensitive {
                        phrase == *other_phrase
                    } else {
                        folded == *other_folded
                    }
            },
        );
        if duplicate {
            return Err("dictionary.error.duplicate");
        }
        seen.push((scope, phrase, folded, rule.case_sensitive));
    }
    Ok(())
}

/// Simple one-to-one case fold for case-insensitive matching and duplicate
/// checks. `ß`/`ẞ` stay distinct from `ss`, like in the reference model.
fn fold_char(ch: char) -> char {
    if ch == '\u{130}' {
        // LATIN CAPITAL LETTER I WITH DOT ABOVE folds to plain `i`.
        return 'i';
    }
    let mut lower = ch.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(first), None) => first,
        _ => ch,
    }
}

#[derive(Clone, Debug)]
struct Candidate {
    needle: Vec<char>,
    spoken: String,
    case_sensitive: bool,
    specific: bool,
}

/// Rules prepared once per session for one model language.
#[derive(Clone, Debug, Default)]
pub struct Dictionary {
    candidates: Vec<Candidate>,
    exact: HashMap<char, Vec<usize>>,
    folded: HashMap<char, Vec<usize>>,
}

impl Dictionary {
    /// Select the rules for the model `language` plus the
    /// all-language rules. Empty fields are skipped defensively; call
    /// [`validate`] before to reject them with a hint.
    pub fn prepare(rules: &[Rule], language: &str) -> Self {
        let mut candidates: Vec<Candidate> = Vec::new();
        for rule in rules {
            let applies = rule
                .language
                .as_deref()
                .is_none_or(|rule_language| rule_language == language);
            if !applies {
                continue;
            }
            let phrase = rule.phrase.trim();
            let spoken = rule.spoken.trim();
            if phrase.is_empty() || spoken.is_empty() {
                continue;
            }
            let needle: Vec<char> = if rule.case_sensitive {
                phrase.chars().collect()
            } else {
                phrase.chars().map(fold_char).collect()
            };
            candidates.push(Candidate {
                needle,
                spoken: spoken.to_owned(),
                case_sensitive: rule.case_sensitive,
                specific: rule.language.is_some(),
            });
        }
        // Longest phrase first; on equal length the language-specific rule first.
        candidates.sort_by(|a, b| {
            b.needle
                .len()
                .cmp(&a.needle.len())
                .then(b.specific.cmp(&a.specific))
        });
        let mut exact: HashMap<char, Vec<usize>> = HashMap::new();
        let mut folded: HashMap<char, Vec<usize>> = HashMap::new();
        for (index, candidate) in candidates.iter().enumerate() {
            let first = candidate.needle[0];
            if candidate.case_sensitive {
                exact.entry(first).or_default().push(index);
            } else {
                folded.entry(first).or_default().push(index);
            }
        }
        Self {
            candidates,
            exact,
            folded,
        }
    }

    /// Replace every match in `text` from left to right. Matched spans are
    /// copied as their spoken form and never scanned again.
    pub fn apply(&self, text: &str) -> String {
        if self.candidates.is_empty() || text.is_empty() {
            return text.to_owned();
        }
        let mut out = String::with_capacity(text.len());
        let mut previous = 0;
        for (start, end) in super::sentence::sentence_byte_ranges(text) {
            out.push_str(&text[previous..start]);
            self.apply_sentence(&text[start..end], &mut out);
            previous = end;
        }
        out.push_str(&text[previous..]);
        out
    }

    fn apply_sentence(&self, text: &str, out: &mut String) {
        let chars: Vec<char> = text.chars().collect();
        let folded: Vec<char> = chars.iter().map(|&ch| fold_char(ch)).collect();
        let boundary = word_boundaries(text, chars.len());
        let mut at = 0;
        while at < chars.len() {
            if boundary[at] {
                if let Some(hit) = self.best_match(&chars, &folded, &boundary, at) {
                    out.push_str(&hit.spoken);
                    at += hit.needle.len();
                    continue;
                }
            }
            out.push(chars[at]);
            at += 1;
        }
    }

    fn best_match(
        &self,
        chars: &[char],
        folded: &[char],
        boundary: &[bool],
        at: usize,
    ) -> Option<&Candidate> {
        let find = |bucket: Option<&Vec<usize>>| {
            bucket.and_then(|bucket| {
                bucket
                    .iter()
                    .map(|&index| &self.candidates[index])
                    .find(|candidate| matches_at(candidate, chars, folded, boundary, at))
            })
        };
        let exact = find(self.exact.get(&chars[at]));
        let insensitive = find(self.folded.get(&folded[at]));
        match (exact, insensitive) {
            (Some(exact), Some(other)) => {
                let better = other.needle.len() > exact.needle.len()
                    || (other.needle.len() == exact.needle.len()
                        && other.specific
                        && !exact.specific);
                Some(if better { other } else { exact })
            }
            (hit, None) => hit,
            (None, hit) => hit,
        }
    }
}

fn matches_at(
    candidate: &Candidate,
    chars: &[char],
    folded: &[char],
    boundary: &[bool],
    at: usize,
) -> bool {
    let end = at + candidate.needle.len();
    if end > chars.len() || !boundary[end] {
        return false;
    }
    let haystack = if candidate.case_sensitive {
        chars
    } else {
        folded
    };
    haystack[at..end] == candidate.needle[..]
}

/// UAX #29 word boundaries as one flag per char index (`len + 1` entries).
fn word_boundaries(text: &str, len: usize) -> Vec<bool> {
    let mut flags = vec![false; len + 1];
    flags[0] = true;
    let mut at = 0;
    for chunk in text.split_word_bounds() {
        at += chunk.chars().count();
        flags[at] = true;
    }
    flags
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    const SENTENCE: &str = "Two Pegasi fly. Pegasus stays.";

    fn rule(language: Option<&str>, phrase: &str, spoken: &str, case_sensitive: bool) -> Rule {
        Rule {
            language: language.map(str::to_owned),
            phrase: phrase.to_owned(),
            spoken: spoken.to_owned(),
            case_sensitive,
        }
    }

    fn pegasus() -> Rule {
        rule(Some(LANGUAGE_ENGLISH), "Pegasi", "pegasee", false)
    }

    fn english(rules: &[Rule]) -> Dictionary {
        Dictionary::prepare(rules, LANGUAGE_ENGLISH)
    }

    fn german(rules: &[Rule]) -> Dictionary {
        Dictionary::prepare(rules, LANGUAGE_GERMAN)
    }

    /// Self-cleaning unique temporary directory.
    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(tag: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "e-reader-dict-{tag}-{}-{nanos}-{n}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create test dir");
            Self { path }
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    // -- apply -------------------------------------------------------------

    #[test]
    fn fresh_install_and_other_language_leave_text_unchanged() {
        let rules = [pegasus()];
        assert_eq!(
            Dictionary::prepare(&[], LANGUAGE_ENGLISH).apply(SENTENCE),
            SENTENCE
        );
        assert_eq!(Dictionary::default().apply(SENTENCE), SENTENCE);
        // The English rule does not reach the German voice.
        assert_eq!(german(&rules).apply(SENTENCE), SENTENCE);
        assert_eq!(german(&rules).apply(""), "");
    }

    #[test]
    fn english_example_rule_on_its_language() {
        let dict = english(&[pegasus()]);
        assert_eq!(dict.apply(SENTENCE), "Two pegasee fly. Pegasus stays.");
        assert_eq!(dict.apply("Pegasus"), "Pegasus");
    }

    #[test]
    fn all_language_rule_applies_to_every_voice() {
        let rules = [
            rule(None, "Pegasi", "pegasee", false),
            rule(Some(LANGUAGE_GERMAN), "Pegasi", "pegasih", false),
        ];
        assert_eq!(
            english(&rules).apply(SENTENCE),
            "Two pegasee fly. Pegasus stays."
        );
        assert_eq!(
            german(&rules).apply(SENTENCE),
            "Two pegasih fly. Pegasus stays."
        );
    }

    #[test]
    fn case_is_ignored_by_default_and_respected_on_request() {
        let dict = english(&[pegasus()]);
        for text in ["PEGASI", "pegasi", "PeGaSi", "Two PEGASI fly."] {
            let expected = text
                .replace("PEGASI", "pegasee")
                .replace("pegasi", "pegasee")
                .replace("PeGaSi", "pegasee");
            assert_eq!(dict.apply(text), expected, "{text}");
        }
        assert_eq!(english(&[pegasus()]).apply("PEGASI!"), "pegasee!");

        let sensitive = rule(Some(LANGUAGE_ENGLISH), "Pegasi", "pegasee", true);
        let dict = english(&[sensitive]);
        assert_eq!(dict.apply(SENTENCE), "Two pegasee fly. Pegasus stays.");
        assert_eq!(dict.apply("PEGASI pegasi Pegasi"), "PEGASI pegasi pegasee");
    }

    #[test]
    fn whole_words_only_and_punctuation_is_preserved() {
        let dict = english(&[pegasus()]);
        assert_eq!(dict.apply("Pegasus stays."), "Pegasus stays.");
        assert_eq!(dict.apply("SuperPegasi"), "SuperPegasi");
        assert_eq!(dict.apply("Pegasi2"), "Pegasi2");
        assert_eq!(dict.apply("2Pegasi"), "2Pegasi");
        assert_eq!(
            dict.apply("(Pegasi), \"Pegasi\"! Pegasi."),
            "(pegasee), \"pegasee\"! pegasee."
        );
        assert_eq!(
            dict.apply("Pegasi, Pegasi; Pegasi?"),
            "pegasee, pegasee; pegasee?"
        );
        // UAX #29 keeps an apostrophe inside a word as one word.
        assert_eq!(dict.apply("Pegasi's"), "Pegasi's");
        assert_eq!(dict.apply("Pegasi’s"), "Pegasi’s");
    }

    #[test]
    fn unicode_words_and_folding() {
        let rules = [
            rule(None, "Über", "Ueber", false),
            rule(None, "Straße", "Strasse", false),
            pegasus(),
        ];
        let dict = english(&rules);
        assert_eq!(dict.apply("über ÜBER Übermut"), "Ueber Ueber Übermut");
        assert_eq!(dict.apply("Die Straße ist groß."), "Die Strasse ist groß.");
        // Simple case fold: `ẞ` folds to `ß`, but `ss` does not fold to `ß`.
        assert_eq!(dict.apply("STRAẞE STRASSE"), "Strasse STRASSE");
        assert_eq!(dict.apply("Größe 🦄: Pegasi!"), "Größe 🦄: pegasee!");
    }

    #[test]
    fn phrases_match_literally_at_word_boundaries() {
        let rules = [
            rule(Some(LANGUAGE_ENGLISH), "New York", "Nju Jork", false),
            rule(Some(LANGUAGE_ENGLISH), "Dr. Smith", "Doctor Smith", false),
            rule(Some(LANGUAGE_ENGLISH), "a.b", "dotted", false),
            rule(Some(LANGUAGE_ENGLISH), "c++", "see plus plus", false),
        ];
        let dict = english(&rules);
        assert_eq!(dict.apply("I love New York!"), "I love Nju Jork!");
        assert_eq!(dict.apply("I love new york!"), "I love Nju Jork!");
        assert_eq!(dict.apply("New Yorker"), "New Yorker");
        assert_eq!(dict.apply("aNew York"), "aNew York");
        assert_eq!(dict.apply("New  York"), "New  York");
        assert_eq!(dict.apply("Dr. Smith arrived."), "Doctor Smith arrived.");
        assert_eq!(dict.apply("Dr. Smiths family"), "Dr. Smiths family");
        // Regex metacharacters are plain text.
        assert_eq!(dict.apply("a.b and axb"), "dotted and axb");
        assert_eq!(dict.apply("I use c++ daily."), "I use see plus plus daily.");
    }

    #[test]
    fn longest_match_at_same_start_wins() {
        let forward = [
            rule(None, "New", "Nju", false),
            rule(None, "New York", "Nju Jork", false),
        ];
        let backward = [forward[1].clone(), forward[0].clone()];
        for rules in [&forward[..], &backward[..]] {
            let dict = english(rules);
            assert_eq!(dict.apply("New York is big."), "Nju Jork is big.");
            assert_eq!(dict.apply("New Jersey"), "Nju Jersey");
            // The longer phrase fails the end boundary, so the shorter one applies.
            assert_eq!(dict.apply("New Yorkers"), "Nju Yorkers");
        }

        // A language-specific shorter rule does not beat a longer all-language rule.
        let mixed = [
            rule(None, "New York", "Nju Jork", false),
            rule(Some(LANGUAGE_ENGLISH), "New", "Nju", false),
        ];
        assert_eq!(english(&mixed).apply("New York City"), "Nju Jork City");

        // The longer phrase consumes the span, so no rule starts inside it.
        let overlap = [
            rule(None, "New York", "NY", false),
            rule(None, "York City", "YC", false),
        ];
        assert_eq!(english(&overlap).apply("New York City"), "NY City");
    }

    #[test]
    fn language_specific_rule_wins_ties() {
        let general = rule(None, "Pegasi", "all", false);
        let specific = rule(Some(LANGUAGE_ENGLISH), "PEGASI", "eng", false);
        for rules in [
            vec![general.clone(), specific.clone()],
            vec![specific.clone(), general.clone()],
        ] {
            assert_eq!(english(&rules).apply("pegasi"), "eng");
            assert_eq!(german(&rules).apply("pegasi"), "all");
        }

        let general = rule(None, "Pegasi", "all", true);
        let specific = rule(Some(LANGUAGE_ENGLISH), "PEGASI", "eng", true);
        let rules = [specific, general];
        assert_eq!(english(&rules).apply("PEGASI Pegasi"), "eng all");
    }

    #[test]
    fn replacements_are_never_rescanned() {
        let rules = [rule(None, "a", "b", false), rule(None, "b", "c", false)];
        assert_eq!(english(&rules).apply("a b c"), "b c c");

        let rules = [rule(None, "ab", "ba", false), rule(None, "ba", "xy", false)];
        assert_eq!(english(&rules).apply("ab ba"), "ba xy");

        let rules = [rule(None, "Pegasi", "Pegasi pegasee", false)];
        assert_eq!(english(&rules).apply("Pegasi"), "Pegasi pegasee");
    }

    #[test]
    fn every_occurrence_is_replaced_exactly_once() {
        let dict = english(&[pegasus()]);
        assert_eq!(
            dict.apply("Pegasi, Pegasi and Pegasi."),
            "pegasee, pegasee and pegasee."
        );
        let rules = [rule(None, "x", "y", false)];
        assert_eq!(english(&rules).apply("x x x"), "y y y");
        // `xxx` is one word, so the single-letter rule does not match inside it.
        assert_eq!(english(&rules).apply("xxx"), "xxx");
    }

    #[test]
    fn prepare_trims_values_and_skips_empty_rules() {
        let rules = [
            rule(None, " Pegasi ", " pegasee ", false),
            rule(None, "   ", "leer", false),
            rule(None, "Leer", "   ", false),
            rule(Some("french"), "Pegasi", "francais", false),
        ];
        assert_eq!(english(&rules).apply("Pegasi"), "pegasee");
        assert_eq!(german(&rules).apply("Pegasi"), "pegasee");
    }

    // -- validate ----------------------------------------------------------

    #[test]
    fn validate_accepts_valid_rules_and_length_limits() {
        let valid = [
            pegasus(),
            rule(Some(LANGUAGE_GERMAN), "Straße", "Strasse", false),
            rule(Some("french"), "Pegasi", "Pégase", false),
            rule(Some("spanish"), "Pegasi", "Pegaso", false),
            rule(None, "Pegasi", "all", true),
            rule(None, "A", "B", false),
        ];
        assert_eq!(validate(&valid), Ok(()));
        assert_eq!(
            Dictionary::prepare(&valid, "french").apply("Pegasi"),
            "Pégase"
        );
        assert_eq!(
            Dictionary::prepare(&valid, "spanish").apply("Pegasi"),
            "Pegaso"
        );
        assert_eq!(validate(&[]), Ok(()));

        let longest_phrase = "ä".repeat(MAX_PHRASE_CHARS);
        let longest_spoken = "ö".repeat(MAX_SPOKEN_CHARS);
        assert_eq!(
            validate(&[rule(None, &longest_phrase, &longest_spoken, false)]),
            Ok(())
        );

        let too_long_phrase = "ä".repeat(MAX_PHRASE_CHARS + 1);
        assert_eq!(
            validate(&[rule(None, &too_long_phrase, "x", false)]),
            Err("dictionary.error.phrase_too_long")
        );
        let too_long_spoken = "ö".repeat(MAX_SPOKEN_CHARS + 1);
        assert_eq!(
            validate(&[rule(None, "x", &too_long_spoken, false)]),
            Err("dictionary.error.spoken_too_long")
        );
        // Length is counted in Unicode scalar values, not UTF-8 bytes.
        assert_eq!(
            validate(&[rule(None, &"a".repeat(200), "b", false)]),
            Ok(())
        );
    }

    #[test]
    fn validate_rejects_empty_fields() {
        assert_eq!(
            validate(&[rule(None, "", "x", false)]),
            Err("dictionary.error.phrase_empty")
        );
        assert_eq!(
            validate(&[rule(None, " \t ", "x", false)]),
            Err("dictionary.error.phrase_empty")
        );
        assert_eq!(
            validate(&[rule(None, "x", "", false)]),
            Err("dictionary.error.spoken_empty")
        );
        assert_eq!(
            validate(&[rule(None, "x", "  \n ", false)]),
            Err("dictionary.error.spoken_empty")
        );
        // A bad entry after a good one is still found.
        assert_eq!(
            validate(&[pegasus(), rule(None, "x", "", false)]),
            Err("dictionary.error.spoken_empty")
        );
    }

    #[test]
    fn validate_rejects_unknown_languages() {
        for language in ["italian", "English", "german ", ""] {
            assert_eq!(
                validate(&[rule(Some(language), "Pegasi", "x", false)]),
                Err("dictionary.error.language"),
                "{language:?}"
            );
        }
        assert_eq!(validate(&[rule(None, "Pegasi", "x", false)]), Ok(()));
        assert_eq!(
            validate(&[rule(Some("english"), "Pegasi", "x", false)]),
            Ok(())
        );
        assert_eq!(
            validate(&[rule(Some("german"), "Pegasi", "x", false)]),
            Ok(())
        );
    }

    #[test]
    fn validate_rejects_conflicting_duplicates_in_same_scope() {
        let duplicate = Err("dictionary.error.duplicate");
        let en = Some(LANGUAGE_ENGLISH);
        // Same phrase, both case-sensitive.
        assert_eq!(
            validate(&[rule(en, "Pegasi", "a", true), rule(en, "Pegasi", "b", true)]),
            duplicate
        );
        // Case-insensitive equal to another case-insensitive rule.
        assert_eq!(
            validate(&[
                rule(en, "Pegasi", "a", false),
                rule(en, "PEGASI", "b", false)
            ]),
            duplicate
        );
        // Case-insensitive overlaps a case-sensitive rule with the same fold.
        assert_eq!(
            validate(&[
                rule(en, "Pegasi", "a", false),
                rule(en, "Pegasi", "b", true)
            ]),
            duplicate
        );
        assert_eq!(
            validate(&[
                rule(en, "Pegasi", "a", true),
                rule(en, "pegasi", "b", false)
            ]),
            duplicate
        );
        // All-language scope is a scope of its own.
        assert_eq!(
            validate(&[
                rule(None, "Pegasi", "a", false),
                rule(None, " pegasi ", "b", false)
            ]),
            duplicate
        );
        // Trimmed phrases are compared.
        assert_eq!(
            validate(&[
                rule(en, "Pegasi", "a", false),
                rule(en, " Pegasi ", "b", false)
            ]),
            duplicate
        );
    }

    #[test]
    fn validate_allows_distinct_rules() {
        let en = Some(LANGUAGE_ENGLISH);
        let de = Some(LANGUAGE_GERMAN);
        // Different case-sensitive spellings are independent rules.
        assert_eq!(
            validate(&[rule(en, "Pegasi", "a", true), rule(en, "pegasi", "b", true)]),
            Ok(())
        );
        // Same phrase for all languages and for one specific language.
        assert_eq!(
            validate(&[
                rule(None, "Pegasi", "a", false),
                rule(en, "Pegasi", "b", false)
            ]),
            Ok(())
        );
        // Same phrase in different language scopes.
        assert_eq!(
            validate(&[
                rule(en, "Pegasi", "a", false),
                rule(de, "Pegasi", "b", false)
            ]),
            Ok(())
        );
        // Different phrases in the same scope.
        assert_eq!(
            validate(&[
                rule(en, "New", "a", false),
                rule(en, "New York", "b", false)
            ]),
            Ok(())
        );
    }

    // -- persistence -------------------------------------------------------

    #[test]
    fn missing_file_is_an_empty_dictionary() {
        let dir = TestDir::new("missing");
        let fresh = dir.path.join("not-created-yet");
        assert_eq!(load(&fresh), Ok(Vec::new()));
        assert!(!fresh.exists(), "load must not create the directory");
        assert_eq!(load(&dir.path), Ok(Vec::new()));
        assert!(!dir.path.join(FILE_NAME).exists());
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = TestDir::new("roundtrip");
        let rules = vec![
            pegasus(),
            rule(Some(LANGUAGE_GERMAN), "Straße", "Strasse", false),
            rule(None, "Pegasi", "all", true),
        ];
        assert_eq!(save(&dir.path, &rules), Ok(()));
        let path = dir.path.join(FILE_NAME);
        assert!(path.is_file());
        assert_eq!(load(&dir.path), Ok(rules.clone()));

        let json = fs::read_to_string(&path).unwrap();
        assert!(json.contains("\"version\": 1"), "{json}");
        assert!(json.contains("\"language\": \"english\""), "{json}");
        assert!(json.contains("\"language\": null"), "{json}");

        // After a restart the same rules produce the same text.
        let before = english(&rules).apply(SENTENCE);
        let reloaded = load(&dir.path).unwrap();
        assert_eq!(english(&reloaded).apply(SENTENCE), before);

        // Saving replaces the file, an empty list clears it.
        assert_eq!(save(&dir.path, &[]), Ok(()));
        assert_eq!(load(&dir.path), Ok(Vec::new()));
        assert!(!dir
            .path
            .join(format!("{FILE_NAME}.{}.tmp", std::process::id()))
            .exists());
    }

    #[test]
    fn load_accepts_missing_optional_fields() {
        let dir = TestDir::new("defaults");
        let path = dir.path.join(FILE_NAME);
        fs::write(
            &path,
            r#"{"version": 1, "rules": [{"phrase": "Pegasi", "spoken": "pegasee"}]}"#,
        )
        .unwrap();
        let loaded = load(&dir.path).unwrap();
        assert_eq!(loaded, vec![rule(None, "Pegasi", "pegasee", false)]);
        assert_eq!(
            english(&loaded).apply(SENTENCE),
            "Two pegasee fly. Pegasus stays."
        );

        fs::write(&path, r#"{"version": 1, "rules": []}"#).unwrap();
        assert_eq!(load(&dir.path), Ok(Vec::new()));
    }

    #[test]
    fn load_reports_broken_files_and_leaves_them_untouched() {
        let dir = TestDir::new("broken");
        let path = dir.path.join(FILE_NAME);

        let broken_json = b"{not json".to_vec();
        fs::write(&path, &broken_json).unwrap();
        assert!(matches!(load(&dir.path), Err(DictionaryError::Format(_))));
        assert_eq!(
            fs::read(&path).unwrap(),
            broken_json,
            "file must stay untouched"
        );

        for content in [
            r#"{"version": 2, "rules": []}"#,
            r#"{"rules": []}"#,
            r#"{"version": 1}"#,
            r#"{"version": 1, "rules": "none"}"#,
            r#"{"version": 1, "rules": [{"phrase": 5, "spoken": "x"}]}"#,
            "[]",
        ] {
            let bytes = content.as_bytes().to_vec();
            fs::write(&path, &bytes).unwrap();
            assert!(
                matches!(load(&dir.path), Err(DictionaryError::Format(_))),
                "expected format error for {content}"
            );
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }

        let invalid_utf8 = vec![0xff, 0xfe, 0x00];
        fs::write(&path, &invalid_utf8).unwrap();
        assert!(matches!(load(&dir.path), Err(DictionaryError::Format(_))));
        assert_eq!(fs::read(&path).unwrap(), invalid_utf8);
    }

    #[test]
    fn load_rejects_invalid_rules_with_validation_key() {
        let dir = TestDir::new("invalid-rules");
        let path = dir.path.join(FILE_NAME);

        let empty_phrase = r#"{"version": 1, "rules": [{"phrase": "", "spoken": "x"}]}"#;
        fs::write(&path, empty_phrase).unwrap();
        assert_eq!(
            load(&dir.path),
            Err(DictionaryError::Rule("dictionary.error.phrase_empty"))
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), empty_phrase);

        let duplicate = r#"{"version": 1, "rules": [
            {"language": "english", "phrase": "Pegasi", "spoken": "a"},
            {"language": "english", "phrase": "PEGASI", "spoken": "b"}
        ]}"#;
        fs::write(&path, duplicate).unwrap();
        assert_eq!(
            load(&dir.path),
            Err(DictionaryError::Rule("dictionary.error.duplicate"))
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), duplicate);

        let unknown_language =
            r#"{"version": 1, "rules": [{"language": "italian", "phrase": "x", "spoken": "y"}]}"#;
        fs::write(&path, unknown_language).unwrap();
        assert_eq!(
            load(&dir.path),
            Err(DictionaryError::Rule("dictionary.error.language"))
        );
    }

    #[test]
    fn save_rejects_invalid_rules_without_touching_the_file() {
        let dir = TestDir::new("save-invalid");
        let path = dir.path.join(FILE_NAME);
        let bad = [rule(None, "x", "", false)];

        assert_eq!(
            save(&dir.path, &bad),
            Err(DictionaryError::Rule("dictionary.error.spoken_empty"))
        );
        assert!(!path.exists(), "invalid save must not create a file");

        let valid = [pegasus()];
        assert_eq!(save(&dir.path, &valid), Ok(()));
        let before = fs::read(&path).unwrap();
        let duplicate = [
            rule(None, "Pegasi", "a", false),
            rule(None, "PEGASI", "b", false),
        ];
        assert_eq!(
            save(&dir.path, &duplicate),
            Err(DictionaryError::Rule("dictionary.error.duplicate"))
        );
        assert_eq!(
            fs::read(&path).unwrap(),
            before,
            "existing file must stay intact"
        );
        assert_eq!(load(&dir.path), Ok(valid.to_vec()));
    }

    #[test]
    fn io_failures_are_reported_as_io_errors() {
        let dir = TestDir::new("io");
        let blocked = dir.path.join("blocked");
        fs::write(&blocked, b"file").unwrap();
        assert!(matches!(
            save(&blocked, &[pegasus()]),
            Err(DictionaryError::Io(_))
        ));
        assert_eq!(fs::read(&blocked).unwrap(), b"file");

        // A directory where the dictionary file is expected is not a readable file.
        let as_dir = dir.path.join("as-dir");
        fs::create_dir_all(as_dir.join(FILE_NAME)).unwrap();
        assert!(matches!(load(&as_dir), Err(DictionaryError::Io(_))));
    }

    #[test]
    fn errors_display_readable_text() {
        let err = DictionaryError::Rule("dictionary.error.duplicate");
        assert_eq!(err.to_string(), "dictionary.error.duplicate");
        let err = DictionaryError::Format("bad".into());
        assert!(err.to_string().contains("bad"));
    }
}
