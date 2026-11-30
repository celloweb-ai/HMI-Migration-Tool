use crate::model::{BoxN, Page, Source};
use anyhow::{bail, Context, Result};
use image::{DynamicImage, ImageDecoder, ImageReader};
use pdfium_render::prelude::*;
use quick_xml::{events::Event, Reader};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fs::File,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex, OnceLock,
    },
    time::SystemTime,
};

pub const MAX_PIXELS: u64 = 36_000_000;
const MAX_MEMBER: u64 = 80 * 1024 * 1024;
static PDFIUM: OnceLock<Pdfium> = OnceLock::new();
static PDFIUM_INIT: Mutex<()> = Mutex::new(());
static DOCUMENT_OPENS: AtomicUsize = AtomicUsize::new(0);
static PAGE_RENDERS: AtomicUsize = AtomicUsize::new(0);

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
    let exe = std::env::current_exe()?.parent().unwrap().to_path_buf();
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
    length: u64,
    modified: Option<SystemTime>,
    document: PdfDocument<'static>,
}
thread_local! { static DOCUMENTS: RefCell<Vec<OpenDocument>> = const { RefCell::new(Vec::new()) }; }

pub fn with_document<T>(
    path: &Path,
    read: impl FnOnce(&PdfDocument<'static>) -> Result<T>,
) -> Result<T> {
    let meta = path.metadata()?;
    let modified = meta.modified().ok();
    DOCUMENTS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(index) = cache.iter().position(|entry| {
            entry.path == path && entry.length == meta.len() && entry.modified == modified
        }) {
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
            DOCUMENT_OPENS.fetch_add(1, Ordering::Relaxed);
            cache.push(OpenDocument {
                path: path.to_path_buf(),
                length: meta.len(),
                modified,
                document,
            });
        }
        read(&cache.last().unwrap().document)
    })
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
    if path.metadata()?.len() > 512 * 1024 * 1024 {
        bail!("Arquivo excede 512 MiB");
    }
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
            let mut ar = zip::ZipArchive::new(File::open(path)?)?;
            if ar.len() > 20000 {
                bail!("DOCX contém mais de 20.000 membros");
            }
            let mut targets = HashMap::new();
            if let Ok(xml) = member_bytes(&mut ar, "word/_rels/document.xml.rels") {
                let mut reader = Reader::from_reader(xml.as_slice());
                loop {
                    match reader.read_event()? {
                        Event::Empty(e) | Event::Start(e)
                            if e.local_name().as_ref() == b"Relationship" =>
                        {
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
            let mut names = vec![];
            if let Ok(xml) = member_bytes(&mut ar, "word/document.xml") {
                let mut r = Reader::from_reader(xml.as_slice());
                loop {
                    match r.read_event()? {
                        Event::Empty(e) | Event::Start(e) if e.local_name().as_ref() == b"blip" => {
                            for a in e.attributes().flatten() {
                                if a.key.local_name().as_ref() == b"embed" {
                                    if let Some(n) = targets.get(
                                        a.decoded_and_normalized_value(
                                            quick_xml::XmlVersion::Implicit1_0,
                                            r.decoder(),
                                        )?
                                        .as_ref(),
                                    ) {
                                        names.push(n.clone());
                                    }
                                }
                            }
                        }
                        Event::Eof => break,
                        _ => (),
                    }
                }
            }
            if names.is_empty() {
                names = ar
                    .file_names()
                    .collect::<std::result::Result<Vec<_>, _>>()?
                    .into_iter()
                    .filter(|n| n.starts_with("word/media/"))
                    .map(|s| s.into_owned())
                    .collect();
                names.sort();
            }
            let mut seen = HashSet::new();
            for n in names {
                if !seen.insert(n.clone()) {
                    continue;
                }
                let ext = n.rsplit('.').next().unwrap_or("").to_lowercase();
                if !["png", "jpg", "jpeg", "bmp", "tif", "tiff"].contains(&ext.as_str()) {
                    continue;
                }
                pages.push(Page::new(
                    start + pages.len(),
                    format!("{file} · Fig. {}", pages.len() + 1),
                    Source::Docx {
                        path: path.to_path_buf(),
                        member: n,
                    },
                ));
            }
            if pages.is_empty() {
                bail!("DOCX sem imagens raster suportadas (WMF/EMF não são raster)");
            }
        }
        "jpg" | "jpeg" | "png" | "bmp" | "tif" | "tiff" => {
            let (w, h) = image::image_dimensions(path)?;
            if u64::from(w) * u64::from(h) > MAX_PIXELS {
                bail!("Imagem excede 36 milhões de pixels");
            }
            pages.push(Page::new(
                start,
                file.to_string(),
                Source::Image(path.to_path_buf()),
            ));
        }
        _ => bail!("Formato não suportado: {ext}"),
    }
    Ok(pages)
}

pub fn load(source: &Source, max_width: u32) -> Result<DynamicImage> {
    load_scaled(source, max_width, 400., 6500)
}
pub fn load_for_export(source: &Source, settings: &crate::model::Settings) -> Result<DynamicImage> {
    if matches!(source, Source::Pdf { .. }) && settings.pdf_supersampling {
        load_scaled(source, 9000, 600., 9000)
    } else {
        load(source, 16000)
    }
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
            let width = if height * u64::from(width) > MAX_PIXELS {
                ((width as f64 * (MAX_PIXELS as f64 / (height * u64::from(width)) as f64).sqrt())
                    as u32)
                    .max(1)
            } else {
                width
            };
            let bitmap = page.render_with_config(
                &PdfRenderConfig::new()
                    .set_target_width(width as i32)
                    .set_maximum_height(max_side as i32),
            )?;
            PAGE_RENDERS.fetch_add(1, Ordering::Relaxed);
            Ok(bitmap.as_image())
        })?,
        Source::Image(path) => decode(ImageReader::open(path)?.with_guessed_format()?)?,
        Source::Docx { path, member } => {
            let mut ar = zip::ZipArchive::new(File::open(path)?)?;
            let b = member_bytes(&mut ar, member)?;
            decode(ImageReader::new(Cursor::new(b)).with_guessed_format()?)?
        }
    };
    if img.width() == 0 || img.height() == 0 {
        bail!("Imagem vazia");
    }
    if img.width() > max_width {
        Ok(img.resize(max_width, 6500, image::imageops::FilterType::Triangle))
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
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        bail!("Imagem excede 36 milhões de pixels");
    }
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder)?;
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
        if width <= 0. || height <= 0. || crop.w <= 0. || crop.h <= 0. {
            return Ok(vec![]);
        }
        let text_page = pdf.text()?;
        let mut tokens = Vec::new();
        let mut cur_chars: Vec<(char, BoxN)> = Vec::new();
        let mut cur_text = String::new();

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
                flush(&mut cur_text, &mut cur_chars, &mut tokens);
                continue;
            };
            if c.is_whitespace() || c.is_control() {
                flush(&mut cur_text, &mut cur_chars, &mut tokens);
                continue;
            }
            let Ok(bounds) = ch.tight_bounds() else {
                flush(&mut cur_text, &mut cur_chars, &mut tokens);
                continue;
            };
            let gx0 = (bounds.left().value / width).clamp(0., 1.);
            let gx1 = (bounds.right().value / width).clamp(0., 1.);
            let gy0 = ((height - bounds.top().value) / height).clamp(0., 1.);
            let gy1 = ((height - bounds.bottom().value) / height).clamp(0., 1.);
            if gx1 <= gx0 || gy1 <= gy0 {
                continue;
            }
            let cx = (gx0 + gx1) * 0.5;
            let cy = (gy0 + gy1) * 0.5;
            if !crop.contains(cx, cy) {
                flush(&mut cur_text, &mut cur_chars, &mut tokens);
                continue;
            }
            let local_box = BoxN {
                x: ((gx0 - crop.x) / crop.w).clamp(0., 1.),
                y: ((gy0 - crop.y) / crop.h).clamp(0., 1.),
                w: ((gx1 - gx0) / crop.w).clamp(0.0001, 1.),
                h: ((gy1 - gy0) / crop.h).clamp(0.0001, 1.),
            };
            if let Some((_, prev)) = cur_chars.last() {
                let prev_cy = prev.y + prev.h * 0.5;
                let cur_cy = local_box.y + local_box.h * 0.5;
                let max_h = prev.h.max(local_box.h).max(0.002);
                let gap = local_box.x - (prev.x + prev.w);
                if (cur_cy - prev_cy).abs() > max_h * 0.65
                    || gap > max_h * 0.65
                    || local_box.x + local_box.w * 0.5 < prev.x
                {
                    flush(&mut cur_text, &mut cur_chars, &mut tokens);
                }
            }
            cur_text.push(c);
            cur_chars.push((c, local_box));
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

