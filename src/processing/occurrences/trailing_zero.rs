//! A shared OCR boundary can place half of the final digit under a unit
//! or a tag. Check the aligned original, independently of the erase mask.
use super::*;
use crate::experion_theme::OccurrenceEvidence;

type Bounds = (u32, u32, u32, u32);

pub(super) fn residual(
    before: &RgbImage,
    after: &RgbImage,
    page: &Page,
    geometry: &ImageGeometry,
    value: &Region,
) -> Option<OccurrenceEvidence> {
    let number = value.text.trim();
    if value.manual
        || !value.independently_confirmed
        || value.confidence? < 0.9
        || !value.authorized_for_removal()
        || matches!(
            value.review_choice,
            Some(crate::model::ReviewChoice::Keep | crate::model::ReviewChoice::Pending)
        )
        || !number.ends_with('0')
        || number.bytes().filter(u8::is_ascii_digit).count() < 2
        || before.dimensions() != after.dimensions()
        || before.dimensions() != geometry.output_size
    {
        return None;
    }
    let (w, h) = before.dimensions();
    let bounds = |row: &Region| -> Option<Bounds> {
        let rect = geometry.map_rect(row.rect)?;
        let [x, y, r, b] = [
            rect.x * w as f32,
            rect.y * h as f32,
            (rect.x + rect.w) * w as f32,
            (rect.y + rect.h) * h as f32,
        ]
        .map(|p| p.round() as u32);
        (x < r && y < b && r <= w && b <= h).then_some((x, y, r, b))
    };
    // Use the original line height. A tightened number_bbox can omit the caps.
    let (l, t, r, b) = bounds(value)?;
    let g = b - t;
    if !(14..=96).contains(&g) || !(g / 2..=10 * g).contains(&(r - l)) {
        return None;
    }
    let (top, bottom) = (t + g / 6, b - g / 6);
    let ink = |x, y| luma(before.get_pixel(x, y).0) < 140;
    let active = |x| (top..bottom).any(|y| ink(x, y));
    let seed = (l..r).rev().find(|&x| active(x))?;
    let start = (l..seed).rev().find(|&x| !active(x))? + 1;
    let stop = (seed..(r + g / 2).min(w)).find(|&x| !active(x))?;
    if start <= l + 2 || stop.abs_diff(r) > g / 3 || !(g / 5..=g * 3 / 5).contains(&(stop - start))
    {
        return None;
    }
    let first = (stop..(stop + 3 * g + 1).min(w)).find(|&x| active(x))?;
    if first < r
        || first - stop < (g / 10).max(3)
        || (stop + 1..first - 1).any(|x| (top..bottom).any(|y| after.get_pixel(x, y)[0] < 150))
    {
        return None;
    }
    let mut owner = None;
    for row in &page.regions {
        if row.uid == value.uid {
            continue;
        }
        let Some((x, y, e, d)) = bounds(row) else {
            continue;
        };
        if y >= bottom || d <= top || e <= start || x > first {
            continue;
        }
        if row.manual
            || row.remove
            || row.removal_requested
            || owner.is_some()
            || !matches!(
                row.review_choice,
                None | Some(crate::model::ReviewChoice::Keep)
            )
            || row.confidence? < 0.9
            || (y + d).abs_diff(t + b) > g / 3
            || !(g / 2..=g * 3 / 2).contains(&(d - y))
            || x < start
            || e < first + g / 3
        {
            return None;
        }
        let valid = match row.kind {
            Kind::Unit => {
                row.independently_confirmed
                    && crate::numeric::is_known_unit(&row.text)
                    && x.abs_diff(r) <= 2
                    && first - stop <= g / 2
            }
            Kind::Tag => {
                x + g / 3 >= r
                    && x <= r + g * 3 / 2
                    && first >= r + g / 2
                    && crate::ocr::normalize_tag(&row.text).is_some()
            }
            _ => false,
        };
        if !valid {
            return None;
        }
        owner = Some(row.uid);
    }
    owner?;
    let (mut prefix, mut cleared) = (0, 0);
    for x in l..start {
        for y in top..bottom {
            if ink(x, y) {
                prefix += 1;
                cleared += usize::from(after.get_pixel(x, y)[0] >= 170);
            }
        }
    }
    if prefix < 12 || 4 * cleared < 3 * prefix {
        return None;
    }
    let occupied = |y| (start..stop).any(|x| ink(x, y));
    let a = (top..bottom).find(|&y| occupied(y))?;
    let c = (top..bottom).rev().find(|&y| occupied(y))? + 1;
    if c - a < g * 2 / 5 || (a + c).abs_diff(t + b) > g / 5 {
        return None;
    }
    arc(before, after, (start, a, stop, c))
}

