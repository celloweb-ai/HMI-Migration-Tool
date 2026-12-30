//! DrawingML picture transforms are applied per occurrence, including shared media.
use super::*;
use crate::model::DocxTransform;
use image::{Rgba, RgbaImage};

#[derive(Default)]
pub(super) struct Figure {
    pub member: String,
    pub transform: DocxTransform,
    pub paragraph: Option<usize>,
}

fn include_figure(pictures: &mut Vec<Figure>, bytes: &mut usize, figure: Figure) -> Result<()> {
    *bytes = bytes
        .checked_add(std::mem::size_of::<Figure>())
        .and_then(|total| total.checked_add(figure.member.len()))
        .filter(|&total| total <= MAX_DOCX_LAYOUT_BYTES)
        .context("Metadados de figuras DOCX excedem 8 MiB")?;
    anyhow::ensure!(
        pictures.len() < crate::session::MAX_PAGES,
        "O DOCX excede o limite de páginas da sessão"
    );
    pictures.push(figure);
    Ok(())
}

pub(super) fn figures(xml: &[u8], targets: &HashMap<String, String>) -> Result<Vec<Figure>> {
    let mut reader = Reader::from_reader(xml);
    let mut pictures = Vec::new();
    let mut metadata_bytes = 0usize;
    let mut current: Option<Figure> = None;
    let mut target = None;
    let mut paragraphs = Vec::new();
    let mut next_paragraph = 0;
    let mut structure = XmlStructure::default();
    loop {
        let event = reader.read_event()?;
        structure.check(&event)?;
        match event {
            Event::Empty(e) if e.local_name().as_ref() == b"p" => {
                next_paragraph += 1;
            }
            Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref() {
                b"p" => {
                    paragraphs.push(next_paragraph);
                    next_paragraph += 1;
                }
                b"imagedata" => include_figure(
                    &mut pictures,
                    &mut metadata_bytes,
                    Figure {
                        member: "VML (conversão necessária)".into(),
                        paragraph: paragraphs.last().copied(),
                        ..Default::default()
                    },
                )?,
                b"pic" => {
                    anyhow::ensure!(current.is_none(), "Figura DOCX aninhada");
                    current = Some(Figure {
                        paragraph: paragraphs.last().copied(),
                        ..Figure::default()
                    })
                }
                b"blip" => {
                    if current.is_some() {
                        if let Some(member) = blip_embed_target(&e, reader.decoder(), targets)? {
                            anyhow::ensure!(
                                metadata_bytes
                                    .checked_add(std::mem::size_of::<Figure>())
                                    .and_then(|total| total.checked_add(member.len()))
                                    .is_some_and(|total| total <= MAX_DOCX_LAYOUT_BYTES),
                                "Metadados de figuras DOCX excedem 8 MiB"
                            );
                            // Keep borrowing until the picture closes, even for repeated blips.
                            target = Some(member);
                        }
                    }
                }
                b"srcRect" | b"xfrm" => {
                    if let Some(figure) = &mut current {
                        let crop = e.local_name().as_ref() == b"srcRect";
                        for attribute in e.attributes() {
                            let attribute = attribute?;
                            let value = attribute.decoded_and_normalized_value(
                                quick_xml::XmlVersion::Implicit1_0,
                                reader.decoder(),
                            )?;
                            match (crop, attribute.key.local_name().as_ref()) {
                                (true, key) => {
                                    if let Some(index) = [b"l".as_slice(), b"t", b"r", b"b"]
                                        .iter()
                                        .position(|k| *k == key)
                                    {
                                        figure.transform.crop[index] =
                                            value.parse().context("Recorte DOCX inválido")?;
                                    }
                                }
                                (false, b"rot") => {
                                    figure.transform.rotation =
                                        value.parse().context("Rotação DOCX inválida")?
                                }
                                (false, b"flipH") => {
                                    figure.transform.flip_horizontal =
                                        value == "1" || value == "true"
                                }
                                (false, b"flipV") => {
                                    figure.transform.flip_vertical = value == "1" || value == "true"
                                }
                                _ => (),
                            }
                        }
                    }
                }
                _ => (),
            },
            Event::End(e) if e.local_name().as_ref() == b"p" => {
                paragraphs.pop();
            }
            Event::End(e) if e.local_name().as_ref() == b"pic" => {
                if let Some(mut figure) = current.take() {
                    if let Some(member) = target.take() {
                        figure.member = member.clone();
                    }
                    include_figure(&mut pictures, &mut metadata_bytes, figure)?;
                }
            }
            Event::Eof => break,
            _ => (),
        }
    }
    anyhow::ensure!(
        current.is_none() && paragraphs.is_empty(),
        "Estrutura DOCX truncada"
    );
    Ok(pictures)
}

