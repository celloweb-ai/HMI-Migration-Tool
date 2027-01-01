use crate::model::{BoxN, Page, Source, SourceVersion};
mod color;
mod docx;
mod docx_source;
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

const NATIVE_PDF_DPI: f32 = 600.;
const NATIVE_SIDE: u32 = 16_000;
pub const MAX_PIXELS: u64 = 36_000_000;
pub(crate) const SUPPORTED_EXTENSIONS: &[&str] =
    &["pdf", "docx", "png", "jpg", "jpeg", "bmp", "tif", "tiff"];
pub(crate) use crate::model::source_revision::MAX_SOURCE_BYTES;
const MAX_MEMBER: u64 = 80 * 1024 * 1024;
/// Material admission diagnostics must survive analytical OCR refreshes.
pub(crate) const DOCX_WARNING_PREFIX: &str = "DOCX:";
const MAX_DOCX_LAYOUT_BYTES: usize = 8 * 1024 * 1024;
const MAX_DOCX_XML_BYTES: u64 = 16 * 1024 * 1024;
const MAX_DOCX_RELS_BYTES: u64 = 4 * 1024 * 1024;
const MAX_DOCX_SEARCH_BYTES: usize = 16 * 1024 * 1024;
const MAX_XML_DEPTH: usize = 256;
const MAX_PDF_SCAN_OBJECTS: usize = 10_000;
const MAX_PDF_SEARCH_BYTES: usize = 32 * 1024 * 1024;
const MAX_PDF_PAGE_CHARS: i32 = 262_144;
const MAX_PDF_PAGE_TOKENS: usize = 65_536;
static PDFIUM: OnceLock<Pdfium> = OnceLock::new();
static PDFIUM_INIT: Mutex<()> = Mutex::new(());

