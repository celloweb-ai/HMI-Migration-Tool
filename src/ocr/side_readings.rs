//! Recheck isolated readings beside an instrument caption. Source pixels and
//! a second recognizer must agree; geometry alone cannot authorize removal.
use super::*;

fn anchored(number: &Detection, detections: &[Detection], (w, h): (u32, u32)) -> bool {
    let b = number.rect;
    let glyph = b.h * h as f32;
    detections.iter().any(|tag| {
        let Some(text) = normalize_tag(&tag.text) else {
            return false;
        };
        tag.confidence >= 0.9
            && [
                "PI-", "PDI-", "TI-", "FI-", "LI-", "PIC-", "TIC-", "FIC-", "LIC-",
            ]
            .iter()
            .any(|p| text.starts_with(p))
            && tag.rect.x >= b.x + b.w
            && (tag.rect.x - b.x - b.w) * w as f32 <= glyph * 3.
            && (tag.rect.y + tag.rect.h * 0.5 - b.y - b.h * 0.5).abs() * h as f32 <= glyph * 0.5
            && detections.iter().any(|unit| {
                unit.confidence >= 0.85
                    && (numeric::is_known_unit(&unit.text)
                        || numeric::parse_numeric_reading(&unit.text)
                            .is_some_and(|p| p.has_unit_suffix))
                    && unit.rect.y > b.y + b.h * 0.5
                    && unit.rect.y - b.y < b.h * 3.
                    && (unit.rect.x + unit.rect.w * 0.5 - tag.rect.x - tag.rect.w * 0.5).abs()
                        * w as f32
                        <= glyph * 3.
            })
    })
}

fn isolated_patch(rgb: &RgbImage, rect: BoxN) -> (RgbImage, BoxN) {
    let (w, h) = rgb.dimensions();
    let (a, b, c, d) = rect.to_pixel_rect(w, h);
    let glyph = d - b;
    let pad = (glyph / 4).clamp(2, 24);
    let (x0, y0, x1, y1) = (
        a.saturating_sub(pad),
        b.saturating_sub(pad),
        (c + pad).min(w),
        (d + pad).min(h),
    );
    let mut patch = image::imageops::crop_imm(rgb, x0, y0, x1 - x0, y1 - y0).to_image();
    let canvas = processing::dominant(&patch);
    let gray_line = |x, y| {
        let p = rgb.get_pixel(x, y).0;
        processing::px_sat(p) <= 18
            && (45..processing::luma(canvas).saturating_sub(24)).contains(&processing::luma(p))
    };
    let top = b.saturating_sub(glyph);
    let bottom = (d + glyph).min(h);
    let mut columns = vec![false; (x1 - x0) as usize];
    if b - top >= glyph / 2 && bottom - d >= glyph / 2 {
        for x in a..c {
            columns[(x - x0) as usize] = (top..b).filter(|&y| gray_line(x, y)).count() * 3
                >= (b - top) as usize
                && (d..bottom).filter(|&y| gray_line(x, y)).count() * 3 >= (bottom - d) as usize;
        }
        let mut i = 0;
        while i < columns.len() {
            if !columns[i] {
                i += 1;
                continue;
            }
            let start = i;
            while i < columns.len() && columns[i] {
                i += 1;
            }
            if i - start > (glyph as usize / 6).max(2) {
                continue;
            }
            for y in 0..patch.height() {
                for x in start.saturating_sub(1)..(i + 1).min(columns.len()) {
                    patch.put_pixel(x as u32, y, image::Rgb(canvas));
                }
            }
        }
    }
    (
        patch,
        BoxN {
            x: x0 as f32 / w as f32,
            y: y0 as f32 / h as f32,
            w: (x1 - x0) as f32 / w as f32,
            h: (y1 - y0) as f32 / h as f32,
        },
    )
}

pub(super) fn retry(
    models: &Path,
    rgb: &RgbImage,
    detections: &[Detection],
    lines: &[Detection],
    cancel: &AtomicBool,
) -> Result<Vec<Detection>> {
    let mut out = Vec::new();
    for (index, number) in detections
        .iter()
        .filter(|d| d.engine == Engine::Paddle && d.confidence >= 0.9)
        .filter(|d| {
            let Some(expected) = numeric::parse_numeric_reading(&d.text) else {
                return false;
            };
            !expected.has_unit_suffix
                && (8. ..=96.).contains(&(d.rect.h * rgb.height() as f32))
                && !lines.iter().any(|line| {
                    line.confidence >= 0.9
                        && overlaps(line.rect, d.rect)
                        && numeric::parse_numeric_reading(&line.text)
                            .is_some_and(|p| numeric::numbers_agree(&expected, &p))
                })
                && anchored(d, detections, rgb.dimensions())
        })
        .enumerate()
    {
        check_cancel(cancel)?;
        ensure!(
            index < 16,
            "Limite da confirmação de leituras laterais atingido"
        );
        let (patch, parent) = isolated_patch(rgb, number.rect);
        let (patch, transform) = prepare_clean_ocr_patch(
            &patch,
            (0, 0, patch.width(), patch.height()),
            3,
            24,
            (960, 360),
        );
        let expected = numeric::parse_numeric_reading(&number.text).expect("numeric agenda");
        for mut line in paddle::lines_cancellable(models, &patch, &[BoxN::default()], cancel)? {
            if line.confidence < 0.9
                || !numeric::parse_numeric_reading(&line.text)
                    .is_some_and(|p| numeric::numbers_agree(&expected, &p) && !p.has_unit_suffix)
            {
                continue;
            }
            let Some(local) = transform.map(line.rect) else {
                continue;
            };
            line.rect = local.global(parent);
            line.char_boxes.clear();
            if overlaps(line.rect, number.rect) {
                out.push(line);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isolated_recognition_clears_only_a_proven_crossing_gray_line_in_its_copy() {
        let mut source = RgbImage::from_pixel(300, 240, image::Rgb([192; 3]));
        for y in 0..240 {
            source.put_pixel(140, y, image::Rgb([100; 3]));
        }
        for y in 90..130 {
            for x in 90..95 {
                source.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
        let original = source.clone();
        let rect = BoxN {
            x: 80. / 300.,
            y: 85. / 240.,
            w: 90. / 300.,
            h: 50. / 240.,
        };
        let (patch, parent) = isolated_patch(&source, rect);
        let (x0, y0, _, _) = parent.to_pixel_rect(300, 240);
        assert_eq!(patch.get_pixel(140 - x0, 110 - y0).0, [192; 3]);
        assert_eq!(patch.get_pixel(92 - x0, 110 - y0).0, [0; 3]);
        assert_eq!(source, original);
        source.put_pixel(140, 20, image::Rgb([192; 3]));
        let only_digit = RgbImage::from_pixel(300, 240, image::Rgb([192; 3]));
        let (patch, _) = isolated_patch(&only_digit, rect);
        assert!(patch.pixels().all(|p| p.0 == [192; 3]));
    }
}
