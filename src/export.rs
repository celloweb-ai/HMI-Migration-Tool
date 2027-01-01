use crate::{
    ingest,
    model::{Kind, Page, Settings, Source},
    ocr, processing,
};
use anyhow::{bail, Context, Result};
use image::{
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
    ImageEncoder,
};
use rayon::prelude::*;
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use zip::{write::SimpleFileOptions, ZipWriter};

mod verification;

pub(crate) fn pixel_proof(image: &image::RgbImage) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(image.as_raw()).into()
}

fn verify_preview(page: &Page, frame: &image::RgbImage) -> Result<()> {
    anyhow::ensure!(
        page.preview_pixels == Some(pixel_proof(frame)),
        "{} · Imagem diferente da prévia aprovada ou sem prova de pixels. Refaça a revisão.",
        page.label
    );
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct TagRow {
    pub region_id: usize,
    pub tag_uid: u64,
    pub unit_uid: Option<u64>,
    pub role: crate::review::ReadoutRole,
    pub value_uid: Option<u64>,
    pub screen: String,
    pub tag: String,
    pub unit: String,
    pub value: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub fn tag_names(page: &Page) -> impl Iterator<Item = String> + '_ {
    page.regions
        .iter()
        .filter(|r| r.kind == Kind::Tag)
        .filter_map(|r| ocr::normalize_tag(&r.text))
}
pub fn tags(page: &Page) -> Vec<TagRow> {
    build_tag_rows(page, None, false).expect("unbounded tag view")
}

fn build_tag_rows(
    page: &Page,
    geometry: Option<&processing::ImageGeometry>,
    bounded: bool,
) -> Result<Vec<TagRow>> {
    let occurrences = crate::review::occurrences(page);
    let mut links: HashMap<usize, Vec<&crate::review::Occurrence>> = HashMap::new();
    for occurrence in &occurrences {
        if let Some(tag) = occurrence.tag {
            links.entry(tag).or_default().push(occurrence);
        }
    }
    let mut rows = Vec::new();
    let mut bytes = 0;
    for (region_id, r) in page
        .regions
        .iter()
        .enumerate()
        .filter(|(_, r)| r.kind == Kind::Tag)
    {
        let rect = if let Some(geometry) = geometry {
            let Some(rect) = geometry.map_rect(r.rect) else {
                continue;
            };
            rect
        } else {
            r.rect
        };
        let associated = links.get(&region_id);
        for index in 0..associated.map_or(1, Vec::len) {
            let link = associated.and_then(|items| items.get(index)).copied();
            let unit = link
                .and_then(|o| o.unit)
                .map(|i| page.regions[i].text.as_str())
                .unwrap_or("");
            let value = link
                .map(|o| page.regions[o.value].text.as_str())
                .unwrap_or("");
            if bounded {
                anyhow::ensure!(
                    rows.len() < MAX_TAG_ROWS,
                    "A planilha excede 100.000 ocorrências; exporte um lote menor"
                );
                account_tag_text([&page.label, &r.text, value, unit, ""], &mut bytes)?;
            }
            rows.push(TagRow {
                region_id,
                tag_uid: r.uid,
                role: link.map(|o| o.role).unwrap_or_default(),
                value_uid: link.map(|o| page.regions[o.value].uid),
                unit_uid: link.and_then(|o| o.unit).map(|i| page.regions[i].uid),
                screen: page.label.clone(),
                tag: ocr::normalize_tag(&r.text).unwrap_or_else(|| r.text.trim().to_owned()),
                unit: unit.to_owned(),
                value: value.to_owned(),
                x: rect.x,
                y: rect.y,
                w: rect.w,
                h: rect.h,
            });
        }
    }
    Ok(rows)
}

/// The tag view and the mandatory workbook share this exact geometry filter.
pub(crate) fn output_tags(page: &Page, geometry: &processing::ImageGeometry) -> Vec<TagRow> {
    build_tag_rows(page, Some(geometry), false).expect("unbounded tag view")
}

const MAX_TAG_METADATA_BYTES: u64 = 32 * 1024 * 1024;
fn account_tag_text(texts: [&str; 5], used: &mut u64) -> Result<()> {
    for text in texts {
        anyhow::ensure!(
            text.encode_utf16().count() <= 32767,
            "Texto excede o limite de célula XLSX"
        );
        let next = used.saturating_add((text.len() as u64).saturating_mul(6).saturating_add(256));
        anyhow::ensure!(
            next <= MAX_TAG_METADATA_BYTES,
            "Metadados Tags.xlsx excedem 32 MiB; exporte um lote menor"
        );
        *used = next;
    }
    Ok(())
}
fn account_tag_metadata(tag: &TagRow, stem: &str, used: &mut u64) -> Result<()> {
    account_tag_text([&tag.screen, &tag.tag, &tag.value, &tag.unit, stem], used)
}

const TAG_HEADERS: [&str; 14] = [
    "Tela",
    "Tag",
    "Valor original",
    "Unidade",
    "X normalizado",
    "Y normalizado",
    "Largura normalizada",
    "Altura normalizada",
    "X (px)",
    "Y (px)",
    "Largura (px)",
    "Altura (px)",
    "Arquivo PNG",
    "Arquivo JPG",
];
const OCCURRENCE_HEADERS: [&str; 6] = [
    "Linha em Tags",
    "Arquivo PNG",
    "UID tag",
    "UID leitura",
    "UID unidade",
    "Função",
];
const MAX_TAG_ROWS: usize = 100_000;

fn tag_workbook(
    rows: &[(TagRow, String)],
    dimensions: (u32, u32),
    png_only: bool,
) -> Result<Vec<u8>> {
    anyhow::ensure!(
        rows.len() <= MAX_TAG_ROWS,
        "A planilha excede 100.000 ocorrências; exporte um lote menor"
    );
    let mut metadata_bytes = 0;
    for (tag, stem) in rows {
        account_tag_metadata(tag, stem, &mut metadata_bytes)?;
    }
    let mut workbook = rust_xlsxwriter::Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name("Tags")?;
    sheet.set_freeze_panes(1, 0)?;
    let headers = TAG_HEADERS;
    let header = rust_xlsxwriter::Format::new().set_bold();
    for (i, text) in headers.iter().enumerate() {
        sheet.write_string_with_format(0, i as u16, *text, &header)?;
    }
    for (i, (tag, stem)) in rows.iter().enumerate() {
        let row = i as u32 + 1;
        for (c, text) in [&tag.screen, &tag.tag, &tag.value, &tag.unit]
            .into_iter()
            .enumerate()
        {
            anyhow::ensure!(
                text.encode_utf16().count() <= 32767,
                "Texto excede o limite de célula XLSX"
            );
            sheet.write_string(row, c as u16, text)?;
        }
        for (c, value) in [tag.x, tag.y, tag.w, tag.h].into_iter().enumerate() {
            sheet.write_number(row, c as u16 + 4, f64::from(value))?;
        }
        let (x, y, right, bottom) = crate::model::BoxN {
            x: tag.x,
            y: tag.y,
            w: tag.w,
            h: tag.h,
        }
        .to_pixel_rect(dimensions.0, dimensions.1);
        for (c, value) in [x, y, right - x, bottom - y].into_iter().enumerate() {
            sheet.write_number(row, c as u16 + 8, value)?;
        }
        sheet.write_string(row, 12, format!("displays/{stem}.png"))?;
        if !png_only {
            sheet.write_string(row, 13, format!("displays/{stem}.jpg"))?;
        }
    }
    sheet.autofilter(0, 0, rows.len() as u32, headers.len() as u16 - 1)?;
    sheet.set_column_range_width(0, headers.len() as u16 - 1, 19.)?;
    sheet.set_column_width(0, 32.)?;
    sheet.set_column_width(1, 24.)?;
    // Keep Tags at fourteen columns for existing consumers. The companion
    // sheet uses text for UIDs so Excel cannot round a 64-bit identifier.
    let ids = workbook.add_worksheet();
    ids.set_name("Ocorrências")?;
    ids.set_freeze_panes(1, 0)?;
    for (i, name) in OCCURRENCE_HEADERS.iter().enumerate() {
        ids.write_string_with_format(0, i as u16, *name, &header)?;
    }
    for (i, (tag, stem)) in rows.iter().enumerate() {
        let row = i as u32 + 1;
        ids.write_number(row, 0, row + 1)?;
        ids.write_string(row, 1, format!("displays/{stem}.png"))?;
        ids.write_string(row, 2, tag.tag_uid.to_string())?;
        if let Some(uid) = tag.value_uid {
            ids.write_string(row, 3, uid.to_string())?;
        }
        if let Some(uid) = tag.unit_uid {
            ids.write_string(row, 4, uid.to_string())?;
        }
        if !tag.role.code().is_empty() {
            ids.write_string(row, 5, tag.role.code())?;
        }
    }
    ids.set_column_range_width(0, 5, 25.)?;
    let mut output =
        crate::bounded_io::LimitedWriter::new(std::io::Cursor::new(Vec::new()), 32 * 1024 * 1024);
    workbook.save_to_writer(&mut output)?;
    Ok(output.into_inner().into_inner())
}

#[derive(Clone, Debug, Serialize)]
pub struct ExportReport {
    pub path: PathBuf,
    pub format: crate::model::OutputFormat,
    pub dimensions: (u32, u32),
    pub configuration: String,
    pub requested: usize,
    pub exported: usize,
    pub failed: usize,
    pub tags: usize,
    pub occurrences: usize,
    /// Exported pages with QA findings or pending regions, counted once per page.
    pub qa_warning_screens: usize,
    pub warnings: Vec<String>,
    pub filters_applied: Vec<String>,
    pub bytes: u64,
}
/// The UI may still carry an old format and quality. Use the same effective
/// policy when building the package and when identifying the latest report.
fn package_settings(settings: &Settings) -> Settings {
    let mut effective = settings.operational();
    effective.output_format = if effective.png_only {
        crate::model::OutputFormat::Png
    } else {
        crate::model::OutputFormat::Both
    };
    effective.quality = 100;
    effective
}

/// Encoding format does not change the validated image or its removal decisions.
pub fn review_configuration(pages: &[Page], settings: &Settings) -> String {
    let mut visual = settings.clone();
    visual.png_only = false;
    configuration(pages, &visual)
}

/// Identity of the exact source revisions, edits and settings submitted to a task.
pub fn configuration(pages: &[Page], settings: &Settings) -> String {
    configuration_with_model(pages, settings, crate::neutral_fill::identity())
}

fn configuration_with_model(pages: &[Page], settings: &Settings, model: (&str, &str)) -> String {
    use sha2::{Digest, Sha256};
    let mut normalized = pages.to_vec();
    for page in &mut normalized {
        page.apply_operational_policy();
    }
    let settings = package_settings(settings);
    let sources: Vec<_> = normalized
        .iter()
        .map(|p| {
            (
                p.id,
                p.selected,
                &p.label,
                p.manual_angle,
                &p.crop_approval,
                p.pipeline_version,
                &p.analysis_recognition,
                (
                    p.source.approval_path_bytes(),
                    match &p.source {
                        Source::Image(_) => (None, None),
                        Source::Pdf { page, .. } => (Some(page), None),
                        Source::Docx {
                            member,
                            occurrence,
                            transform,
                            ..
                        } => (None, Some((member, occurrence, transform))),
                    },
                ),
                p.source.version().ok(),
                p.crop,
                p.angle,
                &p.regions,
                &p.readout_links,
                &p.pixel_cleanups,
                &p.warnings,
                p.preview_pixels,
            )
        })
        .collect();
    let snapshot = (
        sources,
        settings,
        model,
        crate::versions::RENDER_PIPELINE,
        ocr::fresh_recognition_identity(),
        ocr::recognition_content_identity(),
        // Retain the original tuple layout for sessions saved with the
        // default cache. Process-local cache epochs belong to worker keys,
        // never to the identity of an approved screen.
        0_u64,
    );
    // Never reuse an approval after a serialization failure.
    let Ok(bytes) = serde_json::to_vec(&snapshot) else {
        static FAILED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        return format!("invalid-{}", FAILED.fetch_add(1, Ordering::Relaxed));
    };
    format!("{:x}", Sha256::digest(bytes))
}

struct Partial(PathBuf);
impl Drop for Partial {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(test)]
pub(crate) fn blocking_regions(page: &Page) -> usize {
    let policy = crate::review::Policy::new(page);
    page.regions
        .iter()
        .enumerate()
        .filter(|(i, r)| policy.issue(*i).is_some() && r.rect.clipped_local(page.crop).is_some())
        .count()
}

pub fn validate_for_export(pages: &[Page], _settings: &Settings) -> Vec<String> {
    pages
        .iter()
        .filter_map(|p| {
            let policy = crate::review::Policy::new(p);
            let blocked = p
                .regions
                .iter()
                .enumerate()
                .filter(|(i, r)| {
                    r.rect.clipped_local(p.crop).is_some() && policy.invalid_removal(*i)
                })
                .count();
            (blocked > 0).then(|| format!("{} ({blocked})", p.label))
        })
        .collect()
}

/// Keep one summary per display even when hundreds of pixels or regions were
/// located. The complete findings remain available in review and --inspect.
fn qa_warning(
    page: &Page,
    settings: &Settings,
    qa: &crate::experion_theme::QaGateReport,
) -> Option<String> {
    let mut reasons = qa.reasons.clone();
    if !qa.passed && reasons.is_empty() {
        reasons.push("Verificação de qualidade reprovada".to_owned());
    }
    let pending = crate::worker::regional_issues(page, settings).len();
    if pending > 0 {
        reasons.push(format!("Ocorrências aguardando confirmação: {pending}"));
    }
    (!reasons.is_empty()).then(|| format!("QA · {} · {}", page.label, reasons.join(" | ")))
}

fn sanitize_title_token(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_us = false;
    for ch in raw.chars() {
        let ascii = match ch {
            'á' | 'à' | 'ã' | 'â' | 'ä' | 'Á' | 'À' | 'Ã' | 'Â' | 'Ä' => 'A',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'E',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
            'ó' | 'ò' | 'õ' | 'ô' | 'ö' | 'Ó' | 'Ò' | 'Õ' | 'Ô' | 'Ö' => 'O',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
            'ç' | 'Ç' => 'C',
            c if c.is_ascii_alphanumeric() => c.to_ascii_uppercase(),
            _ => '_',
        };
        if ascii == '_' {
            if !prev_us && !out.is_empty() {
                out.push('_');
                prev_us = true;
            }
        } else {
            out.push(ascii);
            prev_us = false;
        }
        if out.len() >= 56 {
            break;
        }
    }
    out.trim_matches('_').to_owned()
}

pub fn display_stem(page: &Page, fallback_index: usize) -> String {
    let num = match &page.source {
        Source::Pdf { page: pg, .. } => *pg as usize + 1,
        _ => fallback_index + 1,
    };
    let banner_title = page
        .regions
        .iter()
        .filter(|r| matches!(r.kind, Kind::Label | Kind::Tag) && r.rect.valid())
        .filter_map(|r| {
            let local = r.rect.local(page.crop);
            let txt = r.text.trim();
            let center = local.x + local.w * 0.5;
            let baseline = local.y + local.h * 0.5;
            // The Station strip carries tabs above the title, controls at
            // the right and process notes below. Titles containing a skid
            // identifier are sometimes classified as equipment tags.
            let heading = (0.043..=0.079).contains(&baseline)
                && (0.24..=0.58).contains(&center)
                && local.h >= 0.012
                && local.w >= 0.035
                && r.confidence.unwrap_or(1.) >= 0.65;
            (local.valid()
                && local.y < 0.14
                && txt.len() >= 6
                && !txt.contains("..")
                && !txt.ends_with(['.', '…'])
                && (heading || r.kind == Kind::Label))
                .then_some((heading, txt.len(), local.w, txt))
        })
        .max_by(|a, b| {
            a.0.cmp(&b.0)
                .then(a.1.cmp(&b.1))
                .then_with(|| a.2.total_cmp(&b.2))
        })
        .map(|(_, _, _, t)| t)
        .unwrap_or_else(|| page.label.as_str());
    let clean_title = sanitize_title_token(banner_title);
    if clean_title.is_empty() {
        format!("page_{num:04}")
    } else {
        format!("page_{num:04}_{clean_title}")
    }
}

/// Preserve the PDF page and title on collisions across documents. A real
/// title can itself end in a numeric suffix, so reserve generated names too.
fn unique_display_stem(stem: String, used: &mut HashMap<String, usize>) -> String {
    let key = stem.to_ascii_lowercase();
    if let std::collections::hash_map::Entry::Vacant(slot) = used.entry(key.clone()) {
        slot.insert(1);
        return stem;
    }
    loop {
        let serial = used.get_mut(&key).unwrap();
        *serial += 1;
        let candidate = format!("{stem}_{serial:02}");
        if let std::collections::hash_map::Entry::Vacant(slot) =
            used.entry(candidate.to_ascii_lowercase())
        {
            slot.insert(1);
            return candidate;
        }
    }
}

fn partial_zip_path(path: &Path) -> PathBuf {
    crate::preferences::unique_temp_path(path).with_extension("partial")
}

fn create_partial(mut next_path: impl FnMut() -> PathBuf) -> std::io::Result<(Partial, fs::File)> {
    // PID reuse after a crash can collide with an orphan. Only guard a file
    // that this export actually created.
    let mut retries = 16;
    loop {
        let path = next_path();
        match OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => return Ok((Partial(path), file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && retries > 0 => retries -= 1,
            Err(e) => return Err(e),
        }
    }
}

const RENDER_BUDGET: u64 = 1024 * 1024 * 1024;
fn estimated_render_bytes(page: &Page, settings: &Settings) -> u64 {
    let source_pixels = match &page.source {
        Source::Image(path) => image::image_dimensions(path)
            .ok()
            .map(|(w, h)| u64::from(w) * u64::from(h))
            .unwrap_or(ingest::MAX_PIXELS),
        _ => ingest::MAX_PIXELS,
    }
    .min(ingest::MAX_PIXELS);
    let (w, h) = settings.size();
    // Prepared source, text mask, component bitset and bounded inference plans.
    source_pixels * 21 + u64::from(w) * u64::from(h) * 12 + 64 * 1024 * 1024
}

fn batch_end(pages: &[(usize, Page)], start: usize, settings: &Settings, workers: usize) -> usize {
    let mut bytes = 0u64;
    let mut end = start;
    while end < pages.len() && end - start < workers.clamp(1, 4) {
        let next = estimated_render_bytes(&pages[end].1, settings);
        if end > start && bytes.saturating_add(next) > RENDER_BUDGET {
            break;
        }
        bytes = bytes.saturating_add(next);
        end += 1;
    }
    end
}

pub fn export(
    pages: Vec<Page>,
    settings: Settings,
    path: &Path,
    cancel: Arc<AtomicBool>,
    mut progress: impl FnMut(usize, usize, String),
) -> Result<ExportReport> {
    export_impl(pages, settings, path, cancel, &mut progress, None)
}

pub fn export_reviewed(
    pages: Vec<Page>,
    settings: Settings,
    path: &Path,
    cancel: Arc<AtomicBool>,
    mut progress: impl FnMut(usize, usize, String),
    approved: &str,
) -> Result<ExportReport> {
    export_impl(pages, settings, path, cancel, &mut progress, Some(approved))
}

/// A reviewed snapshot already contains the decisions used by the preview.
/// Re-running bounded candidate discovery can select a different set of values.
fn page_for_render(original: &image::DynamicImage, page: Page, approved: Option<&str>) -> Page {
    if approved.is_some() {
        page
    } else {
        processing::operational_page(original, &page)
    }
}

fn export_impl(
    pages: Vec<Page>,
    settings: Settings,
    path: &Path,
    cancel: Arc<AtomicBool>,
    mut progress: impl FnMut(usize, usize, String),
    approved: Option<&str>,
) -> Result<ExportReport> {
    struct LayoutGuard;
    impl Drop for LayoutGuard {
        fn drop(&mut self) {
            ingest::release_shared_layouts();
        }
    }
    let _layouts = LayoutGuard;
    let settings = package_settings(&settings);
    let mut pages = pages;
    for page in &mut pages {
        page.apply_operational_policy();
    }
    let approved_pages = approved.map(|_| pages.clone());
    let check_approval = || -> Result<()> {
        ocr::fresh_recognition_identity();
        if let (Some(expected), Some(snapshot)) = (approved, approved_pages.as_ref()) {
            anyhow::ensure!(
                snapshot
                    .iter()
                    .all(|p| !p.needs_ocr() && p.crop_confirmed()),
                "A origem, o recorte ou o reconhecimento mudou. Refaça a revisão."
            );

            anyhow::ensure!(
                review_configuration(snapshot, &settings) == expected,
                "A origem, o modelo ou a política mudou. Refaça a revisão."
            );
        }
        Ok(())
    };
    check_approval()?;
    let submitted_configuration = configuration(&pages, &settings);
    if path.exists() {
        bail!("O destino já existe. Escolha outro nome para preservar o ZIP anterior.");
    }
    if pages.is_empty() {
        bail!("Selecione pelo menos uma tela");
    }
    let (guard, file) = create_partial(|| partial_zip_path(path))
        .context("Não foi possível criar o ZIP temporário; escolha outro destino")?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut tag_rows = Vec::new();
    let mut tag_metadata_bytes = 0;
    let mut screens = Vec::with_capacity(pages.len());
    let mut warnings = vec![];
    let mut exported = 0;
    let mut qa_warning_screens = 0;
    let mut used_stems = HashMap::new();
    let mut filters_seen = std::collections::BTreeSet::new();
    let total = pages.len();

    struct RenderedPage {
        page: Page,
        stem: String,
        jpeg: Vec<u8>,
        png_bytes: Vec<u8>,
        proof: verification::ImageProof,
        tags: Vec<TagRow>,
        qa_warning: Option<String>,
        post_report: processing::PostProcessReport,
    }

    let mut page_idx = 0usize;
    let mut indexed: Vec<(usize, Page)> = pages.into_iter().enumerate().collect();
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4);
    while page_idx < indexed.len() {
        if cancel.load(Ordering::Relaxed) {
            bail!("Exportação cancelada. Nenhum ZIP final foi gravado.");
        }
        let chunk_start = page_idx;
        page_idx = batch_end(&indexed, chunk_start, &settings, workers);
        let chunk = &mut indexed[chunk_start..page_idx];
        progress(
            chunk_start,
            total,
            format!(
                "Processando lote ({}/{total})…",
                (chunk_start + 1).min(total)
            ),
        );

        let settings_ref = &settings;
        let icc: &[u8] = include_bytes!("../assets/sRGB.icc");
        struct ThreadDocGuard;
        impl Drop for ThreadDocGuard {
            fn drop(&mut self) {
                ingest::release_thread_documents();
            }
        }
        let results: Vec<Result<RenderedPage>> = chunk
            .par_iter()
            .map(|(i, page_ref)| {
                let _doc_guard = ThreadDocGuard;
                let check_cancel = || -> Result<()> {
                    if cancel.load(Ordering::Relaxed) {
                        bail!("Exportação cancelada");
                    }
                    Ok(())
                };
                check_cancel()?;
                let mut p = page_ref.clone();
                ocr::fresh_recognition_identity();
                if p.needs_ocr() {
                    anyhow::ensure!(approved.is_none(), "A análise mudou. Refaça a revisão.");
                    ocr::analyze_with_cancel(&mut p,&cancel).context(
                        "OCR necessário antes da limpeza; conclua a revisão manual se OCR indisponível",
                    )?;
                }
                let source_version = p.source.version()?;
                anyhow::ensure!(
                    p.analysis_source_version.is_none_or(|v| v == source_version),
                    "O arquivo de origem mudou durante a exportação. Refaça a revisão."
                );
                check_cancel()?;
                let stem = display_stem(&p, *i);
                let original = ingest::load_native(&p.source)?;
                p = page_for_render(&original, p, approved);
                let blocked = validate_for_export(std::slice::from_ref(&p), settings_ref);
                anyhow::ensure!(blocked.is_empty(),
                    "Exportação bloqueada: retirada sem confirmação numérica ou separação de unidade: {}", blocked.join("; "));
                anyhow::ensure!(p.source.version()? == source_version, "O arquivo de origem mudou durante a exportação. Refaça a revisão.");
                check_cancel()?;
                let processed = processing::render_operational(&original, &p, settings_ref).0;
                processed.qa.check_integrity()?;
                if approved.is_some() { verify_preview(&p,&processed.image)?; }
                let final_tags=build_tag_rows(&p,Some(&processed.geometry),true)?;
                let output = processed.image;
                let post_report = processed.report;
                let qa_warning = qa_warning(&p, settings_ref, &processed.qa);
                drop(original);
                check_cancel()?;
                anyhow::ensure!(p.source.version()? == source_version, "O arquivo de origem mudou durante a exportação. Refaça a revisão.");

                check_cancel()?;
                let mut encoded_jpg=Vec::new();
                if !settings_ref.png_only {
                    let mut encoder=JpegEncoder::new_with_quality(&mut encoded_jpg,100);
                    encoder.set_icc_profile(icc.to_vec())?;
                    encoder.encode(output.as_raw(),output.width(),output.height(),image::ExtendedColorType::Rgb8)?;
                }
                check_cancel()?;
                let mut png_bytes=Vec::new();
                let mut encoder=PngEncoder::new(&mut png_bytes);encoder.set_icc_profile(icc.to_vec())?;
                encoder.write_image(output.as_raw(),output.width(),output.height(),image::ExtendedColorType::Rgb8)?;

                Ok(RenderedPage {
                    page: p,
                    stem,
                    proof: verification::ImageProof::new(&output, &png_bytes, &encoded_jpg),
                    jpeg: encoded_jpg,
                    png_bytes,
                    tags: final_tags,
                    qa_warning,
                    post_report,
                })
            })
            .collect();

        for (offset, res) in results.into_iter().enumerate() {
            let label_fallback = chunk[offset].1.label.clone();
            match res {
                Ok(rp) => {
                    let unique_stem = unique_display_stem(rp.stem, &mut used_stems);
                    if !settings.png_only {
                        zip.start_file(format!("displays/{unique_stem}.jpg"), options)?;
                        zip.write_all(&rp.jpeg)?;
                    }
                    zip.start_file(format!("displays/{unique_stem}.png"), options)?;
                    zip.write_all(&rp.png_bytes)?;
                    screens.push((unique_stem.clone(), rp.proof));
                    filters_seen.extend(rp.post_report.filters_applied);
                    anyhow::ensure!(
                        tag_rows.len().saturating_add(rp.tags.len()) <= MAX_TAG_ROWS,
                        "A planilha excede 100.000 ocorrências. Exporte um lote menor."
                    );
                    for tag in rp.tags {
                        account_tag_metadata(&tag, &unique_stem, &mut tag_metadata_bytes)?;
                        tag_rows.push((tag, unique_stem.clone()));
                    }
                    if let Some(message) = rp.qa_warning {
                        qa_warning_screens += 1;
                        warnings.push(message);
                    }
                    warnings.extend(
                        rp.page
                            .warnings
                            .iter()
                            .map(|w| format!("{}: {w}", rp.page.label)),
                    );
                    exported += 1;
                }
                Err(e)
                    if approved.is_some()
                        || e.is::<crate::experion_theme::IntegrityViolation>() =>
                {
                    bail!("{label_fallback}: {e:#}. Nenhum ZIP final foi gravado.")
                }
                Err(e) => warnings.push(format!("{label_fallback}: {e:#}")),
            }
        }
    }
    if cancel.load(Ordering::Relaxed) {
        bail!("Exportação cancelada");
    }
    if exported == 0 {
        bail!("Nenhuma tela foi exportada. {}", warnings.join(" | "));
    }
    let unique = tag_rows
        .iter()
        .map(|(tag, _)| tag.tag.as_str())
        .collect::<HashSet<_>>()
        .len();
    let workbook = tag_workbook(&tag_rows, settings.size(), settings.png_only)?;
    zip.start_file("Tags.xlsx", options)?;
    zip.write_all(&workbook)?;
    let filters_summary: Vec<String> = filters_seen.into_iter().collect();
    let file = zip.finish()?;
    file.sync_all()?;
    progress(total, total, "Conferindo imagens e planilha do ZIP…".into());
    verification::verify(
        &file,
        &screens,
        &workbook,
        &tag_rows,
        settings.size(),
        settings.png_only,
        &cancel,
    )?;
    let bytes = publish_verified(file, &guard.0, path, &cancel, check_approval)?;
    drop(guard);
    progress(total, total, "Pacote pronto".into());
    Ok(ExportReport {
        path: path.to_path_buf(),
        format: settings.output_format,
        dimensions: settings.size(),
        configuration: submitted_configuration,
        requested: total,
        exported,
        failed: total - exported,
        tags: unique,
        occurrences: tag_rows.len(),
        qa_warning_screens,
        warnings,
        filters_applied: filters_summary,
        bytes,
    })
}

fn publish_verified(
    file: fs::File,
    partial: &Path,
    path: &Path,
    cancel: &AtomicBool,
    check_approval: impl FnOnce() -> Result<()>,
) -> Result<u64> {
    // Finish every fallible read on the verified file, before making it public.
    let bytes = file.metadata()?.len();
    drop(file);
    if cancel.load(Ordering::Relaxed) {
        bail!("Exportação cancelada");
    }
    check_approval()?;
    if cancel.load(Ordering::Relaxed) {
        bail!("Exportação cancelada");
    }
    publish(partial, path).context("Não foi possível publicar o ZIP sem sobrescrever o destino")?;
    Ok(bytes)
}

#[cfg(windows)]
pub(crate) fn publish(source: &Path, destination: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH},
    };
    let source: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    unsafe {
        MoveFileExW(
            PCWSTR(source.as_ptr()),
            PCWSTR(destination.as_ptr()),
            MOVEFILE_WRITE_THROUGH,
        )?;
    }
    Ok(())
}
#[cfg(not(windows))]
pub(crate) fn publish(source: &Path, destination: &Path) -> Result<()> {
    fs::hard_link(source, destination)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn export_snapshot_distinguishes_non_unicode_source_paths_without_panicking() {
        use std::os::windows::ffi::OsStringExt;
        let key = |last| {
            let path = std::ffi::OsString::from_wide(&[65, last]);
            let page = Page::new(0, "sample".into(), Source::Image(path.into()));
            configuration(&[page], &Settings::default())
        };
        assert_eq!(key(0xD800), key(0xD800));
        assert_ne!(key(0xD800), key(0xD801));
    }

    use crate::model::{BoxN, Region, Source};
    #[test]
    fn proof_requires_the_approved_pixels_even_when_the_change_is_neutral() {
        let mut p = Page::new(0, "A".into(), Source::Image("a.bmp".into()));
        let mut image = image::RgbImage::from_pixel(48, 31, image::Rgb([192; 3]));
        assert!(verify_preview(&p, &image).is_err());
        p.preview_pixels = Some(pixel_proof(&image));
        assert!(verify_preview(&p, &image).is_ok());
        image.put_pixel(30, 20, image::Rgb([191; 3]));
        assert!(verify_preview(&p, &image).is_err());
    }
    #[test]
    fn report_uses_actual_png_only_policy_and_review_ignores_encoding() {
        let both = Settings::default();
        let ui = Settings {
            png_only: true,
            quality: 75,
            output_format: crate::model::OutputFormat::Both,
            ..both.clone()
        };
        let written = Settings {
            output_format: crate::model::OutputFormat::Png,
            quality: 100,
            ..ui.clone()
        };
        assert_eq!(configuration(&[], &ui), configuration(&[], &written));
        assert_ne!(configuration(&[], &ui), configuration(&[], &both));
        assert_eq!(
            review_configuration(&[], &ui),
            review_configuration(&[], &both)
        );
    }

    #[test]
    fn model_and_policy_changes_invalidate_review_without_repeating_valid_ocr() {
        let path =
            std::env::temp_dir().join(format!("hmi-model-review-{}.png", std::process::id()));
        image::RgbImage::new(12, 8).save(&path).unwrap();
        let mut page = Page::new(0, "screen".into(), Source::Image(path.clone()));
        page.selected = true;
        page.analyzed = true;
        page.analysis_crop = Some(page.crop);
        assert!(!page.needs_ocr());
        let pages = [page];
        let settings = Settings::default();
        let current = configuration_with_model(&pages, &settings, crate::neutral_fill::identity());
        assert_eq!(current, review_configuration(&pages, &settings));
        assert_ne!(
            current,
            configuration_with_model(
                &pages,
                &settings,
                ("other-weights", crate::neutral_fill::POLICY_ID)
            )
        );
        assert_ne!(
            current,
            configuration_with_model(
                &pages,
                &settings,
                (crate::neutral_fill::MODEL_SHA256, "other-policy")
            )
        );
        assert!(!pages[0].needs_ocr());
        assert_eq!(current, configuration(&pages, &settings));
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn adjacent_label_is_not_joined_to_tag_and_keeps_its_value_unit_association() {
        for (raw, expected) in [
            ("CANAL RX-901", "RX-901"),
            ("CANAL 100-PT-101 A", "100-PT-101A"),
        ] {
            let mut page = Page::new(0, "screen".into(), Source::Image("unused".into()));
            let region = |text: &str, kind, x: f32, width: f32| crate::model::Region {
                text: text.into(),
                kind,
                rect: crate::model::BoxN {
                    x,
                    y: 0.3,
                    w: width,
                    h: 0.03,
                },
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(1.),
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
            };
            page.regions = vec![
                region(raw, ocr::classify(raw), 0.1, 0.2),
                region("12.5", Kind::Value, 0.32, 0.05),
                region("bar", Kind::Unit, 0.38, 0.05),
            ];
            let rows = tags(&page);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].tag, expected);
            assert_eq!(rows[0].value, "12.5");
            assert_eq!(rows[0].unit, "bar");
        }
    }
    #[test]
    fn jpeg_larger_than_two_megabytes_keeps_requested_dimensions_and_quality() {
        let directory = std::env::temp_dir().join(format!("hmi-large-jpeg-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let input = directory.join("noise.bmp");
        image::RgbImage::from_fn(1920, 1080, |x, y| {
            let mut n = x.wrapping_add(y.wrapping_mul(1920)).wrapping_add(1);
            n ^= n << 13;
            n ^= n >> 17;
            n ^= n << 5;
            // High entropy still proves the absence of an artificial JPEG cap;
            // random status colors would correctly fail the operational QA.
            image::Rgb([n as u8; 3])
        })
        .save(&input)
        .unwrap();
        let mut page = Page::new(0, "Detailed image".into(), Source::Image(input));
        page.selected = true;
        page.analyzed = true;
        page.analysis_source_version = Some(page.source.version().unwrap());
        let mut settings = Settings::default();
        settings.apply_preset_original();
        settings.resolution = crate::model::OutputResolution::FullHd1920x1080;
        settings.output_format = crate::model::OutputFormat::Jpeg;
        settings.quality = 100;
        let destination = directory.join("images.zip");
        export(
            vec![page],
            settings,
            &destination,
            Arc::new(AtomicBool::new(false)),
            |_, _, _| {},
        )
        .unwrap();
        let mut archive = zip::ZipArchive::new(fs::File::open(destination).unwrap()).unwrap();
        assert_eq!(archive.len(), 3, "PNG, JPG and Tags.xlsx are mandatory");
        let mut member = archive.by_index(0).unwrap();
        assert!(member.name().unwrap().ends_with(".jpg"));
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut member, &mut bytes).unwrap();
        assert!(
            bytes.len() > 2 * 1024 * 1024,
            "JPEG was silently compressed to an artificial size cap"
        );
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (3072, 1806));
        drop(member);
        drop(archive);
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn export_batches_bound_large_images_without_serializing_small_batches() {
        let path = std::env::temp_dir().join(format!(
            "hmi-batch-memory-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        image::RgbImage::new(64, 32).save(&path).unwrap();
        let small: Vec<_> = (0..4)
            .map(|id| {
                (
                    id,
                    Page::new(id, "small".into(), Source::Image(path.clone())),
                )
            })
            .collect();
        assert_eq!(batch_end(&small, 0, &Settings::default(), 4), 4);
        let large: Vec<_> = (0..4)
            .map(|id| {
                (
                    id,
                    Page::new(
                        id,
                        "large".into(),
                        Source::Pdf {
                            path: path.clone(),
                            page: 0,
                        },
                    ),
                )
            })
            .collect();
        assert_eq!(batch_end(&large, 0, &Settings::default(), 4), 1);
        let ultra = Settings {
            resolution: crate::model::OutputResolution::Uhd3840x2160,
            ..Settings::default()
        };
        assert_eq!(
            batch_end(&large, 0, &ultra, 4),
            1,
            "An oversized single page must still make progress"
        );
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn captures_original_values_and_normalizes_tags() {
        let mut p = Page::new(0, "Tela".into(), Source::Image("x".into()));
        for (text, kind, x) in [
            ("PT-201A", Kind::Tag, 0.1),
            ("14.85", Kind::Value, 0.3),
            ("barg", Kind::Unit, 0.5),
        ] {
            p.regions.push(Region {
                manual: false,
                remove: kind == Kind::Value,
                numeric_only: kind == Kind::Value,
                number_bbox: None,
                confidence: Some(0.95),
                independently_confirmed: kind == Kind::Value,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: text.into(),
                kind,
                rect: BoxN {
                    x,
                    y: 0.2,
                    w: 0.1,
                    h: 0.03,
                },
            });
        }
        let rows = tags(&p);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].unit, "barg");
        assert_eq!(rows[0].value, "14.85");
        let mut second = p.regions[1].clone();
        second.uid = crate::model::new_region_id();
        second.text = "12.50".into();
        second.rect.y += 0.1;
        p.regions.push(second);
        for i in [1, 3] {
            p.readout_links.push(crate::review::ReadoutLink {
                role: if i == 1 {
                    crate::review::ReadoutRole::Pv
                } else {
                    crate::review::ReadoutRole::Sp
                },
                tag: Some(p.regions[0].rect),
                tag_uid: Some(p.regions[0].uid),
                value: p.regions[i].rect,
                value_uid: Some(p.regions[i].uid),
                unit: (i == 1).then_some(p.regions[2].rect),
                unit_uid: (i == 1).then_some(p.regions[2].uid),
            });
        }
        let mut old = serde_json::to_value(&p.readout_links[0]).unwrap();
        assert_eq!(old.as_object_mut().unwrap().remove("role").unwrap(), "PV");
        let legacy: crate::review::ReadoutLink = serde_json::from_value(old).unwrap();
        assert_eq!(legacy.role, crate::review::ReadoutRole::Unspecified);
        p.regions.reverse();
        let rows = tags(&p);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].tag_uid, rows[1].tag_uid);
        assert_ne!(rows[0].value_uid, rows[1].value_uid);
        assert_eq!(rows[0].role.code(), "SP");
        assert_eq!(rows[1].role.code(), "PV");
        assert_eq!(rows[1].unit_uid, Some(p.regions[1].uid));
        assert_eq!(rows[0].value, "12.50");
        let records = rows
            .into_iter()
            .map(|r| (r, "display".into()))
            .collect::<Vec<_>>();
        let bytes = tag_workbook(&records, (1920, 1200), false).unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        use std::io::Read;
        let mut xml = String::new();
        archive
            .by_name("xl/worksheets/sheet2.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        for cell in ["E3", "F2", "F3"] {
            assert!(xml.contains(&format!("r=\"{cell}\"")));
        }
        let mut strings = String::new();
        archive
            .by_name("xl/sharedStrings.xml")
            .unwrap()
            .read_to_string(&mut strings)
            .unwrap();
        for entry in ["SP", "PV", "UID unidade", "Função"] {
            assert!(strings.contains(&format!(">{entry}<")));
        }
    }

    #[test]
    fn export_blocks_unconfirmed_generic_region_and_is_deterministic_on_batch() {
        use image::{Rgb, RgbImage};
        let dir =
            std::env::temp_dir().join(format!("pi_vision_export_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut img = RgbImage::from_pixel(240, 120, Rgb([217, 217, 217]));
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(&mut img, Rgb([20; 3]), 88, 38, 20., &font, "12.5");
        imageproc::drawing::draw_text_mut(&mut img, Rgb([20; 3]), 140, 38, 20., &font, "bar");
        let img1 = dir.join("s1.png");
        let img2 = dir.join("s2.png");
        img.save(&img1).unwrap();
        img.save(&img2).unwrap();

        let make_page = |id, label: &str, path: PathBuf, confirmed: bool| {
            let mut p = Page::new(id, label.into(), Source::Image(path));
            p.analyzed = true;
            p.pipeline_version = crate::versions::PAGE_ANALYSIS;
            p.regions = vec![
                Region {
                    manual: false,
                    remove: false,
                    numeric_only: false,
                    number_bbox: None,
                    confidence: Some(0.95),
                    independently_confirmed: true,
                    uid: crate::model::new_region_id(),
                    removal_requested: false,
                    review_choice: None,
                    text: "PT-101".into(),
                    rect: BoxN {
                        x: 0.1,
                        y: 0.35,
                        w: 0.2,
                        h: 0.1,
                    },
                    kind: Kind::Tag,
                },
                Region {
                    manual: !confirmed,
                    remove: true,
                    numeric_only: confirmed,
                    number_bbox: None,
                    confidence: Some(0.95),
                    independently_confirmed: confirmed,
                    uid: crate::model::new_region_id(),
                    removal_requested: false,
                    review_choice: None,
                    text: if confirmed {
                        "12.5".into()
                    } else {
                        String::new()
                    },
                    rect: BoxN {
                        x: 0.35,
                        y: 0.32,
                        w: 0.2,
                        h: 0.2,
                    },
                    kind: Kind::Value,
                },
                Region {
                    manual: false,
                    remove: false,
                    numeric_only: false,
                    number_bbox: None,
                    confidence: Some(0.95),
                    independently_confirmed: true,
                    uid: crate::model::new_region_id(),
                    removal_requested: false,
                    review_choice: None,
                    text: "Bar".into(),
                    rect: BoxN {
                        x: 0.58,
                        y: 0.35,
                        w: 0.18,
                        h: 0.2,
                    },
                    kind: Kind::Unit,
                },
            ];
            p
        };

        let blocked_zip = dir.join("blocked.zip");
        let err = export(
            vec![make_page(0, "Tela_Bloqueada", img1.clone(), false)],
            Settings::default(),
            &blocked_zip,
            Arc::new(AtomicBool::new(false)),
            |_, _, _| {},
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("Exportação bloqueada"));
        assert!(!blocked_zip.exists());

        let legacy_disabled = dir.join("legacy_disabled.zip");
        let err = export(
            vec![make_page(0, "Tela_Preservada", img1.clone(), false)],
            Settings {
                remove_values: false,
                ..Settings::default()
            },
            &legacy_disabled,
            Arc::new(AtomicBool::new(false)),
            |_, _, _| {},
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("Exportação bloqueada"));
        assert!(
            !legacy_disabled.exists(),
            "A legacy flag cannot bypass confirmation"
        );

        let zip_a = dir.join("out_a.zip");
        let orphan = dir.join("out_a.zip.partial");
        fs::write(&orphan, b"previous").unwrap();
        let zip_b = dir.join("out_b.zip");
        let batch = vec![
            make_page(0, "Tela_1", img1, true),
            make_page(1, "Tela_2", img2, true),
        ];
        let settings = Settings {
            output_format: crate::model::OutputFormat::Png,
            ..Settings::default()
        };
        let r_a = export(
            batch.clone(),
            settings.clone(),
            &zip_a,
            Arc::new(AtomicBool::new(false)),
            |_, _, _| {},
        )
        .unwrap();
        assert_eq!(fs::read(&orphan).unwrap(), b"previous");
        let selected = vec![batch[0].clone()];
        let png = dir.join("png.zip");
        let png_settings = Settings {
            png_only: true,
            output_canvas: Some(crate::model::OutputResolution::Wuxga1920x1200),
            ..settings.clone()
        };
        let png_report = export(
            selected,
            png_settings,
            &png,
            Default::default(),
            |_, _, _| {},
        )
        .unwrap();
        assert_eq!(png_report.dimensions, (1920, 1200));
        let mut bundle = zip::ZipArchive::new(fs::File::open(png).unwrap()).unwrap();
        assert_eq!(bundle.len(), 2);
        assert!(bundle.by_name("Tags.xlsx").is_ok());
        let mut bytes = Vec::new();
        for index in 0..bundle.len() {
            let mut member = bundle.by_index(index).unwrap();
            if member.name().unwrap().ends_with(".png") {
                std::io::Read::read_to_end(&mut member, &mut bytes).unwrap();
            }
        }
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (1920, 1200));
        drop(bundle);
        let _r_b = export(
            batch,
            settings,
            &zip_b,
            Arc::new(AtomicBool::new(false)),
            |_, _, _| {},
        )
        .unwrap();
        assert_eq!(r_a.exported, 2);
        assert_eq!(r_a.tags, 1);
        let mut za = zip::ZipArchive::new(fs::File::open(&zip_a).unwrap()).unwrap();
        let mut zb = zip::ZipArchive::new(fs::File::open(&zip_b).unwrap()).unwrap();
        assert_eq!(za.len(), zb.len());
        assert_eq!(
            za.len(),
            5,
            "Two screens produce PNG and JPG each, plus the consolidated tag workbook"
        );
        let names: Vec<String> = (0..za.len())
            .map(|i| za.by_index(i).unwrap().name().unwrap().into_owned())
            .collect();
        for name in names {
            assert!(name.ends_with(".png") || name.ends_with(".jpg") || name == "Tags.xlsx");
            let mut ba = Vec::new();
            let mut bb = Vec::new();
            std::io::Read::read_to_end(&mut za.by_name(&name).unwrap(), &mut ba).unwrap();
            std::io::Read::read_to_end(&mut zb.by_name(&name).unwrap(), &mut bb).unwrap();
            if name.ends_with(".xlsx") {
                assert!(ba.starts_with(b"PK") && bb.starts_with(b"PK"));
            } else {
                assert_eq!(ba, bb, "mismatch in deterministic entry {name}");
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_pdf_titles_keep_the_physical_page_and_reserve_suffixes() {
        let mut used = HashMap::new();
        let mut name = |stem: &str| unique_display_stem(stem.into(), &mut used);
        assert_eq!(name("page_0280_RO"), "page_0280_RO");
        assert_eq!(name("page_0280_RO_02"), "page_0280_RO_02");
        assert_eq!(name("page_0280_RO"), "page_0280_RO_03");
        assert_eq!(name("page_0280_ro"), "page_0280_ro_04");
        assert_eq!(name("page_0280_RO_03"), "page_0280_RO_03_02");
    }

    #[test]
    fn verified_publication_honors_late_cancel_and_reports_the_verified_file_size() {
        let path = std::env::temp_dir().join(format!(
            "hmi-publication-{}-{}.zip",
            std::process::id(),
            crate::model::new_region_id()
        ));
        let partial = partial_zip_path(&path);
        let cancel = AtomicBool::new(false);
        let publish_file = |late_cancel: bool| {
            let file = fs::File::open(&partial).unwrap();
            publish_verified(file, &partial, &path, &cancel, || {
                if late_cancel {
                    cancel.store(true, Ordering::Relaxed);
                }
                Ok(())
            })
        };
        fs::write(&partial, b"verified").unwrap();
        assert!(publish_file(true).is_err());
        assert!(!path.exists());
        cancel.store(false, Ordering::Relaxed);
        fs::write(&path, b"previous").unwrap();
        assert!(publish_file(false).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"previous");
        fs::remove_file(&path).unwrap();
        let bytes = publish_file(false).unwrap();
        assert_eq!(bytes, 8);
        assert_eq!(fs::read(&path).unwrap(), b"verified");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn partial_zip_path_is_unique_and_cancel_preserves_other_exports() {
        let dir = crate::preferences::unique_temp_path(&std::env::temp_dir().join("export-test"));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("display.v2.zip");
        let other = partial_zip_path(&path);
        let ours = partial_zip_path(&path);
        assert_ne!(other, ours);
        assert_eq!(ours.parent(), Some(dir.as_path()));
        let name = ours.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("display.v2.zip.") && name.ends_with(".partial"));
        fs::write(&other, b"previous").unwrap();
        let mut candidates = [other.clone(), ours.clone()].into_iter();
        let (guard, file) = create_partial(|| candidates.next().unwrap()).unwrap();
        assert_eq!(guard.0, ours);
        assert!(
            publish_verified(file, &guard.0, &path, &AtomicBool::new(true), || Ok(())).is_err()
        );
        drop(guard);
        assert!(!path.exists() && !ours.exists());
        assert_eq!(fs::read(&other).unwrap(), b"previous");
        fs::remove_file(other).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}

#[test]
fn approved_export_never_restarts_bounded_candidate_discovery() {
    let mut page = Page::new(0, "Review".into(), Source::Image("test.png".into()));
    page.regions.push(
        serde_json::from_value(serde_json::json!({
            "kind":"Value", "text":"10%", "remove":true, "numeric_only":true,
            "confidence":0.99, "independently_confirmed":true, "removal_requested":true,
            "rect":{"x":0.1,"y":0.1,"w":0.4,"h":0.12},
            "number_bbox":{"x":0.1,"y":0.1,"w":0.18,"h":0.12}
        }))
        .unwrap(),
    );
    let image = image::DynamicImage::new_rgb8(240, 160);
    let unchanged = page_for_render(&image, page.clone(), Some("verified"));
    assert_eq!(unchanged.regions, page.regions);
    let normalized = page_for_render(&image, page, None);
    assert_eq!(normalized.regions.len(), 2);
    assert!(normalized
        .regions
        .iter()
        .any(|u| u.kind == Kind::Unit && u.text == "%" && !u.remove));
}

#[cfg(test)]
mod selective_integration_tests {
    use super::*;
    #[test]
    fn material_admission_warnings_invalidate_the_export_snapshot() {
        let mut page = Page::new(1, "A".into(), Source::Image("missing-test.png".into()));
        let before = configuration(std::slice::from_ref(&page), &Settings::default());
        page.warnings
            .push("DOCX: composição Word não renderizada".into());
        assert_ne!(before, configuration(&[page], &Settings::default()));
    }
    #[test]
    fn xlsx_budget_is_checked_on_borrowed_text_before_building_rows() {
        let mut used = 0;
        assert!(account_tag_text([&"😀".repeat(16384), "", "", "", ""], &mut used).is_err());
        let mut used = MAX_TAG_METADATA_BYTES - 5;
        assert!(account_tag_text(["x", "", "", "", ""], &mut used).is_err());
        let page = Page::new(0, "test".into(), Source::Image("test.png".into()));
        assert!(build_tag_rows(&page, None, true).unwrap().is_empty());
    }
}
