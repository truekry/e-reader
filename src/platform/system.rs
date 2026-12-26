//! System language and theme detection via Windows APIs.

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

use crate::model::{Language, ThemeMode};

/// `LOCALE_NAME_MAX_LENGTH` from the Windows SDK.
const LOCALE_NAME_MAX_LENGTH: usize = 85;

/// Normalize a BCP-47-ish language tag (`de_AT.UTF-8`, `fr-CA`, `es-MX`) to one
/// of the four supported languages. Unknown tags map to English.
pub fn normalize_language_tag(tag: &str) -> Language {
    let primary = tag
        .trim()
        .trim_start_matches('\u{feff}')
        .split(['-', '_', '.', '@'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match primary.as_str() {
        "de" => Language::De,
        "fr" => Language::Fr,
        "es" => Language::Es,
        _ => Language::En,
    }
}

fn wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn locale_name() -> Option<String> {
    let mut buf = [0u16; LOCALE_NAME_MAX_LENGTH];
    // SAFETY: `buf` is valid for writes of `buf.len()` UTF-16 code units.
    let len = unsafe {
        windows_sys::Win32::Globalization::GetUserDefaultLocaleName(
            buf.as_mut_ptr(),
            buf.len() as i32,
        )
    };
    if len <= 0 {
        return None;
    }
    let len = (len as usize).min(buf.len());
    let text = String::from_utf16_lossy(&buf[..len]);
    let text = text.trim_matches(char::from(0)).trim();
    if text.is_empty() {
        None
    } else {
        Some(text.to_owned())
    }
}

fn ui_language() -> Option<Language> {
    // SAFETY: plain Win32 query without pointer arguments.
    let langid = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    // Primary language id is the low 10 bits of a LANGID.
    let primary = langid & 0x03ff;
    Some(match primary {
        0x07 => Language::De, // LANG_GERMAN
        0x0a => Language::Es, // LANG_SPANISH
        0x0c => Language::Fr, // LANG_FRENCH
        _ => Language::En,
    })
}

/// System UI language (English when unknown).
pub fn system_language() -> Language {
    match locale_name() {
        Some(name) => normalize_language_tag(&name),
        None => ui_language().unwrap_or(Language::En),
    }
}

/// Current Windows app colour scheme; `None` if it cannot be determined.
pub fn try_system_theme_mode() -> Option<ThemeMode> {
    let subkey = wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let value = wide_null("AppsUseLightTheme");
    let mut data: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: both strings are null-terminated UTF-16; `data` is a valid
    // writable DWORD buffer of `size` bytes and `size` is initialized.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            std::ptr::from_mut(&mut data).cast(),
            &mut size,
        )
    };
    if status != ERROR_SUCCESS || size != std::mem::size_of::<u32>() as u32 {
        return None;
    }
    Some(theme_mode_from_dword(data))
}

/// DWORD: 0 = dark, anything else (normally 1) = light.
fn theme_mode_from_dword(value: u32) -> ThemeMode {
    if value == 0 {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    }
}

/// Current Windows app colour scheme, falling back to light.
pub fn system_theme_mode() -> ThemeMode {
    try_system_theme_mode().unwrap_or(ThemeMode::Light)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_common_tags() {
        assert_eq!(normalize_language_tag("de"), Language::De);
        assert_eq!(normalize_language_tag("DE"), Language::De);
        assert_eq!(normalize_language_tag("de-DE"), Language::De);
        assert_eq!(normalize_language_tag("de_AT.UTF-8"), Language::De);
        assert_eq!(normalize_language_tag("de_DE.UTF-8@euro"), Language::De);
        assert_eq!(normalize_language_tag("fr-CA"), Language::Fr);
        assert_eq!(normalize_language_tag("fr_FR.UTF-8"), Language::Fr);
        assert_eq!(normalize_language_tag("es-MX"), Language::Es);
        assert_eq!(normalize_language_tag("es_ES@euro"), Language::Es);
        assert_eq!(normalize_language_tag("es-419"), Language::Es);
        assert_eq!(normalize_language_tag("EN-us"), Language::En);
        assert_eq!(normalize_language_tag("en_GB.UTF-8"), Language::En);
    }

    #[test]
    fn unknown_and_empty_tags_map_to_english() {
        assert_eq!(normalize_language_tag(""), Language::En);
        assert_eq!(normalize_language_tag("   "), Language::En);
        assert_eq!(normalize_language_tag("it-IT"), Language::En);
        assert_eq!(normalize_language_tag("nl_NL.UTF-8"), Language::En);
        assert_eq!(normalize_language_tag("jpn"), Language::En);
        assert_eq!(normalize_language_tag("-de"), Language::En);
        assert_eq!(normalize_language_tag("deu"), Language::En);
        assert_eq!(normalize_language_tag("\u{feff}de-DE"), Language::De);
        assert_eq!(normalize_language_tag("  fr-FR  "), Language::Fr);
        assert_eq!(normalize_language_tag("zh-Hans-CN"), Language::En);
    }

    #[test]
    fn registry_dword_maps_to_theme_mode() {
        assert_eq!(theme_mode_from_dword(0), ThemeMode::Dark);
        assert_eq!(theme_mode_from_dword(1), ThemeMode::Light);
        assert_eq!(theme_mode_from_dword(2), ThemeMode::Light);
    }

    #[test]
    fn system_queries_do_not_panic() {
        let lang = system_language();
        assert!(matches!(
            lang,
            Language::En | Language::De | Language::Fr | Language::Es
        ));
        let probe = try_system_theme_mode();
        assert!(matches!(
            probe,
            None | Some(ThemeMode::Light) | Some(ThemeMode::Dark)
        ));
        assert_eq!(system_theme_mode(), probe.unwrap_or(ThemeMode::Light));
    }
}
