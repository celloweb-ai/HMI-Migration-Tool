//! Local-only diagnostics of the actual review pipeline; customer documents stay outside Git.
use crate::{export, ingest, model::*, processing, worker};
use anyhow::{ensure, Context, Result};
use std::{fs, path::Path, sync::Arc};

mod coverage;

#[derive(Default)]
struct StageWriter {
    encoded: std::collections::HashMap<([u8; 32], u32, u32), Vec<u8>>,
    encoded_bytes: usize,
    encodings: usize,
    writes: usize,
    elapsed: std::time::Duration,
}
impl StageWriter {
    fn save(&mut self, path: &Path, img: &image::RgbImage) -> Result<()> {
        use sha2::{Digest, Sha256};
        use std::collections::hash_map::Entry;
        let start = std::time::Instant::now();
        let key = (
            Sha256::digest(img.as_raw()).into(),
            img.width(),
            img.height(),
        );
        match self.encoded.entry(key) {
            Entry::Occupied(entry) => fs::write(path, entry.get())?,
            Entry::Vacant(entry) => {
                let mut out = std::io::Cursor::new(Vec::new());
                img.write_to(&mut out, image::ImageFormat::Png)?;
                let bytes = out.into_inner();
                fs::write(path, &bytes)?;
                self.encodings += 1;
                if self.encoded_bytes + bytes.capacity() <= 32 * 1024 * 1024 {
                    self.encoded_bytes += bytes.capacity();
                    entry.insert(bytes);
                }
            }
        }
        self.writes += 1;
        self.elapsed += start.elapsed();
        Ok(())
    }
}

// Resolve approval against the complete batch before the inspected page
// is renumbered. A stale session or an unselected page must be prepared anew.
fn approved_selection(session: &crate::session::Session, index: usize) -> bool {
    let Some(expected) = session
        .workflow
        .as_ref()
        .filter(|w| w.step == 3)
        .and_then(|w| w.approval.as_deref())
    else {
        return false;
    };
    if session.version != crate::versions::SESSION_SCHEMA
        || !session.pages.get(index).is_some_and(|p| p.selected)
    {
        return false;
    }
    let pages = selected_pages(&session.pages);
    export::review_configuration(&pages, &session.settings) == expected
        && pages.iter().all(|p| !p.needs_ocr() && p.crop_confirmed())
        && export::validate_for_export(&pages, &session.settings).is_empty()
}