type MediaCheck = Result<Option<String>, String>;

/// Validate once per member, keeping at most one decoded source live. A shared
/// source may still have distinct crops, transparency and rotation warnings.
pub(super) fn validate_media(
    archive: &mut DocxArchive,
    figures: &[Figure],
) -> Result<Vec<MediaCheck>> {
    let mut groups = HashMap::<&str, Vec<usize>>::new();
    for (index, figure) in figures.iter().enumerate() {
        groups.entry(&figure.member).or_default().push(index);
    }
    let mut checks = vec![Ok(None); figures.len()];
    for (member, indices) in groups {
        let image = (|| -> Result<DynamicImage> {
            let ext = member.rsplit('.').next().unwrap_or_default();
            anyhow::ensure!(
                ["png", "jpg", "jpeg", "bmp", "tif", "tiff"]
                    .iter()
                    .any(|e| ext.eq_ignore_ascii_case(e)),
                "formato ou vínculo não suportado"
            );
            let bytes = member_bytes(archive, member)?;
            decode(ImageReader::new(Cursor::new(bytes)).with_guessed_format()?)
        })();
        anyhow::ensure!(
            archive.expanded <= MAX_SOURCE_BYTES,
            "DOCX descomprimido excede 512 MiB"
        );
        let image = match image {
            Ok(image) => image,
            Err(error) => {
                let message: String = format!("{error:#}").chars().take(512).collect();
                for index in indices {
                    checks[index] = Err(message.clone());
                }
                continue;
            }
        };
        let mut transforms = HashMap::new();
        for index in indices {
            let t = figures[index].transform;
            let key = (t.crop, t.rotation, t.flip_horizontal, t.flip_vertical);
            checks[index] = transforms
                .entry(key)
                .or_insert_with(|| {
                    if t == DocxTransform::default() {
                        Ok(alpha_warning(&image))
                    } else {
                        transformed(&image, t)
                            .map(|frame| alpha_warning(&frame))
                            .map_err(|e| format!("{e:#}"))
                    }
                })
                .clone();
        }
    }
    Ok(checks)
}

pub(super) fn apply(image: DynamicImage, transform: DocxTransform) -> Result<DynamicImage> {
    if transform == DocxTransform::default() {
        return Ok(image);
    }
    transformed(&image, transform)
}

