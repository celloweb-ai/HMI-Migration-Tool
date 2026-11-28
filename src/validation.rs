pub use crate::batch_validation::run as batch_check;
use crate::{export, ingest, model::*, ocr, processing};
use anyhow::{ensure, Result};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    sync::{atomic::AtomicBool, Arc},
};

pub fn run(dir: &Path) -> Result<()> {
    let pdf_path = dir.join("Fixture.pdf");
    {
        use pdfium_render::prelude::*;
        let pdf = ingest::pdfium()?;
        let mut doc = pdf.create_new_pdf()?;
        doc.pages_mut().create_page_at_end(PdfPagePaperSize::a4())?;
        doc.pages_mut()
            .create_page_at_end(PdfPagePaperSize::a4r())?;
        doc.save_to_file(&pdf_path)?;
    }
    let pdf_pages = ingest::import(&pdf_path, 0)?;
    ensure!(pdf_pages.len() == 2, "Enumeração PDF");
    let pdf_thumb = ingest::load(&pdf_pages[0].source, 260)?;
    ensure!(pdf_thumb.width() == 260, "Renderização PDF sob demanda");
    pdf_thumb.save(dir.join("pdf-thumbnail.png"))?;
    let source = dir.join("Demo_Separacao.jpg");
    std::fs::write(&source, include_bytes!("../assets/Demo_Separacao.jpg"))?;
    let mut pages = ingest::import(&source, 0)?;
    ensure!(pages.len() == 1, "Importação JPG");
    let mut page = pages.remove(0);
    ocr::analyze(&mut page)?;
    let rows = export::tags(&page);
    let tags: Vec<_> = rows.iter().map(|r| r.tag.clone()).collect();
    ensure!(
        tags.contains(&"PT-201A".to_owned()),
        "OCR não encontrou PT-201A: {tags:?}"
    );
    ensure!(
        tags.contains(&"TT-204".to_owned()),
        "OCR não encontrou TT-204: {tags:?}"
    );
    let settings = Settings::default();
    let input = ingest::load(&page.source, 1600)?;
    let clean = processing::clean(&input, &page, &settings);
    clean.save(dir.join("clean-preview.png"))?;
    let docx = dir.join("Fixture.docx");
    let mut zip = zip::ZipWriter::new(File::create(&docx)?);
    let opt = zip::write::SimpleFileOptions::default();
    for(name,data)in[("word/document.xml",br#"<w:document xmlns:w="w" xmlns:a="a" xmlns:r="r"><w:body><a:blip r:embed="rId1"/></w:body></w:document>"#.as_slice()),("word/_rels/document.xml.rels",br#"<Relationships><Relationship Id="rId1" Target="media/image1.jpg"/></Relationships>"#.as_slice()),("word/media/image1.jpg",include_bytes!("../assets/Demo_Separacao.jpg").as_slice())]{zip.start_file(name,opt)?;zip.write_all(data)?;}
    zip.finish()?;
    let docs = ingest::import(&docx, 1)?;
    ensure!(docs.len() == 1, "DOCX sem Office");
    let decoded = ingest::load(&docs[0].source, 1600)?;
    ensure!(decoded.width() == input.width(), "DOCX preserva imagem");
    // Corrupt images are enumerated safely and fail individually during decode.
    let broken = Page::new(
        2,
        "Imagem ausente".into(),
        Source::Image(dir.join("missing.jpg")),
    );
    let dest = dir.join("Pacote_Validacao.zip");
    if dest.exists() {
        anyhow::bail!("Diretório de evidência já contém Pacote_Validacao.zip; use uma nova pasta para não sobrescrever");
    }
    let report = export::export(
        vec![page.clone(), broken],
        settings.clone(),
        &dest,
        Arc::new(AtomicBool::new(false)),
        |_, _, _| {},
    )?;
    ensure!(
        report.exported == 1 && report.warnings.len() == 1,
        "Lote continua após erro isolado"
    );
    ensure!(
        report.requested == 2 && report.failed == 1,
        "Relatório de falha parcial deve informar o lote completo"
    );
    let mut archive = zip::ZipArchive::new(File::open(&dest)?)?;
    let mut bytes = vec![];
    archive
        .by_name("displays/Tela_0001_Clean.jpg")?
        .read_to_end(&mut bytes)?;
    let image = image::load_from_memory(&bytes)?;
    ensure!(
        (image.width(), image.height()) == (1920, 1080),
        "Resolução Full HD"
    );
    ensure!(bytes.len() < 2_000_000, "JPG menor que 2 MB");
    ensure!(
        bytes.windows(11).any(|w| w == b"ICC_PROFILE"),
        "Perfil sRGB ICC"
    );
    ensure!(
        archive.by_name("tags/Lista_Tags_Original.xlsx").is_ok(),
        "Excel"
    );
    ensure!(
        archive.by_name("tags/Lista_Tags_Original.txt").is_ok(),
        "TXT"
    );
    ensure!(
        export::export(
            vec![page.clone()],
            settings.clone(),
            &dest,
            Arc::new(AtomicBool::new(false)),
            |_, _, _| {}
        )
        .is_err(),
        "Colisão não sobrescreve ZIP"
    );
    let cancelled = dir.join("cancelled.zip");
    ensure!(
        export::export(
            vec![page.clone()],
            settings.clone(),
            &cancelled,
            Arc::new(AtomicBool::new(true)),
            |_, _, _| {}
        )
        .is_err(),
        "Cancelamento"
    );
    ensure!(
        !cancelled.exists() && !cancelled.with_extension("zip.partial").exists(),
        "Cancelamento remove temporário"
    );
    let existing_partial = dir.join("collision.zip.partial");
    std::fs::write(&existing_partial, b"preserve")?;
    ensure!(
        export::export(
            vec![page.clone()],
            settings.clone(),
            &dir.join("collision.zip"),
            Arc::new(AtomicBool::new(false)),
            |_, _, _| {}
        )
        .is_err(),
        "Parcial existente bloqueia exportação"
    );
    ensure!(
        std::fs::read(&existing_partial)? == b"preserve",
        "Parcial preexistente preservado"
    );
    std::fs::write(
        dir.join("session.pivision"),
        serde_json::to_vec_pretty(
            &serde_json::json!({"version":1,"pages":[page],"settings":settings}),
        )?,
    )?;
    let settings_4k = Settings {
        resolution: 2,
        background: Some([30, 30, 30]),
        keep_units: false,
        denoise: true,
        output_format: OutputFormat::Both,
        ..settings.clone()
    };
    let mut page_4k = page.clone();
    page_4k.angle = 0.8;
    let report_4k = export::export(
        vec![page_4k],
        settings_4k,
        &dir.join("Pacote_4K.zip"),
        Arc::new(AtomicBool::new(false)),
        |_, _, _| {},
    )?;
    let mut archive_4k = zip::ZipArchive::new(File::open(&report_4k.path)?)?;
    let mut bytes_4k = vec![];
    archive_4k
        .by_name("displays/Tela_0001_Clean.jpg")?
        .read_to_end(&mut bytes_4k)?;
    let image_4k = image::load_from_memory(&bytes_4k)?;
    ensure!(
        (image_4k.width(), image_4k.height()) == (3840, 2160) && bytes_4k.len() < 2_000_000,
        "4K abaixo de 2 MB"
    );
    let mut png_bytes = vec![];
    archive_4k
        .by_name("displays/Tela_0001_Clean.png")?
        .read_to_end(&mut png_bytes)?;
    let png = image::load_from_memory(&png_bytes)?;
    ensure!((png.width(), png.height()) == (3840, 2160), "PNG 4K");
    ensure!(
        png_bytes.windows(4).any(|w| w == b"iCCP"),
        "PNG inclui perfil ICC"
    );
    let png_settings = Settings {
        output_format: OutputFormat::Png,
        ..settings.clone()
    };
    let png_report = export::export(
        vec![page.clone()],
        png_settings.clone(),
        &dir.join("Pacote_PNG.zip"),
        Arc::new(AtomicBool::new(false)),
        |_, _, _| {},
    )?;
    let mut png_archive = zip::ZipArchive::new(File::open(&png_report.path)?)?;
    ensure!(
        png_archive.by_name("displays/Tela_0001_Clean.jpg").is_err(),
        "PNG-only não deve codificar JPG"
    );
    let mut lossless_bytes = vec![];
    png_archive
        .by_name("displays/Tela_0001_Clean.png")?
        .read_to_end(&mut lossless_bytes)?;
    let source = ingest::load_for_export(&page.source, &png_settings)?;
    let processed = processing::clean(&source, &page, &png_settings);
    let background = png_settings
        .background
        .unwrap_or_else(|| processing::dominant(&processed));
    let expected = processing::fit(&processed, png_settings.size(), background, &png_settings);
    ensure!(
        image::load_from_memory(&lossless_bytes)?.to_rgb8() == expected,
        "PNG mantém todos os pixels processados sem perdas"
    );
    let mut selection = page.clone();
    let value = selection
        .regions
        .iter_mut()
        .find(|r| r.numeric_value())
        .ok_or_else(|| anyhow::anyhow!("Fixture sem valor numérico"))?;
    value.remove = false;
    value.manual = true;
    selection.analyzed = false;
    let preserved = processing::clean(&source, &selection, &png_settings);
    let preserved = processing::fit(&preserved, png_settings.size(), background, &png_settings);
    ensure!(
        preserved != expected,
        "Desmarcar um valor deve preservá-lo na imagem"
    );
    let selection_report = export::export(
        vec![selection],
        png_settings.clone(),
        &dir.join("Pacote_Selecao.zip"),
        Arc::new(AtomicBool::new(false)),
        |_, _, _| {},
    )?;
    let mut selection_zip = zip::ZipArchive::new(File::open(&selection_report.path)?)?;
    let mut selection_bytes = Vec::new();
    selection_zip
        .by_name("displays/Tela_0001_Clean.png")?
        .read_to_end(&mut selection_bytes)?;
    ensure!(
        image::load_from_memory(&selection_bytes)?.to_rgb8() == preserved,
        "Exportação com novo OCR respeita a seleção numérica"
    );
    std::fs::write(
        dir.join("self-test.json"),
        serde_json::to_vec_pretty(
            &serde_json::json!({"success":true,"version":env!("CARGO_PKG_VERSION"),"checks":["PDF enumeração e renderização","OCR original Windows","Tags ISA","Importação JPG","DOCX sem Office","ZIP streaming","Falha isolada","JPG Full HD <2 MB","JPG 4K <2 MB com deskew e denoise","ICC sRGB","Excel e TXT","Colisão preservada","Parcial preexistente preservado","Cancelamento remove parcial","PNG 4K com ICC","Modo PNG-only","PNG preserva pixels sem perdas","Seleção numérica preservada no PNG após OCR na exportação"],"ocr_tags":tags,"export":report,"export_4k":report_4k,"export_png":png_report,"export_selection":selection_report,"peak_working_set_bytes":crate::metrics::memory().1}),
        )?,
    )?;
    Ok(())
}

/// Exercise a longer-than-GPU-cache navigation and return without putting the source PDF in the report.
pub fn quality_check(path: &Path, dir: &Path) -> Result<()> {
    let pages = ingest::import(path, 0)?;
    ensure!(pages.len() > 170, "Comparação requer PDF com página 171");
    let mut page = pages[170].clone();
    let old = ingest::load(&page.source, 6500)?;
    page.set_crop(processing::auto_crop(&old));
    page.analyzed = true;
    let settings = Settings::default();
    // Reproduce the 2.1.1 background threshold and final unsharp for a real before/after fixture.
    let mut baseline = processing::crop(&old, page.crop).to_rgb8();
    let source_bg = processing::dominant(&baseline).map(|v| (v >> 3) * 8 + 4);
    for pixel in baseline.pixels_mut() {
        if (0..3)
            .map(|c| (pixel[c] as i16 - source_bg[c] as i16).abs())
            .max()
            .unwrap()
            < 32
        {
            *pixel = image::Rgb([217; 3]);
        }
    }
    let scale = (1920. / baseline.width() as f64).min(1080. / baseline.height() as f64);
    let width = (baseline.width() as f64 * scale).round() as u32;
    let height = (baseline.height() as f64 * scale).round() as u32;
    let before = image::imageops::unsharpen(
        &image::imageops::resize(
            &baseline,
            width,
            height,
            image::imageops::FilterType::Lanczos3,
        ),
        0.7,
        8,
    );
    let mut before_canvas = image::RgbImage::from_pixel(1920, 1080, image::Rgb([217; 3]));
    image::imageops::replace(
        &mut before_canvas,
        &before,
        ((1920 - width) / 2) as i64,
        ((1080 - height) / 2) as i64,
    );
    before_canvas.save(dir.join("antes-2.1.1.png"))?;
    drop(old);
    drop(baseline);
    let original = ingest::load_for_export(&page.source, &settings)?;
    let native_size = (original.width(), original.height());
    let improved = processing::clean(&original, &page, &settings);
    drop(original);
    let after = processing::fit(&improved, settings.size(), [217; 3], &settings);
    after.save(dir.join("depois-2.2.0.png"))?;
    std::fs::write(
        dir.join("quality-check.json"),
        serde_json::to_vec_pretty(
            &serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"crop":page.crop,"native_render":native_size,"output":[1920,1080],"libraries":["imageproc 0.27.0","fast_image_resize 6.1.0","image 0.25","PDFium"],"notes":"Comparação sem limpeza OCR para avaliar apenas a qualidade visual; etiquetas e valores não são alterados neste ensaio."}),
        )?,
    )?;
    Ok(())
}

