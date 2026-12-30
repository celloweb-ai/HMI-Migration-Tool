//! Editable suggestion for the export dialog. Only the path accepted by the
//! native Save As dialog is passed to the exporter.
use crate::localization::tr;
use crate::model::{Page, Source};
use regex::Regex;
use std::{
    collections::HashMap,
    path::Path,
    sync::{LazyLock, Mutex},
};

fn document(path: &Path) -> String {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([0-9]{4}-[0-9]{2}-[0-9]{4}-[a-zA-Z][0-9]{2}-[0-9]{4}-[0-9]{3})(?:[^0-9]|$)")
            .unwrap()
    });
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    if let Some(number) = NUMBER.captures(stem.trim_start()) {
        return number[1].to_ascii_uppercase();
    }
    let mut out = String::new();
    for ch in stem.chars().take(72) {
        if ch.is_alphanumeric() || ch == '-' {
            out.push(ch);
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
    }
    let token = out.trim_matches(['-', '_']);
    if token.is_empty() {
        tr("Documento")
    } else {
        token.to_owned()
    }
}

fn selection<'a>(mut sources: impl Iterator<Item = &'a Source>) -> String {
    let Some(first) = sources.next() else {
        return tr("Lote");
    };
    let mut count = 1;
    let mut same_document = true;
    for source in sources {
        count += 1;
        same_document &= source.path() == first.path();
    }
    if !same_document {
        return format!("{}_{count}-{}", tr("Lote"), tr("telas"));
    }
    let name = document(first.path());
    if count > 1 {
        return format!("{name}_{count}-{}", tr("telas"));
    }
    let index = match first {
        Source::Pdf { page, .. } => usize::from(*page),
        Source::Docx { occurrence, .. } => occurrence.unwrap_or(0),
        Source::Image(_) => 0,
    };
    format!("{name}_p{:04}", index.saturating_add(1))
}

// The destination directory is unknown until the dialog closes. Disambiguate
// suggestions in this process without changing the user's chosen path.
#[derive(Default)]
struct Recent {
    second: String,
    counts: HashMap<String, usize>,
}

impl Recent {
    fn filename(&mut self, selection: &str, stamp: &str) -> String {
        if self.second != stamp {
            self.second = stamp.to_owned();
            self.counts.clear();
        }
        let count = self.counts.entry(selection.to_lowercase()).or_default();
        *count += 1;
        let prefix = format!("HMI_{selection}_{stamp}");
        if *count == 1 {
            format!("{prefix}.zip")
        } else {
            format!("{prefix}_{count:02}.zip")
        }
    }
}

pub(super) fn suggest(pages: &[Page]) -> String {
    static RECENT: LazyLock<Mutex<Recent>> = LazyLock::new(Default::default);
    let selected = selection(pages.iter().filter(|p| p.selected).map(|p| &p.source));
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    let stamp = format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    );
    RECENT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .filename(&selected, &stamp)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pdf(path: &str, page: u16) -> Source {
        Source::Pdf {
            path: path.into(),
            page,
        }
    }

    #[test]
    fn zip_name_uses_physical_page_and_leading_document_number() {
        let mut recent = Recent::default();
        for suffix in ["", " demo displays", "(1)", "RevB"] {
            let file = format!("9000-99-9999-T00-0001-001{suffix}.pdf");
            let selected = selection([pdf(&file, 602)].iter());
            assert_eq!(selected, "9000-99-9999-T00-0001-001_p0603");
        }
        let key = "9000-99-9999-T00-0001-001_p0603";
        assert_eq!(
            recent.filename(key, "20261228-204905"),
            "HMI_9000-99-9999-T00-0001-001_p0603_20261228-204905.zip"
        );
        assert_eq!(
            recent.filename(key, "20261228-204905"),
            "HMI_9000-99-9999-T00-0001-001_p0603_20261228-204905_02.zip"
        );
        assert_eq!(
            recent.filename(key, "20261228-204906"),
            "HMI_9000-99-9999-T00-0001-001_p0603_20261228-204906.zip"
        );
    }

    #[test]
    fn suggested_names_follow_the_dialog_language_without_translating_source_names() {
        use crate::localization::{language, set_language, Language};
        let before = language();
        let sources = [pdf("Lote.pdf", 0), pdf("Lote.pdf", 1), pdf("Other.pdf", 2)];
        for (lang, document_name, batch, screens, project, inventory) in [
            (
                Language::Portuguese,
                "Documento",
                "Lote",
                "telas",
                "Meu_projeto.pivision",
                "inventario.csv",
            ),
            (
                Language::English,
                "Document",
                "Batch",
                "screens",
                "My_project.pivision",
                "inventory.csv",
            ),
        ] {
            set_language(lang);
            assert_eq!(document(Path::new("...pdf")), document_name);
            assert_eq!(selection(sources[..0].iter()), batch);
            assert_eq!(selection(sources[..2].iter()), format!("Lote_2-{screens}"));
            assert_eq!(selection(sources.iter()), format!("{batch}_3-{screens}"));
            assert_eq!(tr("Meu_projeto.pivision"), project);
            assert_eq!(tr("inventario.csv"), inventory);
        }
        set_language(before);
    }

    #[test]
    fn zip_name_distinguishes_batches_by_source_path() {
        let file = "A/9000-99-9999-G18-0007-001 (1).pdf";
        let mut sources = [pdf(file, 0), pdf(file, 9), pdf(file, 25)];
        assert_eq!(
            selection(sources.iter()),
            "9000-99-9999-G18-0007-001_3-telas"
        );
        sources[2] = pdf("B/9000-99-9999-G18-0007-001 (1).pdf", 25);
        assert_eq!(selection(sources.iter()), "Lote_3-telas");
    }

    #[test]
    fn zip_name_sanitizes_the_selected_basename_and_adds_local_time() {
        let image = Source::Image("pasta/Painel  A...01.png".into());
        let mut pages = [
            Page::new(30, "Outro".into(), pdf("Outro.pdf", 0)),
            Page::new(31, "Tela".into(), image),
        ];
        pages[1].selected = true;
        let name = suggest(&pages);
        assert!(
            Regex::new(r"^HMI_Painel_A_01_p0001_[0-9]{8}-[0-9]{6}\.zip$")
                .unwrap()
                .is_match(&name)
        );
        assert_eq!(document(Path::new("...pdf")), "Documento");
    }
}