fn transformed(image: &DynamicImage, transform: DocxTransform) -> Result<DynamicImage> {
    let [left, top, right, bottom] = transform.crop;
    anyhow::ensure!(
        transform
            .crop
            .iter()
            .all(|p| (-100000..=100000).contains(p)),
        "Recorte DOCX fora dos limites"
    );
    let (w, h) = (image.width() as f64, image.height() as f64);
    let x0 = (w * left as f64 / 100000.).round() as i64;
    let y0 = (h * top as f64 / 100000.).round() as i64;
    let x1 = (w * (1. - right as f64 / 100000.)).round() as i64;
    let y1 = (h * (1. - bottom as f64 / 100000.)).round() as i64;
    anyhow::ensure!(
        x1 > x0
            && y1 > y0
            && x1 - x0 <= 16000
            && y1 - y0 <= 16000
            && (x1 - x0) * (y1 - y0) <= MAX_PIXELS as i64,
        "Dimensões inválidas após recorte DOCX"
    );
    let mut canvas =
        RgbaImage::from_pixel((x1 - x0) as u32, (y1 - y0) as u32, Rgba([255, 255, 255, 0]));
    image::imageops::replace(&mut canvas, &image.to_rgba8(), -x0, -y0);
    let mut image = DynamicImage::ImageRgba8(canvas);
    if transform.flip_horizontal {
        image = image.fliph();
    }
    if transform.flip_vertical {
        image = image.flipv();
    }
    let rotation = transform.rotation.rem_euclid(21_600_000);
    Ok(match rotation {
        0 => image,
        5_400_000 => image.rotate90(),
        10_800_000 => image.rotate180(),
        16_200_000 => image.rotate270(),
        angle => {
            let angle = angle as f32 / 60000.;
            let (sin, cos) = angle.to_radians().sin_cos();
            let nw = (image.height() as f32 * sin.abs() + image.width() as f32 * cos.abs()).ceil()
                as u64;
            let nh = (image.height() as f32 * cos.abs() + image.width() as f32 * sin.abs()).ceil()
                as u64;
            anyhow::ensure!(
                nw <= 16000 && nh <= 16000 && nw * nh <= MAX_PIXELS,
                "Rotação DOCX excede os limites de imagem"
            );
            DynamicImage::ImageRgb8(crate::pixel_ops::rotate(
                &super::opaque(&image, [255; 3]),
                angle,
                [255; 3],
            ))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_outer_document_never_admits_a_finished_picture() {
        assert!(figures(
            br#"<document><pic><blip embed="x"/></pic>"#,
            &HashMap::new()
        )
        .is_err());
        let xml = br#"<document><pic><blip embed="x"/></pic><imagedata id="v"/></document>"#;
        let found = figures(xml, &HashMap::new()).unwrap();
        assert_eq!(found.len(), 2);
        assert!(found[0].member.is_empty());
        assert!(found[1].member.starts_with("VML"));
    }

    #[test]
    fn repeated_media_retains_each_crop_and_rotation() {
        let targets = HashMap::from([("img".into(), "word/media/a.png".into())]);
        let xml = br#"<root><pic><blip embed="img"/><srcRect l="25000" r="25000"/><xfrm rot="5400000"/></pic><pic><blip embed="img"/><xfrm flipH="1"/></pic></root>"#;
        let figures = figures(xml, &targets).unwrap();
        assert_eq!(figures.len(), 2);
        let image = DynamicImage::ImageRgba8(RgbaImage::from_fn(8, 4, |x, y| {
            Rgba([x as u8 * 20, y as u8 * 30, 0, 255])
        }));
        let cropped = apply(image.clone(), figures[0].transform)
            .unwrap()
            .to_rgba8();
        assert_eq!(cropped.dimensions(), (4, 4));
        assert_eq!(cropped.get_pixel(3, 0).0, [40, 0, 0, 255]);
        let flipped = apply(image, figures[1].transform).unwrap().to_rgba8();
        assert_eq!(flipped.dimensions(), (8, 4));
        assert_eq!(flipped.get_pixel(0, 0).0, [140, 0, 0, 255]);
    }

    #[test]
    fn layout_metadata_is_bounded_before_repeating_large_relationship_targets() {
        let target = "a".repeat(MAX_DOCX_LAYOUT_BYTES + 1);
        let targets = HashMap::from([("x".into(), target)]);
        let error = figures(
            br#"<document><pic><blip embed="x"/></pic></document>"#,
            &targets,
        )
        .err()
        .expect("A single huge relationship must not be cloned into the figure list");
        assert!(format!("{error:#}").contains("8 MiB"));
    }
}
