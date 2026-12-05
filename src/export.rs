use crate::{
    ingest,
    model::{Kind, Page, Settings, Source, PIPELINE_VERSION},
    ocr, processing,
};
use anyhow::{bail, Context, Result};
use image::{
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
    ImageEncoder,
};
use rayon::prelude::*;
use rust_xlsxwriter::{Color, Format, Workbook};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use zip::{write::SimpleFileOptions, ZipWriter};

#[derive(Clone, Debug, Serialize)]
pub struct TagRow {
    pub screen: String,
    pub tag: String,
    pub unit: String,
    pub value: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub fn tags(page: &Page) -> Vec<TagRow> {
    let tags_list: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Tag)
        .collect();
    let units_list: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Unit && !r.text.trim().is_empty())
        .collect();
    let values_list: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Value && !r.text.trim().is_empty())
        .collect();

    tags_list
        .iter()
        .filter_map(|r| {
            let tag = ocr::normalize_tag(&r.text)?;
            let find = |candidates: &[&crate::model::Region]| {
                candidates
                    .iter()
                    .copied()
                    .filter(|v| {
                        v.rect.x >= r.rect.x + r.rect.w - 0.005
                            && (v.rect.y - r.rect.y).abs() < r.rect.h.max(v.rect.h) * 0.7
                            && v.rect.x - r.rect.x < 0.5
                            && !tags_list.iter().any(|other| {
                                other.rect.x > r.rect.x
                                    && other.rect.x < v.rect.x
                                    && (other.rect.y - r.rect.y).abs() < r.rect.h
                            })
                    })
                    .min_by(|a, b| a.rect.x.total_cmp(&b.rect.x))
                    .map(|v| v.text.clone())
                    .unwrap_or_default()
            };
            Some(TagRow {
                screen: page.label.clone(),
                tag,
                unit: find(&units_list),
                value: find(&values_list),
                x: r.rect.x,
                y: r.rect.y,
                w: r.rect.w,
                h: r.rect.h,
            })
        })
        .collect()
}
pub fn tags_text(rows: &[TagRow]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let unique: BTreeMap<_, _> = rows.iter().map(|r| (r.tag.clone(), ())).collect();
    unique.keys().cloned().collect::<Vec<_>>().join("\r\n") + "\r\n"
}
fn excel_safe_cell(raw: &str) -> &str {
    // Excel limits strings inside `.xlsx` cells to 32,767 characters (`MaxStringLengthExceeded`).
    const MAX_CHARS: usize = 32_767;
    match raw.char_indices().nth(MAX_CHARS) {
        Some((byte_idx, _)) => &raw[..byte_idx],
        None => raw,
    }
}

pub fn xlsx(rows: &[TagRow]) -> Result<Vec<u8>> {
    let mut wb = Workbook::new();
    let header = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0x124E57))
        .set_font_color(Color::White);
    let mut summary: BTreeMap<String, (usize, std::collections::BTreeSet<String>)> =
        BTreeMap::new();
    for r in rows {
        let v = summary.entry(r.tag.clone()).or_default();
        v.0 += 1;
        v.1.insert(r.screen.clone());
    }
    let sheet = wb.add_worksheet();
    sheet.set_name("Resumo_Unico")?;
    sheet.set_column_width(0, 25.)?;
    sheet.set_column_width(1, 14.)?;
    sheet.set_column_width(2, 65.)?;
    for (i, h) in ["Tag original", "Ocorrências", "Telas"].iter().enumerate() {
        sheet.write_string_with_format(0, i as u16, *h, &header)?;
    }
    for (i, (tag, (n, screens))) in summary.iter().enumerate() {
        sheet.write_string((i + 1) as u32, 0, excel_safe_cell(tag))?;
        sheet.write_number((i + 1) as u32, 1, *n as f64)?;
        let joined = screens.iter().cloned().collect::<Vec<_>>().join("; ");
        sheet.write_string((i + 1) as u32, 2, excel_safe_cell(&joined))?;
    }
    sheet.set_freeze_panes(1, 0)?;
    sheet.autofilter(0, 0, summary.len().max(1) as u32, 2)?;
    let sheet = wb.add_worksheet();
    sheet.set_name("Detalhado_Por_Tela")?;
    sheet.set_column_width(0, 55.)?;
    sheet.set_column_range_width(1, 3, 22.)?;
    sheet.set_column_range_width(4, 7, 18.)?;
    for (i, h) in [
        "Tela / origem",
        "Tag original",
        "Unidade original",
        "Valor original",
        "X normalizado",
        "Y normalizado",
        "Largura norm.",
        "Altura norm.",
    ]
    .iter()
    .enumerate()
    {
        sheet.write_string_with_format(0, i as u16, *h, &header)?;
    }
    for (i, r) in rows.iter().enumerate() {
        let row = (i + 1) as u32;
        for (j, s) in [&r.screen, &r.tag, &r.unit, &r.value].iter().enumerate() {
            sheet.write_string(row, j as u16, excel_safe_cell(s))?;
        }
        for (j, n) in [r.x, r.y, r.w, r.h].iter().enumerate() {
            sheet.write_number(row, (j + 4) as u16, *n as f64)?;
        }
    }
    sheet.set_freeze_panes(1, 1)?;
    sheet.autofilter(0, 0, rows.len().max(1) as u32, 7)?;
    Ok(wb.save_to_buffer()?)
}

