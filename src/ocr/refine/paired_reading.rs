//! Separate a confirmed decimal from its unit when a coloured frame
//! obscures the full-height gap. Require another independently separated
//! occurrence in the same instrument column and an adjacent limit badge.
use super::*;
use crate::domain_profile::is_suo;

fn split(rgb: &RgbImage, rows: &[Region], r: &Region) -> Option<(String, String, BoxN, BoxN)> {
    if !reliable(r)
        || r.kind != Kind::Value
        || !r.independently_confirmed
        || r.remove
        || r.review_choice.is_some()
        || r.removal_requested
        || r.number_bbox.is_some()
        || r.numeric_only
        || r.confidence? < 0.95
    {
        return None;
    }
    let parsed = numeric::parse_numeric_reading(r.text.trim())?;
    let number = parsed.numeric_text;
    let unit = parsed.unit_suffix?;
    if !matches!(number.as_bytes(), [b'0'..=b'9', b'.' | b',', b'0'..=b'9'])
        || !numeric::is_known_unit(&unit)
    {
        return None;
    }
    let (w, h) = rgb.dimensions();
    let (l, t, end, b) = r.rect.to_pixel_rect(w, h);
    let g = b - t;
    if !(30..=90).contains(&g)
        || !(2 * g..=4 * g).contains(&(end - l))
        || rows
            .iter()
            .any(|v| !std::ptr::eq(v, r) && v.rect.iou(r.rect) > 0.)
    {
        return None;
    }
    let limit = rows.iter().any(|s| {
        let (x, y, _, d) = s.rect.to_pixel_rect(w, h);
        reliable(s)
            && !s.remove
            && s.kind == Kind::Alarm
            && matches!(s.text.trim(), "HH" | "LL")
            && x >= end
            && x - end <= g
            && (y + d).abs_diff(t + b) <= g / 3
    });
    if !limit {
        return None;
    }
    let reference = rows.iter().find_map(|v| {
        if !reliable(v)
            || !v.authorized_for_removal()
            || !v.independently_confirmed
            || v.text.trim() != number
            || matches!(
                v.review_choice,
                Some(ReviewChoice::Keep | ReviewChoice::Pending)
            )
        {
            return None;
        }
        let (x, y, right, d) = v.rect.to_pixel_rect(w, h);
        if x.abs_diff(l) > g / 2
            || !(g..=20 * g).contains(&y.abs_diff(t))
            || !(g * 2 / 3..=g * 3 / 2).contains(&(right - x))
        {
            return None;
        }
        rows.iter()
            .any(|s| {
                let (a, c, e, f) = s.rect.to_pixel_rect(w, h);
                s.kind == Kind::Unit
                    && reliable(s)
                    && s.independently_confirmed
                    && !s.remove
                    && s.text.trim().eq_ignore_ascii_case(&unit)
                    && a + 2 >= right
                    && a <= right + g / 4
                    && e.abs_diff(end) <= g / 2
                    && (c + f).abs_diff(y + d) < g / 3
            })
            .then_some(right - x)
    })?;
    let mid = (t + b) / 2;
    let column = |x| {
        (mid - g / 3..mid + g / 3)
            .filter(|&y| crate::pixel_ops::luma(rgb.get_pixel(x, y).0) < 150)
            .count()
    };
    let nominal = l + reference;
    let last = (nominal - g / 3..nominal + g / 8)
        .rev()
        .find(|&x| column(x) >= 3)?;
    let first = (last + 1..end).find(|&x| column(x) >= 3)?;
    if !(g / 10..=g / 3).contains(&(first - last))
        || last + g / 2 >= end
        || !(last + 1..first).all(|x| column(x) == 0)
        || (first..end).filter(|&x| column(x) >= 3).count() < g as usize / 2
    {
        return None;
    }
    let mut runs = 0;
    let mut active = false;
    for i in l..=last {
        let now = column(i) >= 3;
        runs += usize::from(now && !active);
        active = now;
    }
    if runs != 2 {
        return None;
    }
    let cut = (first + last).div_ceil(2) as f32 / w as f32;
    let nb = BoxN {
        w: cut - r.rect.x,
        ..r.rect
    };
    let ub = BoxN {
        x: cut,
        w: r.rect.x + r.rect.w - cut,
        ..r.rect
    };
    Some((number, unit, nb, ub))
}

