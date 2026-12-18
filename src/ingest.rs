use crate::model::{BoxN, Page, Source, SourceVersion};
mod color;
mod docx;
use anyhow::{bail, Context, Result};
use image::{DynamicImage, ImageDecoder, ImageReader};
use pdfium_render::prelude::*;
use quick_xml::{events::Event, Reader};
use std::{
    cell::RefCell,
    collections::HashMap,
    fs::File,
    io::{Cursor, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

pub const MAX_PIXELS: u64 = 36_000_000;
pub(crate) const SUPPORTED_EXTENSIONS: &[&str] =
    &["pdf", "docx", "png", "jpg", "jpeg", "bmp", "tif", "tiff"];
pub(crate) const MAX_SOURCE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_MEMBER: u64 = 80 * 1024 * 1024;
static PDFIUM: OnceLock<Pdfium> = OnceLock::new();
static PDFIUM_INIT: Mutex<()> = Mutex::new(());

pub fn pdfium() -> Result<&'static Pdfium> {
    if let Some(pdf) = PDFIUM.get() {
        return Ok(pdf);
    }
    let _initializing = PDFIUM_INIT
        .lock()
        .map_err(|_| anyhow::anyhow!("Inicialização PDFium interrompida"))?;
    if let Some(pdf) = PDFIUM.get() {
        return Ok(pdf);
    }
    let exe_path = std::env::current_exe()?;
    let exe = exe_path
        .parent()
        .context("Diretório do executável inválido")?
        .to_path_buf();
    let candidates = [
        exe.join("pdfium.dll"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("runtime/pdfium.dll"),
    ];
    let mut errors = vec![];
    for p in candidates {
        if p.exists() {
            match Pdfium::bind_to_library(&p) {
                Ok(bindings) => {
                    let _ = PDFIUM.set(Pdfium::new(bindings));
                    return Ok(PDFIUM.get().unwrap());
                }
                Err(error) => errors.push(library_error(&p, &format!("{error:?}"))),
            }
        }
    }
    if !errors.is_empty() {
        bail!("{}", errors.join("\n"));
    }
    bail!("pdfium.dll ausente. Mantenha a DLL distribuída junto do executável.")
}

fn library_error(path: &Path, detail: &str) -> String {
    let compact: String = detail.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.contains("source:32") {
        format!("PDFium temporariamente em uso por outro processo (Windows 32): {}. Aguarde o término da cópia/atualização do aplicativo e tente novamente. Esse aviso não significa que a DLL está corrompida.",path.display())
    } else {
        format!("Não foi possível carregar PDFium em {}. Mantenha a DLL x64 fornecida junto do executável. Detalhes: {detail}",path.display())
    }
}

struct OpenDocument {
    path: PathBuf,
    version: SourceVersion,
    document: PdfDocument<'static>,
}
thread_local! { static DOCUMENTS: RefCell<Vec<OpenDocument>> = const { RefCell::new(Vec::new()) }; }

pub fn release_thread_documents() {
    DOCUMENTS.with(|cache| cache.borrow_mut().clear());
}

pub fn with_document<T>(
    path: &Path,
    read: impl FnOnce(&PdfDocument<'static>) -> Result<T>,
) -> Result<T> {
    let version = Source::Pdf {
        path: path.to_owned(),
        page: 0,
    }
    .version()?;
    DOCUMENTS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(index) = cache
            .iter()
            .position(|entry| entry.path == path && entry.version == version)
        {
            let entry = cache.remove(index);
            cache.push(entry);
        } else {
            cache.retain(|entry| entry.path != path);
            // Keep at most two open documents, preserving PDFium's parsed objects across pages.
            if cache.len() >= 2 {
                cache.remove(0);
            }
            let document = pdfium()?
                .load_pdf_from_file(path, None)
                .context("Não foi possível abrir PDF (protegido, em uso ou inválido)")?;
            cache.push(OpenDocument {
                path: path.to_path_buf(),
                version,
                document,
            });
        }
        read(&cache.last().unwrap().document)
    })
}

fn enforce_source_size(path: &Path) -> Result<()> {
    if path.metadata()?.len() > MAX_SOURCE_BYTES {
        bail!("Arquivo excede 512 MiB");
    }
    Ok(())
}

fn open_docx_archive(path: &Path) -> Result<zip::ZipArchive<File>> {
    enforce_source_size(path)?;
    let ar = zip::ZipArchive::new(File::open(path)?)?;
    if ar.len() > 20000 {
        bail!("DOCX contém mais de 20.000 membros");
    }
    Ok(ar)
}

fn read_docx_relationships(ar: &mut zip::ZipArchive<File>) -> Result<HashMap<String, String>> {
    let mut targets = HashMap::new();
    if let Ok(xml) = member_bytes(ar, "word/_rels/document.xml.rels") {
        let mut reader = Reader::from_reader(xml.as_slice());
        loop {
            match reader.read_event()? {
                Event::Empty(e) | Event::Start(e) if e.local_name().as_ref() == b"Relationship" => {
                    let mut id = String::new();
                    let mut target = String::new();
                    let mut external = false;
                    for a in e.attributes().flatten() {
                        let v = a
                            .decoded_and_normalized_value(
                                quick_xml::XmlVersion::Implicit1_0,
                                reader.decoder(),
                            )?
                            .into_owned();
                        match a.key.as_ref() {
                            b"Id" => id = v,
                            b"Target" => target = v,
                            b"TargetMode" => external = v == "External",
                            _ => (),
                        }
                    }
                    if !external {
                        if let Some(normalized) = normalize_docx_media_target(&target) {
                            targets.insert(id, normalized);
                        }
                    }
                }
                Event::Eof => break,
                _ => (),
            }
        }
    }
    Ok(targets)
}

fn blip_embed_target<'a>(
    e: &quick_xml::events::BytesStart<'_>,
    decoder: quick_xml::Decoder,
    targets: &'a HashMap<String, String>,
) -> Result<Option<&'a String>> {
    for a in e.attributes().flatten() {
        if a.key.local_name().as_ref() == b"embed" {
            let val =
                a.decoded_and_normalized_value(quick_xml::XmlVersion::Implicit1_0, decoder)?;
            if let Some(m) = targets.get(val.as_ref()) {
                return Ok(Some(m));
            }
        }
    }
    Ok(None)
}

