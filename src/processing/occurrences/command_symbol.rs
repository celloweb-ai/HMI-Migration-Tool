//! A weak "A" can span a reverse-video command and the pointed alarm
//! below it. Check both shapes against the original before attributing the
//! apparent ink loss to the alarm. This never changes the OCR inventory.
use super::*;
use crate::experion_theme::OccurrenceEvidence;

type Bounds = (u32, u32, u32, u32);

fn red([r, g, b]: [u8; 3]) -> bool {
    r > 210 && g < 45 && b < 45
}

fn yellow([r, g, b]: [u8; 3]) -> bool {
    r > 160 && g > 130 && b < 95
}

// Recover the plate from the source, not the low-confidence outer box.
// The bar and stem must survive at their original positions, and the
// negative space must become light. A solid black tile cannot pass.
fn command(before: &RgbImage, after: &RgbImage, (x, y, r, b): Bounds) -> Option<(Bounds, usize)> {
    let (mut left, mut top, mut right, mut bottom) = (r, b, x, y);
    let mut surface = 0;
    for j in y..b {
        for i in x..r {
            if red(before.get_pixel(i, j).0) {
                if after.get_pixel(i, j)[0] < 160 {
                    return None;
                }
                surface += 1;
                left = left.min(i);
                right = right.max(i + 1);
                top = top.min(j);
                bottom = bottom.max(j + 1);
            }
        }
    }
    let (w, h) = (right.checked_sub(left)?, bottom.checked_sub(top)?);
    if w < 12 || w.abs_diff(h) > w / 3 || surface * 3 < w * h * 2 {
        return None;
    }
    let cx = left + w / 2;
    let mut bar = 0;
    let mut stem = 0;
    let mut ink = 0;
    for j in top..bottom {
        let mut strokes = 0;
        for i in left..right {
            if before.get_pixel(i, j).0.iter().all(|&v| v >= 200) {
                if after.get_pixel(i, j)[0] >= 130 || (j >= top + h / 3 && i.abs_diff(cx) > w / 5) {
                    return None;
                }
                strokes += 1;
            }
        }
        if j < top + h / 3 {
            bar = bar.max(strokes);
        } else if strokes > 0 {
            stem += 1;
        }
        ink += strokes;
    }
    (bar >= w / 3 && stem >= h / 3 && ink >= 15)
        .then_some(((left, top, right, bottom), (surface + ink) as usize))
}

// Read down the center line. An upward warning sign has a dark tip, a
// yellow gap, a vertical stroke, another gap, a dot and a dark base. A
// solid yellow lamp or a process triangle is insufficient evidence.
fn warning(before: &RgbImage, cx: u32, start: u32, end: u32, w: u32) -> Option<(u32, u32)> {
    let dark = |x, y| luma(before.get_pixel(x, y).0) < 96;
    let gold = |x, y| yellow(before.get_pixel(x, y).0);
    let apex = (start..end).find(|&j| dark(cx, j))?;
    let base = (apex..end).find(|&j| (cx - w / 3..=cx + w / 3).all(|i| dark(i, j)))?;
    let h = base - apex + 1;
    if apex - start > w / 2 || h.abs_diff(w) > w / 3 {
        return None;
    }
    let mut rows = apex..base;
    rows.find(|&j| gold(cx, j))?;
    let stem = rows.find(|&j| dark(cx, j))?;
    let gap = rows.find(|&j| gold(cx, j))?;
    let dot = rows.find(|&j| dark(cx, j))?;
    let last = rows.find(|&j| gold(cx, j))?;
    let sides = |j| gold(cx - w / 4, j) && gold(cx + w / 4, j);
    (gap - stem >= h / 5
        && last - dot < gap - stem
        && !(apex..apex + h / 3).any(sides)
        && (apex + h / 2..last).filter(|&j| sides(j)).count() >= (h / 4) as usize)
        .then_some((apex, base))
}