fn pdfium_candidates(exe_dir: &Path) -> impl Iterator<Item = PathBuf> {
    [
        exe_dir.join("pdfium.dll"),
        #[cfg(debug_assertions)]
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("runtime/pdfium.dll"),
    ]
    .into_iter()
    .filter(|candidate| candidate.is_absolute())
}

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
    let mut errors = vec![];
    for p in pdfium_candidates(&exe) {
        if p.is_file() {
            let p = p.canonicalize()?;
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

/// Shared DOCX metadata belongs to the project, never to a single render job.
pub(crate) fn release_shared_layouts() {
    docx_source::release();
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
    let metadata = path.metadata()?;
    anyhow::ensure!(metadata.is_file(), "A origem deve ser um arquivo regular");
    if metadata.len() > MAX_SOURCE_BYTES {
        bail!("Arquivo excede 512 MiB");
    }
    Ok(())
}

struct DocxArchive {
    zip: zip::ZipArchive<File>,
    expanded: u64,
}

fn open_docx_archive(path: &Path) -> Result<DocxArchive> {
    // ZIP needs random access. Check the opened file, then cap each decompressed
    // member independently rather than copying the whole container into RAM.
    open_docx_file(File::open(path)?, MAX_SOURCE_BYTES)
}

fn open_docx_file(file: File, limit: u64) -> Result<DocxArchive> {
    anyhow::ensure!(
        file.metadata()?.len() <= limit,
        "Arquivo excede o limite de tamanho do DOCX"
    );
    let ar = zip::ZipArchive::new(file)?;
    if ar.len() > 20000 {
        bail!("DOCX contém mais de 20.000 membros");
    }
    Ok(DocxArchive {
        zip: ar,
        expanded: 0,
    })
}

// quick-xml checks paired tag names, but EOF can still arrive inside a wrapper.
#[derive(Default)]
struct XmlStructure {
    depth: usize,
    root: bool,
}
impl XmlStructure {
    fn check(&mut self, event: &Event<'_>) -> Result<()> {
        match event {
            Event::Start(_) | Event::Empty(_) => {
                if self.depth == 0 {
                    anyhow::ensure!(!self.root, "Mais de uma raiz XML no DOCX");
                    self.root = true;
                }
                anyhow::ensure!(
                    self.depth < MAX_XML_DEPTH,
                    "Profundidade XML excessiva no DOCX"
                );
                self.depth += usize::from(matches!(event, Event::Start(_)));
            }
            Event::End(_) => {
                self.depth = self
                    .depth
                    .checked_sub(1)
                    .context("Fechamento XML inesperado")?
            }
            Event::DocType(_) => bail!("DTD não é permitido no XML DOCX"),
            Event::Text(text) if self.depth == 0 => {
                anyhow::ensure!(
                    text.xml10_content()?.trim().is_empty(),
                    "Texto fora da raiz XML DOCX"
                );
            }
            Event::CData(_) | Event::GeneralRef(_) if self.depth == 0 => {
                bail!("Conteúdo fora da raiz XML DOCX")
            }
            Event::Eof => anyhow::ensure!(self.root && self.depth == 0, "Estrutura DOCX truncada"),
            _ => (),
        }
        Ok(())
    }
}

fn read_docx_relationships(ar: &mut DocxArchive) -> Result<HashMap<String, String>> {
    let mut targets = HashMap::new();
    {
        let xml = member_bytes(ar, "word/_rels/document.xml.rels")
            .context("Relações DOCX ausentes ou ilegíveis")?;
        let mut reader = Reader::from_reader(xml.as_slice());
        let mut structure = XmlStructure::default();
        loop {
            let event = reader.read_event()?;
            structure.check(&event)?;
            match event {
                Event::Empty(e) | Event::Start(e) if e.local_name().as_ref() == b"Relationship" => {
                    let mut id = String::new();
                    let mut target = String::new();
                    let mut external = false;
                    for a in e.attributes() {
                        let a = a?;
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
                            anyhow::ensure!(
                                !id.is_empty() && targets.insert(id, normalized).is_none(),
                                "Relação de mídia DOCX sem identificador ou repetida"
                            );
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
    for a in e.attributes() {
        let a = a?;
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

fn member_bytes(archive: &mut DocxArchive, name: &str) -> Result<Vec<u8>> {
    let limit = match name {
        "word/document.xml" => MAX_DOCX_XML_BYTES,
        "word/_rels/document.xml.rels" => MAX_DOCX_RELS_BYTES,
        _ => MAX_MEMBER,
    };
    let member = archive.zip.by_name(name)?;
    anyhow::ensure!(
        member.size() <= limit,
        "Membro DOCX excede o limite de {} MiB: {name}",
        limit / (1024 * 1024)
    );
    let remaining = MAX_SOURCE_BYTES.saturating_sub(archive.expanded);
    let mut bytes = Vec::new();
    let result = member
        .take(limit.min(remaining) + 1)
        .read_to_end(&mut bytes);
    // Count even partial reads. A CRC failure is not a refund of the work done.
    archive.expanded += bytes.len() as u64;
    anyhow::ensure!(
        archive.expanded <= MAX_SOURCE_BYTES,
        "DOCX descomprimido excede 512 MiB"
    );
    result?;
    anyhow::ensure!(
        bytes.len() as u64 <= limit,
        "Membro DOCX excede o limite: {name}"
    );
    Ok(bytes)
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
    let version_source = Source::Image(path.to_owned());
    let import_version = version_source.version()?;
    let mut pages = vec![];
    match ext.as_str() {
        "pdf" => {
            let count = with_document(path, |doc| pdf_page_count(doc.pages().len()))?;
            anyhow::ensure!(
                usize::from(count) <= crate::session::MAX_PAGES,
                "Documento excede 10.000 páginas"
            );
            for i in 0..count {
                pages.push(Page::new(
                    start
                        .checked_add(pages.len())
                        .context("IDs de página excedem a capacidade")?,
                    format!("{file} · Pág. {}", i + 1),
                    Source::Pdf {
                        path: path.to_path_buf(),
                        page: i,
                    },
                ));
            }
        }
        "docx" => {
            let version = Source::Image(path.to_owned()).version()?;
            let mut ar = open_docx_archive(path)?;
            let targets = read_docx_relationships(&mut ar)?;
            let xml = member_bytes(&mut ar, "word/document.xml")
                .context("Estrutura DOCX ausente ou ilegível")?;
            let figures = docx::figures(&xml, &targets)?;
            anyhow::ensure!(
                figures.len() <= crate::session::MAX_PAGES,
                "O DOCX excede o limite de páginas da sessão"
            );
            let checks = docx::validate_media(&mut ar, &figures)?;
            let mut discarded = Vec::new();
            for (occurrence, (figure, check)) in figures.into_iter().zip(checks).enumerate() {
                let n = figure.member;
                let warning = match check {
                    Ok(warning) => warning,
                    Err(error) => {
                        discarded.push(format!("Figura {} ({n}): {error}", occurrence + 1));
                        continue;
                    }
                };
                let mut page = Page::new(
                    start
                        .checked_add(pages.len())
                        .context("IDs de página excedem a capacidade")?,
                    format!("{file} · Fig. {}", occurrence + 1),
                    Source::Docx {
                        path: path.to_path_buf(),
                        member: n,
                        occurrence: Some(occurrence),
                        transform: figure.transform,
                    },
                );
                page.warnings.extend(warning);
                pages.push(page);
            }
            if pages.is_empty() {
                bail!(
                    "DOCX sem imagens raster decodificáveis. {}",
                    discarded.join("; ")
                );
            }
            for page in &mut pages {
                page.warnings.push(format!("{DOCX_WARNING_PREFIX} importação de figuras raster por ocorrência, com transformações DrawingML; a composição completa de textos/formas Word não é renderizada. Para essa composição, converta o documento completo para PDF."));
            }
            if !discarded.is_empty() {
                let warning = format!(
                    "DOCX: {} figura(s) ilegível(is) descartada(s). {}",
                    discarded.len(),
                    discarded.join("; ")
                );
                let summary = format!("DOCX: {} figura(s) descartada(s). Consulte a primeira tela importada para detalhes.", discarded.len());
                for page in pages.iter_mut().skip(1) {
                    page.warnings.push(summary.clone());
                }
                pages[0].warnings.push(warning);
            }
            anyhow::ensure!(
                Source::Image(path.to_owned()).version()? == version,
                "O DOCX mudou durante a importação. Importe o documento novamente."
            );
        }
        "jpg" | "jpeg" | "png" | "bmp" | "tif" | "tiff" => {
            let source = Source::Image(path.to_path_buf());
            let version = source.version()?;
            let reader = ImageReader::open(path)?.with_guessed_format()?;
            let image =
                decode(reader).context("Imagem raster ilegível; nenhum item foi importado")?;
            validate_dimensions(image.width(), image.height())?;
            anyhow::ensure!(
                source.version()? == version,
                "A origem mudou durante a importação"
            );
            let mut page = Page::new(start, file.to_string(), source);
            page.warnings.extend(alpha_warning(&image));
            pages.push(page);
        }
        _ => bail!("Formato não suportado: {ext}"),
    }
    anyhow::ensure!(
        pages.len() <= crate::session::MAX_PAGES,
        "A importação excede o limite de páginas da sessão"
    );
    anyhow::ensure!(
        version_source.version()? == import_version,
        "A origem mudou durante a importação; nenhum item foi admitido"
    );
    Ok(pages)
}

/// Detect multipage Classic TIFF and BigTIFF before silently admitting frame one.
fn require_single_tiff_frame(file: &mut (impl Read + Seek)) -> Result<()> {
    let length = file.seek(SeekFrom::End(0))?;
    file.rewind()?;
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
    load_scaled(source, NATIVE_SIDE, NATIVE_PDF_DPI, NATIVE_SIDE)
}

// Use a single evidenced opaque edge color, never RGB hidden by zero alpha.
// A missing or ambiguous backing plane keeps the legacy white paper convention.
fn alpha_background(image: &DynamicImage) -> [u8; 3] {
    use image::GenericImageView;
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 {
        return [255; 3];
    }
    let mut counts = HashMap::new();
    let edges = (0..w)
        .flat_map(|x| [(x, 0), (x, h - 1)])
        .chain((0..h).flat_map(|y| [(0, y), (w - 1, y)]));
    for (x, y) in edges {
        let [r, g, b, a] = image.get_pixel(x, y).0;
        if a == 255 {
            *counts.entry([r, g, b]).or_insert(0u64) += 1;
        }
    }
    counts
        .into_iter()
        .find(|&(_, count)| count > u64::from(w + h))
        .map(|(rgb, _)| rgb)
        .unwrap_or([255; 3])
}

fn alpha_warning(image: &DynamicImage) -> Option<String> {
    use image::GenericImageView;
    if !image.color().has_alpha() || !image.pixels().any(|(_, _, p)| p[3] < 255) {
        return None;
    }
    let [r, g, b] = alpha_background(image);
    Some(format!(
        "Raster: transparência composta sobre RGB ({r}, {g}, {b}). Confira o fundo."
    ))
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
            let page = doc.pages().get(i32::from(*page))?;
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
            bitmap
                .as_image()
                .context("Falha ao converter a página PDF em imagem")
        })?,
        Source::Image(path) => decode(ImageReader::open(path)?.with_guessed_format()?)?,
        Source::Docx {
            path,
            member,
            occurrence,
            transform,
        } => docx_source::with_source(path, member, *occurrence, *transform, |archive| {
            let b = member_bytes(archive, member)?;
            docx::apply(
                decode(ImageReader::new(Cursor::new(b)).with_guessed_format()?)?,
                *transform,
            )
        })?,
    };
    if img.width() == 0 || img.height() == 0 {
        bail!("Imagem vazia");
    }
    let img = if img.color().has_alpha() {
        DynamicImage::ImageRgb8(opaque(&img, alpha_background(&img)))
    } else {
        img
    };
    if img.width() > max_width || img.height() > max_side {
        Ok(img.resize(max_width, max_side, image::imageops::FilterType::Triangle))
    } else {
        Ok(img)
    }
}

fn decode<R: std::io::BufRead + std::io::Seek>(mut reader: ImageReader<R>) -> Result<DynamicImage> {
    if reader.format() == Some(image::ImageFormat::Tiff) {
        let mut input = reader.into_inner();
        require_single_tiff_frame(&mut input)?;
        input.rewind()?;
        reader = ImageReader::with_format(input, image::ImageFormat::Tiff);
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16000);
    limits.max_image_height = Some(16000);
    limits.max_alloc = Some(180 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    validate_dimensions(w, h)?;
    anyhow::ensure!(
        !matches!(
            decoder.original_color_type(),
            image::ExtendedColorType::Cmyk8 | image::ExtendedColorType::Cmyk16
        ),
        "Imagem CMYK sem conversão fiel. Converta para sRGB antes de importar."
    );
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
        let pdf = doc.pages().get(i32::from(*index))?;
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
        // Pdfium allocates a complete index vector in chars().
        check_pdf_chars(text_page.len())?;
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
                     tokens: &mut Vec<PdfTextToken>|
         -> Result<()> {
            if cur_chars.is_empty() {
                cur_text.clear();
                return Ok(());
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
                anyhow::ensure!(
                    tokens.len() < MAX_PDF_PAGE_TOKENS,
                    "Excesso de tokens na página PDF"
                );
                tokens.push(PdfTextToken {
                    text: std::mem::take(cur_text),
                    rect,
                    chars: std::mem::take(cur_chars),
                });
            } else {
                cur_text.clear();
                cur_chars.clear();
            }
            Ok(())
        };

        for ch in text_page.chars().iter() {
            let Some(c) = ch.unicode_char() else {
                previous_raw = None;
                flush(&mut cur_text, &mut cur_chars, &mut tokens)?;
                continue;
            };
            if c.is_whitespace() || c.is_control() {
                previous_raw = None;
                flush(&mut cur_text, &mut cur_chars, &mut tokens)?;
                continue;
            }
            let Ok(bounds) = ch.tight_bounds() else {
                previous_raw = None;
                flush(&mut cur_text, &mut cur_chars, &mut tokens)?;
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
                flush(&mut cur_text, &mut cur_chars, &mut tokens)?;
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
                    flush(&mut cur_text, &mut cur_chars, &mut tokens)?;
                }
            }
            cur_text.push(c);
            cur_chars.push((c, local_box));
            previous_raw = Some(raw);
        }
        flush(&mut cur_text, &mut cur_chars, &mut tokens)?;
        Ok(tokens)
    })
}

fn check_pdf_chars(len: i32) -> Result<()> {
    anyhow::ensure!(
        (0..=MAX_PDF_PAGE_CHARS).contains(&len),
        "Quantidade inválida de caracteres na página PDF"
    );
    Ok(())
}

// PDFium uses signed indices. Reject invalid counts before converting to the
// session's u16 page indices, including a document larger than that range.
fn pdf_page_count(count: i32) -> Result<u16> {
    let pages = u16::try_from(count).context("Quantidade inválida de páginas PDF")?;
    anyhow::ensure!(
        (1..=crate::session::MAX_PAGES).contains(&usize::from(pages)),
        "Documento PDF vazio ou com mais de 10.000 páginas"
    );
    Ok(pages)
}

fn collect_pdf_texts(
    count: u16,
    mut remaining: usize,
    mut read: impl FnMut(u16) -> Result<String>,
) -> Result<Vec<String>> {
    anyhow::ensure!(
        usize::from(count) <= crate::session::MAX_PAGES,
        "Documento excede 10.000 páginas"
    );
    let mut out = Vec::with_capacity(usize::from(count));
    for index in 0..count {
        let text = read(index)?;
        remaining = remaining
            .checked_sub(text.len())
            .context("Busca PDF excede o limite de 32 MiB")?;
        out.push(text);
    }
    Ok(out)
}

/// Extract searchable plain text for every page of a PDF document.
pub fn extract_pdf_page_texts(path: &Path) -> Result<Vec<String>> {
    with_document(path, |doc| {
        let count = pdf_page_count(doc.pages().len())?;
        collect_pdf_texts(count, MAX_PDF_SEARCH_BYTES, |index| {
            let Ok(page) = doc.pages().get(i32::from(index)) else {
                return Ok(String::new());
            };
            let Ok(text) = page.text() else {
                return Ok(String::new());
            };
            check_pdf_chars(text.len())?;
            Ok(text.all())
        })
    })
}

#[derive(Default)]
struct SearchParagraph<'a> {
    ordinal: usize,
    text: String,
    media: Vec<&'a str>,
    in_text: bool,
}

fn charge_docx_search(remaining: &mut usize, bytes: usize) -> Result<()> {
    *remaining = remaining
        .checked_sub(bytes)
        .context("Busca DOCX excede o limite de 16 MiB")?;
    Ok(())
}

fn parse_docx_paragraphs<'a>(
    xml: &[u8],
    targets: &'a HashMap<String, String>,
) -> Result<Vec<SearchParagraph<'a>>> {
    let mut paragraphs = Vec::new();
    let mut reader = Reader::from_reader(xml);
    let mut stack: Vec<SearchParagraph<'a>> = Vec::new();
    let mut next_paragraph = 0;
    let mut structure = XmlStructure::default();
    let mut remaining = MAX_DOCX_SEARCH_BYTES;
    let mut references = 0usize;
    loop {
        let event = reader.read_event()?;
        structure.check(&event)?;
        let opens = matches!(event, Event::Start(_));
        match event {
            Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref() {
                b"p" => {
                    if opens {
                        charge_docx_search(&mut remaining, std::mem::size_of::<SearchParagraph>())?;
                        stack.push(SearchParagraph {
                            ordinal: next_paragraph,
                            ..Default::default()
                        });
                    }
                    next_paragraph += 1;
                }
                b"tab" | b"br" | b"cr" => {
                    if let Some(top) = stack.last_mut() {
                        charge_docx_search(&mut remaining, 1)?;
                        top.text.push(if e.local_name().as_ref() == b"tab" {
                            '\t'
                        } else {
                            '\n'
                        });
                    }
                }
                b"t" if opens => {
                    if let Some(top) = stack.last_mut() {
                        top.in_text = true;
                    }
                }
                b"blip" => {
                    if let Some(top) = stack.last_mut() {
                        if let Some(member) = blip_embed_target(&e, reader.decoder(), targets)? {
                            references += 1;
                            anyhow::ensure!(
                                references <= crate::session::MAX_PAGES,
                                "Referências de imagens DOCX excedem o limite de páginas"
                            );
                            // Charge the potential output key as well as its borrowed slot.
                            charge_docx_search(
                                &mut remaining,
                                member.len() + std::mem::size_of::<&str>(),
                            )?;
                            top.media.push(member.as_str());
                        }
                    }
                }
                _ => (),
            },
            Event::End(e) => match e.local_name().as_ref() {
                b"t" => {
                    if let Some(top) = stack.last_mut() {
                        top.in_text = false;
                    }
                }
                b"p" => {
                    if let Some(top) = stack.pop() {
                        if !top.text.trim().is_empty() || !top.media.is_empty() {
                            paragraphs.push(top);
                        }
                    }
                }
                _ => (),
            },
            Event::Eof => break,
            event => {
                if let Some(top) = stack.last_mut().filter(|p| p.in_text) {
                    let text = match event {
                        Event::CData(e) => e.decode()?.into_owned(),
                        Event::GeneralRef(e) => {
                            quick_xml::escape::unescape(&format!("&{};", e.decode()?))?.into_owned()
                        }
                        Event::Text(e) => e.xml10_content()?.into_owned(),
                        _ => continue,
                    };
                    charge_docx_search(&mut remaining, text.len())?;
                    top.text.push_str(&text);
                }
            }
        }
    }
    Ok(paragraphs)
}

/// Extract contextual paragraph text for each embedded `word/media/*` figure in a DOCX file.
pub fn extract_docx_figure_texts(path: &Path) -> Result<HashMap<(String, usize), String>> {
    let mut ar = open_docx_archive(path)?;
    let targets = read_docx_relationships(&mut ar)?;
    let xml = member_bytes(&mut ar, "word/document.xml")?;
    let mut paragraphs = parse_docx_paragraphs(&xml, &targets)?;
    paragraphs.sort_by_key(|p| p.ordinal);
    // Trim once, rather than rescanning long whitespace runs for every picture.
    let paragraphs: Vec<_> = paragraphs
        .iter()
        .map(|p| (p.ordinal, p.text.trim(), &p.media))
        .collect();
    let parsed = docx::figures(&xml, &targets)?;
    let figures: Vec<_> = if parsed.is_empty() {
        paragraphs
            .iter()
            .flat_map(|(id, _, media)| media.iter().map(move |&m| (m, Some(*id))))
            .collect()
    } else {
        parsed
            .iter()
            .map(|f| (f.member.as_str(), f.paragraph))
            .collect()
    };
    let mut anchors: Vec<_> = figures.iter().filter_map(|(_, id)| *id).collect();
    anchors.sort_unstable();
    anchors.dedup();
    let mut output = HashMap::new();
    let mut remaining = MAX_DOCX_SEARCH_BYTES;
    for (occurrence, (member, own)) in figures.iter().enumerate() {
        let Some(own) = own else {
            continue;
        };
        charge_docx_search(&mut remaining, member.len())?;
        let mut context = Vec::new();
        let first = paragraphs.partition_point(|(id, _, _)| *id < own.saturating_sub(2));
        for (id, text, media) in &paragraphs[first..] {
            if *id > own.saturating_add(2) {
                break;
            }
            if text.is_empty() {
                continue;
            }
            let right = anchors.partition_point(|a| a < id);
            let nearest = anchors[right.saturating_sub(1)..(right + 1).min(anchors.len())]
                .iter()
                .min_by_key(|p| (id.abs_diff(**p), **p));
            let selected = id == own || (media.is_empty() && nearest == Some(own));
            if selected {
                charge_docx_search(
                    &mut remaining,
                    text.len() + usize::from(!context.is_empty()),
                )?;
                context.push(*text);
            }
        }
        output.insert(((*member).to_owned(), occurrence), context.join("\n"));
    }
    Ok(output)
}

fn pdf_layout(source: &Source) -> Result<Option<PdfLayout>> {
    let Source::Pdf { path, page: index } = source else {
        return Ok(None);
    };
    with_document(path, |doc| {
        let pdf = doc.pages().get(i32::from(*index))?;
        let (width, height) = (pdf.width().value, pdf.height().value);
        if !width.is_finite() || !height.is_finite() || width <= 0. || height <= 0. {
            return Ok(None);
        }
        let mut layout = PdfLayout {
            points: (width, height),
            ..Default::default()
        };
        let mut remaining = MAX_PDF_SCAN_OBJECTS;
        for object in pdf.objects().iter() {
            scan_image_objects(
                &object,
                &pdf,
                0,
                [1., 0., 0., 1., 0., 0.],
                &mut layout,
                &mut remaining,
            )?;
        }
        Ok(Some(layout))
    })
}

pub fn largest_pdf_image_crop(source: &Source) -> Result<Option<BoxN>> {
    let Some(layout) = pdf_layout(source)? else {
        return Ok(None);
    };
    // Never remove headers, overlays or a second display silently.
    if layout.images > 1 || (layout.images > 0 && layout.overlay) {
        return Ok(Some(BoxN::default()));
    }
    Ok(layout.candidate)
}

/// A suggestion applies to the rendered PDF, including vector overlays.
/// The operator can inspect, adjust, undo or restore the entire sheet.
pub fn suggest_pdf_figure_crop(source: &Source) -> Result<Option<BoxN>> {
    Ok(pdf_layout(source)?.and_then(|layout| layout.suggestion()))
}

pub fn pdf_render_details(
    source: &Source,
    rendered: (u32, u32),
) -> Result<Option<serde_json::Value>> {
    let Some(layout) = pdf_layout(source)? else {
        return Ok(None);
    };
    let (width, height) = layout.points;
    let dpi = (
        72. * rendered.0 as f32 / width,
        72. * rendered.1 as f32 / height,
    );
    Ok(Some(serde_json::json!({
        "renderer":"PDFium","page_points":layout.points,
        "requested_dpi":NATIVE_PDF_DPI,"effective_dpi":dpi,
        "limited":dpi.0.min(dpi.1)+1.<NATIVE_PDF_DPI,
        "pixel_limit":MAX_PIXELS,"side_limit":NATIVE_SIDE,
        "images":layout.images,"other_objects":layout.overlay,
        "suggested_crop":layout.suggestion(),"figure_pixels":layout.figure_pixels,
        "figure_bounds":layout.candidate,
    })))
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

#[derive(Default)]
struct PdfLayout {
    images: usize,
    overlay: bool,
    candidate: Option<BoxN>,
    points: (f32, f32),
    figure_pixels: Option<(i32, i32)>,
    bounds: Vec<BoxN>,
}
impl PdfLayout {
    fn suggestion(&self) -> Option<BoxN> {
        let main = self.candidate?;
        if self.images != self.bounds.len() || main.w * main.h < 0.25 {
            return None;
        }
        let mut found = false;
        for r in &self.bounds {
            if *r == main && !found {
                found = true;
                continue;
            }
            let overlaps = r.x < main.x + main.w
                && r.x + r.w > main.x
                && r.y < main.y + main.h
                && r.y + r.h > main.y;
            if r.w * r.h > 0.025 || overlaps {
                return None;
            }
        }
        found.then_some(main)
    }
}

fn scan_image_objects(
    object: &PdfPageObject<'_>,
    page: &PdfPage<'_>,
    depth: usize,
    parent: [f32; 6],
    layout: &mut PdfLayout,
    remaining: &mut usize,
) -> Result<()> {
    anyhow::ensure!(depth < 32, "PDF com formulários excessivamente aninhados");
    // A bounded depth alone cannot prevent repeated visits to shared XObjects.
    *remaining = remaining
        .checked_sub(1)
        .context("Excesso de objetos na página PDF")?;
    if let Some(image) = object.as_image_object() {
        layout.images += 1;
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
            if candidate.valid() && layout.bounds.len() < 64 {
                layout.bounds.push(candidate);
            }
            let area = candidate.w * candidate.h;
            if candidate.valid()
                && candidate.w >= 0.25
                && candidate.h >= 0.15
                && (0.10..0.92).contains(&area)
            {
                layout.candidate = Some(candidate);
                layout.figure_pixels = image.width().ok().zip(image.height().ok());
            }
        }
    } else if let Some(form) = object.as_x_object_form_object() {
        let matrix = multiply(parent, form.matrix()?);
        for index in form.as_range() {
            scan_image_objects(
                &form.get(index)?,
                page,
                depth + 1,
                matrix,
                layout,
                remaining,
            )?;
        }
    } else {
        layout.overlay = true;
    }
    Ok(())
}

#[cfg(test)]
mod docx_source_tests;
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
        // Reloading a saved raster source and decoding a DOCX member must
        // obey the same single-frame contract as direct admission.
        assert!(load_native(&Source::Image(path.clone())).is_err());
        let bytes = std::fs::read(&path).unwrap();
        assert!(decode(
            ImageReader::new(Cursor::new(bytes))
                .with_guessed_format()
                .unwrap()
        )
        .is_err());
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