fn member_bytes(archive: &mut zip::ZipArchive<File>, name: &str) -> Result<Vec<u8>> {
    let mut f = archive.by_name(name)?;
    if f.size() > MAX_MEMBER {
        bail!("Imagem/XML maior que o limite de 80 MiB: {name}");
    }
    let mut b = Vec::new();
    f.by_ref().take(MAX_MEMBER + 1).read_to_end(&mut b)?;
    if b.len() as u64 > MAX_MEMBER {
        bail!("Membro ZIP excede o limite");
    }
    Ok(b)
}

/// Resolves a relationship `Target` inside `word/_rels/document.xml.rels` into a normalized
/// ZIP archive path under `word/media/` (blocking traversal and backslashes).
fn normalize_docx_media_target(target: &str) -> Option<String> {
    let clean = target.replace('\\', "/");
    if clean.contains("..") {
        return None;
    }
    let clean = clean.trim_start_matches("./");
    let full = if let Some(rest) = clean.strip_prefix('/') {
        rest.to_owned()
    } else if clean.starts_with("word/") {
        clean.to_owned()
    } else {
        format!("word/{clean}")
    };
    full.starts_with("word/media/").then_some(full)
}

pub fn import(path: &Path, start: usize) -> Result<Vec<Page>> {
    let absolute = path.canonicalize()?;
    let path = absolute.as_path();
    enforce_source_size(path)?;
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let mut pages = vec![];
    match ext.as_str() {
        "pdf" => {
            let count = with_document(path, |doc| Ok(doc.pages().len()))?;
            anyhow::ensure!(
                usize::from(count) <= crate::session::MAX_PAGES,
                "Documento excede 10.000 páginas"
            );
            for i in 0..count {
                pages.push(Page::new(
                    start + pages.len(),
                    format!("{file} · Pág. {}", i + 1),
                    Source::Pdf {
                        path: path.to_path_buf(),
                        page: i,
                    },
                ));
            }
        }
        "docx" => {
            let mut ar = open_docx_archive(path)?;
            let targets = read_docx_relationships(&mut ar)?;
            let mut figures = if let Ok(xml) = member_bytes(&mut ar, "word/document.xml") {
                docx::figures(&xml, &targets)?
            } else {
                vec![]
            };
            if figures.is_empty() {
                let mut names: Vec<_> = ar
                    .file_names()
                    .collect::<std::result::Result<Vec<_>, _>>()?
                    .into_iter()
                    .filter(|n| n.starts_with("word/media/"))
                    .map(|n| n.into_owned())
                    .collect();
                names.sort();
                figures = names
                    .into_iter()
                    .map(|member| docx::Figure {
                        member,
                        ..Default::default()
                    })
                    .collect();
            }
            let mut discarded = Vec::new();
            for (occurrence, figure) in figures.into_iter().enumerate() {
                let n = figure.member;
                let ext = n.rsplit('.').next().unwrap_or("").to_lowercase();
                if !["png", "jpg", "jpeg", "bmp", "tif", "tiff"].contains(&ext.as_str()) {
                    continue;
                }
                let usable = (|| -> Result<()> {
                    let bytes = member_bytes(&mut ar, &n)?;
                    let decoded =
                        decode(ImageReader::new(Cursor::new(bytes)).with_guessed_format()?)?;
                    docx::apply(decoded, figure.transform)?;
                    Ok(())
                })();
                if let Err(error) = usable {
                    discarded.push(format!("Figura {} ({n}): {error:#}", occurrence + 1));
                    continue;
                }
                pages.push(Page::new(
                    start + pages.len(),
                    format!("{file} · Fig. {}", occurrence + 1),
                    Source::Docx {
                        path: path.to_path_buf(),
                        member: n,
                        occurrence: Some(occurrence),
                        transform: figure.transform,
                    },
                ));
            }
            if pages.is_empty() {
                bail!(
                    "DOCX sem imagens raster decodificáveis. {}",
                    discarded.join("; ")
                );
            }
            if !discarded.is_empty() {
                let warning = format!(
                    "DOCX: {} figura(s) ilegível(is) descartada(s). {}",
                    discarded.len(),
                    discarded.join("; ")
                );
                for page in &mut pages {
                    page.warnings.push(warning.clone());
                }
            }
        }
        "jpg" | "jpeg" | "png" | "bmp" | "tif" | "tiff" => {
            let source = Source::Image(path.to_path_buf());
            let version = source.version()?;
            let reader = ImageReader::open(path)?.with_guessed_format()?;
            if reader.format() == Some(image::ImageFormat::Tiff) {
                require_single_tiff_frame(path)?;
            }
            let image =
                decode(reader).context("Imagem raster ilegível; nenhum item foi importado")?;
            validate_dimensions(image.width(), image.height())?;
            anyhow::ensure!(
                source.version()? == version,
                "A origem mudou durante a importação"
            );
            pages.push(Page::new(start, file.to_string(), source));
        }
        _ => bail!("Formato não suportado: {ext}"),
    }
    Ok(pages)
}

