//! A dashed process signal may cross a NaN valve position. The same column
//! must contain an independent, unobstructed NaN and percent sign. The clean
//! occurrence supplies only a test for equality, never pixels for the output.
use super::*;
use crate::model::Region;

struct Match {
    number: BoxN,
    unit: BoxN,
    split: Split,
    wire: [u8; 3],
}

/// The OCR crop starts at an integer pixel, while its normalized PDF
/// location can be displaced by up to half a sample. Store the centers
/// of the outermost proved pixels so floor/ceil recover the very same
/// raster extent after conversion to page coordinates and back. An extra
/// row of the neighboring valve would invalidate the exact comparison.
fn source_pixel_centers(rect: BoxN, (w, h): (u32, u32)) -> BoxN {
    let (l, t, r, b) = rect.to_pixel_rect(w, h);
    BoxN {
        x: (l as f32 + 0.5) / w as f32,
        y: (t as f32 + 0.5) / h as f32,
        w: (r - l - 1) as f32 / w as f32,
        h: (b - t - 1) as f32 / h as f32,
    }
}

fn compare(image: &RgbImage, number: BoxN, unit: BoxN, reference_top: u32) -> Option<Match> {
    let (w, h) = image.dimensions();
    let (l, t, r, b) = number.to_pixel_rect(w, h);
    let (u, _, end, _) = unit.to_pixel_rect(w, h);
    let g = b - t;
    if !(32..=96).contains(&g)
        || u <= r
        || u - r > g / 4
        || end - u > g
        || end - u < g / 3
        || reference_top.abs_diff(t) < 2 * g
        || reference_top + g > h
    {
        return None;
    }
    let mut shade = None;
    let mut wire_points = Vec::new();
    let mut percent_ink = 0;
    let canvas = image.get_pixel(l, reference_top + g - 1).0;
    for j in 0..g {
        for x in l..end {
            let p = image.get_pixel(x, t + j).0;
            let q = image.get_pixel(x, reference_top + j).0;
            if (r..u).contains(&x) && q != canvas {
                return None;
            }
            if p == q {
                percent_ink += u32::from(x >= u && q != canvas);
                continue;
            }
            if px_sat(p) != 0 || !(60..=155).contains(&p[0]) || *shade.get_or_insert(p) != p {
                return None;
            }
            wire_points.push((x, t + j));
        }
    }
    let wire = shade?;
    let x0 = wire_points.iter().map(|p| p.0).min()?;
    let x1 = wire_points.iter().map(|p| p.0).max()?;
    let y0 = wire_points.iter().map(|p| p.1).min()?;
    let y1 = wire_points.iter().map(|p| p.1).max()?;
    let (dx, dy) = (x1 - x0, y1 - y0);
    if percent_ink < 2 * g
        || x0 >= r
        || x1 <= u
        || dy < g / 2
        || dx < g
        || wire_points.len() < g as usize * 2
        || wire_points
            .iter()
            .any(|&(x, y)| ((y - y0) * dx).abs_diff((x1 - x) * dy) > dx * g / 3)
    {
        return None;
    }
    // This tone must be absent from the entire reference. Classifying
    // antialiasing as a wire would lose some of the original letter strokes.
    if (reference_top..reference_top + g).any(|y| (l..end).any(|x| image.get_pixel(x, y).0 == wire))
    {
        return None;
    }
    let reference = prove(image, (l, reference_top, r, reference_top + g))?;
    let local = |(x, y): (u32, u32)| (x, t + (y - reference_top));
    let glyphs: Vec<_> = reference
        .glyphs
        .into_iter()
        .map(local)
        .filter(|&(x, y)| image.get_pixel(x, y).0 != wire)
        .collect();
    let mut contour: Vec<_> = reference.contour.into_iter().map(local).collect();
    // Include the dash tails in the fringe guard. Only actual source
    // pixels of the proved tone are pinned. Holes in the wire stay holes.
    for y in t.saturating_sub(g / 3)..(b + g / 3).min(h) {
        for x in l..end {
            if image.get_pixel(x, y).0 == wire {
                contour.push((x, y));
            }
        }
    }
    Some(Match {
        number,
        unit,
        split: Split { glyphs, contour },
        wire,
    })
}

