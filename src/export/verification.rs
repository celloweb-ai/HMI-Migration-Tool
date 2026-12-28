//! Re-open the exact staged ZIP before publishing it. Only small fingerprints
//! survive the render batch. Decode one image at a time and read XLSX sparsely.
use super::{TagRow, OCCURRENCE_HEADERS, TAG_HEADERS};
use anyhow::{ensure, Context, Result};
use calamine::{DataRef, DataType, Reader};
use image::{ImageDecoder, ImageFormat, ImageReader, RgbImage};
use sha2::{Digest, Sha256};
use std::{
    io::{Cursor, Read, Seek},
    sync::atomic::{AtomicBool, Ordering},
};
use zip::ZipArchive;

pub(super) struct ImageProof {
    png_len: usize,
    pixels: [u8; 32],
    jpeg: Option<(usize, [u8; 32])>,
}

impl ImageProof {
    pub(super) fn new(frame: &RgbImage, png: &[u8], jpg: &[u8]) -> Self {
        Self {
            png_len: png.len(),
            // Check decoded pixels, independently of PNG compression or metadata.
            pixels: Sha256::digest(frame.as_raw()).into(),
            // JPEG is lossy. Bind it to the exact encoding made from this frame.
            jpeg: (!jpg.is_empty()).then(|| (jpg.len(), Sha256::digest(jpg).into())),
        }
    }
}

fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    ensure!(!cancel.load(Ordering::Relaxed), "Exportação cancelada");
    Ok(())
}

pub(super) fn verify(
    mut file: impl Read + Seek,
    screens: &[(String, ImageProof)],
    workbook: &[u8],
    rows: &[(TagRow, String)],
    size: (u32, u32),
    png_only: bool,
    cancel: &AtomicBool,
) -> Result<()> {
    check_cancel(cancel)?;
    file.rewind()?;
    let mut zip = ZipArchive::new(file).context("Não foi possível abrir o ZIP temporário")?;
    let count = screens.len() * if png_only { 1 } else { 2 };
    ensure!(
        zip.len() == count + 1 && !screens.is_empty(),
        "A quantidade de arquivos no ZIP difere do lote exportado"
    );
    let mut index = 0;
    let mut files = std::collections::HashSet::with_capacity(screens.len());
    for (stem, proof) in screens {
        ensure!(
            files.insert(stem.as_str()) && proof.jpeg.is_none() == png_only,
            "Inventário de imagens inconsistente no ZIP"
        );
        // Match by physical index and exact expected name. A lookup by name
        // alone may hide duplicate files.
        for (ext, format, len) in [
            ("jpg", ImageFormat::Jpeg, proof.jpeg.map(|v| v.0)),
            ("png", ImageFormat::Png, Some(proof.png_len)),
        ] {
            let Some(len) = len else { continue };
            check_cancel(cancel)?;
            let mut member = zip.by_index(index)?;
            let name = format!("displays/{stem}.{ext}");
            ensure!(
                member.name()? == name && member.size() == len as u64,
                "Nome ou tamanho divergente no ZIP para {name}"
            );
            let mut bytes = Vec::with_capacity(len);
            // Bound the read by the known encoder output and force the final CRC check.
            (&mut member).take(len as u64 + 1).read_to_end(&mut bytes)?;
            ensure!(bytes.len() == len, "Imagem incompleta no ZIP para {name}");
            verify_image(&bytes, format, size, proof)
                .with_context(|| format!("Falha ao conferir {name}"))?;
            index += 1;
        }
    }
    check_cancel(cancel)?;
    ensure!(
        rows.iter().all(|(_, stem)| files.contains(stem.as_str())),
        "Tags.xlsx referencia uma tela ausente do ZIP"
    );
    let mut sheet = zip.by_index(index)?;
    ensure!(
        sheet.name()? == "Tags.xlsx" && sheet.size() == workbook.len() as u64,
        "Tags.xlsx está ausente ou incompleto"
    );
    // Compare with the in-memory workbook before parsing it. No second 32 MiB copy.
    let mut buf = [0u8; 16384];
    for part in workbook.chunks(buf.len()) {
        sheet.read_exact(&mut buf[..part.len()])?;
        ensure!(part == &buf[..part.len()], "Tags.xlsx foi alterado no ZIP");
    }
    ensure!(
        sheet.read(&mut buf)? == 0,
        "Tags.xlsx contém dados excedentes"
    );
    verify_workbook(workbook, rows, size, png_only, cancel)
}

