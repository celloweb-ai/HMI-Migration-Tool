//! A short OCR box may clip both caps of an inverse zero. Require the entire
//! sealed chamber, a separate unit and an independently read, matching zero
//! beside the same unit on a nearby light row. No OCR text is synthesized.
use super::*;

type Rect = (u32, u32, u32, u32);

fn automatic(r: &Region) -> bool {
    !r.manual && !r.removal_requested && r.review_choice.is_none() && r.rect.valid()
}

fn paired_unit<'a>(rows: &'a [Region], value: &Region, w: u32, h: u32) -> Option<&'a Region> {
    let (_, t, r, b) = value.rect.to_pixel_rect(w, h);
    let g = b - t;
    let mut units = rows.iter().filter(|u| {
        if u.kind != Kind::Unit
            || !automatic(u)
            || u.remove
            || !u.independently_confirmed
            || u.confidence.unwrap_or_default() < 0.8
            || !numeric::is_known_unit(u.text.trim())
        {
            return false;
        }
        let (x, y, _, d) = u.rect.to_pixel_rect(w, h);
        x + 2 >= r
            && x <= r + g / 2
            && (y + d).abs_diff(t + b) <= g / 3
            && (g / 2..=2 * g).contains(&(d - y))
    });
    let unit = units.next()?;
    units.next().is_none().then_some(unit)
}

fn zero_mask(rgb: &RgbImage, (l, t, r, b): Rect, inverse: bool) -> Option<(Rect, Vec<(u32, u32)>)> {
    sealed_zero((l, t, r, b), |x, y| {
        let intensity = crate::pixel_ops::luma(rgb.get_pixel(x, y).0);
        if inverse {
            intensity >= 108
        } else {
            intensity <= 113
        }
    })
}

pub(super) fn sealed_zero(
    (l, t, r, b): Rect,
    foreground: impl Fn(u32, u32) -> bool,
) -> Option<(Rect, Vec<(u32, u32)>)> {
    let mut ink = Vec::new();
    let mut bounds = (r, b, l, t);
    for y in t..b {
        for x in l..r {
            if foreground(x, y) {
                bounds = (
                    bounds.0.min(x),
                    bounds.1.min(y),
                    bounds.2.max(x + 1),
                    bounds.3.max(y + 1),
                );
                ink.push((x, y));
            }
        }
    }
    if ink.is_empty() {
        return None;
    }
    let (a, c, e, f) = bounds;
    let (w, h) = (e - a, f - c);
    if !(16..=80).contains(&h)
        || !(h / 2..=h * 4 / 5).contains(&w)
        || ink.len() * 3 < (w * h) as usize
        || ink.len() * 3 > (w * h * 2) as usize
    {
        return None;
    }
    for (x, y) in &mut ink {
        *x -= a;
        *y -= c;
    }
    // Two side strokes enclosing a blank centre, with top and bottom caps.
    if !(h / 3..2 * h / 3).all(|y| {
        ink.iter().any(|&(i, j)| j == y && i < w / 3)
            && ink.iter().any(|&(i, j)| j == y && i >= 2 * w / 3)
            && !ink
                .iter()
                .any(|&(i, j)| j == y && (w / 3..2 * w / 3).contains(&i))
    }) || !(w / 3..2 * w / 3).all(|x| {
        ink.iter().any(|&(i, j)| i == x && j < h / 5)
            && ink.iter().any(|&(i, j)| i == x && j >= 4 * h / 5)
    }) {
        return None;
    }
    Some((bounds, ink))
}

