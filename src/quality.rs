//! Local-only diagnostics of the actual review pipeline; customer documents stay outside Git.
use crate::{export, ingest, model::*, processing, worker};
use anyhow::{ensure, Context, Result};
use std::{fs, path::Path};

pub fn inspect(source: &Path, number: u16, directory: &Path) -> Result<()> {
    ensure!(
        !directory.exists(),
        "Escolha uma pasta nova para a inspeção"
    );
    fs::create_dir_all(directory)?;
    let saved = source.extension().is_some_and(|e| e == "pivision");
    let (mut page, settings): (Page, Settings) = if saved {
        let session: serde_json::Value = serde_json::from_slice(&fs::read(source)?)?;
        let page = session["pages"]
            .as_array()
            .and_then(|p| p.get(usize::from(number - 1)))
            .context("Página fora do intervalo da sessão")?;
        (
            serde_json::from_value(page.clone())?,
            serde_json::from_value(session["settings"].clone())?,
        )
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
    let original = ingest::load(&page.source, 4096)?;
    if !saved {
        let crop = ingest::largest_pdf_image_crop(&page.source)?
            .unwrap_or_else(|| processing::auto_crop(&original));
        page.set_crop(crop);
    }
    processing::crop(&original, page.crop).save(directory.join("original-crop.png"))?;
    let preview = worker::render_preview(&page, original.clone(), &settings, false)?;
    let page = preview.analyzed_page.unwrap_or_else(|| Box::new(page));
    ensure!(page.analyzed, "OCR não concluído");
    let mut trace_error = None;
    processing::clean_with_trace(&original, &page, &settings, |stage, img| {
        if let Err(error) = img.save(directory.join(format!("stage-{stage}.png"))) {
            trace_error = Some(error);
        }
    });
    if let Some(error) = trace_error {
        return Err(error.into());
    }
    preview.normalized.save(directory.join("normalized.png"))?;
    if let Some(before) = &preview.comparison_original {
        ensure!(
            before.width() == preview.normalized.width()
                && before.height() == preview.normalized.height(),
            "Camadas de comparação desalinhadas"
        );
        before.save(directory.join("comparison-original.png"))?;
    }
    let preserve = Settings {
        remove_values: false,
        ..settings.clone()
    };
    let unchanged = worker::render_preview(&page, original, &preserve, false)?;
    unchanged
        .normalized
        .save(directory.join("values-preserved.png"))?;
    let on = preview.normalized.to_rgb8();
    let off = unchanged.normalized.to_rgb8();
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
        .filter(|r| r.authorized_for_removal())
        .count();
    fs::write(
        directory.join("review-session.pivision"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "version": PIPELINE_VERSION, "pages": [page], "settings": settings
        }))?,
    )?;
    fs::write(
        directory.join("quality.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "app": crate::branding::APP_NAME, "version": env!("CARGO_PKG_VERSION"),
            "source_page": match &page.source { Source::Pdf { page, .. } => u32::from(*page) + 1, _ => u32::from(number) }, "preview_dimensions": on.dimensions(),
            "tags": export::tags(&page).len(), "numeric_candidates": values,
            "selected_numeric_values": selected, "pixels_changed_by_value_control": changed,
            "warnings": page.warnings, "regions": page.regions, "qa_gate": preview.qa_gate
        }))?,
    )?;
    ensure!(
        selected == 0 || changed > 0,
        "O controle de remoção não alterou nenhum pixel"
    );
    Ok(())
}
