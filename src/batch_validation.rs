//! Exercise the same import queue, selected-page collection and export worker as the GUI.
use crate::{
    export::ExportReport,
    ingest,
    model::*,
    worker::{self, Message, Task},
};
use anyhow::{ensure, Result};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    sync::{atomic::AtomicBool, mpsc::Receiver, Arc},
    time::Duration,
};

pub fn run(dir: &Path) -> Result<()> {
    use pdfium_render::prelude::*;
    let pdf = dir.join("Three_Pages.pdf");
    let mut document = ingest::pdfium()?.create_new_pdf()?;
    for _ in 0..3 {
        document
            .pages_mut()
            .create_page_at_end(PdfPagePaperSize::a4())?;
    }
    document.save_to_file(&pdf)?;
    drop(document);
    let jpg = dir.join("Display_A.jpg");
    std::fs::write(&jpg, include_bytes!("../assets/Demo_Separacao.jpg"))?;
    let png = dir.join("Display_B.png");
    image::load_from_memory(include_bytes!("../assets/Demo_Separacao.jpg"))?.save(&png)?;
    let docx = dir.join("Two_Images.docx");
    let mut zip = zip::ZipWriter::new(File::create(&docx)?);
    let options = zip::write::SimpleFileOptions::default();
    for(name,data)in [
        ("word/document.xml",br#"<w:document xmlns:w="w" xmlns:a="a" xmlns:r="r"><w:body><a:blip r:embed="rId1"/><a:blip r:embed="rId2"/></w:body></w:document>"#.as_slice()),
        ("word/_rels/document.xml.rels",br#"<Relationships><Relationship Id="rId1" Target="media/image1.jpg"/><Relationship Id="rId2" Target="media/image2.jpg"/></Relationships>"#.as_slice()),
        ("word/media/image1.jpg",include_bytes!("../assets/Demo_Separacao.jpg").as_slice()),
        ("word/media/image2.jpg",include_bytes!("../assets/Demo_Separacao.jpg").as_slice())
    ] {zip.start_file(name,options)?;zip.write_all(data)?;}
    zip.finish()?;
    let (tx, rx) = worker::start(
        eframe::egui::Context::default(),
        Arc::new(AtomicBool::new(false)),
    );
    tx.send(Task::Import(vec![pdf, docx, jpg, png], 0))?;
    let Message::Imported(mut pages, errors) = rx.recv_timeout(Duration::from_secs(60))? else {
        anyhow::bail!("Import result missing");
    };
    ensure!(errors.is_empty(), "Import errors: {errors:?}");
    ensure!(pages.len() == 7, "Four sources must yield seven screens");
    ensure!(
        pages
            .iter()
            .enumerate()
            .all(|(i, p)| p.id == i && p.selected),
        "All screens must be selected with unique IDs"
    );
    let settings = Settings {
        output_format: OutputFormat::Both,
        ..Default::default()
    };
    std::fs::write(
        dir.join("Batch.pivision"),
        serde_json::to_vec_pretty(
            &serde_json::json!({"version":1,"pages":pages,"settings":settings}),
        )?,
    )?;
    tx.send(Task::Export(
        selected_pages(&pages),
        settings.clone(),
        dir.join("All_Seven.zip"),
    ))?;
    let complete = await_export(&rx)?;
    ensure!(
        complete.requested == 7 && complete.exported == 7 && complete.failed == 0,
        "Complete batch: {complete:?}"
    );
    verify_archive(&complete, 7)?;
    for (i, page) in pages.iter_mut().enumerate() {
        page.selected = i == 1 || i == 5;
    }
    tx.send(Task::Export(
        selected_pages(&pages),
        settings.clone(),
        dir.join("Selected_Two.zip"),
    ))?;
    let subset = await_export(&rx)?;
    ensure!(
        subset.requested == 2 && subset.exported == 2 && subset.failed == 0,
        "Selected subset: {subset:?}"
    );
    verify_archive(&subset, 2)?;
    for page in &mut pages {
        page.selected = true;
    }
    pages.push(Page::new(
        7,
        "Missing image (intentional)".into(),
        Source::Image(dir.join("missing.png")),
    ));
    tx.send(Task::Export(
        selected_pages(&pages),
        settings,
        dir.join("Seven_And_One_Failure.zip"),
    ))?;
    let partial = await_export(&rx)?;
    ensure!(
        partial.requested == 8 && partial.exported == 7 && partial.failed == 1,
        "Partial batch: {partial:?}"
    );
    verify_archive(&partial, 7)?;
    // In combined format an oversized JPG must not discard its valid PNG.
    let mut noise = image::RgbImage::new(1920, 1080);
    let mut random = 123456789u32;
    for pixel in noise.pixels_mut() {
        for channel in &mut pixel.0 {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            *channel = random as u8;
        }
    }
    let noise_path = dir.join("High_Entropy.png");
    noise.save(&noise_path)?;
    drop(noise);
    let mut noisy = ingest::import(&noise_path, 10)?.remove(0);
    noisy.analyzed = true;
    let noisy_settings = Settings {
        background: None,
        sharpness: false,
        deskew: false,
        denoise: false,
        output_format: OutputFormat::Both,
        ..Default::default()
    };
    tx.send(Task::Export(
        vec![noisy, pages[5].clone()],
        noisy_settings,
        dir.join("Large_JPG_PNG_Fallback.zip"),
    ))?;
    let fallback = await_export(&rx)?;
    ensure!(
        fallback.requested == 2 && fallback.exported == 2 && fallback.failed == 0,
        "Both format must preserve both screens: {fallback:?}"
    );
    let mut fallback_zip = zip::ZipArchive::new(File::open(&fallback.path)?)?;
    ensure!(
        fallback_zip
            .by_name("displays/Tela_0011_Clean.jpg")
            .is_err(),
        "Oversized JPG must be omitted"
    );
    ensure!(
        fallback_zip.by_name("displays/Tela_0011_Clean.png").is_ok(),
        "Valid PNG must remain"
    );
    ensure!(
        fallback_zip
            .file_names()
            .filter(|name| name.starts_with("displays/"))
            .count()
            == 3,
        "Noise PNG and both demo formats"
    );
    std::fs::write(
        dir.join("batch-check.json"),
        serde_json::to_vec_pretty(
            &serde_json::json!({"success":true,"version":env!("CARGO_PKG_VERSION"),"input_files":4,"imported_screens":7,"complete":complete,"subset":subset,"partial":partial,"large_jpg_fallback":fallback,"pdf_fixture":"Three blank pages verify page enumeration, OCR without text, and rendering. Four embedded/raster screens use the demo with real OCR."}),
        )?,
    )?;
    Ok(())
}
pub fn real_pdf(path: &Path, dir: &Path) -> Result<()> {
    let pages = ingest::import(path, 0)?;
    let first = if pages.len() > 174 { 170 } else { 0 };
    let mut selected: Vec<_> = pages.iter().skip(first).take(5).cloned().collect();
    ensure!(selected.len() > 1, "Multiple pages are needed");
    for page in &mut selected {
        let preview = ingest::load(&page.source, 1200)?;
        page.set_crop(crate::processing::auto_crop(&preview));
    }
    let (tx, rx) = worker::start(
        eframe::egui::Context::default(),
        Arc::new(AtomicBool::new(false)),
    );
    tx.send(Task::Export(
        selected_pages(&selected),
        Settings::default(),
        dir.join("Real_PDF_Five_JPG.zip"),
    ))?;
    let report = await_export(&rx)?;
    std::fs::write(
        dir.join("real-pdf-check.json"),
        serde_json::to_vec_pretty(
            &serde_json::json!({"success":report.exported==selected.len(),"source_pages":pages.len(),"selected_pages":(first+1..=first+selected.len()).collect::<Vec<_>>(),"result":report}),
        )?,
    )?;
    ensure!(
        report.requested == selected.len() && report.exported == selected.len(),
        "Real PDF batch: {report:?}"
    );
    Ok(())
}
fn await_export(rx: &Receiver<Message>) -> Result<ExportReport> {
    loop {
        match rx.recv_timeout(Duration::from_secs(60))? {
            Message::Exported(result) => return result.map_err(anyhow::Error::msg),
            Message::Error(error) => anyhow::bail!(error),
            _ => {}
        }
    }
}
fn verify_archive(report: &ExportReport, expected: usize) -> Result<()> {
    let mut zip = zip::ZipArchive::new(File::open(&report.path)?)?;
    let files: Vec<_> = zip
        .file_names()
        .filter(|name| name.starts_with("displays/"))
        .map(str::to_owned)
        .collect();
    ensure!(
        files.len() == expected * 2,
        "Each screen must have JPG and PNG"
    );
    ensure!(
        files
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            == files.len(),
        "No duplicate output names"
    );
    for name in files {
        let mut bytes = Vec::new();
        zip.by_name(&name)?.read_to_end(&mut bytes)?;
        let image = image::load_from_memory(&bytes)?;
        ensure!(
            (image.width(), image.height()) == (1920, 1080),
            "Full HD output"
        );
    }
    let mut manifest = String::new();
    zip.by_name("manifest.json")?
        .read_to_string(&mut manifest)?;
    let manifest: serde_json::Value = serde_json::from_str(&manifest)?;
    ensure!(
        manifest["pages"].as_array().unwrap().len() == expected,
        "Manifest must contain each converted screen"
    );
    ensure!(
        zip.by_name("tags/Lista_Tags_Original.xlsx").is_ok(),
        "Combined Excel is required"
    );
    Ok(())
}