// A limit and an adjacent MSUO/ASUO label may have been split inside
// the last digit. Never restore this clipped stroke as part of the badge.
// Only trim as far as the first blank column within a continuous gap.
fn badge_edge(rgb: &RgbImage, rows: &[Region], badge: &Region) -> Option<(usize, BoxN)> {
    if badge.kind != Kind::Status
        || !is_suo(badge.text.trim())
        || !badge.independently_confirmed
        || !reliable(badge)
        || badge.remove
        || !matches!(badge.review_choice, None | Some(ReviewChoice::Keep))
        || badge.removal_requested
    {
        return None;
    }
    let (w, h) = rgb.dimensions();
    let (x, t, r, b) = badge.rect.to_pixel_rect(w, h);
    let g = b - t;
    if !(24..=72).contains(&g) || !(2 * g..=4 * g).contains(&(r - x)) || x < g {
        return None;
    }
    let mut values = rows.iter().enumerate().filter(|(_, v)| {
        if v.kind != Kind::Value
            || !reliable(v)
            || v.manual
            || v.remove
            || v.removal_requested
            || v.number_bbox.is_some_and(|b| b != v.rect)
            || v.review_choice.is_some()
            || !matches!(
                v.text.trim().as_bytes(),
                [b'0'..=b'9', b'.' | b',', b'0'..=b'9']
            )
        {
            return false;
        }
        let (_, y, e, d) = v.rect.to_pixel_rect(w, h);
        e.abs_diff(x) <= 2 && y.abs_diff(t) <= 2 && d.abs_diff(b) <= 2
    });
    let (value, _) = values.next()?;
    if values.next().is_some() {
        return None;
    }
    let mid = (t + b) / 2;
    let core = mid - g / 4..mid + g / 4;
    let connected = core
        .clone()
        .filter(|&j| (x - 2..=x).all(|i| crate::pixel_ops::luma(rgb.get_pixel(i, j).0) < 130))
        .count();
    if connected < (g / 5) as usize {
        return None;
    }
    let cut = (x + 1..=x + g / 6).find(|&i| {
        (i..i + g / 8).all(|u| {
            core.clone().all(|j| {
                let p = rgb.get_pixel(u, j).0;
                crate::pixel_ops::px_sat(p) < 25 && (170..=214).contains(&crate::pixel_ops::luma(p))
            })
        })
    })?;
    let shifted = cut as f32 / w as f32;
    Some((
        value,
        BoxN {
            x: shifted,
            w: badge.rect.w + badge.rect.x - shifted,
            ..badge.rect
        },
    ))
}