#[derive(Clone, Debug, Serialize)]
pub struct ExportReport {
    pub path: PathBuf,
    pub requested: usize,
    pub exported: usize,
    pub failed: usize,
    pub tags: usize,
    pub warnings: Vec<String>,
    pub filters_applied: Vec<String>,
    pub bytes: u64,
}
struct Partial(PathBuf);
impl Drop for Partial {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub fn blocking_regions(page: &Page) -> usize {
    page.regions.iter().filter(|r| r.blocks_export()).count()
}

pub fn validate_for_export(pages: &[Page], settings: &Settings) -> Vec<String> {
    if !settings.remove_values {
        return Vec::new();
    }
    pages
        .iter()
        .filter_map(|p| {
            let blocked = blocking_regions(p);
            (blocked > 0).then(|| format!("{} ({blocked})", p.label))
        })
        .collect()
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
        .filter(|r| r.kind == Kind::Label && r.rect.valid())
        .filter_map(|r| {
            let local = r.rect.local(page.crop);
            let txt = r.text.trim();
            if local.valid() && local.y < 0.14 && txt.len() >= 6 && !txt.contains("..") {
                Some((txt.len(), local.w, txt))
            } else {
                None
            }
        })
        .max_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)))
        .map(|(_, _, t)| t)
        .unwrap_or_else(|| page.label.as_str());
    let clean_title = sanitize_title_token(banner_title);
    if clean_title.is_empty() {
        format!("page_{num:04}")
    } else {
        format!("page_{num:04}_{clean_title}")
    }
}