/// Detect multipage Classic TIFF and BigTIFF before silently admitting frame one.
fn require_single_tiff_frame(path: &Path) -> Result<()> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let mut header = [0u8; 8];
    file.read_exact(&mut header)?;
    let little = match &header[..2] {
        b"II" => true,
        b"MM" => false,
        _ => bail!("Cabeçalho TIFF inválido"),
    };
    let word = |b: [u8; 2]| {
        if little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        }
    };
    let long = |b: [u8; 4]| {
        if little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        }
    };
    let wide = |b: [u8; 8]| {
        if little {
            u64::from_le_bytes(b)
        } else {
            u64::from_be_bytes(b)
        }
    };
    let big = word([header[2], header[3]]) == 43;
    let first = if big {
        anyhow::ensure!(
            word([header[4], header[5]]) == 8 && header[6..8] == [0, 0],
            "BigTIFF inválido"
        );
        let mut bytes = [0; 8];
        file.read_exact(&mut bytes)?;
        wide(bytes)
    } else {
        anyhow::ensure!(word([header[2], header[3]]) == 42, "TIFF inválido");
        u64::from(long(header[4..8].try_into()?))
    };
    anyhow::ensure!(
        first > 0 && first < length,
        "Diretório TIFF fora do arquivo"
    );
    file.seek(SeekFrom::Start(first))?;
    let count = if big {
        let mut b = [0; 8];
        file.read_exact(&mut b)?;
        wide(b)
    } else {
        let mut b = [0; 2];
        file.read_exact(&mut b)?;
        u64::from(word(b))
    };
    let next = count
        .checked_mul(if big { 20 } else { 12 })
        .and_then(|n| first.checked_add(if big { 8 } else { 2 })?.checked_add(n))
        .context("Diretório TIFF excessivo")?;
    anyhow::ensure!(
        next.checked_add(if big { 8 } else { 4 })
            .is_some_and(|end| end <= length),
        "Diretório TIFF truncado"
    );
    file.seek(SeekFrom::Start(next))?;
    let following = if big {
        let mut b = [0; 8];
        file.read_exact(&mut b)?;
        wide(b)
    } else {
        let mut b = [0; 4];
        file.read_exact(&mut b)?;
        u64::from(long(b))
    };
    anyhow::ensure!(following == 0,
        "TIFF multipágina não é importado parcialmente. Separe os quadros em PNG/TIFF individuais e adicione-os como lote.");
    Ok(())
}

