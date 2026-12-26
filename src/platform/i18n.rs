//! Translation catalogs with English fallback for missing keys.

use std::collections::BTreeMap;

use crate::model::{Language, LanguagePref, ReaderError};

const EN_JSON: &str = include_str!("../../assets/i18n/en.json");
const DE_JSON: &str = include_str!("../../assets/i18n/de.json");
const FR_JSON: &str = include_str!("../../assets/i18n/fr.json");
const ES_JSON: &str = include_str!("../../assets/i18n/es.json");

/// Loaded translation catalog with English fallback for missing keys.
#[derive(Clone, Debug)]
pub struct I18n {
    language: Language,
    current: BTreeMap<String, String>,
    fallback: BTreeMap<String, String>,
}

/// Resolve the preference against the system language.
pub fn effective_language(pref: LanguagePref, system: Language) -> Language {
    match pref {
        LanguagePref::System => system,
        LanguagePref::En => Language::En,
        LanguagePref::De => Language::De,
        LanguagePref::Fr => Language::Fr,
        LanguagePref::Es => Language::Es,
    }
}

fn parse_catalog(json: &str) -> BTreeMap<String, String> {
    // A broken catalog degrades to English fallback instead of panicking.
    serde_json::from_str(json).unwrap_or_default()
}

impl I18n {
    /// Embedded JSON catalog of `language`.
    pub fn catalog_json(language: Language) -> &'static str {
        match language {
            Language::En => EN_JSON,
            Language::De => DE_JSON,
            Language::Fr => FR_JSON,
            Language::Es => ES_JSON,
        }
    }

    /// Build a catalog from explicit JSON maps. Missing or empty entries in
    /// `current_json` fall back to `fallback_json`. Intended for tests that
    /// simulate a missing translation without touching the real catalogs.
    pub fn from_catalogs(language: Language, current_json: &str, fallback_json: &str) -> Self {
        Self {
            language,
            current: parse_catalog(current_json),
            fallback: parse_catalog(fallback_json),
        }
    }

    pub fn load(pref: LanguagePref, system: Language) -> Self {
        let language = effective_language(pref, system);
        Self::from_catalogs(language, Self::catalog_json(language), EN_JSON)
    }

    pub fn language(&self) -> Language {
        self.language
    }

    /// Translate `key`; missing or empty keys fall back to English, then to the key.
    pub fn tr(&self, key: &str) -> String {
        if let Some(text) = self.current.get(key).filter(|text| !text.is_empty()) {
            return text.clone();
        }
        if let Some(text) = self.fallback.get(key).filter(|text| !text.is_empty()) {
            return text.clone();
        }
        key.to_owned()
    }

    /// Translate and substitute `{name}` placeholders.
    pub fn tr_args(&self, key: &str, args: &[(&str, &str)]) -> String {
        let mut text = self.tr(key);
        for (name, value) in args {
            text = text.replace(&format!("{{{name}}}"), value);
        }
        text
    }

    /// Translate a structured `ReaderError` using its kind key and parameters.
    pub fn error(&self, error: &ReaderError) -> String {
        let mut text = self.tr(error.kind.key());
        for (name, value) in &error.params {
            text = text.replace(&format!("{{{name}}}"), value);
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ErrorKind;

    fn catalog(language: Language) -> BTreeMap<String, String> {
        parse_catalog(I18n::catalog_json(language))
    }

    fn placeholders(text: &str) -> Vec<&str> {
        let mut out = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            let after = &rest[start + 1..];
            let Some(end) = after.find('}') else {
                break;
            };
            out.push(&after[..end]);
            rest = &after[end + 1..];
        }
        out
    }

    #[test]
    fn effective_language_prefers_manual_choice() {
        use Language::{De, En, Es, Fr};
        use LanguagePref::{De as PDe, En as PEn, Es as PEs, Fr as PFr, System};

        assert_eq!(effective_language(System, En), En);
        assert_eq!(effective_language(System, De), De);
        assert_eq!(effective_language(System, Fr), Fr);
        assert_eq!(effective_language(System, Es), Es);
        assert_eq!(effective_language(PEn, De), En);
        assert_eq!(effective_language(PDe, Fr), De);
        assert_eq!(effective_language(PFr, De), Fr);
        assert_eq!(effective_language(PEs, En), Es);
    }

    #[test]
    fn catalogs_have_identical_keys_and_no_empty_values() {
        let en = catalog(Language::En);
        assert!(!en.is_empty(), "en.json must not be empty");
        for language in [Language::En, Language::De, Language::Fr, Language::Es] {
            let other = catalog(language);
            let en_keys: Vec<&String> = en.keys().collect();
            let other_keys: Vec<&String> = other.keys().collect();
            assert_eq!(
                other_keys,
                en_keys,
                "{} catalog keys differ from en.json",
                language.code()
            );
            for (key, value) in &other {
                assert!(
                    !value.trim().is_empty(),
                    "{}: empty value for {key}",
                    language.code()
                );
            }
        }
    }

    #[test]
    fn placeholders_and_fixed_terms_are_preserved() {
        let en = catalog(Language::En);
        for language in [Language::De, Language::Fr, Language::Es] {
            let other = catalog(language);
            for (key, en_value) in &en {
                let value = other.get(key).expect("same key set");
                assert_eq!(
                    placeholders(value),
                    placeholders(en_value),
                    "{}: placeholders differ for {key}",
                    language.code()
                );
                if en_value.contains('…') {
                    assert!(
                        value.contains('…'),
                        "{}: typographic ellipsis missing for {key}",
                        language.code()
                    );
                }
                if en_value.contains('×') {
                    assert!(
                        value.contains('×'),
                        "{}: multiplication sign missing for {key}",
                        language.code()
                    );
                }
            }
            assert_eq!(other.get("app.name").map(String::as_str), Some("e-reader"));
            assert_eq!(
                other.get("reader.copy").map(String::as_str),
                Some(match language {
                    Language::De => "Kopieren",
                    Language::Fr => "Copier",
                    Language::Es => "Copiar",
                    Language::En => "Copy",
                })
            );
            assert_eq!(
                other.get("settings.language.en").map(String::as_str),
                Some("English")
            );
            assert_eq!(
                other.get("settings.language.de").map(String::as_str),
                Some("Deutsch")
            );
            assert_eq!(
                other.get("settings.language.fr").map(String::as_str),
                Some("Français")
            );
            assert_eq!(
                other.get("settings.language.es").map(String::as_str),
                Some("Español")
            );
        }
    }

    #[test]
    fn load_selects_catalog_and_translates() {
        let de = I18n::load(LanguagePref::System, Language::De);
        assert_eq!(de.language(), Language::De);
        assert_eq!(de.tr("header.open"), "Öffnen");
        assert_eq!(de.tr("app.name"), "e-reader");
        assert_eq!(de.tr("reader.copy"), "Kopieren");

        let fr = I18n::load(LanguagePref::Fr, Language::De);
        assert_eq!(fr.language(), Language::Fr);
        assert_eq!(fr.tr("header.open"), "Ouvrir");

        let es = I18n::load(LanguagePref::Es, Language::En);
        assert_eq!(es.language(), Language::Es);
        assert_eq!(es.tr("header.open"), "Abrir");

        let en = I18n::load(LanguagePref::En, Language::De);
        assert_eq!(en.language(), Language::En);
        assert_eq!(en.tr("header.open"), "Open");

        let sys = I18n::load(LanguagePref::System, Language::Fr);
        assert_eq!(sys.language(), Language::Fr);
    }

    #[test]
    fn every_key_in_every_catalog_translates() {
        let en = catalog(Language::En);
        for language in [Language::En, Language::De, Language::Fr, Language::Es] {
            let i18n = I18n::load(
                match language {
                    Language::En => LanguagePref::En,
                    Language::De => LanguagePref::De,
                    Language::Fr => LanguagePref::Fr,
                    Language::Es => LanguagePref::Es,
                },
                Language::En,
            );
            for key in en.keys() {
                let text = i18n.tr(key);
                assert_ne!(&text, key, "{}: key {key} not translated", language.code());
                // All placeholders of the canonical text must survive translation.
                for name in placeholders(&en[key]) {
                    assert!(
                        text.contains(&format!("{{{name}}}")),
                        "{}: placeholder {{{name}}} missing in {key}",
                        language.code()
                    );
                }
            }
        }
    }

    #[test]
    fn missing_key_falls_back_to_english_then_to_key() {
        // Simulate a French catalog without one key; no real key is touched.
        let mut fr: BTreeMap<String, String> = catalog(Language::Fr);
        let removed = fr.remove("start.open_button").expect("fr has the key");
        assert_eq!(removed, "Ouvrir un EPUB");
        let fr_without_key = serde_json::to_string(&fr).unwrap();
        let i18n = I18n::from_catalogs(Language::Fr, &fr_without_key, EN_JSON);
        assert_eq!(i18n.language(), Language::Fr);
        assert_eq!(i18n.tr("start.open_button"), "Open EPUB");
        // Neighbouring keys still come from French.
        assert_eq!(i18n.tr("start.drop_hint"), "ou déposez un fichier EPUB ici");
        // A key missing in both catalogs resolves to the key itself.
        assert_eq!(i18n.tr("no.such.key"), "no.such.key");

        // Empty translations also fall back to English.
        let mut empty_fr = fr.clone();
        empty_fr.insert("header.open".into(), String::new());
        let i18n_empty = I18n::from_catalogs(
            Language::Fr,
            &serde_json::to_string(&empty_fr).unwrap(),
            EN_JSON,
        );
        assert_eq!(i18n_empty.tr("header.open"), "Open");

        // Broken catalog JSON degrades to English instead of panicking.
        let broken = I18n::from_catalogs(Language::De, "{not json", EN_JSON);
        assert_eq!(broken.tr("header.open"), "Open");
    }

    #[test]
    fn tr_args_replaces_placeholders() {
        let de = I18n::load(LanguagePref::De, Language::En);
        let text = de.tr_args("loading.book", &[("name", "Mein Buch.epub")]);
        assert!(text.contains("Mein Buch.epub"), "{text}");
        assert!(!text.contains("{name}"), "{text}");
        assert!(text.ends_with('…'), "{text}");

        let fr = I18n::load(LanguagePref::Fr, Language::En);
        assert_eq!(
            fr.tr_args("settings.font_size_value", &[("value", "20")]),
            "20 pt"
        );
        assert_eq!(
            fr.tr_args("settings.line_height_value", &[("value", "1.50")]),
            "1.50×"
        );
    }

    #[test]
    fn error_translation_includes_parameters() {
        let de = I18n::load(LanguagePref::De, Language::En);
        let missing = ReaderError::missing_chapter("OEBPS/text/ch1.xhtml");
        let text = de.error(&missing);
        assert!(text.contains("OEBPS/text/ch1.xhtml"), "{text}");
        assert!(text.contains("fehlt ein Kapitel"), "{text}");
        assert!(!text.contains("{path}"), "{text}");

        let limit = ReaderError::limit("32 MiB");
        let text = de.error(&limit);
        assert!(text.contains("32 MiB"), "{text}");
        assert!(!text.contains("{limit}"), "{text}");

        let fr = I18n::load(LanguagePref::Fr, Language::En);
        let not_found = ReaderError::file_not_found("C:\\Bücher\\Roman.epub");
        let text = fr.error(&not_found);
        assert!(text.contains("C:\\Bücher\\Roman.epub"), "{text}");
        assert!(text.contains("introuvable"), "{text}");

        let es = I18n::load(LanguagePref::Es, Language::En);
        let io_err = ReaderError::io("Zugriff verweigert");
        let text = es.error(&io_err);
        assert!(text.contains("Zugriff verweigert"), "{text}");
        assert!(text.contains("archivo"), "{text}");

        // Every structured error kind has a real translation in every catalog.
        let all_kinds = [
            ErrorKind::FileNotFound,
            ErrorKind::PermissionDenied,
            ErrorKind::Io,
            ErrorKind::InvalidArchive,
            ErrorKind::NotEpub,
            ErrorKind::MissingContainer,
            ErrorKind::MissingPackage,
            ErrorKind::MissingSpine,
            ErrorKind::MissingChapter,
            ErrorKind::Xml,
            ErrorKind::LimitExceeded,
            ErrorKind::UnsupportedDrm,
            ErrorKind::InvalidImage,
            ErrorKind::SettingsSave,
            ErrorKind::Unknown,
        ];
        for language in [Language::En, Language::De, Language::Fr, Language::Es] {
            let i18n = I18n::load(LanguagePref::System, language);
            for kind in all_kinds {
                let error = ReaderError::new(kind)
                    .with_param("path", "p")
                    .with_param("detail", "d")
                    .with_param("limit", "l");
                let text = i18n.error(&error);
                assert_ne!(text, kind.key(), "{}: {}", language.code(), kind.key());
                assert!(!text.contains('{'), "{}: {}", language.code(), text);
            }
        }
    }
}
