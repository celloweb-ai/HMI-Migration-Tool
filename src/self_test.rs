//! Offline acceptance of the same ingestion, OCR and export paths used by the GUI.
use crate::{branding, export, ingest, model::*, ocr};
use anyhow::{ensure, Context, Result};
use std::{
    fs,
    io::Read,
    path::Path,
    sync::{atomic::AtomicBool, Arc},
};
mod rendering;

pub fn run(directory: &Path) -> Result<()> {
    ensure!(
        !directory.exists(),
        "Escolha uma pasta nova para o autoteste"
    );
    if let Some(parent) = directory.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(directory)?;
    ocr::verify_runtime()?;
    let image_path = directory.join("Demo_Separacao.jpg");
    fs::write(&image_path, include_bytes!("../assets/Demo_Separacao.jpg"))?;
    let mut image_page = ingest::import(&image_path, 0)?
        .into_iter()
        .next()
        .context("Imagem de demonstração sem página")?;
    image_page.selected = true;
    ocr::analyze(&mut image_page)?;
    let tag_rows = export::tags(&image_page);
    for expected in ["PT-201A", "TT-204", "LT-201"] {
        ensure!(
            tag_rows.iter().any(|row| row.tag == expected),
            "Tag de demonstração ausente: {expected}"
        );
    }
    ensure!(
        image_page
            .regions
            .iter()
            .any(|r| r.kind == Kind::Interlock && r.text.trim() == "PSD"),
        "OCR não preservou a semântica do selo PSD na tela de demonstração"
    );
    rendering::verify(directory)?;

    let pdf_path = directory.join("native-text.pdf");
    write_pdf(&pdf_path)?;
    let mut pdf_page = ingest::import(&pdf_path, 1)?
        .into_iter()
        .next()
        .context("PDF sintético sem página")?;
    pdf_page.selected = true;
    let native = ingest::extract_pdf_text_tokens(&pdf_page.source, BoxN::default())?;
    ensure!(!native.is_empty(), "PDFium não extraiu o texto nativo");
    ocr::analyze(&mut pdf_page)?;
    ensure!(
        pdf_page
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Tag && r.text.contains("PT-301A"))
            .count()
            == 1,
        "A tag nativa deve aparecer uma única vez após a fusão com o OCR raster"
    );

    let settings = Settings {
        resolution: crate::model::OutputResolution::FullHd1920x1080,
        ..Settings::default()
    };
    let destination = directory.join("acceptance.zip");
    let pages = vec![image_page.clone(), pdf_page];
    let report = export::export(
        pages.clone(),
        settings.clone(),
        &destination,
        Arc::new(AtomicBool::new(false)),
        |_, _, _| {},
    )?;
    ensure!(
        report.exported == 2 && report.failed == 0,
        "Exportação incompleta"
    );
    let original_zip = fs::read(&destination)?;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&original_zip))?;
    let names = archive
        .file_names()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let png_names: Vec<String> = names
        .iter()
        .filter(|n| n.ends_with(".png"))
        .map(|n| n.to_string())
        .collect();
    ensure!(png_names.len() == 2, "PNG de uma das telas ausente");
    for name in &png_names {
        let mut data = Vec::new();
        archive.by_name(name)?.read_to_end(&mut data)?;
        let decoded = image::load_from_memory(&data)?;
        ensure!(
            (decoded.width(), decoded.height()) == settings.size(),
            "Dimensões PNG incorretas"
        );
        let jpeg_name = format!("{}.jpg", name.trim_end_matches(".png"));
        let mut jpeg = Vec::new();
        archive.by_name(&jpeg_name)?.read_to_end(&mut jpeg)?;
        let decoded = image::load_from_memory(&jpeg)?;
        ensure!(
            (decoded.width(), decoded.height()) == settings.size(),
            "Dimensões JPG incorretas"
        );
    }
    let mut workbook = Vec::new();
    archive.by_name("Tags.xlsx")?.read_to_end(&mut workbook)?;
    let mut excel = zip::ZipArchive::new(std::io::Cursor::new(workbook))?;
    ensure!(
        excel.by_name("xl/worksheets/sheet1.xml")?.size() > 0,
        "Planilha de tags vazia ou inválida"
    );
    ensure!(
        archive.len() == 5,
        "O pacote deve conter PNG e JPG de cada tela e Tags.xlsx"
    );
    ensure!(
        export::export(
            pages.clone(),
            settings.clone(),
            &destination,
            Arc::new(AtomicBool::new(false)),
            |_, _, _| {}
        )
        .is_err(),
        "ZIP existente foi sobrescrito"
    );
    ensure!(
        fs::read(&destination)? == original_zip,
        "ZIP existente foi alterado"
    );

    let region = image_page
        .regions
        .iter_mut()
        .find(|r| r.numeric_value())
        .context("Valor numérico de demonstração ausente")?;
    region.remove = true;
    region.numeric_only = false;
    region.number_bbox = None;
    let blocked = directory.join("blocked.zip");
    ensure!(
        export::export(
            vec![image_page],
            settings.clone(),
            &blocked,
            Arc::new(AtomicBool::new(false)),
            |_, _, _| {}
        )
        .is_err(),
        "Área genérica não bloqueou exportação"
    );
    ensure!(!blocked.exists(), "Exportação bloqueada publicou um ZIP");
    let cancelled = directory.join("cancelled.zip");
    ensure!(
        export::export(
            pages,
            settings,
            &cancelled,
            Arc::new(AtomicBool::new(true)),
            |_, _, _| {}
        )
        .is_err(),
        "Cancelamento não foi respeitado"
    );
    ensure!(!cancelled.exists(), "Cancelamento publicou o ZIP final");
    for entry in fs::read_dir(directory)? {
        let name = entry?.file_name();
        let name = name.to_string_lossy();
        ensure!(
            !(name.starts_with("cancelled.zip") && name.ends_with(".partial")),
            "Cancelamento deixou arquivos parciais"
        );
    }
    fs::write(
        directory.join("self-test.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "app": branding::APP_NAME, "version": env!("CARGO_PKG_VERSION"), "passed": true,
            "checks": ["paddle_runtime", "image_ocr", "native_pdf_text", "pdf_ocr", "native_tag_unique", "batch_export", "png_dimensions", "jpeg_dimensions", "tags_workbook", "complete_bundle", "no_overwrite", "generic_region_block", "cancel_cleanup", "pixel_fidelity", "psd_preservation", "uniform_background_no_halos", "final_coordinates", "geometry_qa_gate"],
            "exported": report.exported, "tags": report.tags
        }))?,
    )?;
    Ok(())
}

fn write_pdf(path: &Path) -> Result<()> {
    let content = "BT /F1 18 Tf 40 120 Td (PT-301A 12.5 barg) Tj ET\n";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 200] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        format!("<< /Length {} >>\nstream\n{content}endstream", content.len()),
    ];
    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.push_str(&format!("{} 0 obj\n{object}\nendobj\n", index + 1));
    }
    let xref = pdf.len();
    pdf.push_str("xref\n0 6\n0000000000 65535 f \n");
    for offset in offsets {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    ));
    fs::write(path, pdf)?;
    Ok(())
}