pub fn load(source: &Source, max_width: u32) -> Result<DynamicImage> {
    load_scaled(source, max_width, 400., 6500)
}
/// Canonical pixels for OCR, review and export; thumbnail limits never enter this path.
pub fn load_native(source: &Source) -> Result<DynamicImage> {
    load_scaled(source, 16000, 600., 16000)
}

pub(crate) fn opaque(image: &DynamicImage, background: [u8; 3]) -> image::RgbImage {
    if !image.color().has_alpha() {
        return image.to_rgb8();
    }
    image::RgbImage::from_fn(image.width(), image.height(), |x, y| {
        use image::GenericImageView;
        let p = image.get_pixel(x, y);
        let alpha = u32::from(p[3]);
        image::Rgb(std::array::from_fn(|c| {
            ((u32::from(p[c]) * alpha + u32::from(background[c]) * (255 - alpha) + 127) / 255) as u8
        }))
    })
}

fn validate_dimensions(w: u32, h: u32) -> Result<()> {
    anyhow::ensure!(
        w > 0 && h > 0 && w <= 16000 && h <= 16000,
        "Dimensões da imagem excedem o limite de 16.000 pixels por eixo"
    );
    anyhow::ensure!(
        u64::from(w) * u64::from(h) <= MAX_PIXELS,
        "Imagem excede 36 milhões de pixels"
    );
    Ok(())
}

fn load_scaled(source: &Source, max_width: u32, dpi: f32, max_side: u32) -> Result<DynamicImage> {
    let img = match source {
        Source::Pdf { path, page } => with_document(path, |doc| {
            let page = doc.pages().get(*page)?;
            let page_w = page.width().value;
            let page_h = page.height().value;
            if !page_w.is_finite() || !page_h.is_finite() || page_w <= 0. || page_h <= 0. {
                bail!("Página PDF com dimensões inválidas");
            }
            // Native PDF antialiasing is sampled before the final Lanczos reduction.
            let width = ((page_w * dpi / 72.).ceil() as u32)
                .min(max_width)
                .min(max_side)
                .max(1);
            let height = (((page_h / page_w) * width as f32).ceil() as u64).max(1);
            let total_pixels = height.saturating_mul(u64::from(width));
            let width = if total_pixels > MAX_PIXELS {
                ((width as f64 * (MAX_PIXELS as f64 / total_pixels as f64).sqrt()) as u32).max(1)
            } else {
                width
            };
            let bitmap = page.render_with_config(
                &PdfRenderConfig::new()
                    .set_target_width(width as i32)
                    .set_maximum_height(max_side as i32),
            )?;
            Ok(bitmap.as_image())
        })?,
        Source::Image(path) => decode(ImageReader::open(path)?.with_guessed_format()?)?,
        Source::Docx {
            path,
            member,
            transform,
            ..
        } => {
            let mut ar = open_docx_archive(path)?;
            let b = member_bytes(&mut ar, member)?;
            docx::apply(
                decode(ImageReader::new(Cursor::new(b)).with_guessed_format()?)?,
                *transform,
            )?
        }
    };
    let img = if img.color().has_alpha() {
        DynamicImage::ImageRgb8(opaque(&img, [255; 3]))
    } else {
        img
    };
    if img.width() == 0 || img.height() == 0 {
        bail!("Imagem vazia");
    }
    if img.width() > max_width || img.height() > max_side {
        Ok(img.resize(max_width, max_side, image::imageops::FilterType::Triangle))
    } else {
        Ok(img)
    }
}

fn decode<R: std::io::BufRead + std::io::Seek>(mut reader: ImageReader<R>) -> Result<DynamicImage> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16000);
    limits.max_image_height = Some(16000);
    limits.max_alloc = Some(180 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    validate_dimensions(w, h)?;
    let orientation = decoder.orientation().ok();
    let profile = decoder
        .icc_profile()
        .context("Não foi possível ler o perfil ICC")?;
    let mut img = color::to_srgb(DynamicImage::from_decoder(decoder)?, profile.as_deref())?;
    if let Some(orientation) = orientation {
        img.apply_orientation(orientation);
    }
    Ok(img)
}

#[derive(Clone, Debug)]
pub struct PdfTextToken {
    pub text: String,
    pub rect: BoxN,
    pub chars: Vec<(char, BoxN)>,
}