/// Extract contextual paragraph text for each embedded `word/media/*` figure in a DOCX file.
pub fn extract_docx_figure_texts(path: &Path) -> Result<HashMap<String, String>> {
    let mut ar = zip::ZipArchive::new(File::open(path)?)?;
    let mut targets = HashMap::new();
    if let Ok(xml) = member_bytes(&mut ar, "word/_rels/document.xml.rels") {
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

    let mut paragraphs: Vec<(String, Vec<String>)> = Vec::new();
    if let Ok(xml) = member_bytes(&mut ar, "word/document.xml") {
        let mut reader = Reader::from_reader(xml.as_slice());
        let mut in_p = false;
        let mut in_t = false;
        let mut p_text = String::new();
        let mut p_media = Vec::new();
        loop {
            match reader.read_event()? {
                Event::Start(e) => match e.local_name().as_ref() {
                    b"p" => {
                        in_p = true;
                        p_text.clear();
                        p_media.clear();
                    }
                    b"t" if in_p => in_t = true,
                    b"blip" if in_p => {
                        for a in e.attributes().flatten() {
                            if a.key.local_name().as_ref() == b"embed" {
                                if let Some(m) = targets.get(
                                    a.decoded_and_normalized_value(
                                        quick_xml::XmlVersion::Implicit1_0,
                                        reader.decoder(),
                                    )?
                                    .as_ref(),
                                ) {
                                    p_media.push(m.clone());
                                }
                            }
                        }
                    }
                    _ => (),
                },
                Event::Empty(e) if in_p && e.local_name().as_ref() == b"blip" => {
                    for a in e.attributes().flatten() {
                        if a.key.local_name().as_ref() == b"embed" {
                            if let Some(m) = targets.get(
                                a.decoded_and_normalized_value(
                                    quick_xml::XmlVersion::Implicit1_0,
                                    reader.decoder(),
                                )?
                                .as_ref(),
                            ) {
                                p_media.push(m.clone());
                            }
                        }
                    }
                }
                Event::Text(e) if in_p && in_t => {
                    p_text.push_str(&e.xml10_content()?);
                }
                Event::End(e) => match e.local_name().as_ref() {
                    b"t" => in_t = false,
                    b"p" if in_p => {
                        in_p = false;
                        in_t = false;
                        if !p_text.trim().is_empty() || !p_media.is_empty() {
                            paragraphs
                                .push((std::mem::take(&mut p_text), std::mem::take(&mut p_media)));
                        }
                    }
                    _ => (),
                },
                Event::Eof => break,
                _ => (),
            }
        }
    }

    let mut by_member: HashMap<String, String> = HashMap::new();
    for (idx, (_, media)) in paragraphs.iter().enumerate() {
        if media.is_empty() {
            continue;
        }
        let lo = idx.saturating_sub(2);
        let hi = (idx + 3).min(paragraphs.len());
        let context = paragraphs[lo..hi]
            .iter()
            .map(|(t, _)| t.trim())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        for m in media {
            by_member
                .entry(m.clone())
                .and_modify(|prev| {
                    if !prev.is_empty() {
                        prev.push('\n');
                    }
                    prev.push_str(&context);
                })
                .or_insert_with(|| context.clone());
        }
    }
    Ok(by_member)
}

pub fn largest_pdf_image_crop(source: &Source) -> Result<Option<BoxN>> {
    let Source::Pdf { path, page: index } = source else {
        return Ok(None);
    };
    with_document(path, |doc| {
        let pdf = doc.pages().get(*index)?;
        let (width, height) = (pdf.width().value, pdf.height().value);
        if width <= 0. || height <= 0. {
            return Ok(None);
        }
        let mut best: Option<(f32, BoxN)> = None;
        for object in pdf.objects().iter() {
            scan_image_objects(
                &object,
                width,
                height,
                0,
                [1., 0., 0., 1., 0., 0.],
                &mut best,
            )?;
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
    width: f32,
    height: f32,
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
            for (cx, cy) in corners {
                let (px, py) = if depth == 0 {
                    (cx, cy)
                } else {
                    (
                        parent[0] * cx + parent[2] * cy + parent[4],
                        parent[1] * cx + parent[3] * cy + parent[5],
                    )
                };
                min_x = min_x.min(px);
                max_x = max_x.max(px);
                min_y = min_y.min(py);
                max_y = max_y.max(py);
            }
            let x0 = (min_x / width).clamp(0., 1.);
            let x1 = (max_x / width).clamp(0., 1.);
            let y0 = ((height - max_y) / height).clamp(0., 1.);
            let y1 = ((height - min_y) / height).clamp(0., 1.);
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
            scan_image_objects(&form.get(index)?, width, height, depth + 1, matrix, best)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