fn locate(image: &RgbImage, rows: &[Region], crop: BoxN, target: BoxN) -> Option<Match> {
    let (w, h) = image.dimensions();
    let (l, t, _, b) = target.to_pixel_rect(w, h);
    let g = b - t;
    if !(32..=96).contains(&g) {
        return None;
    }
    let confirmed = |r: &&Region| {
        !r.manual && r.independently_confirmed && r.confidence.is_some_and(|s| s >= 0.97)
    };
    for r in rows
        .iter()
        .filter(confirmed)
        .filter(|r| r.kind == Kind::Value && r.numeric_only && r.text == "NaN")
    {
        let Some(n) = r.effective_numeric_rect().clipped_local(crop) else {
            continue;
        };
        let (x, y, right, base) = n.to_pixel_rect(w, h);
        if x.abs_diff(l) > g / 6 || y.abs_diff(t) < g * 2 || (base - y).abs_diff(g) > g / 3 {
            continue;
        }
        for u in rows
            .iter()
            .filter(confirmed)
            .filter(|r| r.kind == Kind::Unit && r.text == "%")
        {
            let Some(suffix) = u.rect.clipped_local(crop) else {
                continue;
            };
            let (ux, uy, _, ub) = suffix.to_pixel_rect(w, h);
            if uy.abs_diff(y) > 2 || ub.abs_diff(base) > 2 || ux.abs_diff(right) > g / 4 {
                continue;
            }
            let number = BoxN {
                w: n.x + n.w - target.x,
                ..target
            };
            let unit = BoxN {
                x: suffix.x,
                w: suffix.w,
                ..target
            };
            let mid = (y + base) / 2;
            for top in mid.saturating_sub(g * 2 / 3)..=mid.saturating_sub(g / 3) {
                if let Some(m) = compare(image, number, unit, top) {
                    return Some(m);
                }
            }
        }
    }
    None
}

pub(super) fn split(image: &RgbImage, page: &Page, number: BoxN) -> Option<Split> {
    let m = locate(image, &page.regions, page.crop, number)?;
    let w = image.width() as f32;
    ((m.number.w - number.w).abs() * w < 2.).then_some(m.split)
}

fn wire_speck(image: &RgbImage, r: &Region, m: &Match) -> bool {
    if r.kind != Kind::Value
        || r.manual
        || r.independently_confirmed
        || r.remove
        || r.removal_requested
        || r.review_choice.is_some()
        || !r.confidence.is_some_and(|c| c < 0.5)
        || r.text.len() != 1
        || !r.text.as_bytes()[0].is_ascii_digit()
    {
        return false;
    }
    let (w, h) = image.dimensions();
    let (l, t, right, bottom) = m.number.to_pixel_rect(w, h);
    let g = bottom - t;
    let (x, y, end, b) = r.rect.to_pixel_rect(w, h);
    if x < l
        || end > right
        || y + 2 < bottom
        || b > bottom + g / 3
        || end - x > g / 3
        || b - y > g / 3
    {
        return false;
    }
    let canvas = image.get_pixel(l, bottom - 1).0;
    let mut count = 0;
    for yy in y..b {
        for xx in x..end {
            let p = image.get_pixel(xx, yy).0;
            if p == m.wire {
                count += 1;
            } else if p != canvas {
                return false;
            }
        }
    }
    count * 3 >= (end - x) * (b - y)
}