/// Extract native PDF character geometry inside `crop`, returning crop-local normalized tokens.
pub fn extract_pdf_text_tokens(source: &Source, crop: BoxN) -> Result<Vec<PdfTextToken>> {
    let Source::Pdf { path, page: index } = source else {
        return Ok(vec![]);
    };
    with_document(path, |doc| {
        let pdf = doc.pages().get(*index)?;
        let (width, height) = (pdf.width().value, pdf.height().value);
        if !width.is_finite()
            || !height.is_finite()
            || width <= 0.
            || height <= 0.
            || !crop.w.is_finite()
            || !crop.h.is_finite()
            || crop.w <= 0.
            || crop.h <= 0.
        {
            return Ok(vec![]);
        }
        let text_page = pdf.text()?;
        // Use PDFium's own page-to-device transform (including /Rotate and CropBox).
        // A large square device preserves subpixel precision in normalized coordinates
        // without allocating a bitmap or depending on the chosen render resolution.
        const DEVICE: i32 = 100_000;
        let coordinates = PdfRenderConfig::new().set_target_size(DEVICE, DEVICE);
        let mut tokens = Vec::new();
        let mut cur_chars: Vec<(char, BoxN)> = Vec::new();
        let mut cur_text = String::new();
        let mut previous_raw: Option<(f32, f32, f32, f32)> = None;

        let flush = |cur_text: &mut String,
                     cur_chars: &mut Vec<(char, BoxN)>,
                     tokens: &mut Vec<PdfTextToken>| {
            if cur_chars.is_empty() {
                cur_text.clear();
                return;
            }
            let x0 = cur_chars.iter().map(|(_, b)| b.x).fold(1.0_f32, f32::min);
            let y0 = cur_chars.iter().map(|(_, b)| b.y).fold(1.0_f32, f32::min);
            let x1 = cur_chars
                .iter()
                .map(|(_, b)| b.x + b.w)
                .fold(0.0_f32, f32::max);
            let y1 = cur_chars
                .iter()
                .map(|(_, b)| b.y + b.h)
                .fold(0.0_f32, f32::max);
            let rect = BoxN {
                x: x0.clamp(0., 1.),
                y: y0.clamp(0., 1.),
                w: (x1 - x0).max(0.0001).min(1. - x0.clamp(0., 1.)),
                h: (y1 - y0).max(0.0001).min(1. - y0.clamp(0., 1.)),
            };
            if rect.valid() && !cur_text.trim().is_empty() {
                tokens.push(PdfTextToken {
                    text: std::mem::take(cur_text),
                    rect,
                    chars: std::mem::take(cur_chars),
                });
            } else {
                cur_text.clear();
                cur_chars.clear();
            }
        };

        for ch in text_page.chars().iter() {
            let Some(c) = ch.unicode_char() else {
                previous_raw = None;
                flush(&mut cur_text, &mut cur_chars, &mut tokens);
                continue;
            };
            if c.is_whitespace() || c.is_control() {
                previous_raw = None;
                flush(&mut cur_text, &mut cur_chars, &mut tokens);
                continue;
            }
            let Ok(bounds) = ch.tight_bounds() else {
                previous_raw = None;
                flush(&mut cur_text, &mut cur_chars, &mut tokens);
                continue;
            };
            let mut gx0 = 1.0_f32;
            let mut gy0 = 1.0_f32;
            let mut gx1 = 0.0_f32;
            let mut gy1 = 0.0_f32;
            for x in [bounds.left(), bounds.right()] {
                for y in [bounds.bottom(), bounds.top()] {
                    let (px, py) = pdf.points_to_pixels(x, y, &coordinates)?;
                    let nx = (px as f32 / DEVICE as f32).clamp(0., 1.);
                    let ny = (py as f32 / DEVICE as f32).clamp(0., 1.);
                    gx0 = gx0.min(nx);
                    gy0 = gy0.min(ny);
                    gx1 = gx1.max(nx);
                    gy1 = gy1.max(ny);
                }
            }
            if gx1 <= gx0 || gy1 <= gy0 {
                continue;
            }
            let cx = (gx0 + gx1) * 0.5;
            let cy = (gy0 + gy1) * 0.5;
            if !crop.contains(cx, cy) {
                previous_raw = None;
                flush(&mut cur_text, &mut cur_chars, &mut tokens);
                continue;
            }
            let cx0 = gx0.clamp(crop.x, crop.x + crop.w);
            let cx1 = gx1.clamp(cx0, crop.x + crop.w);
            let cy0 = gy0.clamp(crop.y, crop.y + crop.h);
            let cy1 = gy1.clamp(cy0, crop.y + crop.h);
            let lx = ((cx0 - crop.x) / crop.w).clamp(0., 1. - 0.0001);
            let ly = ((cy0 - crop.y) / crop.h).clamp(0., 1. - 0.0001);
            let local_box = BoxN {
                x: lx,
                y: ly,
                w: ((cx1 - cx0) / crop.w).clamp(0.0001, 1. - lx),
                h: ((cy1 - cy0) / crop.h).clamp(0.0001, 1. - ly),
            };
            let raw = (
                bounds.left().value,
                bounds.bottom().value,
                bounds.width().value,
                bounds.height().value,
            );
            // Group characters in page space before the page rotation changes the
            // reading direction. The output boxes remain in rendered image space.
            if let Some(prev) = previous_raw {
                let max_h = prev.3.max(raw.3).max(0.001);
                let gap = raw.0 - (prev.0 + prev.2);
                if (raw.1 + raw.3 * 0.5 - prev.1 - prev.3 * 0.5).abs() > max_h * 0.65
                    || gap > max_h * 0.65
                    || raw.0 + raw.2 * 0.5 < prev.0
                {
                    flush(&mut cur_text, &mut cur_chars, &mut tokens);
                }
            }
            cur_text.push(c);
            cur_chars.push((c, local_box));
            previous_raw = Some(raw);
        }
        flush(&mut cur_text, &mut cur_chars, &mut tokens);
        Ok(tokens)
    })
}

