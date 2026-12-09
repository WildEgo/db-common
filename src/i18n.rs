//! Translatable request text shared by the APIs.
//!
//! Every localized field accepts a plain string, written in the request's own
//! language (its `Accept-Language`), a single keyed object that targets one
//! locale with `i18n_key`, or a list of keyed objects to write several locales
//! atomically.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::locale::SUPPORTED;

/// A translatable text value.
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
#[serde(untagged)]
pub enum LocalizedText {
    Plain(String),
    Keyed(KeyedTranslation),
    Many(Vec<KeyedTranslation>),
}

/// Explicitly targeted translation of one field.
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct KeyedTranslation {
    /// Locale key, one of [`SUPPORTED`].
    pub i18n_key: String,
    pub translation: String,
}

impl LocalizedText {
    /// Resolves every locale to write and its text. A plain value goes to the
    /// request locale; keyed values are validated against the supported
    /// locales, and a list may not repeat a locale.
    pub fn resolve_all(&self, request_locale: &str) -> Result<Vec<(String, &str)>, String> {
        match self {
            LocalizedText::Plain(text) => {
                Ok(vec![(request_locale.to_string(), text.as_str())])
            }
            LocalizedText::Keyed(keyed) => Ok(vec![resolve_one(keyed)?]),
            LocalizedText::Many(items) => {
                if items.is_empty() {
                    return Err("translations must not be empty".to_string());
                }
                let mut seen = HashSet::new();
                let mut resolved = Vec::with_capacity(items.len());
                for keyed in items {
                    let (locale, text) = resolve_one(keyed)?;
                    if !seen.insert(locale.clone()) {
                        return Err(format!("duplicate i18n_key '{locale}'"));
                    }
                    resolved.push((locale, text));
                }
                Ok(resolved)
            }
        }
    }
}

fn resolve_one(keyed: &KeyedTranslation) -> Result<(String, &str), String> {
    let key = keyed.i18n_key.trim().to_ascii_lowercase();
    if !SUPPORTED.contains(&key.as_str()) {
        return Err(format!(
            "unsupported i18n_key '{}'; expected one of: {}",
            keyed.i18n_key,
            SUPPORTED.join(", ")
        ));
    }
    Ok((key, keyed.translation.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_targets_the_request_locale() {
        let value: LocalizedText = serde_json::from_str("\"Supino\"").unwrap();
        let resolved = value.resolve_all("pt").unwrap();
        assert_eq!(resolved, vec![("pt".to_string(), "Supino")]);
    }

    #[test]
    fn keyed_text_targets_its_locale() {
        let value: LocalizedText =
            serde_json::from_str(r#"{"i18n_key": "fr", "translation": "Développé"}"#).unwrap();
        let resolved = value.resolve_all("en").unwrap();
        assert_eq!(resolved, vec![("fr".to_string(), "Développé")]);
    }

    #[test]
    fn a_list_writes_several_locales() {
        let value: LocalizedText = serde_json::from_str(
            r#"[{"i18n_key": "pt", "translation": "Supino"}, {"i18n_key": "es", "translation": "Press"}]"#,
        )
        .unwrap();
        let resolved = value.resolve_all("en").unwrap();
        assert_eq!(
            resolved,
            vec![
                ("pt".to_string(), "Supino"),
                ("es".to_string(), "Press"),
            ]
        );
    }

    #[test]
    fn unknown_and_duplicate_keys_are_rejected() {
        let unknown: LocalizedText =
            serde_json::from_str(r#"{"i18n_key": "de", "translation": "Drücken"}"#).unwrap();
        assert!(unknown.resolve_all("en").is_err());

        let duplicate: LocalizedText = serde_json::from_str(
            r#"[{"i18n_key": "pt", "translation": "A"}, {"i18n_key": "pt", "translation": "B"}]"#,
        )
        .unwrap();
        assert!(duplicate.resolve_all("en").is_err());
    }
}