fn verify_image(
    bytes: &[u8],
    format: ImageFormat,
    size: (u32, u32),
    proof: &ImageProof,
) -> Result<()> {
    let decoder = ImageReader::with_format(Cursor::new(bytes), format).into_decoder()?;
    ensure!(
        decoder.dimensions() == size && decoder.color_type() == image::ColorType::Rgb8,
        "Dimensões ou formato de pixels divergentes"
    );
    let mut rgb = vec![0; decoder.total_bytes() as usize];
    decoder.read_image(&mut rgb)?;
    ensure!(
        rgb.as_chunks::<3>()
            .0
            .iter()
            .all(|p| p[0] == p[1] && p[1] == p[2]),
        "A imagem contém pixels coloridos"
    );
    if format == ImageFormat::Png {
        ensure!(
            Sha256::digest(&rgb)[..] == proof.pixels,
            "O PNG não corresponde aos pixels da tela normalizada"
        );
    } else {
        let (_, hash) = proof.jpeg.context("JPG inesperado")?;
        ensure!(
            Sha256::digest(bytes)[..] == hash,
            "O JPG não corresponde à tela normalizada"
        );
    }
    Ok(())
}

fn text(cell: &DataRef<'_>, expected: &str) -> bool {
    cell.get_string() == Some(expected) || (expected.is_empty() && cell.is_empty())
}

fn number(cell: &DataRef<'_>, expected: f64) -> bool {
    matches!(cell, DataRef::Float(_) | DataRef::Int(_))
        && cell.as_f64().is_some_and(|v| (v - expected).abs() <= 1e-12)
}