fn arc(before: &RgbImage, after: &RgbImage, (l, t, r, b): Bounds) -> Option<OccurrenceEvidence> {
    let (w, h) = (r - l, b - t);
    if h < 12 || !(h / 2..=h * 4 / 5).contains(&w) {
        return None;
    }
    let ink = |x, y| luma(before.get_pixel(x, y).0) < 140;
    // Both side strokes, a clear centre and both caps must be present in
    // the source. Neither a parenthesis alone nor a straight rail qualifies.
    if !(t + h / 3..t + 2 * h / 3).all(|y| {
        (l..l + w / 3).any(|x| ink(x, y))
            && (l + 2 * w / 3..r).any(|x| ink(x, y))
            && (l + w / 3..l + 2 * w / 3).all(|x| !ink(x, y) && after.get_pixel(x, y)[0] >= 150)
    }) || !(l + w / 3..l + 2 * w / 3)
        .all(|x| (t..t + h / 4).any(|y| ink(x, y)) && (b - h / 4..b).any(|y| ink(x, y)))
    {
        return None;
    }
    let (mut samples, mut matched) = (0, 0);
    let mut prev = None::<(u32, u32)>;
    for y in t..b {
        let (mut left, mut right) = (r, l);
        for x in l..r {
            if !ink(x, y) {
                continue;
            }
            let source = before.get_pixel(x, y).0;
            if px_sat(source) > 40 {
                return None;
            }
            samples += 1;
            let out = after.get_pixel(x, y)[0];
            if out < 145 && luma(source).abs_diff(out) <= 24 {
                if x < l + w / 2 {
                    return None;
                }
                matched += 1;
                left = left.min(x);
                right = right.max(x);
            }
        }
        // One connected stroke turning inward at the top and bottom.
        if left > right
            || prev.is_some_and(|(a, c)| left > c + 1 || right + 1 < a)
            || ((y == t || y + 1 == b) && left >= r - w / 5)
            || ((t + h / 3..t + 2 * h / 3).contains(&y) && right < r - w / 4)
        {
            return None;
        }
        prev = Some((left, right));
    }
    if samples * 3 < (w * h) as usize
        || samples * 3 > (2 * w * h) as usize
        || matched * 2 < 3 * h as usize
        || matched * 4 < samples
    {
        return None;
    }
    Some(OccurrenceEvidence {
        method: "trailing_zero_arc",
        samples,
        matched,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn row(kind: Kind, text: &str, x: u32, w: u32) -> Region {
        Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: x as f32 / 512.,
                y: 44. / 128.,
                w: w as f32 / 512.,
                h: 32. / 128.,
            },
            remove: kind == Kind::Value,
            numeric_only: kind == Kind::Value,
            manual: false,
            review_choice: None,
            removal_requested: false,
            confidence: Some(0.996),
            independently_confirmed: true,
            number_bbox: None,
        }
    }

    #[test]
    fn proved_right_arc_crossing_an_automatic_unit_or_tag_boundary() {
        for tag in [false, true] {
            let geometry = ImageGeometry::new((512, 128), (0, 0, 512, 128), 0., (512, 128));
            let mut page = Page::new(
                0,
                "test".into(),
                crate::model::Source::Image("unused".into()),
            );
            page.regions = vec![
                row(Kind::Value, "230", 100, 142 - 100),
                if tag {
                    row(Kind::Tag, "TI-3210-08", 142, 82)
                } else {
                    row(Kind::Unit, "m3/hr", 142, 64)
                },
            ];
            let mut src = RgbImage::from_pixel(512, 128, Rgb([221; 3]));
            let mut out = src.clone();
            let letter = if tag { 179 } else { 155 };
            for j in 0..20 {
                for x in 111..125 {
                    src.put_pixel(x, 50 + j, Rgb([55; 3]));
                }
                for x in letter..letter + 6 {
                    src.put_pixel(x, 50 + j, Rgb([50; 3]));
                    out.put_pixel(x, 50 + j, Rgb([50; 3]));
                }
                let inset = match j.min(19 - j) {
                    0 => 3,
                    1 => 2,
                    2 | 3 => 1,
                    _ => 0,
                };
                for x in 136 + inset..148 - inset {
                    if (2..18).contains(&j) && x >= 138 + inset && x < 146 - inset {
                        continue;
                    }
                    src.put_pixel(x, 50 + j, Rgb([65; 3]));
                    if x >= 142 {
                        out.put_pixel(x, 50 + j, Rgb([65; 3]));
                    }
                }
            }
            let hit =
                |a: &RgbImage, b: &RgbImage, p: &Page| residual(a, b, p, &geometry, &p.regions[0]);
            assert_eq!(hit(&src, &out, &page).unwrap().method, "trailing_zero_arc");
            for case in 0..12 {
                let mut p = page.clone();
                let mut a = src.clone();
                let mut b = out.clone();
                match case {
                    0 => p.regions[0].manual = true,
                    1 => p.regions[0].remove = false,
                    2 => p.regions[1].manual = true,
                    3 => p.regions[0].text = "238".into(),
                    4 => p.regions[0].independently_confirmed = false,
                    5 => p.regions.push(row(Kind::Protect, "", 141, 5)),
                    6 => p.regions[1].kind = Kind::Label,
                    7 => {
                        for x in 148..letter {
                            a.put_pixel(x, 59, Rgb([60; 3]));
                        }
                    }
                    8 => {
                        for y in 50..70 {
                            a.put_pixel(142, y, Rgb([60; 3]));
                        }
                    }
                    9 => {
                        for x in 136..148 {
                            b.put_pixel(x, 60, Rgb([221; 3]));
                        }
                    }
                    10 => {
                        for y in 50..70 {
                            for x in 136..148 {
                                b.put_pixel(x, y, Rgb(if x == 147 { [65; 3] } else { [221; 3] }));
                            }
                        }
                    }
                    _ => {
                        for y in 50..70 {
                            for x in 136..148 {
                                b.put_pixel(x, y, Rgb([221; 3]));
                            }
                        }
                    }
                }
                assert!(hit(&a, &b, &p).is_none(), "case {case}, tag {tag}");
            }
        }
    }
}