/// Extract searchable plain text for every page of a PDF document.
pub fn extract_pdf_page_texts(path: &Path) -> Result<Vec<String>> {
    with_document(path, |doc| {
        let count = doc.pages().len();
        let mut out = Vec::with_capacity(count as usize);
        for index in 0..count {
            let text = doc
                .pages()
                .get(index)
                .ok()
                .and_then(|p| p.text().ok().map(|t| t.all()))
                .unwrap_or_default();
            out.push(text);
        }
        Ok(out)
    })
}

fn parse_docx_paragraphs(
    xml: &[u8],
    targets: &HashMap<String, String>,
) -> Result<Vec<(usize, String, Vec<String>)>> {
    let mut paragraphs: Vec<(usize, String, Vec<String>)> = Vec::new();
    let mut reader = Reader::from_reader(xml);
    let mut p_stack: Vec<(String, Vec<String>, bool, usize)> = Vec::new();
    let mut next_paragraph = 0;
    loop {
        match reader.read_event()? {
            Event::Start(e) => match e.local_name().as_ref() {
                b"p" => {
                    p_stack.push((String::new(), Vec::new(), false, next_paragraph));
                    next_paragraph += 1;
                }
                b"t" => {
                    if let Some(top) = p_stack.last_mut() {
                        top.2 = true;
                    }
                }
                b"blip" => {
                    if let Some(top) = p_stack.last_mut() {
                        if let Some(m) = blip_embed_target(&e, reader.decoder(), targets)? {
                            top.1.push(m.clone());
                        }
                    }
                }
                _ => (),
            },
            Event::Empty(e) if e.local_name().as_ref() == b"p" => {
                next_paragraph += 1;
            }
            Event::Empty(e) if e.local_name().as_ref() == b"blip" => {
                if let Some(top) = p_stack.last_mut() {
                    if let Some(m) = blip_embed_target(&e, reader.decoder(), targets)? {
                        top.1.push(m.clone());
                    }
                }
            }
            Event::Text(e) => {
                if let Some((text, _, true, _)) = p_stack.last_mut() {
                    text.push_str(&e.xml10_content()?);
                }
            }
            Event::End(e) => match e.local_name().as_ref() {
                b"t" => {
                    if let Some(top) = p_stack.last_mut() {
                        top.2 = false;
                    }
                }
                b"p" => {
                    if let Some((text, media, _, ordinal)) = p_stack.pop() {
                        if !text.trim().is_empty() || !media.is_empty() {
                            paragraphs.push((ordinal, text, media));
                        }
                    }
                }
                _ => (),
            },
            Event::Eof => break,
            _ => (),
        }
    }
    Ok(paragraphs)
}

/// Extract contextual paragraph text for each embedded `word/media/*` figure in a DOCX file.
pub fn extract_docx_figure_texts(path: &Path) -> Result<HashMap<(String, usize), String>> {
    let mut ar = open_docx_archive(path)?;
    let targets = read_docx_relationships(&mut ar)?;
    let xml = match member_bytes(&mut ar, "word/document.xml") {
        Ok(xml) => xml,
        Err(_) => return Ok(HashMap::new()),
    };
    let mut paragraphs = parse_docx_paragraphs(&xml, &targets)?;
    paragraphs.sort_by_key(|(id, _, _)| *id);
    let parsed = docx::figures(&xml, &targets)?;
    let figures: Vec<_> = if parsed.is_empty() {
        paragraphs
            .iter()
            .flat_map(|(id, _, media)| media.iter().map(move |m| (m.clone(), Some(*id))))
            .collect()
    } else {
        parsed
            .into_iter()
            .map(|f| (f.member, f.paragraph))
            .collect()
    };
    let mut output = HashMap::new();
    for (occurrence, (member, own)) in figures.iter().enumerate() {
        let Some(own) = own else {
            continue;
        };
        let mut context = Vec::new();
        for (id, text, media) in &paragraphs {
            if text.trim().is_empty() {
                continue;
            }
            let selected = *id == *own
                || (media.is_empty()
                    && id.abs_diff(*own) <= 2
                    && figures
                        .iter()
                        .filter_map(|(_, p)| *p)
                        .min_by_key(|p| (id.abs_diff(*p), *p))
                        .is_some_and(|p| p == *own));
            if selected {
                context.push(text.trim());
            }
        }
        output.insert((member.clone(), occurrence), context.join("\n"));
    }
    Ok(output)
}