// A diagonal pipe can emerge on the rim of a removed warning. Its dark
// pixels must follow one narrow diagonal, with original and final strokes
// on both sides of the crossing. An isolated rim or base is not a pipe.
fn diagonal(
    before: &RgbImage,
    after: &RgbImage,
    rim: &[(u32, u32)],
    cx: u32,
    base: u32,
    w: u32,
) -> bool {
    let Some(&(x, first)) = rim.first() else {
        return true;
    };
    let side = if x > cx { 1 } else { -1 };
    let offset = |i, j| (i64::from(i) - i64::from(cx)) * side + i64::from(j);
    let mut lo = offset(x, first);
    let mut hi = lo;
    for &(i, j) in rim {
        if (i > cx) != (x > cx) || luma(before.get_pixel(i, j).0) >= 170 {
            return false;
        }
        lo = lo.min(offset(i, j));
        hi = hi.max(offset(i, j));
    }
    if hi - lo > i64::from((w / 6).max(2)) {
        return false;
    }
    let stroke = |j: u32, anchor: bool| {
        (lo - 1..=hi + 1).any(|intercept| {
            let i = i64::from(cx) + side * (intercept - i64::from(j));
            if !(0..i64::from(before.width())).contains(&i) {
                return false;
            }
            let a = luma(before.get_pixel(i as u32, j).0);
            let b = after.get_pixel(i as u32, j)[0];
            b < 120 && (!anchor || (a < 120 && a.abs_diff(b) <= 12))
        })
    };
    let below = base.saturating_add(w / 3).min(before.height() - 1);
    (first.saturating_sub(w / 2)..first)
        .filter(|&j| stroke(j, true))
        .count()
        >= 2
        && (base + 1..=below).filter(|&j| stroke(j, true)).count() >= 2
        && (first..=base + 1).all(|j| stroke(j, false))
}

