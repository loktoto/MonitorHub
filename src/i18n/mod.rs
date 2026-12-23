//! Additional UI localizations beyond English and Traditional/Simplified Chinese.
//!
//! Each language module maps the exact English source strings passed to
//! `Locale::text` (plus page navigation metadata and workspace/kind labels)
//! to localized strings. `Locale::text` falls back to its English argument
//! when a key is not in the table, so untranslated runtime/dynamic strings
//! degrade gracefully to English without ever rendering an empty label.

mod de;
mod es;
mod fr;
mod ja;
mod ko;
mod pt_br;
mod ru;

use crate::settings::Locale;
use std::{collections::HashMap, sync::OnceLock};

fn table_for(locale: Locale) -> Option<&'static [(&'static str, &'static str)]> {
    match locale {
        Locale::Spanish => Some(es::STRINGS),
        Locale::French => Some(fr::STRINGS),
        Locale::German => Some(de::STRINGS),
        Locale::Japanese => Some(ja::STRINGS),
        Locale::Korean => Some(ko::STRINGS),
        Locale::PortugueseBrazil => Some(pt_br::STRINGS),
        Locale::Russian => Some(ru::STRINGS),
        _ => None,
    }
}

fn map() -> &'static HashMap<(Locale, &'static str), &'static str> {
    static MAP: OnceLock<HashMap<(Locale, &'static str), &'static str>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut map = HashMap::new();
        for locale in Locale::ALL {
            if let Some(table) = table_for(locale) {
                for &(key, value) in table {
                    map.insert((locale, key), value);
                }
            }
        }
        map
    })
}

/// Look up `english` in `locale`'s dictionary. `None` means "use the English source string".
pub fn translate(locale: Locale, english: &str) -> Option<&'static str> {
    if english.is_empty() {
        return None;
    }
    map().get(&(locale, english)).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_locale_roundtrips_through_codes_and_names() {
        assert_eq!(Locale::ALL.len(), 10);
        for locale in Locale::ALL {
            assert!(!locale.name().is_empty());
            let code = serde_json::to_string(&locale).unwrap();
            let from_json: Locale = serde_json::from_str(&code).unwrap();
            assert_eq!(from_json, locale);
            let from_code = Locale::from_code(&code.trim_matches('"').to_lowercase()).expect("code must parse");
            assert_eq!(from_code, locale);
        }
    }

    #[test]
    fn every_dictionary_entry_is_nonempty_and_fully_covers_tables() {
        for locale in Locale::ALL {
            let table = table_for(locale);
            match (locale, table) {
                (Locale::English | Locale::TraditionalChinese | Locale::SimplifiedChinese, None) => continue,
                (_, Some(table)) => {
                    assert_eq!(table.len(), 334, "{locale:?} dictionary size");
                    for &(key, value) in table {
                        assert!(!key.is_empty() && !value.trim().is_empty());
                        assert_eq!(translate(locale, key), Some(value));
                    }
                }
                _ => panic!("dictionary mismatch for {locale:?}"),
            }
        }
        // Core navigation labels resolve in every locale (never the empty string bug).
        for locale in Locale::ALL {
            for label in ["Overview", "Thermals & Alerts", "Stress Lab", "Monitoring", "Hardware", "Diagnostics", "Language", "View"] {
                let translated = locale.text(label, "繁", "简");
                assert!(!translated.is_empty(), "empty translation for {label} in {locale:?}");
            }
        }
        assert_eq!(Locale::English.text("View", "檢視", "查看"), "View");
        assert_eq!(Locale::Japanese.text("Language", "言語", "语言"), "言語");
        assert_eq!(Locale::German.text("Start check", "開始檢查", "开始检查"), "Test starten");
        assert_eq!(Locale::French.text("Unknown dynamic key 123", "未知", "未知"), "Unknown dynamic key 123");
    }

    #[test]
    fn new_locales_serialize_with_stable_codes() {
        for (locale, expected) in [
            (Locale::Spanish, "\"es\""),
            (Locale::French, "\"fr\""),
            (Locale::German, "\"de\""),
            (Locale::Japanese, "\"ja\""),
            (Locale::Korean, "\"ko\""),
            (Locale::PortugueseBrazil, "\"pt-BR\""),
            (Locale::Russian, "\"ru\""),
        ] {
            assert_eq!(serde_json::to_string(&locale).unwrap(), expected);
            assert_eq!(serde_json::from_str::<Locale>(expected).unwrap(), locale);
        }
    }
}
