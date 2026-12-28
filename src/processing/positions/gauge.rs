//! Recover a missed zero beside a vertical control valve. The lower-right
//! corner may touch the round gauge diagonally, so follow four neighbours
//! only. No OCR region, source unit or equipment pixel is rewritten.
use super::*;

pub(in crate::processing) fn erase_unread(
    image: &mut RgbImage,
    page: &Page,
    canvas: [u8; 3],
    edges: &[(u32, u32)],
) {
    let tone = luma(canvas);
    if !(170..=215).contains(&tone) || px_sat(canvas) > 12 {
        return;
    }
    finish_clipped_positions(image, page, canvas, edges);
    split_zero::erase(image, page, canvas, edges);
    let (w, h) = image.dimensions();
    let mut fill = crate::cv::components::FloodFill::default();
    for valve in page.regions.iter().filter(|v| {
        v.kind == Kind::Tag
            && v.confidence.unwrap_or_default() >= 0.9
            && crate::model::is_control_valve_tag(&v.text.to_ascii_uppercase())
    }) {
        let Some(rect) = valve.rect.clipped_local(page.crop) else {
            continue;
        };
        let (_, y, right, bottom) = rect.to_pixel_rect(w, h);
        let scale = bottom - y;
        if !(14..=96).contains(&scale) {
            continue;
        }
        let (sw, sh) = (
            (right + 4 * scale).min(w) - right,
            (bottom + 4 * scale).min(h) - bottom,
        );
        let dims = (sw as usize, sh as usize);
        let mut seen = vec![false; dims.0 * dims.1];
        let ink = |i: usize, j: usize| {
            let p = image.get_pixel(right + i as u32, bottom + j as u32).0;
            px_sat(p) <= 12 && luma(p) <= tone - 16
        };
        let mut candidate = None;
        'rows: for j in 0..dims.1 {
            for i in 0..dims.0 {
                if seen[j * dims.0 + i] || !ink(i, j) {
                    continue;
                }
                let cc = fill.take(dims, (i, j), &mut seen, 1, |a, b, dx, dy| {
                    (dx == 0 || dy == 0) && ink(a, b)
                });
                let (l, t, r, b) = cc.bounds;
                let height = b + 1 - t;
                let width = r + 1 - l;
                if l == 0
                    || t == 0
                    || r + 1 == dims.0
                    || b + 1 == dims.1
                    || height < 12
                    || height * 2 < scale as usize
                    || height > scale as usize
                    || !(height / 2..=height * 4 / 5).contains(&width)
                    || !(width * height / 3..=width * height * 4 / 5).contains(&cc.points.len())
                {
                    continue;
                }
                let x = right + l as u32;
                let y = bottom + t as u32;
                if !zero_percent(image, x, y, width as u32, height as u32, tone) {
                    continue;
                }
                // Leave all recognized fields (including explicit Keep) to
                // their regular masks. A protected stroke vetoes the whole zero.
                let occupied = page
                    .regions
                    .iter()
                    .filter_map(|r| r.rect.clipped_local(page.crop))
                    .any(|q| {
                        let (a, b, c, d) = q.to_pixel_rect(w, h);
                        a < x + width as u32 && c > x && b < y + height as u32 && d > y
                    });
                if occupied || candidate.is_some() {
                    candidate = None;
                    break 'rows;
                }
                candidate = Some(cc.points);
            }
        }
        if let Some(points) = candidate {
            let pixels = points
                .iter()
                .map(|&(i, j)| (right + i as u32, bottom + j as u32));
            if pixels.clone().all(|p| edges.binary_search(&p).is_err()) {
                for (x, y) in pixels {
                    image.put_pixel(x, y, Rgb(canvas));
                }
            }
        }
    }
}

