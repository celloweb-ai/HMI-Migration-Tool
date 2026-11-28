use crate::{
    ingest,
    model::{Kind, Page, Settings},
    ocr, processing,
};
use anyhow::{bail, Context, Result};
use image::{
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
    ImageEncoder, RgbImage,
};
use rust_xlsxwriter::{Color, Format, Workbook};
use serde::Serialize;
use std::{
    collections::BTreeMap,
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
    page.regions
        .iter()
        .filter(|r| r.kind == Kind::Tag)
        .filter_map(|r| {
            let tag = ocr::normalize_tag(&r.text)?;
            let find = |kind| {
                page.regions
                    .iter()
                    .filter(|v| {
                        v.kind == kind
                            && !v.text.trim().is_empty()
                            && v.rect.x >= r.rect.x + r.rect.w - 0.005
                            && (v.rect.y - r.rect.y).abs() < r.rect.h.max(v.rect.h) * 0.7
                            && v.rect.x - r.rect.x < 0.5
                            && !page.regions.iter().any(|other| {
                                other.kind == Kind::Tag
                                    && other.rect.x > r.rect.x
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
                unit: find(Kind::Unit),
                value: find(Kind::Value),
                x: r.rect.x,
                y: r.rect.y,
                w: r.rect.w,
                h: r.rect.h,
            })
        })
        .collect()
}
pub fn tags_text(rows: &[TagRow]) -> String {
    let unique: BTreeMap<_, _> = rows.iter().map(|r| (r.tag.clone(), ())).collect();
    unique.keys().cloned().collect::<Vec<_>>().join("\r\n") + "\r\n"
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
        sheet.write_string((i + 1) as u32, 0, tag)?;
        sheet.write_number((i + 1) as u32, 1, *n as f64)?;
        sheet.write_string(
            (i + 1) as u32,
            2,
            screens.iter().cloned().collect::<Vec<_>>().join("; "),
        )?;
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
            sheet.write_string(row, j as u16, *s)?;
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
    pub bytes: u64,
}
struct Partial(PathBuf);
impl Drop for Partial {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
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
    let partial = path.with_extension("zip.partial");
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
    let total = pages.len();
    for (i, mut p) in pages.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            bail!("Exportação cancelada. Nenhum ZIP final foi gravado.");
        }
        progress(i, total, format!("Processando {}", p.label));
        let result = (|| -> Result<(Option<Vec<u8>>, Option<RgbImage>, Vec<TagRow>)> {
            if !p.analyzed {
                ocr::analyze(&mut p).context(
                    "OCR necessário antes da limpeza; conclua a revisão manual se OCR indisponível",
                )?;
            }
            // Tag data is captured from original OCR before all image transformations.
            let tag_rows = tags(&p);
            let original = ingest::load_for_export(&p.source, &settings)?;
            let clean = processing::clean(&original, &p, &settings);
            drop(original);
            let bg = settings
                .background
                .unwrap_or_else(|| processing::dominant(&clean));
            let output = processing::fit(&clean, settings.size(), bg, &settings);
            drop(clean);
            let mut encoded = vec![];
            if settings.output_format.jpeg() {
                for q in (92..=settings.quality.clamp(92, 95)).rev() {
                    encoded.clear();
                    let mut encoder = JpegEncoder::new_with_quality(&mut encoded, q);
                    encoder.set_icc_profile(include_bytes!("../assets/sRGB.icc").to_vec())?;
                    encoder.encode(
                        output.as_raw(),
                        output.width(),
                        output.height(),
                        image::ExtendedColorType::Rgb8,
                    )?;
                    if encoded.len() < 2_000_000 {
                        break;
                    }
                }
                if encoded.len() >= 2_000_000 {
                    if !settings.output_format.png() {
                        bail!("JPG excede 2 MB na qualidade mínima de 92%; escolha PNG sem perdas ou reduza a resolução");
                    }
                    warnings.push(format!(
                        "{}: JPG excede 2 MB; PNG sem perdas foi preservado no pacote.",
                        p.label
                    ));
                }
            }
            Ok((
                (settings.output_format.jpeg() && encoded.len() < 2_000_000).then_some(encoded),
                settings.output_format.png().then_some(output),
                tag_rows,
            ))
        })();
        match result {
            Ok((jpeg, png, tag_rows)) => {
                let jpeg_bytes = jpeg.as_ref().map(Vec::len);
                let mut files = vec![];
                if let Some(bytes) = jpeg {
                    let name = format!("displays/Tela_{:04}_Clean.jpg", p.id + 1);
                    zip.start_file(&name, options)?;
                    zip.write_all(&bytes)?;
                    files.push(name);
                }
                if let Some(image) = png {
                    let name = format!("displays/Tela_{:04}_Clean.png", p.id + 1);
                    zip.start_file(&name, options)?;
                    let mut encoder = PngEncoder::new(&mut zip);
                    encoder.set_icc_profile(include_bytes!("../assets/sRGB.icc").to_vec())?;
                    encoder.write_image(
                        image.as_raw(),
                        image.width(),
                        image.height(),
                        image::ExtendedColorType::Rgb8,
                    )?;
                    files.push(name);
                }
                manifest_pages.push(serde_json::json!({"file":files[0],"files":files,"bytes":jpeg_bytes,"source":p.source,"label":p.label,"crop":p.crop,"angle_degrees":p.angle,"regions":p.regions}));
                rows.extend(tag_rows);
                warnings.extend(p.warnings.iter().map(|w| format!("{}: {w}", p.label)));
                exported += 1;
            }
            Err(e) => warnings.push(format!("{}: {e:#}", p.label)),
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
    zip.start_file("manifest.json", options)?;
    zip.write_all(&serde_json::to_vec_pretty(&serde_json::json!({"app":"PI Vision Display Extractor","version":env!("CARGO_PKG_VERSION"),"processing":"CPU fast_image_resize Lanczos3; imageproc bilateral/bicubic; nitidez adaptativa; OCR Windows","settings":settings,"pages":manifest_pages,"warnings":warnings,"tags_original":rows}))?)?;
    zip.start_file("LEIA-ME.txt", options)?;
    zip.write_all(format!("PI Vision Display Extractor {version}\r\n\r\n{exported} telas, {unique} tags únicas.\r\nImagens RGB com perfil ICC sRGB. Revisar visualmente a limpeza antes do uso.\r\n\r\n1. Crie um display no PI Vision com a resolução {}x{}.\r\n2. Insira a imagem correspondente como imagem de fundo e bloqueie-o.\r\n3. Use a planilha/TXT de tags originais para configurar os valores dinâmicos.\r\n\r\nCoordenadas da planilha: normalizadas em relação à página/imagem original, antes do recorte e deskew.\r\nNenhuma conexão PI/OT é realizada. Upscale: Lanczos3 + nitidez; não é Real-ESRGAN.\r\n\r\nAvisos:\r\n{}",settings.size().0,settings.size().1,warnings.join("\r\n"),version=env!("CARGO_PKG_VERSION")).as_bytes())?;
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
    fn captures_original_values_and_normalizes_tags() {
        let mut p = Page::new(0, "Tela".into(), Source::Image("x".into()));
        for (text, kind, x) in [
            ("PT-201A", Kind::Tag, 0.1),
            ("14.85", Kind::Value, 0.3),
            ("barg", Kind::Unit, 0.5),
        ] {
            p.regions.push(Region {
                manual: false,
                remove: true,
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
}