/// Exercise a longer-than-GPU-cache navigation and return without putting the source PDF in the report.
pub fn benchmark_pdf(path: &Path, dir: &Path) -> Result<()> {
    use crate::cache::{ThumbnailCache, THUMB_WIDTH};
    use std::time::Instant;
    let started = Instant::now();
    let pages = ingest::import(path, 0)?;
    let import_ms = started.elapsed().as_secs_f64() * 1000.;
    ensure!(!pages.is_empty(), "PDF vazio");
    let pages: Vec<_> = pages.into_iter().take(80).collect();
    let before = ingest::pdf_stats();
    let mut cache = ThumbnailCache::new(dir.join("thumbnails"));
    let started = Instant::now();
    for page in &pages {
        cache.load(&page.source, || ingest::load(&page.source, THUMB_WIDTH))?;
    }
    let first_pass_ms = started.elapsed().as_secs_f64() * 1000.;
    let after_first = ingest::pdf_stats();
    let first_stats = cache.stats;
    // A fresh cache object also verifies persistence beyond a UI texture LRU or app session.
    drop(cache);
    let mut cache = ThumbnailCache::new(dir.join("thumbnails"));
    let started = Instant::now();
    for page in pages.iter().rev() {
        cache.load(&page.source, || ingest::load(&page.source, THUMB_WIDTH))?;
    }
    let return_ms = started.elapsed().as_secs_f64() * 1000.;
    let after_return = ingest::pdf_stats();
    ensure!(
        cache.stats.hits == pages.len() && cache.stats.renders == 0,
        "Navegação de retorno deve usar somente cache"
    );
    ensure!(
        after_return.1 == after_first.1,
        "Retornar não deve renderizar páginas novamente"
    );
    ensure!(
        after_return.0 == before.0,
        "Navegação deve reutilizar o PDF já aberto na importação"
    );
    std::fs::write(
        dir.join("benchmark.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "success":true,"pages":pages.len(),"import_ms":import_ms,"first_pass_ms":first_pass_ms,
            "return_ms":return_ms,"first_pass_cache":first_stats,"return_cache":cache.stats,
            "document_reopens_during_navigation":after_return.0-before.0,"extra_renders_on_return":after_return.1-after_first.1,
            "peak_working_set_bytes":crate::metrics::memory().1
        }))?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pdf_engine_and_document_are_reused_after_more_than_forty_pages() {
        use pdfium_render::prelude::*;
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("evidence")
            .join(format!("pdf-cache-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("fixture.pdf");
        {
            let mut doc = ingest::pdfium().unwrap().create_new_pdf().unwrap();
            for _ in 0..64 {
                doc.pages_mut()
                    .create_page_at_end(PdfPagePaperSize::a4())
                    .unwrap();
            }
            doc.save_to_file(&file).unwrap();
        }
        benchmark_pdf(&file, &dir).unwrap();
        assert!(std::ptr::eq(
            ingest::pdfium().unwrap(),
            ingest::pdfium().unwrap()
        ));
    }
}
