//! Isolate an attached A in a controller's reverse-video setpoint. The
//! electrical suffix remains ambiguous outside a verified SP/PV pair.
use super::*;

fn split(rgb: &RgbImage, rows: &[Region], r: &Region) -> Option<(String, BoxN, BoxN)> {
    if r.kind != Kind::Label || !reliable(r) || r.review_choice.is_some() || r.remove {
        return None;
    }
    let number = r.text.trim().strip_suffix(['A', 'a'])?.trim();
    if !numeric::is_standalone_numeric(number) {
        return None;
    }
    let (w, h) = rgb.dimensions();
    let (x, y, right, b) = r.rect.to_pixel_rect(w, h);
    let g = b - y;
    if !(24..=112).contains(&g) || !(2 * g..=6 * g).contains(&(right - x)) {
        return None;
    }
    let row = |kind: Kind, text: &str| {
        rows.iter()
            .filter(|a| a.kind == kind && reliable(a) && a.text.trim() == text)
            .map(|a| a.rect.to_pixel_rect(w, h))
            .collect::<Vec<_>>()
    };
    let (mid, pv) = ((y + b) / 2, row(Kind::Label, "PV"));
    let paired = row(Kind::Label, "SP").iter().any(|&(l, t, end, d)| {
        end <= x
            && x - end <= 3 * g
            && t <= mid
            && d >= mid
            && pv.iter().any(|&(u, v, _, z)| {
                u.abs_diff(l) <= g / 3
                    && (g * 2 / 3..=g * 2).contains(&((v + z) / 2).saturating_sub(mid))
                    && rows.iter().any(|a| {
                        let (left, top, e, bot) = a.rect.to_pixel_rect(w, h);
                        a.kind == Kind::Unit
                            && reliable(a)
                            && !a.remove
                            && a.text.trim() == "%"
                            && e.abs_diff(right) <= g / 2
                            && left > x
                            && top <= (v + z) / 2
                            && bot >= (v + z) / 2
                    })
            })
    });
    if !paired {
        return None;
    }
    let probe = BoxN {
        w: r.rect.w - g as f32 * 0.5 / w as f32,
        ..r.rect
    };
    let (_, t, last, d) = crate::ocr::inverse_fields::sealed_bounds(rgb, probe)?;
    if !(g / 3..=g).contains(&right.saturating_sub(last)) || last <= x + g || t >= mid || d <= mid {
        return None;
    }
    let dark = |i, j| crate::pixel_ops::luma(rgb.get_pixel(i, j).0) < 150;
    if !(last..last + g / 16).all(|i| (y..b).all(|j| !dark(i, j)))
        || (y..b)
            .filter(|&j| (last..right).any(|i| dark(i, j)))
            .count()
            < (g / 2) as usize
        || (x..last).filter(|&i| (t..d).any(|j| !dark(i, j))).count() < (g / 2) as usize
    {
        return None;
    }
    let cut = last as f32 / w as f32;
    Some((
        number.into(),
        BoxN {
            w: cut - r.rect.x,
            ..r.rect
        },
        BoxN {
            x: cut,
            w: r.rect.x + r.rect.w - cut,
            ..r.rect
        },
    ))
}

pub(super) fn apply(rgb: &RgbImage, rows: &mut Vec<Region>) {
    for i in 0..rows.len() {
        let Some((number, digits, unit)) = split(rgb, rows, &rows[i]) else {
            continue;
        };
        let reading = &mut rows[i];
        let mut suffix = reading.clone();
        suffix.uid = crate::model::new_region_id();
        suffix.text = "A".into();
        suffix.kind = Kind::Unit;
        suffix.rect = unit;
        suffix.numeric_only = false;
        suffix.number_bbox = None;
        reading.kind = Kind::Value;
        reading.text = number;
        reading.numeric_only = true;
        reading.rect = digits;
        reading.number_bbox = Some(digits);
        reading.remove = true;
        rows.push(suffix);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;
    #[test]
    fn sp_requires_the_pv_pair_and_a_sealed_value_with_separate_ink() {
        let mut img = RgbImage::from_pixel(512, 512, Rgb([221; 3]));
        for y in 90..150 {
            for x in 120..340 {
                let stroke = (104..138).contains(&y) && (180..330).contains(&x) && x % 12 < 5;
                img.put_pixel(x, y, Rgb([if stroke { 200 } else { 0 }; 3]));
            }
        }
        for y in 104..138 {
            for x in 353..368 {
                img.put_pixel(x, y, Rgb([70; 3]));
            }
        }
        let make = |kind, text: &str, x, y, w| Region {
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
            independently_confirmed: false,
        };
        let mut rows = vec![
            make(Kind::Label, "132.50A", 180, 94, 200),
            make(Kind::Label, "SP", 70, 94, 42),
            make(Kind::Label, "PV", 70, 158, 42),
            make(Kind::Unit, "%", 345, 158, 34),
        ];
        for missing in 1..4 {
            let mut bad = rows.clone();
            bad.remove(missing);
            apply(&img, &mut bad);
            assert_eq!(bad[0].kind, Kind::Label);
        }
        for text in ["132A", "132.50a", "132,50 A", "132.50 A"] {
            let mut input = rows.clone();
            input[0].text = text.into();
            apply(&img, &mut input);
            assert_eq!(input[0].kind, Kind::Value);
            assert_eq!(input[4].text, "A");
            assert_eq!(input[4].kind, Kind::Unit);
            assert!(!input[4].remove);
        }
        for text in ["TI-132A", "132", "A"] {
            let mut input = rows.clone();
            input[0].text = text.into();
            apply(&img, &mut input);
            assert_eq!(input.len(), 4);
            assert!(!input[0].remove);
        }
        let mut bad = img.clone();
        bad.put_pixel(339, 128, Rgb([221; 3]));
        assert!(split(&bad, &rows, &rows[0]).is_none());
        apply(&img, &mut rows);
        assert_eq!(rows[0].kind, Kind::Value);
        assert_eq!(rows[0].text, "132.50");
        assert!(rows[0].remove);
        assert_eq!(rows[4].kind, Kind::Unit);
        assert_eq!(rows[4].text, "A");
        assert!(!rows[3].remove && !rows[4].remove);
        assert_eq!(rows[4].rect.to_pixel_rect(512, 512).0, 340);
    }
}