pub(super) fn verify(
    before: &RgbImage,
    after: &RgbImage,
    page: &Page,
    geometry: &ImageGeometry,
    region: &Region,
    bounds: BoxN,
    labels: &[u64],
) -> Option<OccurrenceEvidence> {
    let size = before.dimensions();
    if region.kind != Kind::Unit
        || region.text.trim() != "A"
        || region.manual
        || region.remove
        || region.independently_confirmed
        || !region.confidence.is_some_and(|p| p < 0.5)
        || labels.is_empty()
        || after.dimensions() != size
        || geometry.output_size != size
        || !bounds.valid()
    {
        return None;
    }
    let (x, y, r, b) = bounds.to_pixel_rect(size.0, size.1);
    if !(12..=128).contains(&(r - x)) || !(24..=160).contains(&(b - y)) {
        return None;
    }
    let mut label = None;
    for other in &page.regions {
        if other.uid == region.uid || other.rect.iou(region.rect) <= 0. {
            continue;
        }
        if other.kind != Kind::Label
            || other.manual
            || other.remove
            || other.text.trim() != "T"
            || !labels.contains(&other.uid)
            || coverage(other.rect, region.rect) < 0.98
        {
            return None;
        }
        if other.confidence.is_some_and(|p| p >= 0.75) {
            // OCR may return both the entire plate and a tighter box on
            // the same glyph. Choose by area, never by insertion order.
            let tile = geometry.map_rect(other.rect)?.to_pixel_rect(size.0, size.1);
            let area = u64::from(tile.2 - tile.0) * u64::from(tile.3 - tile.1);
            label = label.max(Some((area, tile)));
        }
    }
    let (_, tile) = label?;
    let ((l, t, right, bottom), mut samples) = command(before, after, tile)?;
    let w = right - l;
    let cx = l + w / 2;
    let (apex, base) = warning(before, cx, bottom, b, w)?;
    let mut rim = Vec::new();
    for j in y..b {
        for i in x..r {
            if (l..right).contains(&i) && (t..bottom).contains(&j) {
                continue;
            }
            let tone = after.get_pixel(i, j)[0];
            // Allow the antialiased rim but do not count a nearby diagonal
            // pipe as part of the sign. Its core must have cleared.
            let radius = j.saturating_sub(apex).div_ceil(2);
            if (apex..=base).contains(&j) && i.abs_diff(cx) <= radius + w / 5 {
                if i.abs_diff(cx) <= radius.min(w / 3) {
                    if tone < 170 {
                        return None;
                    }
                } else if tone < 170 {
                    rim.push((i, j));
                }
                samples += 1;
            } else if luma(before.get_pixel(i, j).0) < 96 {
                if tone >= 145 {
                    return None;
                }
                samples += 1;
            }
        }
    }
    diagonal(before, after, &rim, cx, base, w).then_some(OccurrenceEvidence {
        method: "command_strokes_and_warning_triangle",
        samples,
        matched: samples,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn command_and_warning_require_each_stroke_the_cleared_sign_and_surrounding_ink() {
        let size = (128, 128);
        let geometry = ImageGeometry::new(size, (0, 0, 128, 128), 0., size);
        let mut page = Page::new(
            0,
            "symbols".into(),
            crate::model::Source::Image("test".into()),
        );
        let region = |kind, text: &str, confidence, x: f32, y: f32, w: f32, h: f32| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: x / 128.,
                y: y / 128.,
                w: w / 128.,
                h: h / 128.,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(confidence),
            independently_confirmed: false,
            removal_requested: false,
            review_choice: None,
        };
        let a = region(Kind::Unit, "A", 0.3, 18., 4., 64., 66.);
        let t = region(Kind::Label, "T", 0.9, 43., 7., 26., 31.);
        let narrow = region(Kind::Label, "T", 0.8, 50., 12., 12., 12.);
        let labels = [t.uid, narrow.uid];
        page.regions.push(t);
        page.regions.push(narrow);
        let mut src = RgbImage::from_pixel(128, 128, Rgb([210; 3]));
        let black = Rgb([0; 3]);
        let gray = Rgb([210; 3]);
        let gold = Rgb([235, 190, 25]);
        src.put_pixel(25, 54, black);
        let mut out = src.clone();
        for j in 10..35 {
            for i in 46..66 {
                let stroke = (j == 15 && (50..63).contains(&i))
                    || ((55..57).contains(&i) && (16..30).contains(&j));
                src.put_pixel(
                    i,
                    j,
                    if stroke {
                        Rgb([255; 3])
                    } else {
                        Rgb([255, 0, 0])
                    },
                );
                if stroke {
                    out.put_pixel(i, j, black);
                }
            }
        }
        for j in 39..=62 {
            let radius = (j - 39) / 2 + 1;
            for i in 56 - radius..=56 + radius {
                let edge = i == 56 - radius || i == 56 + radius || j == 62;
                let mark = i == 56 && matches!(j, 39..=41 | 46..=53 | 57..=59);
                src.put_pixel(i, j, if edge || mark { black } else { gold });
            }
        }
        let check = |a: &Region, p: &Page, source: &RgbImage, target: &RgbImage| {
            verify(source, target, p, &geometry, a, a.rect, &labels)
        };
        let proof = check(&a, &page, &src, &out).unwrap();
        assert_eq!(proof.samples, proof.matched);
        page.regions.reverse();
        assert_eq!(check(&a, &page, &src, &out).unwrap().samples, proof.samples);
        let mut residual = out.clone();
        for i in 44..50 {
            residual.put_pixel(i, 62, black);
        }
        assert!(check(&a, &page, &src, &residual).is_none());
        for sign in [-1, 1] {
            let mut source = src.clone();
            let mut target = out.clone();
            for j in 50..68 {
                let i = (56 + sign * (71 - j)) as u32;
                source.put_pixel(i, j as u32, black);
                target.put_pixel(i, j as u32, black);
            }
            assert!(check(&a, &page, &source, &target).is_some());
            target.put_pixel((56 + sign * 11) as u32, 60, gray);
            assert!(check(&a, &page, &source, &target).is_none());
        }
        for (i, j, value) in [
            (56, 21, gray),
            (54, 15, gray),
            (49, 20, black),
            (56, 52, black),
            (25, 54, gray),
        ] {
            let mut damaged = out.clone();
            damaged.put_pixel(i, j, value);
            assert!(check(&a, &page, &src, &damaged).is_none());
        }
        let mut no_dot = src.clone();
        for j in 57..=59 {
            no_dot.put_pixel(56, j, gold);
        }
        assert!(check(&a, &page, &no_dot, &out).is_none());
        let mut unit = a.clone();
        unit.independently_confirmed = true;
        assert!(check(&unit, &page, &src, &out).is_none());
        unit.independently_confirmed = false;
        unit.manual = true;
        assert!(check(&unit, &page, &src, &out).is_none());
        page.regions
            .push(region(Kind::Unit, "A", 0.98, 24., 41., 12., 20.));
        assert!(check(&a, &page, &src, &out).is_none());
        page.regions.clear();
        assert!(check(&a, &page, &src, &out).is_none());
    }
}