fn verify_workbook(
    bytes: &[u8],
    rows: &[(TagRow, String)],
    size: (u32, u32),
    png_only: bool,
    cancel: &AtomicBool,
) -> Result<()> {
    let mut book = calamine::Xlsx::new(Cursor::new(bytes))?;
    ensure!(
        book.sheet_names() == ["Tags", "Ocorrências"],
        "Abas incorretas em Tags.xlsx"
    );
    for (name, headers) in [
        ("Tags", TAG_HEADERS.as_slice()),
        ("Ocorrências", OCCURRENCE_HEADERS.as_slice()),
    ] {
        let mut reader = book.worksheet_cells_reader(name)?;
        let mut next = reader.next_cell_with_formula_metadata()?;
        for row in 0..=rows.len() {
            check_cancel(cancel)?;
            let mut cells: [DataRef<'_>; 14] = Default::default();
            let mut min_col = 0;
            while next.as_ref().is_some_and(|cell| cell.pos.0 as usize == row) {
                let cell = next.take().context("Célula ausente em Tags.xlsx")?;
                let col = cell.pos.1 as usize;
                ensure!(
                    col >= min_col && col < headers.len() && cell.formula.is_none(),
                    "Célula inválida em Tags.xlsx, aba {name}, linha {}",
                    row + 1
                );
                cells[col] = cell.value;
                min_col = col + 1;
                next = reader.next_cell_with_formula_metadata()?;
            }
            if row == 0 {
                ensure!(
                    headers.iter().zip(&cells).all(|(h, c)| text(c, h)),
                    "Cabeçalho incorreto em Tags.xlsx, aba {name}"
                );
                continue;
            }
            let (tag, stem) = &rows[row - 1];
            // Match rows in order, including repeated tags with distinct PV/SP
            // readings, empty links and 64-bit UIDs stored as literal text.
            let png = format!("displays/{stem}.png");
            let matches = if name == "Tags" {
                let (x, y, right, bottom) = crate::model::BoxN {
                    x: tag.x,
                    y: tag.y,
                    w: tag.w,
                    h: tag.h,
                }
                .to_pixel_rect(size.0, size.1);
                text(&cells[0], &tag.screen)
                    && text(&cells[1], &tag.tag)
                    && text(&cells[2], &tag.value)
                    && text(&cells[3], &tag.unit)
                    && [tag.x, tag.y, tag.w, tag.h]
                        .into_iter()
                        .zip(&cells[4..8])
                        .all(|(v, c)| number(c, f64::from(v)))
                    && [x, y, right - x, bottom - y]
                        .into_iter()
                        .zip(&cells[8..12])
                        .all(|(v, c)| number(c, f64::from(v)))
                    && text(&cells[12], &png)
                    && if png_only {
                        text(&cells[13], "")
                    } else {
                        text(&cells[13], &format!("displays/{stem}.jpg"))
                    }
            } else {
                let uid = |id: Option<u64>| id.map(|n| n.to_string()).unwrap_or_default();
                number(&cells[0], (row + 1) as f64)
                    && text(&cells[1], &png)
                    && text(&cells[2], &tag.tag_uid.to_string())
                    && text(&cells[3], &uid(tag.value_uid))
                    && text(&cells[4], &uid(tag.unit_uid))
                    && text(&cells[5], tag.role.code())
            };
            ensure!(
                matches,
                "Ocorrência divergente em Tags.xlsx, aba {name}, linha {}",
                row + 1
            );
        }
        ensure!(
            next.is_none(),
            "Há linhas excedentes em Tags.xlsx, aba {name}"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{export::tag_workbook, review::ReadoutRole};
    use image::{codecs::jpeg::JpegEncoder, Rgb};
    use std::io::Write;
    use zip::{write::SimpleFileOptions, ZipWriter};

    const SIZE: (u32, u32) = (16, 8);

    fn rows() -> Vec<(TagRow, String)> {
        [ReadoutRole::Pv, ReadoutRole::Sp]
            .into_iter()
            .enumerate()
            .map(|(i, role)| {
                (
                    TagRow {
                        region_id: 0,
                        tag_uid: u64::MAX,
                        unit_uid: Some(101),
                        role,
                        value_uid: Some(i as u64 + 400),
                        screen: "=Tela A & B".into(),
                        tag: "PT-101".into(),
                        unit: "bar g".into(),
                        value: "1.0".into(),
                        x: 0.1213,
                        y: 0.1,
                        w: 0.25,
                        h: 0.4,
                    },
                    "a".into(),
                )
            })
            .collect()
    }

    fn bundle(entries: &[(&str, &[u8])]) -> Result<Cursor<Vec<u8>>> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            zip.start_file(*name, SimpleFileOptions::default())?;
            zip.write_all(bytes)?;
        }
        Ok(zip.finish()?)
    }

    fn image(gray: u8) -> Result<(RgbImage, Vec<u8>, Vec<u8>)> {
        let rgb = RgbImage::from_pixel(SIZE.0, SIZE.1, Rgb([gray; 3]));
        let mut png = Cursor::new(Vec::new());
        rgb.write_to(&mut png, ImageFormat::Png)?;
        let mut jpg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpg, 100).encode_image(&rgb)?;
        Ok((rgb, png.into_inner(), jpg))
    }

    #[test]
    fn workbook_preserves_repeated_tags_and_rejects_duplicated_or_drifted_occurrences() -> Result<()>
    {
        let original = rows();
        let cancel = AtomicBool::new(false);
        for png_only in [true, false] {
            let book = tag_workbook(&original, SIZE, png_only)?;
            let check = |b: &[u8]| verify_workbook(b, &original, SIZE, png_only, &cancel);
            check(&book)?;
            let mut copy = original.clone();
            copy[1] = copy[0].clone();
            assert!(check(&tag_workbook(&copy, SIZE, png_only)?).is_err());
            assert!(check(&tag_workbook(&original[..1], SIZE, png_only)?).is_err());
            let mut changed = original.clone();
            changed[0].0.x += 0.01;
            assert!(check(&tag_workbook(&changed, SIZE, png_only)?).is_err());
            assert!(check(&tag_workbook(&original, SIZE, !png_only)?).is_err());
            let mut extra = original.clone();
            extra.push(extra[0].clone());
            assert!(check(&tag_workbook(&extra, SIZE, png_only)?).is_err());
        }
        Ok(())
    }

    #[test]
    fn staged_archive_checks_inventory_names_contents_and_cancellation() -> Result<()> {
        let (frame, png, jpg) = image(125)?;
        let rows = rows();
        let wb = tag_workbook(&rows, SIZE, false)?;
        let proof = [("a".into(), ImageProof::new(&frame, &png, &jpg))];
        let cancel = AtomicBool::new(false);
        let entries: [(&str, &[u8]); 3] = [
            ("displays/a.jpg", &jpg),
            ("displays/a.png", &png),
            ("Tags.xlsx", &wb),
        ];
        let check = |members: &[(&str, &[u8])]| {
            verify(bundle(members)?, &proof, &wb, &rows, SIZE, false, &cancel)
        };
        check(&entries)?;
        assert!(check(&entries[..2]).is_err());
        let mut changed = entries;
        changed[1].0 = "displays/b.png";
        assert!(check(&changed).is_err());
        let mut corrupted = wb.clone();
        corrupted[7] ^= 1;
        changed = entries;
        changed[2].1 = &corrupted;
        assert!(check(&changed).is_err());
        cancel.store(true, Ordering::Relaxed);
        assert!(check(&entries).is_err());
        Ok(())
    }

    #[test]
    fn image_verification_rejects_swaps_color_format_and_size() -> Result<()> {
        let (frame, png, jpg) = image(130)?;
        let proof = ImageProof::new(&frame, &png, &jpg);
        verify_image(&png, ImageFormat::Png, SIZE, &proof)?;
        verify_image(&jpg, ImageFormat::Jpeg, SIZE, &proof)?;
        let (_, other_png, other_jpg) = image(15)?;
        assert!(verify_image(&other_png, ImageFormat::Png, SIZE, &proof).is_err());
        assert!(verify_image(&other_jpg, ImageFormat::Jpeg, SIZE, &proof).is_err());
        assert!(verify_image(&jpg, ImageFormat::Png, SIZE, &proof).is_err());
        assert!(verify_image(&png, ImageFormat::Png, (8, 16), &proof).is_err());
        let mut colored = frame;
        colored.put_pixel(0, 0, Rgb([131, 130, 130]));
        let mut bytes = Cursor::new(Vec::new());
        colored.write_to(&mut bytes, ImageFormat::Png)?;
        let bad = ImageProof::new(&colored, bytes.get_ref(), &[]);
        assert!(verify_image(bytes.get_ref(), ImageFormat::Png, SIZE, &bad).is_err());
        Ok(())
    }
}