fn zero_percent(img: &RgbImage, x: u32, y: u32, w: u32, h: u32, bg: u8) -> bool {
    if x < 4 * h || y < 2 * h || x + w + 2 * h >= img.width() || y + 3 * h >= img.height() {
        return false;
    }
    let dark = |i, j| {
        let p = img.get_pixel(i, j).0;
        px_sat(p) <= 12 && luma(p) < bg - 58
    };
    let blank = |i, j| {
        let p = img.get_pixel(i, j).0;
        px_sat(p) <= 12 && luma(p).abs_diff(bg) <= 8
    };
    // Closed zero with a clear centre and no preceding sign or digit.
    if !(y + h / 3..y + 2 * h / 3)
        .all(|j| dark(x + w / 4, j) && blank(x + w / 2, j) && dark(x + 7 * w / 8, j))
        || !dark(x + w / 2, y)
        || !dark(x + w / 2, y + h - 1)
        || !(x - h / 2..x).all(|i| (y..y + h).all(|j| blank(i, j)))
    {
        return false;
    }
    // Both flat black ends of the vertical valve straddle the readout.
    let rail = |j| {
        let mut run = 0;
        (x - 4 * h..x - h / 3).any(|i| {
            run = if dark(i, j) { run + 1 } else { 0 };
            run >= 2 * h
        })
    };
    if !(y - 2 * h..y - h / 2).any(rail) || !(y + h + h / 2..y + 3 * h).any(rail) {
        return false;
    }
    // Prove the percent sign by two ring strokes and the descending slash.
    let Some(u) = (x + w + 1..=x + w + h / 3).find(|&i| (y..y + h / 2).any(|j| dark(i, j))) else {
        return false;
    };
    let stroke = |a: u32, b: u32| dark(u + a * h / 100, y + b * h / 100);
    let ring = |cx: u32, cy: u32| {
        (cx.saturating_sub(5)..=cx + 5)
            .any(|c| !stroke(c, cy) && stroke(c - 17, cy) && stroke(c + 17, cy))
    };
    ring(26, 26)
        && ring(91, 75)
        && (75..=90).any(|i| stroke(i, 10))
        && (51..=63).any(|i| stroke(i, 50))
        && (26..=40).any(|i| stroke(i, 90))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unread_zero_keeps_percent_valve_and_diagonally_touching_gauge() {
        let mut page = Page::new(
            0,
            "valve".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Tag,
            text: "FV-2410-08A".into(),
            rect: BoxN {
                x: 68. / 512.,
                y: 90. / 512.,
                w: 240. / 512.,
                h: 40. / 512.,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
            removal_requested: false,
            review_choice: None,
        });
        let bg = [192; 3];
        let black = Rgb([0; 3]);
        for gap in [0, 3] {
            let mut expected = RgbImage::from_pixel(512, 512, Rgb(bg));
            for y in [157, 246] {
                for x in 285..355 {
                    expected.put_pixel(x, y, black);
                }
            }
            // Percent sign with two rings and a slash.
            for (x, y) in [(403, 190), (423, 202)] {
                for i in 0..14 {
                    for j in 0..15 {
                        if !(4..10).contains(&i) || !(4..11).contains(&j) {
                            expected.put_pixel(x + i, y + j, black);
                        }
                    }
                }
            }
            for j in 0..27 {
                for i in 0..3 {
                    expected.put_pixel(425 + i - j * 16 / 27, 190 + j, black);
                }
            }
            for x in 397..413 {
                expected.put_pixel(x, 217 + gap, black);
            }
            for x in 390..420 {
                expected.put_pixel(x, 218 + gap, black);
            }
            let mut source = expected.clone();
            for j in 0..27 {
                let (l, r) = if !(3..24).contains(&j) {
                    (4, 17)
                } else {
                    (0, 20)
                };
                for i in l..r {
                    if !(7..13).contains(&i) || !(3..24).contains(&j) {
                        source.put_pixel(380 + i, 190 + j, Rgb([if i < 3 { 126 } else { 26 }; 3]));
                    }
                }
            }
            let mut out = source.clone();
            erase_unread(&mut out, &page, bg, &[]);
            assert!(out == expected, "unread zero with gap {gap}");
            let mut protected = source.clone();
            erase_unread(&mut protected, &page, bg, &[(380, 199)]);
            assert!(protected == source);
            for (x, y) in [(407, 194), (427, 206), (387, 200)] {
                let mut invalid = source.clone();
                // Fill the entire counter, not just one row of the glyph.
                for j in y..y + 7 {
                    for i in x..x + 6 {
                        invalid.put_pixel(i, j, black);
                    }
                }
                let before = invalid.clone();
                erase_unread(&mut invalid, &page, bg, &[]);
                assert!(invalid == before, "unproved geometry at ({x},{y})");
            }
        }
    }
}