fn confirmed(rgb: &RgbImage, rows: &[Region], value: &Region) -> Option<BoxN> {
    if value.kind != Kind::Value
        || value.text.trim() != "0"
        || value.independently_confirmed
        || value.remove
        || !value.numeric_only
        || !automatic(value)
        || value.confidence.unwrap_or_default() < 0.85
    {
        return None;
    }
    let (w, h) = rgb.dimensions();
    let (x, y, r, b) = value.rect.to_pixel_rect(w, h);
    let g = b - y;
    if !(18..=80).contains(&g) || !(g / 2..=g * 5 / 4).contains(&(r - x)) {
        return None;
    }
    let unit = paired_unit(rows, value, w, h)?;
    let (ux, uy, ur, ub) = unit.rect.to_pixel_rect(w, h);
    // Probe over the blank prefix so the broad plate can be found even
    // when the narrow, vertically clipped digit is all the detector sees.
    let hint = BoxN {
        x: x.checked_sub(2 * g)? as f32 / w as f32,
        y: uy as f32 / h as f32,
        w: (r - x + 2 * g) as f32 / w as f32,
        h: (ub - uy) as f32 / h as f32,
    };
    let plate @ (l, t, end, d) = inverse_fields::sealed_bounds(rgb, hint)?;
    if end > ux
        || ux - end > g / 2
        || !(3 * (d - t)..=6 * (d - t)).contains(&(end - l))
        || rows.iter().any(|other| {
            let (a, c, e, f) = other.rect.to_pixel_rect(w, h);
            !std::ptr::eq(other, value) && a < end && e > l && c < d && f > t
        })
    {
        return None;
    }
    let ((a, c, e, f), ink) = zero_mask(rgb, plate, true)?;
    if a.abs_diff(x) > g / 4
        || e.abs_diff(r) > g / 3
        || c.abs_diff(y) > g / 4
        || f.abs_diff(b) > g / 4
        || c < t + 4
        || f + 4 > d
        || a < l + 4
        || e + 4 > end
        || (t..d).any(|j| {
            (l..end).any(|i| {
                (!(a - 4..e + 4).contains(&i) || !(c..f).contains(&j))
                    && rgb.get_pixel(i, j).0 != [0; 3]
            })
        })
    {
        return None;
    }
    let reference = rows.iter().any(|other| {
        if other.text.trim() != "0"
            || !automatic(other)
            || !other.authorized_for_removal()
            || !other.independently_confirmed
            || other.confidence.unwrap_or_default() < 0.95
        {
            return false;
        }
        let rect @ (p, q, s, v) = other.rect.to_pixel_rect(w, h);
        if p.abs_diff(x) > g / 4
            || s.abs_diff(r) > g / 3
            || !(g..=5 * g).contains(&q.abs_diff(y))
            || !(g..=3 * g).contains(&(v - q))
        {
            return false;
        }
        let Some(u) = paired_unit(rows, other, w, h) else {
            return false;
        };
        if !u.text.trim().eq_ignore_ascii_case(unit.text.trim())
            || u.rect.to_pixel_rect(w, h).2.abs_diff(ur) > g / 4
        {
            return false;
        }
        let Some((_, mask)) = zero_mask(rgb, rect, false) else {
            return false;
        };
        let common = ink
            .iter()
            .filter(|p| {
                mask.binary_search_by_key(&(p.1, p.0), |&(x, y)| (y, x))
                    .is_ok()
            })
            .count();
        common * 100 >= (mask.len() + ink.len() - common) * 85
    });
    reference.then_some(BoxN {
        x: (a - 4) as f32 / w as f32,
        y: (c - 2) as f32 / h as f32,
        w: (e - a + 8) as f32 / w as f32,
        h: (f - c + 4) as f32 / h as f32,
    })
}

pub(super) fn apply(rgb: &RgbImage, rows: &mut [Region]) {
    let matches: Vec<_> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, v)| confirmed(rgb, rows, v).map(|r| (i, r)))
        .collect();
    for (i, rect) in matches {
        rows[i].number_bbox = Some(rect);
        rows[i].rect = rect;
        rows[i].independently_confirmed = true;
        rows[i].remove = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn row(kind: Kind, text: &str, (l, t, r, b): Rect, confirmed: bool) -> Region {
        let rect = BoxN {
            x: l as f32 / 512.,
            y: t as f32 / 512.,
            w: (r - l) as f32 / 512.,
            h: (b - t) as f32 / 512.,
        };
        Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect,
            manual: false,
            confidence: Some(if confirmed { 0.98 } else { 0.87 }),
            independently_confirmed: confirmed,
            remove: kind == Kind::Value && confirmed,
            numeric_only: kind == Kind::Value,
            number_bbox: (kind == Kind::Value).then_some(rect),
            removal_requested: false,
            review_choice: None,
        }
    }

    #[test]
    fn clipped_inverse_zero_requires_same_unit_closed_plate_and_matching_reading() {
        let mut image = RgbImage::from_pixel(512, 512, Rgb([221; 3]));
        for y in 100..150 {
            for x in 70..270 {
                image.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        for x in 0..20 {
            for y in 0..32 {
                if !(4..16).contains(&x) || !(4..28).contains(&y) {
                    image.put_pixel(243 + x, 109 + y, Rgb([221; 3]));
                    image.put_pixel(243 + x, 204 + y, Rgb([0; 3]));
                }
            }
        }
        let original = vec![
            row(Kind::Value, "0", (241, 111, 269, 139), false),
            row(Kind::Unit, "kw", (274, 105, 320, 145), true),
            row(Kind::Value, "0", (240, 196, 268, 244), true),
            row(Kind::Unit, "kW", (274, 196, 320, 244), true),
        ];
        let mut rows = original.clone();
        apply(&image, &mut rows);
        assert!(rows[0].authorized_for_removal() && rows[0].independently_confirmed);
        assert_eq!(rows[0].rect.to_pixel_rect(512, 512), (239, 107, 267, 143));
        assert_eq!(rows[1..], original[1..]);
        for scenario in 0..10 {
            let mut candidate = original.clone();
            let mut img = image.clone();
            match scenario {
                0 => candidate[0].manual = true,
                1 => candidate[0].review_choice = Some(ReviewChoice::Keep),
                2 => candidate[1].independently_confirmed = false,
                3 => candidate[2].text = "8".into(),
                4 => candidate[3].text = "V".into(),
                5 => candidate.push(row(Kind::Protect, "", (75, 102, 255, 147), false)),
                6 => img.put_pixel(130, 125, Rgb([220; 3])),
                7 => img.put_pixel(70, 120, Rgb([221; 3])),
                8 => {
                    for x in 247..259 {
                        img.put_pixel(x, 125, Rgb([221; 3]));
                    }
                }
                _ => {
                    for x in 247..259 {
                        img.put_pixel(x, 221, Rgb([0; 3]));
                    }
                }
            }
            let before = candidate.clone();
            apply(&img, &mut candidate);
            assert_eq!(candidate, before, "scenario {scenario}");
        }
    }
}