pub(super) fn apply(rgb: &RgbImage, rows: &mut Vec<Region>) {
    trimmed_zero::apply(rgb, rows);
    for i in 0..rows.len() {
        if let Some((value, rect)) = badge_edge(rgb, rows, &rows[i]) {
            // The OCR split has a shared edge. Move both halves together:
            // safety capture excludes adjacent numeric boxes from its halo.
            let number = &mut rows[value];
            number.rect.w = rect.x - number.rect.x;
            if number.number_bbox.is_some() {
                number.number_bbox = Some(number.rect);
            }
            rows[i].rect = rect;
        }
        let Some((number, unit, nb, ub)) = split(rgb, rows, &rows[i]) else {
            continue;
        };
        let v = &mut rows[i];
        let mut suffix = v.clone();
        suffix.uid = crate::model::new_region_id();
        suffix.kind = Kind::Unit;
        suffix.text = unit;
        suffix.rect = ub;
        v.text = number;
        v.rect = nb;
        v.number_bbox = Some(nb);
        v.numeric_only = true;
        v.remove = true;
        rows.push(suffix);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn confirmed_limit_reading_requires_a_gap_matching_unit_and_independent_peer() {
        let mut img = RgbImage::from_pixel(512, 512, Rgb([221; 3]));
        for y in 242..270 {
            for x in (250..260).chain(276..296).chain(306..340).chain(356..370) {
                img.put_pixel(x, y, Rgb([80; 3]));
            }
        }
        let make = |kind: Kind, text: &str, x: u32, y: u32, w: u32| crate::model::Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: x as f32 / 512.,
                y: y as f32 / 512.,
                w: w as f32 / 512.,
                h: 52. / 512.,
            },
            number_bbox: None,
            numeric_only: false,
            manual: false,
            remove: false,
            review_choice: None,
            removal_requested: false,
            confidence: Some(0.99),
            independently_confirmed: true,
        };
        let mut rows = vec![
            make(Kind::Value, "1.5 bar g", 240, 230, 148),
            make(Kind::Alarm, "HH", 402, 230, 50),
            make(Kind::Value, "1.5", 240, 68, 57),
            make(Kind::Unit, "bar g", 299, 68, 78),
        ];
        rows[2].numeric_only = true;
        rows[2].remove = true;
        let mut clipped = vec![
            make(Kind::Value, "1.0", 50, 300, 50),
            make(Kind::Status, "MSUO", 100, 300, 140),
        ];
        let mut source = RgbImage::from_pixel(512, 512, Rgb([192; 3]));
        for x in 94..105 {
            for y in 311..340 {
                source.put_pixel(x, y, Rgb([80; 3]));
            }
        }
        let (value, corrected) = badge_edge(&source, &clipped, &clipped[1]).unwrap();
        assert_eq!(corrected.to_pixel_rect(512, 512), (105, 300, 240, 352));
        let mut merged = clipped.clone();
        merged[0].numeric_only = true;
        merged[0].number_bbox = Some(merged[0].rect);
        apply(&source, &mut merged);
        assert_eq!(merged[0].rect.to_pixel_rect(512, 512), (50, 300, 105, 352));
        assert_eq!(merged[0].number_bbox, Some(merged[0].rect));
        assert_eq!(merged[1].rect, corrected);
        // OCR assigns Keep automatically to MSUO. A manual choice is binding.
        clipped[1].review_choice = Some(ReviewChoice::Keep);
        assert_eq!(
            badge_edge(&source, &clipped, &clipped[1]),
            Some((value, corrected))
        );
        clipped[1].choose(ReviewChoice::Keep);
        assert!(badge_edge(&source, &clipped, &clipped[1]).is_none());
        clipped[1].manual = false;
        clipped[1].review_choice = None;
        for x in 105..125 {
            source.put_pixel(x, 325, Rgb([0; 3]));
        }
        assert!(badge_edge(&source, &clipped, &clipped[1]).is_none());
        let mut clean = rows.clone();
        apply(&img, &mut clean);
        assert_eq!(clean.len(), 5);
        assert_eq!(clean[0].text, "1.5");
        assert!(clean[0].authorized_for_removal());
        assert_eq!(clean[0].uid, rows[0].uid);
        assert_eq!(clean[1..4], rows[1..]);
        assert_eq!(clean[4].kind, Kind::Unit);
        assert_eq!(clean[4].text, "bar g");
        assert!(!clean[4].remove);
        assert!((296..306).contains(&clean[4].rect.to_pixel_rect(512, 512).0));
        for n in 0..8 {
            let mut test = rows.clone();
            let mut source = img.clone();
            match n {
                0 => test[0].manual = true,
                1 => test[0].review_choice = Some(ReviewChoice::Keep),
                2 => test[0].independently_confirmed = false,
                3 => test[1].kind = Kind::Label,
                4 => test[2].text = "2.5".into(),
                5 => test[3].text = "kg".into(),
                6 => test.push(make(Kind::Protect, "", 269, 230, 12)),
                _ => {
                    for x in 296..306 {
                        for y in 242..270 {
                            source.put_pixel(x, y, Rgb([80; 3]));
                        }
                    }
                }
            }
            let before = test.clone();
            apply(&source, &mut test);
            assert_eq!(test, before, "scenario {n}");
        }
    }
}