pub(crate) fn recover(
    image: &RgbImage,
    rows: &mut Vec<Region>,
    mut reread: impl FnMut(BoxN) -> anyhow::Result<Option<f32>>,
) -> anyhow::Result<()> {
    let original = rows.clone();
    for row in original.iter().filter(|r| {
        r.kind == Kind::Value
            && !r.numeric_only
            && r.text == "NaN%"
            && !r.manual
            && !r.remove
            && !r.removal_requested
            && r.review_choice.is_none()
            && !r.independently_confirmed
            && r.confidence.is_some_and(|c| c >= 0.97)
    }) {
        let Some(m) = locate(image, &original, BoxN::default(), row.rect) else {
            continue;
        };
        if ((row.rect.x + row.rect.w) - (m.unit.x + m.unit.w)).abs() > row.rect.w * 0.08
            || original.iter().any(|r| {
                r.uid != row.uid
                    && (r.manual
                        || r.review_choice.is_some()
                        || matches!(
                            r.kind,
                            Kind::Protect | Kind::Tag | Kind::Interlock | Kind::Unit
                        ))
                    && r.rect.iou(row.rect) > 0.
            })
        {
            continue;
        }
        let Some(score) = reread(m.number)?.filter(|v| *v >= 0.97) else {
            continue;
        };
        let Some(number) = rows.iter_mut().find(|r| r.uid == row.uid) else {
            continue;
        };
        let mut suffix = row.clone();
        suffix.uid = crate::model::new_region_id();
        suffix.kind = Kind::Unit;
        suffix.text = "%".into();
        suffix.rect = m.unit;
        suffix.number_bbox = None;
        suffix.independently_confirmed = true;
        number.text = "NaN".into();
        number.rect = source_pixel_centers(m.number, image.dimensions());
        number.number_bbox = Some(number.rect);
        number.numeric_only = true;
        number.independently_confirmed = true;
        number.confidence = Some(row.confidence.unwrap_or_default().min(score));
        number.remove = true;
        rows.retain(|r| !wire_speck(image, r, &m));
        rows.push(suffix);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossed_nan_preserves_the_exact_scanlines_through_fractional_pdf_crops() {
        let size = (1024, 512);
        let original = BoxN {
            x: 118. / 1024.,
            y: 110. / 512.,
            w: 84. / 1024.,
            h: 48. / 512.,
        };
        let centered = source_pixel_centers(original, size);
        let pixels = original.to_pixel_rect(size.0, size.1);
        assert_eq!(centered.to_pixel_rect(size.0, size.1), pixels);
        for shift in [-0.46, 0.42] {
            let crop = BoxN {
                x: 200. / 2048.,
                y: 216. / 1024.,
                w: 0.5,
                h: 0.5,
            };
            let fractional = BoxN {
                x: (200. + shift) / 2048.,
                y: (216. - shift) / 1024.,
                ..crop
            };
            let roundtrip = |r: BoxN| {
                r.global(fractional)
                    .clipped_local(crop)
                    .unwrap()
                    .to_pixel_rect(size.0, size.1)
            };
            assert_ne!(roundtrip(original), pixels);
            assert_eq!(roundtrip(centered), pixels);
        }
    }

    #[test]
    fn crossed_nan_requires_exact_ink_and_never_recreates_a_wire() {
        let mut image = RgbImage::from_pixel(256, 256, Rgb([192; 3]));
        for offset in [0, 128] {
            for y in 0..26 {
                for x in [18, 74] {
                    for i in 0u32..21 {
                        if !(5..16).contains(&i) || i.abs_diff((y * 20) / 25) < 3 {
                            image.put_pixel(x + i, 25 + y + offset, Rgb([55; 3]));
                        }
                    }
                }
                if y >= 6 {
                    for i in 45..62 {
                        image.put_pixel(i, 25 + y + offset, Rgb([55; 3]));
                    }
                }
                for x in 0..6 {
                    image.put_pixel(123 - y / 2 + x, y + 25 + offset, Rgb([55; 3]));
                }
            }
            for j in 0..=27 {
                image.put_pixel(37 - j, 9 + j + offset, Rgb([0; 3]));
            }
        }
        let number = BoxN {
            x: 10. / 256.,
            y: 10. / 256.,
            w: 90. / 256.,
            h: 52. / 256.,
        };
        let unit = BoxN {
            x: 104. / 256.,
            w: 26. / 256.,
            ..number
        };
        assert!(compare(&image, number, unit, 138).is_none());
        for x in (61..87).chain(98..127) {
            for y in 0..5 {
                image.put_pixel(x, 56 - (x - 61) / 2 + y, Rgb([105; 3]));
            }
        }
        let m = compare(&image, number, unit, 138).unwrap();
        let mut out = image.clone();
        for (x, y) in m.split.glyphs {
            assert!(x < 100);
            assert!(!m.split.contour.contains(&(x, y)));
            out.put_pixel(x, y, Rgb([192; 3]));
        }
        for y in 10..62 {
            for x in 10..130 {
                let p = image.get_pixel(x, y);
                if x >= 100 || p.0 == [105; 3] || p.0 == [0; 3] {
                    assert_eq!(out.get_pixel(x, y), p);
                } else {
                    assert_eq!(out.get_pixel(x, y).0, [192; 3]);
                }
            }
        }
        // An unexplained stroke on the unit or a changed letter vetoes the split.
        for (x, y) in [(110, 20), (20, 40)] {
            let mut altered = image.clone();
            altered.put_pixel(x, y, Rgb([11; 3]));
            assert!(compare(&altered, number, unit, 138).is_none());
        }
    }
}