pub fn largest_pdf_image_crop(source: &Source) -> Result<Option<BoxN>> {
    let Source::Pdf { path, page: index } = source else {
        return Ok(None);
    };
    with_document(path, |doc| {
        let pdf = doc.pages().get(*index)?;
        let (width, height) = (pdf.width().value, pdf.height().value);
        if !width.is_finite() || !height.is_finite() || width <= 0. || height <= 0. {
            return Ok(None);
        }
        let mut best: Option<(f32, BoxN)> = None;
        for object in pdf.objects().iter() {
            scan_image_objects(&object, &pdf, 0, [1., 0., 0., 1., 0., 0.], &mut best)?;
        }
        Ok(best.map(|(_, b)| b))
    })
}

fn multiply(a: [f32; 6], b: PdfMatrix) -> [f32; 6] {
    [
        a[0] * b.a() + a[2] * b.b(),
        a[1] * b.a() + a[3] * b.b(),
        a[0] * b.c() + a[2] * b.d(),
        a[1] * b.c() + a[3] * b.d(),
        a[0] * b.e() + a[2] * b.f() + a[4],
        a[1] * b.e() + a[3] * b.f() + a[5],
    ]
}

fn scan_image_objects(
    object: &PdfPageObject<'_>,
    page: &PdfPage<'_>,
    depth: usize,
    parent: [f32; 6],
    best: &mut Option<(f32, BoxN)>,
) -> Result<()> {
    anyhow::ensure!(depth < 32, "PDF com formulários excessivamente aninhados");
    if object.as_image_object().is_some() {
        if let Ok(q) = object.bounds() {
            let corners = [
                (q.left().value, q.bottom().value),
                (q.right().value, q.bottom().value),
                (q.left().value, q.top().value),
                (q.right().value, q.top().value),
            ];
            let mut min_x = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            const DEVICE: i32 = 100_000;
            let config = PdfRenderConfig::new().set_target_size(DEVICE, DEVICE);
            for (cx, cy) in corners {
                let (px, py) = if depth == 0 {
                    (cx, cy)
                } else {
                    (
                        parent[0] * cx + parent[2] * cy + parent[4],
                        parent[1] * cx + parent[3] * cy + parent[5],
                    )
                };
                let (dx, dy) =
                    page.points_to_pixels(PdfPoints::new(px), PdfPoints::new(py), &config)?;
                let (x, y) = (dx as f32 / DEVICE as f32, dy as f32 / DEVICE as f32);
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
            let x0 = min_x.clamp(0., 1.);
            let x1 = max_x.clamp(0., 1.);
            let y0 = min_y.clamp(0., 1.);
            let y1 = max_y.clamp(0., 1.);
            let candidate = BoxN {
                x: x0,
                y: y0,
                w: (x1 - x0).max(0.),
                h: (y1 - y0).max(0.),
            };
            let area = candidate.w * candidate.h;
            if candidate.valid()
                && candidate.w >= 0.25
                && candidate.h >= 0.15
                && (0.10..0.92).contains(&area)
                && best.is_none_or(|(best_area, _)| area > best_area)
            {
                *best = Some((area, candidate));
            }
        }
    } else if let Some(form) = object.as_x_object_form_object() {
        let matrix = multiply(parent, form.matrix()?);
        for index in form.as_range() {
            scan_image_objects(&form.get(index)?, page, depth + 1, matrix, best)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod regression;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a13_raster_admission_rejects_decodable_header_with_truncated_pixels() {
        let path = std::env::temp_dir().join(format!("hmi-truncated-{}.png", std::process::id()));
        image::RgbImage::from_fn(100, 100, |x, y| image::Rgb([x as u8, y as u8, 120]))
            .save(&path)
            .unwrap();
        assert_eq!(import(&path, 0).unwrap().len(), 1);
        let mut data = std::fs::read(&path).unwrap();
        data.truncate(45);
        std::fs::write(&path, data).unwrap();
        assert_eq!(
            ImageReader::open(&path).unwrap().into_dimensions().unwrap(),
            (100, 100)
        );
        assert!(import(&path, 0).is_err());
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn a14_real_multipage_tiff_is_rejected_instead_of_silently_importing_frame_one() {
        let path = std::env::temp_dir().join(format!("hmi-multipage-{}.tiff", std::process::id()));
        image::RgbImage::from_pixel(8, 8, image::Rgb([192; 3]))
            .save(&path)
            .unwrap();
        assert_eq!(import(&path, 0).unwrap().len(), 1);
        let mut bytes = std::fs::read(&path).unwrap();
        let le = &bytes[..2] == b"II";
        let u16at = |p: usize| {
            if le {
                u16::from_le_bytes(bytes[p..p + 2].try_into().unwrap())
            } else {
                u16::from_be_bytes(bytes[p..p + 2].try_into().unwrap())
            }
        };
        let offset = if le {
            u32::from_le_bytes(bytes[4..8].try_into().unwrap())
        } else {
            u32::from_be_bytes(bytes[4..8].try_into().unwrap())
        } as usize;
        let next = offset + 2 + u16at(offset) as usize * 12;
        let ifd = bytes[offset..next + 4].to_vec();
        let second = bytes.len() as u32;
        bytes[next..next + 4].copy_from_slice(&if le {
            second.to_le_bytes()
        } else {
            second.to_be_bytes()
        });
        bytes.extend(ifd);
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(
            load_native(&Source::Image(path.clone())).unwrap().width(),
            8
        );
        let error = import(&path, 0).unwrap_err();
        assert!(format!("{error:#}").contains("multipágina"));
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn export_preserves_tall_raster_detail_beyond_preview_height_limit() {
        let path = std::env::temp_dir().join(format!(
            "hmi-tall-export-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        image::RgbImage::from_pixel(8, 7000, image::Rgb([40, 80, 120]))
            .save(&path)
            .unwrap();
        let image = load_native(&Source::Image(path.clone())).unwrap();
        assert_eq!((image.width(), image.height()), (8, 7000));
        assert_eq!(image.as_rgb8().unwrap().get_pixel(4, 6999).0, [40, 80, 120]);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn sharing_violation_is_not_reported_as_corruption() {
        let message = library_error(
            Path::new("pdfium.dll"),
            "LoadLibraryError(LoadLibraryExW { source: 32 })",
        );
        assert!(message.contains("temporariamente em uso"));
        assert!(!message.contains("incompatível ou corrompido"));
    }

    #[test]
    fn docx_media_target_normalization_handles_dot_backslash_and_rejects_traversal() {
        assert_eq!(
            normalize_docx_media_target("./media/fig1.png").as_deref(),
            Some("word/media/fig1.png")
        );
        assert_eq!(
            normalize_docx_media_target(r"media\sub\fig2.jpg").as_deref(),
            Some("word/media/sub/fig2.jpg")
        );
        assert_eq!(
            normalize_docx_media_target("/word/media/fig3.png").as_deref(),
            Some("word/media/fig3.png")
        );
        assert!(normalize_docx_media_target("../secrets.txt").is_none());
        assert!(normalize_docx_media_target("embeddings/data.bin").is_none());
    }

    #[test]
    fn docx_figure_text_extraction_separates_paragraphs() {
        use std::{fs, io::Write};
        let dir = std::env::temp_dir().join(format!("pivision_docx_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sample.docx");
        let file = fs::File::create(&path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        zip.start_file("word/_rels/document.xml.rels", opts)
            .unwrap();
        zip.write_all(
            br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId5" Target="media/fig1.png"/></Relationships>"#,
        )
        .unwrap();
        zip.start_file("word/document.xml", opts).unwrap();
        zip.write_all(
            br#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><w:body><w:p><w:r><w:t>PT-101A</w:t></w:r><w:drawing><a:blip r:embed="rId5"/></w:drawing></w:p><w:p><w:r><w:t>FT-202B</w:t></w:r></w:p></w:body></w:document>"#,
        )
        .unwrap();
        zip.finish().unwrap();

        let texts = extract_docx_figure_texts(&path).unwrap();
        let combined = texts
            .get(&("word/media/fig1.png".into(), 0))
            .expect("figure text");
        assert!(combined.contains("PT-101A"));
        assert!(combined.contains('\n'));
        assert!(combined.contains("FT-202B"));
        let _ = fs::remove_dir_all(&dir);
    }
}