pub fn inspect(
    source: &Path,
    number: u16,
    directory: &Path,
    reference: Option<&Path>,
) -> Result<()> {
    ensure!(
        number >= 1,
        "O número da página deve ser maior ou igual a 1"
    );
    ensure!(
        !directory.exists(),
        "Escolha uma pasta nova para a inspeção"
    );
    if let Some(parent) = directory.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(directory)?;
    let saved = source
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pivision"));
    let (mut page, settings, approved) = if saved {
        let session = crate::session::load_validated_session(source)?;
        let approved = approved_selection(&session, usize::from(number - 1));
        let page = session
            .pages
            .into_iter()
            .nth(usize::from(number - 1))
            .context("Página fora do intervalo da sessão")?;
        (page, session.settings, approved)
    } else {
        (
            ingest::import(source, 0)?
                .into_iter()
                .nth(usize::from(number - 1))
                .context("Página fora do intervalo do documento")?,
            Settings::default(),
            false,
        )
    };
    page.id = 0;
    page.selected = true;
    let original = Arc::new(ingest::load_native(&page.source)?);
    if !saved {
        let crop = worker::compute_auto_crop(&page.source, &original);
        page.set_crop(crop);
    }
    let crop = processing::crop(&original, page.crop).into_rgb8();
    crop.save(directory.join("original-crop.png"))?;
    let version = page.source.version()?;
    let preparation = std::time::Instant::now();
    if approved {
        ensure!(
            Some(version) == page.analysis_source_version,
            "O arquivo de origem mudou. Refaça a revisão."
        );
    } else {
        page = worker::prepare_preview_page(page, &original)?.0;
    }
    let preparation_ms = preparation.elapsed().as_millis();
    let mut trace = StageWriter::default();
    let mut trace_result = Ok(());
    let render = std::time::Instant::now();
    let (preview, fill_report) = worker::preview_with_diagnostics(
        page,
        original.clone(),
        &settings,
        Some(version),
        true,
        Some(&mut |stage, img| {
            if trace_result.is_ok() {
                trace_result = trace.save(&directory.join(format!("stage-{stage}.png")), img);
            }
        }),
    )?;
    trace_result?;
    let render_ms = render.elapsed().saturating_sub(trace.elapsed).as_millis();
    let stage_encodings = trace.encodings;
    trace.encoded.clear();
    let page = preview
        .analyzed_page
        .context("Inventário operacional ausente")?;
    ensure!(page.analyzed, "OCR não concluído");
    let source_page = match &page.source {
        Source::Pdf { page, .. } => u32::from(*page) + 1,
        _ => u32::from(number),
    };
    let actions = processing::AppliedActions::new(
        &page,
        &settings,
        preview.qa_gate.as_ref().context("QA da imagem ausente")?,
        preview
            .geometry
            .as_ref()
            .context("Geometria da imagem ausente")?,
    );
    let coverage = coverage::evaluate(&page, source_page, &crop, reference, &actions)?;
    drop(crop);
    let normalized = preview
        .normalized
        .as_ref()
        .context("Prévia normalizada ausente")?;
    normalized.save(directory.join("normalized.png"))?;
    if let Some(before) = &preview.comparison_original {
        ensure!(
            before.width() == normalized.width() && before.height() == normalized.height(),
            "Camadas de comparação desalinhadas"
        );
        before.save(directory.join("comparison-original.png"))?;
    }
    let reference_start = std::time::Instant::now();
    let unchanged = processing::render_reference_with_fill(&original, &page, &settings);
    let reference_ms = reference_start.elapsed().as_millis();
    let preserved = unchanged.image;
    preserved.save(directory.join("values-preserved.png"))?;
    let on = normalized.to_rgb8();
    let off = preserved;
    ensure!(
        on.dimensions() == off.dimensions(),
        "A opção numérica alterou as dimensões da tela"
    );
    let changed = on
        .pixels()
        .zip(off.pixels())
        .filter(|(a, b)| a != b)
        .count();
    let values = page.regions.iter().filter(|r| r.numeric_value()).count();
    let selected = page
        .regions
        .iter()
        .filter(|r| {
            r.authorized_for_removal()
                && processing::removal_action(r, &page, &settings) == "remove_value"
        })
        .count();
    crate::session::write_session_file(
        &directory.join("review-session.pivision"),
        std::slice::from_ref(page.as_ref()),
        &settings,
    )?;
    let pdf_details =
        match ingest::pdf_render_details(&page.source, (original.width(), original.height())) {
            Ok(details) => details,
            Err(error) => Some(serde_json::json!({"error": error.to_string()})),
        };
    let regional: Vec<_> = worker::regional_issues(&page, &settings)
        .into_iter()
        .map(|issue| {
            let uid = issue
                .region
                .and_then(|i| page.regions.get(i))
                .map(|r| r.uid);
            serde_json::json!({"region_uid": uid, "reason": issue.message})
        })
        .collect();
    let passed = preview
        .qa_gate
        .as_ref()
        .is_some_and(|qa| qa.passed && qa.check_integrity().is_ok())
        && regional.is_empty()
        && (selected == 0 || changed > 0)
        && coverage.all_required_matched != Some(false)
        && coverage.unexpected_removals.is_empty();
    fs::write(
        directory.join("quality.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "app": crate::branding::APP_NAME, "version": env!("CARGO_PKG_VERSION"),
            "pipeline_version": crate::versions::RENDER_PIPELINE, "inspection_passed": passed,
            "render_source_sha256": env!("HMI_RENDER_SOURCE_SHA256"),
            "session_schema": crate::versions::SESSION_SCHEMA,
            "page_analysis_version": crate::versions::PAGE_ANALYSIS,
            "source_dimensions": [original.width(), original.height()], "source_crop": page.crop,
            "pdf_render":pdf_details,
            "neutral_fill_trace": fill_report,
            "inspection_timing": {"preparation_ms": preparation_ms, "render_and_qa_ms":render_ms,
                "reference_render_ms":reference_ms, "stage_output_ms":trace.elapsed.as_millis(),
                "stage_files":trace.writes, "stage_encodings":stage_encodings},
            "geometry": preview.geometry, "regional_issues": regional,
            "ocr_timing": crate::ocr::last_timing_report(),
            "applied_actions":actions, "ocr_coverage":coverage,
            "normalization_verified": coverage.verified(passed),
            "source_page":source_page, "preview_dimensions": on.dimensions(),
            "display_stem": export::display_stem(&page, 0),
            "tags": export::tags(&page).len(), "numeric_candidates": values,
            "selected_numeric_values": selected, "pixels_changed_by_value_control": changed,
            "warnings": page.warnings, "regions": page.regions, "qa_gate": preview.qa_gate,
            "filters_applied":preview.filters_applied,
        }))?,
    )?;
    ensure!(coverage.all_required_matched != Some(false) && coverage.unexpected_removals.is_empty(),
        "Cobertura OCR insuficiente ou retiradas inesperadas. Confira ocr_coverage em quality.json.");
    ensure!(
        selected == 0 || changed > 0,
        "O controle de remoção não alterou nenhum pixel"
    );
    let qa = preview
        .qa_gate
        .as_ref()
        .context("QA da conversão ausente")?;
    qa.check_integrity()?;
    ensure!(
        qa.passed,
        "QA da conversão reprovado: {}",
        qa.reasons.join("; ")
    );
    ensure!(
        regional.is_empty(),
        "Regiões com revisão pendente: {}",
        regional.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_stage_encodes_once_and_keeps_independent_evidence_files() {
        let folder = crate::preferences::unique_temp_path(&std::env::temp_dir().join("qa-stages"));
        fs::create_dir(&folder).unwrap();
        let mut writer = StageWriter::default();
        let image = image::RgbImage::new(32, 18);
        let one = folder.join("one.png");
        let two = folder.join("two.png");
        writer.save(&one, &image).unwrap();
        writer.save(&two, &image).unwrap();
        assert_eq!(writer.encodings, 1);
        assert_eq!(fs::read(&one).unwrap(), fs::read(&two).unwrap());
        writer.save(&one, &image::RgbImage::new(18, 32)).unwrap();
        assert_eq!(writer.encodings, 2);
        assert_eq!(image::open(two).unwrap().into_rgb8(), image);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn integrity_losses_block_even_when_an_advisory_is_present() {
        use crate::experion_theme::{OccurrenceCheck, OccurrenceResult};
        let mut qa = crate::experion_theme::run_qa_gate(&image::RgbImage::new(96, 64), (96, 64), 0);
        qa.passed = false;
        qa.reasons.push("Aviso".to_owned());
        qa.check_integrity().unwrap();
        qa.damaged_static_edge_pixels = 1;
        assert!(qa.check_integrity().is_err());
        qa.damaged_static_edge_pixels = 0;
        qa.damaged_protected_pixels = 1;
        assert!(qa.check_integrity().is_err());
        qa.damaged_protected_pixels = 0;
        qa.occurrences.push(OccurrenceCheck {
            region_uid: 1,
            kind: Kind::Unit,
            result: OccurrenceResult::LostUnit,
            evidence: None,
            source_ink: 48,
            retained_ink: 30,
            overlapping_labels: vec![],
        });
        assert!(qa.check_integrity().is_err());
        qa.occurrences[0].retained_ink = 0;
        assert!(qa.check_integrity().is_err());
        qa.occurrences[0].result = OccurrenceResult::Inconclusive;
        qa.check_integrity().unwrap();
    }

    #[test]
    fn inspection_reuses_only_approved_members_of_the_unchanged_batch() {
        let path =
            crate::preferences::unique_temp_path(&std::env::temp_dir().join("inspect-input"));
        crate::preferences::write_new(&path, b"first").unwrap();
        let mut page = Page::new(1, "Display".into(), Source::Image(path.clone()));
        page.analyzed = true;
        page.selected = true;
        page.analysis_source_version = page.source.version().ok();
        page.analysis_recognition = Some(crate::ocr::fresh_recognition_identity());
        assert!(page.confirm_crop());
        let mut other = page.clone();
        other.id = 0;
        other.selected = false;
        let settings = Settings::default();
        let approval = Some(export::review_configuration(
            std::slice::from_ref(&page),
            &settings,
        ));
        let session = crate::session::Session {
            pages: vec![other, page],
            settings,
            version: crate::versions::SESSION_SCHEMA,
            workflow: Some(crate::session::Workflow {
                step: 3,
                reached: 3,
                approval,
            }),
            session_path: None,
        };
        assert!(!approved_selection(&session, 0));
        assert!(approved_selection(&session, 1));
        fs::write(&path, b"second").unwrap();
        assert!(!approved_selection(&session, 1));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn inspect_rejects_zero_page_and_invalid_pivision_session() {
        let base = std::env::temp_dir().join(format!("hmi_quality_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let fake_img = base.join("dummy.png");
        fs::write(&fake_img, b"").unwrap();
        let out0 = base.join("out0");
        assert!(inspect(&fake_img, 0, &out0, None).is_err());

        let bad_session = base.join("bad.PIVISION");
        fs::write(
            &bad_session,
            serde_json::to_vec(&serde_json::json!({
                "version": 1,
                "pages": [{
                    "id": 0,
                    "label": "bad",
                    "source": { "kind": "image", "path": fake_img },
                    "selected": true,
                    "analyzed": false,
                    "pipeline_version": 1,
                    "crop": { "x": -0.5, "y": 0.0, "w": 2.0, "h": 1.0 },
                    "angle": 0.0,
                    "regions": [],
                    "warnings": []
                }],
                "settings": Settings::default()
            }))
            .unwrap(),
        )
        .unwrap();
        let out1 = base.join("out1");
        assert!(inspect(&bad_session, 1, &out1, None).is_err());
        let _ = fs::remove_dir_all(&base);
    }
}
