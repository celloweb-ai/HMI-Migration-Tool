//! On a reverse-video M, the upper strokes can produce a second H
//! detection. Resolve it before applying the alarm preservation policy.
use super::*;

// A loose L box may include the first column of a magenta selection rim.
// Trim only that overhang. Keep the neutral face and all original lettering.
pub(super) fn trim_selection_edge(source: &RgbImage, rows: &mut [Region]) {
    let (w, h) = source.dimensions();
    for r in rows
        .iter_mut()
        .filter(|r| !r.manual && r.kind == Kind::Label && r.text.trim() == "L")
    {
        let (l, t, right, b) = r.rect.to_pixel_rect(w, h);
        if !(12..=120).contains(&(b - t)) || !(8..=120).contains(&(right - l)) || right + 2 >= w {
            continue;
        }
        let magenta = |x: u32, y: u32| {
            let [red, g, blue] = source.get_pixel(x, y).0;
            red.min(blue) > g.saturating_add(100) && red.min(blue) > 170
        };
        let edge = |x| (t..b).filter(|&y| magenta(x, y)).count() * 10 >= (b - t) as usize * 9;
        if !edge(right) || !edge(right + 1) {
            continue;
        }
        let mut stop = right;
        while stop > l && edge(stop - 1) {
            stop -= 1;
        }
        if stop < right && (right - stop) * 10 <= right - l && (t..b).all(|y| !magenta(stop - 1, y))
        {
            r.rect.w = stop as f32 / w as f32 - r.rect.x;
        }
    }
}

fn mode_glyph(rgb: &RgbImage, rect: BoxN) -> bool {
    let (x, y, r, b) = rect.to_pixel_rect(rgb.width(), rgb.height());
    let (w, h) = (r - x, b - y);
    if !(26..=96).contains(&h) || w.abs_diff(h) > h / 4 {
        return false;
    }
    let gray = |i: u32, j: u32| rgb.get_pixel(x + w * i / 100, y + h * j / 100).0;
    // Solid gray margins, two side stems and a low central vertex.
    // A real H has a central crossbar and no low vertex.
    let bright = |i, j| gray(i, j).iter().all(|&c| c >= 185);
    let base = |i, j| gray(i, j) == [128; 3];
    (15..85).all(|i| base(i, 15) && base(i, 85))
        && (30..=68).all(|j| (15..30).any(|i| bright(i, j)) && (65..80).any(|i| bright(i, j)))
        && (44..56).all(|i| base(i, 30))
        && (65..=72).all(|j| (43..57).any(|i| bright(i, j)))
}

pub(super) fn retire(rgb: &RgbImage, rows: &mut Vec<Region>) {
    let mut discard = HashSet::new();
    for mode in rows.iter().filter(|m| {
        m.kind == Kind::Status
            && m.text.trim() == "M"
            && m.remove
            && !m.manual
            && m.review_choice.is_none()
            && m.independently_confirmed
            && m.confidence.unwrap_or(0.) >= 0.99
            && m.rect.valid()
    }) {
        let a = mode.rect;
        let mut overlaps = rows
            .iter()
            .filter(|r| r.uid != mode.uid && r.rect.iou(a) > 0.);
        let Some(other) = overlaps.next() else {
            continue;
        };
        let b = other.rect;
        if other.kind == Kind::Alarm
            && other.text.trim() == "H"
            && !other.manual
            && !other.independently_confirmed
            && other.review_choice.is_none()
            && other.confidence.unwrap_or(1.) < 0.95
            && overlaps.next().is_none()
            && b.x > a.x
            && b.x + b.w < a.x + a.w
            && b.y > a.y
            && b.y + b.h < a.y + a.h
            && b.h < a.h * 0.55
            && b.w < a.w * 0.75
            && mode_glyph(rgb, a)
        {
            discard.insert(other.uid);
        }
    }
    rows.retain(|r| !discard.contains(&r.uid));
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;
    #[test]
    fn trim_only_the_magenta_fringe_of_automatic_l() {
        let mut image = RgbImage::from_pixel(64, 64, Rgb([128; 3]));
        for y in 0..64 {
            for x in 39..44 {
                image.put_pixel(x, y, Rgb([255, 0, 255]));
            }
        }
        let label = Region {
            uid: 1,
            kind: Kind::Label,
            text: "L".into(),
            manual: false,
            rect: BoxN {
                x: 8. / 64.,
                y: 12. / 64.,
                w: 32. / 64.,
                h: 40. / 64.,
            },
            confidence: Some(0.99),
            independently_confirmed: false,
            remove: false,
            number_bbox: None,
            numeric_only: false,
            removal_requested: false,
            review_choice: None,
        };
        let mut rows = [
            label.clone(),
            Region {
                manual: true,
                ..label.clone()
            },
            Region {
                kind: Kind::Unit,
                ..label
            },
        ];
        trim_selection_edge(&image, &mut rows);
        assert_eq!(rows[0].rect.w, 31. / 64.);
        assert_eq!(rows[1].rect.w, 32. / 64.);
        assert_eq!(rows[2].rect.w, 32. / 64.);
    }

    #[test]
    fn verified_mode_only_supersedes_an_automatic_partial_alarm() {
        let mut image = RgbImage::from_pixel(50, 50, Rgb([128; 3]));
        for y in 13..39 {
            for x in [10, 35] {
                image.put_pixel(x, y, Rgb([221; 3]));
            }
            if y >= 30 {
                image.put_pixel(25, y, Rgb([221; 3]));
            }
        }
        let mode = Region {
            uid: 1,
            kind: Kind::Status,
            text: "M".into(),
            rect: BoxN {
                x: 0.,
                y: 0.,
                w: 1.,
                h: 1.,
            },
            manual: false,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.998),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        };
        let alarm = Region {
            uid: 2,
            kind: Kind::Alarm,
            text: "H".into(),
            rect: BoxN {
                x: 0.2,
                y: 0.3,
                w: 0.6,
                h: 0.4,
            },
            remove: false,
            confidence: Some(0.93),
            independently_confirmed: false,
            ..mode.clone()
        };
        for case in 0..6 {
            let mut rows = vec![mode.clone(), alarm.clone()];
            match case {
                1 => rows[1].manual = true,
                2 => rows[1].review_choice = Some(ReviewChoice::Keep),
                3 => rows[1].independently_confirmed = true,
                4 => rows[1].rect.x = 0.5,
                5 => image.put_pixel(25, 34, Rgb([128; 3])),
                _ => {}
            }
            retire(&image, &mut rows);
            assert_eq!(rows.len(), if case == 0 { 1 } else { 2 }, "case {case}");
        }
    }
}
