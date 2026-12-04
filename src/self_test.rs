//! Offline acceptance of the same ingestion, OCR and export paths used by the GUI.
use crate::{branding, export, ingest, model::*, ocr};
use anyhow::{ensure, Context, Result};
use std::{
    fs,
    io::Read,
    path::Path,
    sync::{atomic::AtomicBool, Arc},
};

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

    let settings = Settings {
        resolution: 0,
        super_res: SuperResMode::Off,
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
        .into_iter()
        .filter(|n| n.ends_with(".png"))
        .map(|n| n.into_owned())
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
    }
    let mut manifest = String::new();
    archive
        .by_name("manifest.json")?
        .read_to_string(&mut manifest)?;
    let manifest: serde_json::Value = serde_json::from_str(&manifest)?;
    ensure!(
        manifest["app"] == branding::APP_NAME,
        "Nome do app incorreto no manifesto"
    );
    ensure!(
        manifest["version"] == env!("CARGO_PKG_VERSION"),
        "Versão incorreta no manifesto"
    );
    ensure!(
        archive.by_name("tags/Lista_Tags_Original.xlsx").is_ok(),
        "Inventário XLSX ausente"
    );
    ensure!(
        archive.by_name("tags/Lista_Tags_Original.txt").is_ok(),
        "Inventário TXT ausente"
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
    let mut cancelled_partial = cancelled.as_os_str().to_os_string();
    cancelled_partial.push(".partial");
    ensure!(
        !cancelled.exists() && !Path::new(&cancelled_partial).exists(),
        "Cancelamento deixou arquivos parciais"
    );
    fs::write(
        directory.join("self-test.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "app": branding::APP_NAME, "version": env!("CARGO_PKG_VERSION"), "passed": true,
            "checks": ["paddle_runtime", "ocrs_runtime", "image_ocr", "native_pdf_text", "pdf_ocr", "batch_export", "png_dimensions", "xlsx_txt", "manifest_identity", "no_overwrite", "generic_region_block", "cancel_cleanup"],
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
