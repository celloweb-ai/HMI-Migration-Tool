use crate::model::{BoxN, Kind, Page, Region};
use anyhow::{Context, Result};
use image::DynamicImage;
use regex::Regex;
use std::sync::OnceLock;

fn tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b[A-Z]{1,7}[-_][0-9]{2,7}[A-Z0-9]*(?:[./][A-Z0-9]+)?\b").unwrap()
    })
}
pub fn normalize_tag(text: &str) -> Option<String> {
    let t = text.replace(['–', '—', '−'], "-").replace(' ', "");
    tag_re()
        .find(&t)
        .map(|m| m.as_str().to_uppercase().replace('_', "-"))
}
pub fn classify(s: &str) -> Kind {
    let clean = s.trim_matches(|c: char| c == ':' || c == ';' || c == ',' || c == '(' || c == ')');
    if normalize_tag(clean).is_some() {
        return Kind::Tag;
    }
    let upper = clean.to_uppercase();
    if [
        "OPEN", "CLOSED", "CLOSE", "RUN", "RUNNING", "STOP", "STOPPED", "ALM", "ALARM", "BAD",
        "FAIL", "FAULT", "ON", "OFF", "---", "###", "????",
    ]
    .contains(&upper.as_str())
    {
        return Kind::Value;
    }
    let lower = clean.to_lowercase();
    if [
        "bar", "barg", "bara", "mbar", "kpa", "mpa", "pa", "psi", "psig", "°c", "°f", "ºc",
        "celsius", "rpm", "%", "m³/h", "m3/h", "m³", "m3", "kg/h", "t/h", "l/h", "l/min", "hz",
        "kw", "mw", "v", "a", "mm", "m", "s",
    ]
    .contains(&lower.as_str())
    {
        return Kind::Unit;
    }
    if clean.chars().any(|c| c.is_ascii_digit())
        && clean
            .chars()
            .all(|c| c.is_ascii_digit() || ".,+-−%".contains(c))
    {
        return Kind::Value;
    }
    Kind::Label
}

#[cfg(windows)]
pub fn recognize(img: &DynamicImage) -> Result<(Vec<Region>, f32)> {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows::{
        core::HSTRING,
        Globalization::Language,
        Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap},
        Media::Ocr::OcrEngine,
        Storage::Streams::DataWriter,
    };
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }
    let _com = Com;
    let engine =
        OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(&HSTRING::from("en-US"))?)
            .or_else(|_| OcrEngine::TryCreateFromUserProfileLanguages())
            .context(
                "OCR local indisponível. Instale um idioma com OCR nas Configurações do Windows",
            )?;
    let max = OcrEngine::MaxImageDimension()? as u32;
    let scaled = img.resize(
        max.min(2600),
        max.min(2600),
        image::imageops::FilterType::Lanczos3,
    );
    let mut rgba = scaled.to_rgba8();
    for p in rgba.pixels_mut() {
        p.0.swap(0, 2);
    }
    let writer = DataWriter::new()?;
    writer.WriteBytes(rgba.as_raw())?;
    let buffer = writer.DetachBuffer()?;
    let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        rgba.width() as i32,
        rgba.height() as i32,
        BitmapAlphaMode::Ignore,
    )?;
    let result = engine.RecognizeAsync(&bitmap)?.get()?;
    let angle = result.TextAngle().and_then(|a| a.Value()).unwrap_or(0.) as f32;
    let mut regions = vec![];
    for line in result.Lines()? {
        for word in line.Words()? {
            let text = word.Text()?.to_string();
            let b = word.BoundingRect()?;
            let rect = BoxN {
                x: b.X / rgba.width() as f32,
                y: b.Y / rgba.height() as f32,
                w: b.Width / rgba.width() as f32,
                h: b.Height / rgba.height() as f32,
            };
            regions.push(Region {
                manual: false,
                remove: true,
                kind: classify(&text),
                text,
                rect,
            });
        }
    }
    // OCR often splits ISA identifiers into three words: PT - 201A.
    let mut i = 0;
    while i < regions.len() {
        let mut merged = None;
        for n in (2..=3).rev() {
            if i + n > regions.len() || regions[i].kind == Kind::Tag {
                continue;
            }
            let slice = &regions[i..i + n];
            let first = &slice[0];
            let last = &slice[n - 1];
            if slice
                .iter()
                .all(|r| (r.rect.y - first.rect.y).abs() < first.rect.h * 0.65)
                && last.rect.x - first.rect.x < first.rect.h * 12.
            {
                let joined = slice.iter().map(|r| r.text.as_str()).collect::<String>();
                if let Some(tag) = normalize_tag(&joined) {
                    if tag.len() == joined.len() {
                        let x = first.rect.x;
                        let y = slice.iter().map(|r| r.rect.y).fold(1., f32::min);
                        let right = slice.iter().map(|r| r.rect.x + r.rect.w).fold(0., f32::max);
                        let bottom = slice.iter().map(|r| r.rect.y + r.rect.h).fold(0., f32::max);
                        merged = Some((
                            n,
                            Region {
                                manual: false,
                                remove: true,
                                text: tag,
                                rect: BoxN {
                                    x,
                                    y,
                                    w: right - x,
                                    h: bottom - y,
                                },
                                kind: Kind::Tag,
                            },
                        ));
                        break;
                    }
                }
            }
        }
        if let Some((n, r)) = merged {
            regions.splice(i..i + n, [r]);
        }
        i += 1;
    }
    Ok((regions, angle))
}
#[cfg(not(windows))]
pub fn recognize(_img: &DynamicImage) -> Result<(Vec<Region>, f32)> {
    anyhow::bail!("OCR nativo requer Windows 10/11")
}

pub fn analyze(page: &mut Page) -> Result<()> {
    let original = crate::ingest::load(&page.source, 3200)?;
    let crop = crate::processing::crop(&original, page.crop);
    let (mut regions, angle) = recognize(&crop)?;
    for r in &mut regions {
        r.rect = r.rect.global(page.crop);
    }
    page.replace_ocr_regions(regions);
    page.angle = angle.clamp(-5., 5.);
    page.analyzed = true;
    page.warnings.clear();
    if page.regions.is_empty() {
        page.warnings
            .push("OCR não encontrou texto; revise as áreas manualmente.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn industrial_text_is_not_silently_erased() {
        for t in ["PT-201A", "TT-204", "P-201A", "FCV-205"] {
            assert_eq!(classify(t), Kind::Tag);
        }
        for t in ["14.85", "---", "RUNNING", "BAD"] {
            assert_eq!(classify(t), Kind::Value);
        }
        for t in ["barg", "°C", "m³/h", "%"] {
            assert_eq!(classify(t), Kind::Unit);
        }
        for t in ["Vaso", "Caldeira", "U200", "Pressão"] {
            assert_eq!(classify(t), Kind::Label);
        }
    }
}
