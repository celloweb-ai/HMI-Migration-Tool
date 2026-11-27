use crate::model::{Page, Source};
use anyhow::{bail, Context, Result};
use image::{DynamicImage, ImageDecoder, ImageReader};
use pdfium_render::prelude::*;
use quick_xml::{events::Event, Reader};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{Cursor, Read},
    path::{Path, PathBuf},
};

pub const MAX_PIXELS: u64 = 36_000_000;
const MAX_MEMBER: u64 = 80 * 1024 * 1024;
pub fn pdfium() -> Result<Pdfium> {
    let exe = std::env::current_exe()?.parent().unwrap().to_path_buf();
    let candidates = [
        exe.join("pdfium.dll"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("runtime/pdfium.dll"),
    ];
    for p in candidates {
        if p.exists() {
            return Ok(Pdfium::new(
                Pdfium::bind_to_library(p).context("PDFium incompatível ou corrompido")?,
            ));
        }
    }
    bail!("pdfium.dll ausente. Mantenha a DLL distribuída junto do executável.")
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
            let pdf = pdfium()?;
            let doc = pdf
                .load_pdf_from_file(path, None)
                .context("Não foi possível abrir PDF (protegido ou inválido)")?;
            for i in 0..doc.pages().len() {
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
                                let v = a.unescape_value()?.into_owned();
                                match a.key.as_ref() {
                                    b"Id" => id = v,
                                    b"Target" => target = v,
                                    b"TargetMode" => external = v == "External",
                                    _ => (),
                                }
                            }
                            if !external && !target.contains("..") {
                                let target = if target.starts_with("/word/") {
                                    target.trim_start_matches('/').to_owned()
                                } else {
                                    format!("word/{target}")
                                };
                                if target.starts_with("word/media/") {
                                    targets.insert(id, target);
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
                                    if let Some(n) = targets.get(a.unescape_value()?.as_ref()) {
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
                    .filter(|n| n.starts_with("word/media/"))
                    .map(str::to_owned)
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
    let img = match source {
        Source::Pdf { path, page } => {
            let pdf = pdfium()?;
            let doc = pdf.load_pdf_from_file(path, None)?;
            let page = doc.pages().get(*page)?;
            // 400 DPI for export, bounded by the requested width and memory budget.
            let width = ((page.width().value * 400. / 72.).ceil() as u32)
                .min(max_width)
                .min(6500);
            let height = ((page.height().value / page.width().value) * width as f32).ceil() as u64;
            let width = if height * u64::from(width) > MAX_PIXELS {
                (width as f64 * (MAX_PIXELS as f64 / (height * u64::from(width)) as f64).sqrt())
                    as u32
            } else {
                width
            };
            let bitmap = page.render_with_config(
                &PdfRenderConfig::new()
                    .set_target_width(width as i32)
                    .set_maximum_height(6500),
            )?;
            bitmap.as_image()
        }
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
    let decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        bail!("Imagem excede 36 milhões de pixels");
    }
    Ok(DynamicImage::from_decoder(decoder)?)
}
