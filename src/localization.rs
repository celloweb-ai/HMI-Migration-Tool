use serde::{Deserialize, Serialize};
use std::{cell::Cell, collections::HashMap, sync::OnceLock};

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

struct PatternEntry {
    parts: Vec<String>,
    target: String,
}

struct Catalog {
    #[cfg(test)]
    entries: Vec<(String, String)>,
    pt_to_en: HashMap<String, String>,
    en_to_pt: HashMap<String, String>,
    pt_patterns: Vec<PatternEntry>,
    en_patterns: Vec<PatternEntry>,
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let map: std::collections::BTreeMap<String, String> =
            serde_json::from_str(include_str!("../assets/i18n-en-US.json"))
                .expect("Embedded translation catalog must be valid");
        let mut pt_to_en = HashMap::with_capacity(map.len());
        let mut en_to_pt = HashMap::with_capacity(map.len());
        let mut pt_patterns: Vec<(usize, PatternEntry)> = Vec::new();
        let mut en_patterns: Vec<(usize, PatternEntry)> = Vec::new();
        #[cfg(test)]
        let mut entries = Vec::with_capacity(map.len());
        for (pt, en) in map {
            if pt.contains("{}") {
                let pt_parts: Vec<String> = pt.split("{}").map(str::to_owned).collect();
                let pt_score: usize = pt_parts.iter().map(String::len).sum();
                let en_parts: Vec<String> = en.split("{}").map(str::to_owned).collect();
                let en_score: usize = en_parts.iter().map(String::len).sum();
                pt_patterns.push((
                    pt_score * 1024 + pt.len(),
                    PatternEntry {
                        parts: pt_parts,
                        target: en.clone(),
                    },
                ));
                en_patterns.push((
                    en_score * 1024 + en.len(),
                    PatternEntry {
                        parts: en_parts,
                        target: pt.clone(),
                    },
                ));
            }
            en_to_pt.entry(en.clone()).or_insert_with(|| pt.clone());
            pt_to_en.insert(pt.clone(), en.clone());
            #[cfg(test)]
            entries.push((pt, en));
        }
        // More specific patterns must precede generic error wrappers.
        pt_patterns.sort_by_key(|a| std::cmp::Reverse(a.0));
        en_patterns.sort_by_key(|a| std::cmp::Reverse(a.0));
        Catalog {
            #[cfg(test)]
            entries,
            pt_to_en,
            en_to_pt,
            pt_patterns: pt_patterns.into_iter().map(|(_, p)| p).collect(),
            en_patterns: en_patterns.into_iter().map(|(_, p)| p).collect(),
        }
    })
}
pub fn tr(message: impl AsRef<str>) -> String {
    translate(language(), message.as_ref(), 0)
}
fn translate(language: Language, message: &str, depth: usize) -> String {
    let cat = catalog();
    match language {
        Language::English => {
            if let Some(en) = cat.pt_to_en.get(message) {
                return en.clone();
            }
            if cat.en_to_pt.contains_key(message) {
                return message.to_owned();
            }
        }
        Language::Portuguese => {
            if let Some(pt) = cat.en_to_pt.get(message) {
                return pt.clone();
            }
            if cat.pt_to_en.contains_key(message) {
                return message.to_owned();
            }
        }
    }
    if depth < 4 {
        // A QA reason can itself be a template ending in {}. Split before a
        // greedy capture swallows the following reasons. Exact catalog entries
        // (including prose such as "LOCAL | REMOTE") already matched above.
        if message.contains(" | ") {
            return message
                .split(" | ")
                .map(|reason| translate(language, reason, depth + 1))
                .collect::<Vec<_>>()
                .join(" | ");
        }
        let (primary, secondary) = match language {
            Language::English => (&cat.pt_patterns, &cat.en_patterns),
            Language::Portuguese => (&cat.en_patterns, &cat.pt_patterns),
        };
        for (patterns, already_target) in [(primary, false), (secondary, true)] {
            for pat in patterns {
                if let Some(values) = capture(&pat.parts, message) {
                    if already_target {
                        // Already in target language, just translate embedded arguments if needed.
                        let mut out = pat.parts[0].clone();
                        for (value, part) in values.into_iter().zip(&pat.parts[1..]) {
                            out.push_str(&translate(language, value, depth + 1));
                            out.push_str(part);
                        }
                        return out;
                    }
                    let mut parts = pat.target.split("{}");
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
fn capture<'a>(parts: &[String], message: &'a str) -> Option<Vec<&'a str>> {
    if parts.len() < 2 {
        return None;
    }
    let mut rest = message.strip_prefix(parts[0].as_str())?;
    let mut values = Vec::with_capacity(parts.len() - 1);
    for (i, part) in parts.iter().enumerate().skip(1) {
        if i == parts.len() - 1 {
            let value = rest.strip_suffix(part.as_str())?;
            values.push(value);
            return Some(values);
        }
        if part.is_empty() {
            return None;
        }
        let end = rest.find(part.as_str())?;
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
        assert!(catalog().entries.len() > 150);
        for (pt, en) in &catalog().entries {
            assert!(!pt.trim().is_empty() && !en.trim().is_empty());
            assert_eq!(pt.matches("{}").count(), en.matches("{}").count(), "{pt}");
        }
    }
    fn check_both_languages(source: &str, english: &str) {
        assert_eq!(translate(Language::English, source, 0), english);
        assert_eq!(translate(Language::Portuguese, english, 0), source);
    }

    #[test]
    fn qa_summaries_translate_each_reason_and_keep_the_document_label() {
        check_both_languages(
            "QA · Relatório.pdf · Pág. 12 · A leitura numérica permaneceu na imagem final | O estado permaneceu na imagem final | A unidade perdeu traços na imagem final | A unidade desapareceu da imagem final | Limite de busca de sobreposições atingido",
            "QA · Relatório.pdf · Page 12 · The numeric reading remains in the final image | The status remains in the final image | The unit lost strokes in the final image | The unit is missing from the final image | Overlap search limit reached",
        );
        check_both_languages(
            "QA · Painel.docx · Fig. 3 · Preenchimentos: Máscara de preenchimentos incompatível | Ocorrências aguardando confirmação: 2",
            "QA · Painel.docx · Fig. 3 · Fills: Incompatible fill mask | Occurrences awaiting confirmation: 2",
        );
        check_both_languages(
            "QA · test.png · pixels magenta residuais: 8 | pixels ciano residuais: 4",
            "QA · test.png · residual magenta pixels: 8 | residual cyan pixels: 4",
        );
        check_both_languages(
            "Pixels residuais · vermelho 1 · amarelo 2 · ciano 3 · magenta 4",
            "Residual pixels · red 1 · yellow 2 · cyan 3 · magenta 4",
        );
    }

    #[test]
    fn fill_messages_keep_bounds_counts_and_dynamic_limits() {
        for (pt, en) in [
            ("Preenchimento fora do limite.", "Fill exceeds the limit."),
            (
                "Preenchimento fora do limite em (7, 8), 120 × 60 px. Revise os componentes localizados (2/3).",
                "Fill exceeds the limit at (7, 8), 120 × 60 px. Review the detected components (2/3).",
            ),
            ("Geometria de preenchimentos incompatível", "Incompatible fill geometry"),
            ("Máscara de preenchimentos incompatível", "Incompatible fill mask"),
            (
                "A imagem excede o limite de propostas de preenchimento (500) em [1, 2, 3, 4]. Revise uma área menor",
                "The image exceeds the fill proposal limit (500) at [1, 2, 3, 4]. Review a smaller area",
            ),
            ("Saída de preenchimentos inválida", "Invalid fill output"),
            (
                "A imagem excede o limite de regiões de preenchimento aprovadas (100) em [2, 4, 6, 8]. Revise uma área menor",
                "The image exceeds the approved fill region limit (100) at [2, 4, 6, 8]. Review a smaller area",
            ),
            ("O plano de preenchimentos excede o limite de memória", "The fill plan exceeds the memory limit"),
        ] {
            check_both_languages(pt, en);
        }
    }

    #[test]
    fn save_suggestions_and_runtime_errors_are_localized() {
        for (pt, en) in [
            ("Documento", "Document"),
            ("Lote", "Batch"),
            ("telas", "screens"),
            ("Meu_projeto.pivision", "My_project.pivision"),
            ("inventario.csv", "inventory.csv"),
            (
                "Membro DOCX excede o limite de 32 MiB: word/document.xml",
                "DOCX entry exceeds the 32 MiB limit: word/document.xml",
            ),
            (
                "Falha de integridade na biblioteca de OCR onnxruntime.dll",
                "Integrity check failed for OCR library onnxruntime.dll",
            ),
        ] {
            check_both_languages(pt, en);
        }
    }

    #[test]
    fn review_location_and_file_names_survive_language_switches() {
        for (source, english) in [
            (
                "pixels vermelhos residuais: 13 · Ponto 1/3",
                "residual red pixels: 13 · Point 1/3",
            ),
            ("Revisão-01.pdf · Pág. 276", "Revisão-01.pdf · Page 276"),
            ("PNG sem perdas + JPG + Excel", "Lossless PNG + JPG + Excel"),
        ] {
            assert_eq!(translate(Language::English, source, 0), english);
            assert_eq!(translate(Language::Portuguese, english, 0), source);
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
        assert_eq!(tr("Botão do meio"), "Botão do meio");
        assert_eq!(
            translate(Language::English, "Botão do meio", 0),
            "Middle button"
        );
        assert_eq!(
            translate(Language::English, "manifest.json + LEIA-ME.txt", 0),
            "manifest.json + README.txt"
        );
    }
}
