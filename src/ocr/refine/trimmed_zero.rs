//! Refine an OCR boundary through the last zero of a confirmed reading.
//! A right-hand stroke held by a unit or a tag must not be pasted back as text.
use super::*;

fn boundary(rgb: &RgbImage, rows: &[Region], number: &Region, next: &Region) -> Option<f32> {
    let (w, h) = rgb.dimensions();
    let (l, t, r, b) = number.rect.to_pixel_rect(w, h);
    let (x, y, end, d) = next.rect.to_pixel_rect(w, h);
    let g = b - t;
    let tag = next.kind == Kind::Tag;
    if !(24..=96).contains(&g)
        || x <= l
        || x.abs_diff(r) > g / 3
        || (t + b).abs_diff(y + d) > g / 3
        || !(g / 2..=g * 3 / 2).contains(&(d - y))
        || !reliable(next)
        || next.remove
        || next.removal_requested
        || !matches!(next.review_choice, None | Some(ReviewChoice::Keep))
        || if tag {
            x >= r || next.text.trim().len() < 5
        } else {
            next.kind != Kind::Unit
                || !next.independently_confirmed
                || !numeric::is_known_unit(next.text.trim())
                || next.text.trim().len() < 2
        }
    {
        return None;
    }
    let (top, bottom) = (t + g / 6, b - g / 6);
    let ink = |i, j| crate::pixel_ops::luma(rgb.get_pixel(i, j).0) <= 140;
    let active = |i| (top..bottom).any(|j| ink(i, j));
    // The split has to cross the two caps of a closed zero, leaving a clear
    // gap before the next letter. An isolated trailing mark is insufficient.
    let start = (l..x).rev().find(|&i| !active(i))? + 1;
    let stop = (x..end).find(|&i| !active(i))?;
    let zw = stop - start;
    if !(g / 5..=g * 3 / 5).contains(&zw)
        || x - start < zw / 4
        || stop - x < zw / 4
        || start <= l + 2
    {
        return None;
    }
    let ((_, a, _, c), _) = inverse_zero::sealed_zero((start, top, stop, bottom), ink)?;
    if c - a < g * 2 / 5 || (a + c).abs_diff(t + b) > g / 5 {
        return None;
    }
    // The adjacent tag is often lighter than the live reading, including
    // several columns of antialiasing before its first strong stroke.
    let first = (stop..end).find(|&i| {
        if tag {
            (top..bottom).any(|j| crate::pixel_ops::luma(rgb.get_pixel(i, j).0) < 175)
        } else {
            active(i)
        }
    })?;
    let space = first - stop;
    if end - first < g / 2
        || !(g / 10..=if tag { 3 * g } else { g / 2 }).contains(&space)
        || (tag && (stop > r || first < r + g / 2))
        || (!tag && (stop <= r || x.abs_diff(r) > 2))
        || (stop + 2..first.saturating_sub(2))
            .any(|i| (top..bottom).any(|j| crate::pixel_ops::luma(rgb.get_pixel(i, j).0) < 175))
        || rows.iter().any(|a| {
            !std::ptr::eq(a, number)
                && !std::ptr::eq(a, next)
                && (a.rect.iou(number.rect) > 0. || a.rect.iou(next.rect) > 0.)
        })
    {
        return None;
    }
    let cut = (stop + first) / 2;
    Some(cut as f32 / w as f32)
}

pub(super) fn apply(rgb: &RgbImage, rows: &mut [Region]) {
    for n in 0..rows.len() {
        let v = &rows[n];
        if v.kind != Kind::Value
            || !reliable(v)
            || !v.independently_confirmed
            || !v.numeric_only
            || !v.authorized_for_removal()
            || matches!(
                v.review_choice,
                Some(ReviewChoice::Keep | ReviewChoice::Pending)
            )
            || !v.text.trim().ends_with('0')
            || v.text.trim().len() < 2
        {
            continue;
        }
        let hit = rows
            .iter()
            .enumerate()
            .filter(|(_, u)| matches!(u.kind, Kind::Unit | Kind::Tag))
            .find_map(|(i, u)| boundary(rgb, rows, v, u).map(|cut| (i, cut)));
        if let Some((i, cut)) = hit {
            if rows[i].kind == Kind::Unit {
                let v = &mut rows[n];
                v.rect.w = cut - v.rect.x;
                if let Some(nb) = v.number_bbox.as_mut() {
                    nb.w = cut - nb.x;
                }
            }
            let u = &mut rows[i].rect;
            u.w = u.x + u.w - cut;
            u.x = cut;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn clipped_zero_needs_two_caps_separation_and_an_automatic_pair() {
        let make = |kind: Kind, text: &str, l: u32, r: u32| {
            let rect = BoxN {
                x: l as f32 / 256.,
                y: 0.25,
                w: (r - l) as f32 / 256.,
                h: 0.5,
            };
            let value = kind == Kind::Value;
            Region {
                uid: crate::model::new_region_id(),
                kind,
                text: text.into(),
                rect,
                number_bbox: value.then_some(rect),
                numeric_only: value,
                remove: value,
                removal_requested: value,
                manual: false,
                review_choice: None,
                confidence: Some(0.99),
                independently_confirmed: true,
            }
        };
        for tag in [false, true] {
            let mut img = RgbImage::from_pixel(256, 128, Rgb([221; 3]));
            let suffix = if tag {
                make(Kind::Tag, "TT-1000", 91, 236)
            } else {
                make(Kind::Unit, "m3/hr", 91, 205)
            };
            let rows = vec![
                make(Kind::Value, "20", 40, if tag { 104 } else { 91 }),
                suffix,
            ];
            let letter = if tag { 151 } else { 111 };
            for y in 48..80 {
                for x in 40..letter + 14 {
                    if (81..101).contains(&x) && (!(85..97).contains(&x) || !(52..76).contains(&y))
                        || (55..74).contains(&x)
                        || x >= letter
                    {
                        img.put_pixel(x, y, Rgb([55; 3]));
                    }
                }
            }
            let mut result = rows.clone();
            apply(&img, &mut result);
            assert_eq!(result[1].rect.to_pixel_rect(256, 128).0, (101 + letter) / 2);
            if tag {
                assert_eq!(result[0], rows[0]);
            } else {
                assert_eq!(
                    result[0].number_bbox.unwrap().to_pixel_rect(256, 128).2,
                    106
                );
            }
            let done = result.clone();
            apply(&img, &mut result);
            assert_eq!(result, done);
            for n in 0..9 {
                let mut test = rows.clone();
                let mut original = img.clone();
                match n {
                    0 => test[0].manual = true,
                    1 => test[0].review_choice = Some(ReviewChoice::Keep),
                    2 => test[1].manual = true,
                    3 => test[0].independently_confirmed = false,
                    4 => test[0].text = "26".into(),
                    5 => test.push(make(Kind::Protect, "", 86, 112)),
                    6 => {
                        for y in 48..52 {
                            original.put_pixel(90, y, Rgb([221; 3]));
                        }
                    }
                    7 => {
                        for x in 81..letter {
                            original.put_pixel(x, 65, Rgb([55; 3]));
                        }
                    }
                    _ => test[1].kind = Kind::Label,
                }
                let expected = test.clone();
                apply(&original, &mut test);
                assert_eq!(test, expected, "scenario {n}");
            }
        }
    }
}