fn partial_zip_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".partial");
    PathBuf::from(os)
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
    let input_buffers = if settings.onnx_seg_mode == crate::model::OnnxSegMode::Off {
        12
    } else {
        24
    };
    let (w, h) = settings.size();
    source_pixels * input_buffers + u64::from(w) * u64::from(h) * 12 + 32 * 1024 * 1024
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
    if path.exists() {
        bail!("O destino já existe. Escolha outro nome para preservar o ZIP anterior.");
    }
    if pages.is_empty() {
        bail!("Selecione pelo menos uma tela");
    }
    let blocked = validate_for_export(&pages, &settings);
    if !blocked.is_empty() {
        bail!(
            "Exportação bloqueada: existem áreas genéricas selecionadas para remoção sem confirmação numérica ({}). Reexecute o OCR ou confirme/remova essas regiões na revisão.",
            blocked.join("; ")
        );
    }
    let partial = partial_zip_path(path);
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&partial)
        .context("Não foi possível criar o ZIP temporário; escolha outro destino")?;
    let guard = Partial(partial.clone());
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut rows = vec![];
    let mut warnings = vec![];
    let mut exported = 0;
    let mut manifest_pages = vec![];
    let mut used_stems = HashSet::new();
    let mut filters_seen = std::collections::BTreeSet::new();
    let total = pages.len();

    struct RenderedPage {
        page: Page,
        stem: String,
        jpeg: Option<Vec<u8>>,
        png_bytes: Option<Vec<u8>>,
        tags: Vec<TagRow>,
        extra_warnings: Vec<String>,
        qa_gate: crate::experion_theme::QaGateReport,
        post_report: processing::PostProcessReport,
        onnx_seg_applied: bool,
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
                if p.needs_ocr() {
                    ocr::analyze(&mut p).context(
                        "OCR necessário antes da limpeza; conclua a revisão manual se OCR indisponível",
                    )?;
                    let blocked_now = blocking_regions(&p);
                    if settings_ref.remove_values && blocked_now > 0 {
                        bail!(
                            "Página possui {blocked_now} região(ões) genérica(s) sem confirmação numérica após OCR"
                        );
                    }
                }
                let source_version = p.source.version()?;
                anyhow::ensure!(
                    p.analysis_source_version.is_none_or(|v| v == source_version),
                    "O arquivo de origem mudou durante a exportação. Refaça a revisão."
                );
                check_cancel()?;
                let tag_rows = tags(&p);
                let stem = display_stem(&p, *i);
                let original = ingest::load_for_export(&p.source, settings_ref)?;
                anyhow::ensure!(p.source.version()? == source_version, "O arquivo de origem mudou durante a exportação. Refaça a revisão.");
                check_cancel()?;
                let processed = processing::clean_with_geometry(&original, &p, settings_ref, None);
                let title_end = processed.fitted_title_end(settings_ref.size());
                let onnx_seg_applied = processed.onnx_seg_applied;
                let clean = processed.image;
                drop(original);
                check_cancel()?;
                let bg = if settings_ref.experion_monochrome {
                    processing::dominant(&clean)
                } else {
                    settings_ref
                        .background
                        .unwrap_or_else(|| processing::dominant(&clean))
                };
                let (output, mut post_report) =
                    processing::fit_with_report(&clean, settings_ref.size(), bg, settings_ref);
                if onnx_seg_applied {
                    post_report.filters_applied.insert(0, crate::hmi_seg::FILTER_DESCRIPTION.into());
                }
                let size = settings_ref.size();
                drop(clean);
                anyhow::ensure!(p.source.version()? == source_version, "O arquivo de origem mudou durante a exportação. Refaça a revisão.");
                let qa_gate =
                    crate::experion_theme::run_qa_gate_for_page(&output, &p, size, title_end);

                let mut extra_warnings = vec![];
                if !qa_gate.passed {
                    extra_warnings.push(format!(
                        "{}: QA Gate — {}",
                        p.label,
                        qa_gate.reasons.join("; ")
                    ));
                }
                check_cancel()?;
                let mut encoded_jpg = vec![];
                if settings_ref.output_format.jpeg() {
                    for q in (92..=settings_ref.quality.clamp(92, 95)).rev() {
                        encoded_jpg.clear();
                        let mut encoder = JpegEncoder::new_with_quality(&mut encoded_jpg, q);
                        encoder.set_icc_profile(icc.to_vec())?;
                        encoder.encode(
                            output.as_raw(),
                            output.width(),
                            output.height(),
                            image::ExtendedColorType::Rgb8,
                        )?;
                        if encoded_jpg.len() < 2_000_000 {
                            break;
                        }
                    }
                    if encoded_jpg.len() >= 2_000_000 {
                        if !settings_ref.output_format.png() {
                            bail!("JPG excede 2 MB na qualidade mínima de 92%; escolha PNG sem perdas ou reduza a resolução");
                        }
                        extra_warnings.push(format!(
                            "{}: JPG excede 2 MB; PNG sem perdas foi preservado no pacote.",
                            p.label
                        ));
                    }
                }
                check_cancel()?;
                let png_bytes = if settings_ref.output_format.png() {
                    let mut buf = Vec::new();
                    let mut encoder = PngEncoder::new(&mut buf);
                    encoder.set_icc_profile(icc.to_vec())?;
                    encoder.write_image(
                        output.as_raw(),
                        output.width(),
                        output.height(),
                        image::ExtendedColorType::Rgb8,
                    )?;
                    Some(buf)
                } else {
                    None
                };

                Ok(RenderedPage {
                    page: p,
                    stem,
                    jpeg: (settings_ref.output_format.jpeg() && encoded_jpg.len() < 2_000_000)
                        .then_some(encoded_jpg),
                    png_bytes,
                    tags: tag_rows,
                    extra_warnings,
                    qa_gate,
                    post_report,
                    onnx_seg_applied,
                })
            })
            .collect();

        for (offset, res) in results.into_iter().enumerate() {
            let label_fallback = chunk[offset].1.label.clone();
            match res {
                Ok(rp) => {
                    let mut unique_stem = rp.stem;
                    let mut dup = 2usize;
                    while !used_stems.insert(unique_stem.clone()) {
                        unique_stem = format!("page_{:04}_{dup}", chunk[offset].0 + 1);
                        dup += 1;
                    }
                    let mut files = vec![];
                    let mut jpeg_bytes = 0usize;
                    let mut png_len = 0usize;
                    if let Some(jpeg) = rp.jpeg {
                        let name = format!("displays/{unique_stem}.jpg");
                        jpeg_bytes = jpeg.len();
                        zip.start_file(&name, options)?;
                        zip.write_all(&jpeg)?;
                        files.push(name);
                    }
                    if let Some(png_raw) = rp.png_bytes {
                        let name = format!("displays/{unique_stem}.png");
                        png_len = png_raw.len();
                        zip.start_file(&name, options)?;
                        zip.write_all(&png_raw)?;
                        files.push(name);
                    }
                    let primary_bytes = if jpeg_bytes > 0 { jpeg_bytes } else { png_len };
                    manifest_pages.push(serde_json::json!({
                        "file": files.first().cloned().unwrap_or_default(),
                        "files": files,
                        "bytes": primary_bytes,
                        "source": rp.page.source,
                        "label": rp.page.label,
                        "crop": rp.page.crop,
                        "angle_degrees": rp.page.angle,
                        "analysis_source_version": rp.page.analysis_source_version,
                        "onnx_seg_applied": rp.onnx_seg_applied,
                        "qa_gate": rp.qa_gate,
                        "filters_applied": rp.post_report.filters_applied,
                        "regions": rp.page.regions
                    }));
                    filters_seen.extend(rp.post_report.filters_applied);
                    rows.extend(rp.tags);
                    warnings.extend(rp.extra_warnings);
                    warnings.extend(
                        rp.page
                            .warnings
                            .iter()
                            .map(|w| format!("{}: {w}", rp.page.label)),
                    );
                    exported += 1;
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
    let unique = rows
        .iter()
        .map(|r| &r.tag)
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    if settings.txt {
        zip.start_file("tags/Lista_Tags_Original.txt", options)?;
        zip.write_all(tags_text(&rows).as_bytes())?;
    }
    if settings.xlsx {
        zip.start_file("tags/Lista_Tags_Original.xlsx", options)?;
        zip.write_all(&xlsx(&rows)?)?;
    }
    let filters_summary: Vec<String> = filters_seen.into_iter().collect();
    zip.start_file("manifest.json", options)?;
    zip.write_all(&serde_json::to_vec_pretty(&serde_json::json!({
        "app": crate::branding::APP_NAME,
        "version": env!("CARGO_PKG_VERSION"),
        "pipeline_version": PIPELINE_VERSION,
        "processing": "Recorte/chrome -> segmentação ONNX v10 opcional -> denoise opcional -> limpeza OCR/CV e Area Filter -> limpeza/proteção ONNX -> paleta/fundo/geometria -> Real-ESRGAN / Lanczos3 -> Background Snap -> Dark-Boost -> Unsharp Mask -> Grayscale Guard; OCR Paddle PP-OCRv5 + OCRS + PDFium",
        "filters_summary": filters_summary,
        "settings": settings,
        "pages": manifest_pages,
        "warnings": warnings,
        "tags_original": rows
    }))?)?;
    zip.start_file("LEIA-ME.txt", options)?;
    zip.write_all(
        format!(
            "{app} {version}\r\n\r\n{exported} telas, {unique} tags únicas.\r\nImagens RGB com perfil ICC sRGB. Revisar visualmente a limpeza antes do uso.\r\n\r\n1. Crie um display no PI Vision com a resolução {}x{}.\r\n2. Insira a imagem correspondente (JPG ou PNG) como imagem de fundo e bloqueie-o.\r\n3. Use a planilha/TXT de tags originais para configurar os valores dinâmicos.\r\n\r\nCoordenadas da planilha: normalizadas em relação à página/imagem original, antes do recorte e deskew.\r\nFiltros aplicados: {filters}\r\nNenhuma conexão PI/OT é realizada.\r\n\r\nAvisos:\r\n{warns}",
            settings.size().0,
            settings.size().1,
            filters = filters_summary.join(" · "),
            warns = warnings.join("\r\n"),
            version = env!("CARGO_PKG_VERSION"),
            app = crate::branding::APP_NAME
        )
        .as_bytes(),
    )?;
    let file = zip.finish()?;
    file.sync_all()?;
    drop(file);
    if cancel.load(Ordering::Relaxed) {
        bail!("Exportação cancelada");
    }
    // Atomic publication without overwriting a destination created concurrently.
    publish(&partial, path)
        .context("Não foi possível publicar o ZIP sem sobrescrever o destino")?;
    drop(guard);
    let bytes = path.metadata()?.len();
    progress(total, total, "Pacote pronto".into());
    Ok(ExportReport {
        path: path.to_path_buf(),
        requested: total,
        exported,
        failed: total - exported,
        tags: unique,
        warnings,
        filters_applied: filters_summary,
        bytes,
    })
}

#[cfg(windows)]
fn publish(source: &Path, destination: &Path) -> Result<()> {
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
fn publish(source: &Path, destination: &Path) -> Result<()> {
    fs::hard_link(source, destination)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BoxN, Region, Source};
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
            resolution: 3,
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
                engines_agreed: kind == Kind::Value,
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
        let data = xlsx(&rows).unwrap();
        assert!(data.starts_with(b"PK"));
    }

    #[test]
    fn xlsx_truncates_oversized_cell_strings_without_failing() {
        let mut rows = Vec::new();
        for i in 0..900 {
            rows.push(TagRow {
                screen: format!("Screen_With_A_Very_Long_Experion_Display_Name_{i:04}.pdf"),
                tag: "PT-101".into(),
                unit: "Barg".into(),
                value: "14.85".into(),
                x: 0.1,
                y: 0.2,
                w: 0.1,
                h: 0.03,
            });
        }
        let data = xlsx(&rows).unwrap();
        assert!(data.starts_with(b"PK"));
    }

    #[test]
    fn export_blocks_unconfirmed_generic_region_and_is_deterministic_on_batch() {
        use image::{Rgb, RgbImage};
        let dir =
            std::env::temp_dir().join(format!("pi_vision_export_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut img = RgbImage::from_pixel(240, 120, Rgb([217, 217, 217]));
        for y in 40..60 {
            for x in 90..115 {
                img.put_pixel(x, y, Rgb([20, 40, 120]));
            }
        }
        let img1 = dir.join("s1.png");
        let img2 = dir.join("s2.png");
        img.save(&img1).unwrap();
        img.save(&img2).unwrap();

        let make_page = |id, label: &str, path: PathBuf, confirmed: bool| {
            let mut p = Page::new(id, label.into(), Source::Image(path));
            p.analyzed = true;
            p.pipeline_version = PIPELINE_VERSION;
            p.regions = vec![
                Region {
                    manual: false,
                    remove: false,
                    numeric_only: false,
                    number_bbox: None,
                    confidence: Some(0.95),
                    engines_agreed: true,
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
                    engines_agreed: confirmed,
                    text: if confirmed {
                        "12.5".into()
                    } else {
                        String::new()
                    },
                    rect: BoxN {
                        x: 0.35,
                        y: 0.32,
                        w: 0.16,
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
                    engines_agreed: true,
                    text: "Bar".into(),
                    rect: BoxN {
                        x: 0.55,
                        y: 0.35,
                        w: 0.1,
                        h: 0.1,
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

        let preserved_generic = dir.join("preserved_generic.zip");
        let preserved_report = export(
            vec![make_page(0, "Tela_Preservada", img1.clone(), false)],
            Settings {
                remove_values: false,
                onnx_seg_mode: crate::model::OnnxSegMode::Off,
                ..Settings::default()
            },
            &preserved_generic,
            Arc::new(AtomicBool::new(false)),
            |_, _, _| {},
        )
        .unwrap();
        assert_eq!(
            preserved_report.exported, 1,
            "Disabled numeric removal must not be blocked by inactive masks"
        );

        let zip_a = dir.join("out_a.zip");
        let zip_b = dir.join("out_b.zip");
        let batch = vec![
            make_page(0, "Tela_1", img1, true),
            make_page(1, "Tela_2", img2, true),
        ];
        let settings = Settings {
            output_format: crate::model::OutputFormat::Both,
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
        let names: Vec<String> = (0..za.len())
            .map(|i| za.by_index(i).unwrap().name().unwrap().into_owned())
            .collect();
        for name in names {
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
    fn partial_zip_path_preserves_dots_and_empty_tags_text_is_empty() {
        assert_eq!(
            partial_zip_path(Path::new("display.v2.zip")),
            PathBuf::from("display.v2.zip.partial")
        );
        assert_eq!(tags_text(&[]), "");
    }
}
