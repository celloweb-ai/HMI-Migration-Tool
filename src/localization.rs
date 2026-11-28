use serde::{Deserialize, Serialize};
use std::{cell::Cell, sync::OnceLock};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "pt-BR")]
    Portuguese,
    #[serde(rename = "en-US")]
    English,
}
thread_local! { static LANGUAGE:Cell<Language> = const { Cell::new(Language::Portuguese) }; }
pub fn set_language(language: Language) {
    LANGUAGE.with(|current| current.set(language));
}
pub fn language() -> Language {
    LANGUAGE.with(Cell::get)
}
fn catalog() -> &'static Vec<(String, String)> {
    static CATALOG: OnceLock<Vec<(String, String)>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let map: std::collections::BTreeMap<String, String> =
            serde_json::from_str(include_str!("../assets/i18n-en-US.json"))
                .expect("Embedded translation catalog must be valid");
        // More specific patterns must precede generic error wrappers.
        let mut entries: Vec<_> = map.into_iter().collect();
        entries.sort_by_key(|(pt, _)| std::cmp::Reverse(pt.len()));
        entries
    })
}
pub fn tr(message: impl AsRef<str>) -> String {
    translate(language(), message.as_ref(), 0)
}
fn translate(language: Language, message: &str, depth: usize) -> String {
    for (pt, en) in catalog() {
        if message == pt || message == en {
            return if language == Language::English {
                en.clone()
            } else {
                pt.clone()
            };
        }
    }
    if depth < 4 {
        for (pt, en) in catalog() {
            if !pt.contains("{}") {
                continue;
            }
            for pattern in [pt, en] {
                if let Some(values) = capture(pattern, message) {
                    let target = if language == Language::English {
                        en
                    } else {
                        pt
                    };
                    let mut parts = target.split("{}");
                    let mut translated = parts.next().unwrap_or_default().to_owned();
                    for (value, part) in values.into_iter().zip(parts) {
                        translated.push_str(&translate(language, value, depth + 1));
                        translated.push_str(part);
                    }
                    return translated;
                }
            }
        }
    }
    if depth < 4 {
        if message.contains('\n') {
            return message
                .split('\n')
                .map(|line| translate(language, line, depth + 1))
                .collect::<Vec<_>>()
                .join("\n");
        }
        if let Some((prefix, detail)) = message.split_once(": ") {
            return format!(
                "{}: {}",
                translate(language, prefix, depth + 1),
                translate(language, detail, depth + 1)
            );
        }
    }
    // OS/library details remain as returned; application text around them is translated.
    message.to_owned()
}
fn capture<'a>(pattern: &str, message: &'a str) -> Option<Vec<&'a str>> {
    let parts: Vec<_> = pattern.split("{}").collect();
    if parts.len() < 2 {
        return None;
    }
    let mut rest = message.strip_prefix(parts[0])?;
    let mut values = Vec::new();
    for (i, part) in parts.iter().enumerate().skip(1) {
        if i == parts.len() - 1 {
            let value = rest.strip_suffix(part)?;
            values.push(value);
            return Some(values);
        }
        if part.is_empty() {
            return None;
        }
        let end = rest.find(part)?;
        values.push(&rest[..end]);
        rest = &rest[end + part.len()..];
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_preserves_placeholders_and_has_both_languages() {
        assert!(catalog().len() > 150);
        for (pt, en) in catalog() {
            assert!(!pt.trim().is_empty() && !en.trim().is_empty());
            assert_eq!(pt.matches("{}").count(), en.matches("{}").count(), "{pt}");
        }
    }
    #[test]
    fn language_switch_translates_dynamic_notices_without_altering_file_names() {
        let message = "Miniaturas de Relatório_Operação.pdf: Arquivo de origem não encontrado";
        let english = translate(Language::English, message, 0);
        assert!(english.contains("Thumbnails for Relatório_Operação.pdf"));
        assert!(english.contains("Source file not found"));
        assert_eq!(translate(Language::Portuguese, &english, 0), message);
        assert_eq!(
            translate(Language::English, "123.PT-201A", 0),
            "123.PT-201A"
        );
        assert_eq!(
            translate(Language::English, "Tela 4 de 10", 0),
            "Screen 4 of 10"
        );
    }
}
