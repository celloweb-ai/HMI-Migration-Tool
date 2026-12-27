//! Local-only diagnostics of the actual review pipeline; customer documents stay outside Git.
use crate::{export, ingest, model::*, processing, worker};
use anyhow::{ensure, Context, Result};
use std::{fs, path::Path, sync::Arc};

mod coverage;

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
    let (mut page, settings): (Page, Settings) = if saved {
        let session = crate::session::load_validated_session(source)?;
        let page = session
            .pages
            .into_iter()
            .nth(usize::from(number - 1))
            .context("Página fora do intervalo da sessão")?;
        (page, session.settings)
    } else {
        (
            ingest::import(source, 0)?
                .into_iter()
                .nth(usize::from(number - 1))
                .context("Página fora do intervalo do documento")?,
            Settings::default(),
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
    let preview = worker::render_preview(&page, original.clone(), &settings, false)?;
    let page = preview.analyzed_page.unwrap_or_else(|| Box::new(page));
    ensure!(page.analyzed, "OCR não concluído");
    let source_page = match &page.source {
        Source::Pdf { page, .. } => u32::from(*page) + 1,
        _ => u32::from(number),
    };
    let coverage = coverage::evaluate(&page, source_page, &crop, reference)?;
    drop(crop);
    let mut trace_error = None;
    let (_, fill_report) =
        processing::clean_with_trace(&original, &page, &settings, |stage, img| {
            if let Err(error) = img.save(directory.join(format!("stage-{stage}.png"))) {
                trace_error = Some(error);
            }
        });
    if let Some(error) = trace_error {
        return Err(error.into());
    }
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
    let preserve = Settings {
        remove_values: false,
        ..settings.clone()
    };
    let mut preserved_page = (*page).clone();
    for region in &mut preserved_page.regions {
        if region.kind == Kind::Value {
            region.choose(ReviewChoice::Keep);
        }
    }
    let unchanged = processing::render_reference_with_fill(&original, &preserved_page, &preserve);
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
    let passed = preview.qa_gate.as_ref().is_some_and(|qa| qa.passed)
        && regional.is_empty()
        && (selected == 0 || changed > 0)
        && coverage.all_required_matched != Some(false)
        && coverage.unexpected_removals.is_empty();
    fs::write(
        directory.join("quality.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "app": crate::branding::APP_NAME, "version": env!("CARGO_PKG_VERSION"),
            "pipeline_version": PIPELINE_VERSION, "inspection_passed": passed,
            "source_dimensions": [original.width(), original.height()], "source_crop": page.crop,
            "pdf_render":pdf_details,
            "neutral_fill_trace": fill_report,
            "geometry": preview.geometry, "regional_issues": regional,
            "ocr_timing": crate::ocr::last_timing_report(),
            "ocr_coverage":coverage, "normalization_verified": passed && coverage.full_coverage,
            "source_page":source_page, "preview_dimensions": on.dimensions(),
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
