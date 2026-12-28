//! A weak OCR label can cover only the top half of a confirmed valve
//! position and continue into the percent sign. The regular mask correctly
//! honours that label. Recover the remaining arch only after the bottom was
//! actually erased. Never expand a mask through the engineering unit.
use super::*;
use crate::model::{Region, ReviewChoice};

pub(super) fn erase(image: &mut RgbImage, page: &Page, canvas: [u8; 3], edges: &[(u32, u32)]) {
    let (w, h) = image.dimensions();
    for number in page.regions.iter().filter(|r| {
        r.kind == Kind::Value
            && !r.manual
            && r.independently_confirmed
            && r.confidence.unwrap_or_default() >= 0.90
            && r.text.trim() == "0"
            && r.authorized_for_removal()
            && matches!(r.review_choice, None | Some(ReviewChoice::Remove))
    }) {
        let Some(rect) = number.effective_numeric_rect().clipped_local(page.crop) else {
            continue;
        };
        let (l, t, r, b) = rect.to_pixel_rect(w, h);
        let height = b - t;
        if !(15..=128).contains(&height)
            || !(height * 2 / 5..=height * 9 / 10).contains(&(r - l))
            || l == 0
        {
            continue;
        }
        let Some((stop, end)) = collision(page, number, (w, h), (l, t, r, b)) else {
            continue;
        };
        let tone = luma(canvas);
        let dark = |x, y| luma(image.get_pixel(x, y).0) < tone.saturating_sub(70);
        let mid = (l + r) / 2;
        // A cap, two separate arms and a clear lower half. A horizontal
        // or vertical rule, tint or a protected source stroke vetoes it.
        if !(t..t + height / 3).any(|y| dark(mid, y))
            || (t..end)
                .filter(|&y| {
                    !dark(mid, y)
                        && (l..mid).any(|x| dark(x, y))
                        && (mid + 1..r).any(|x| dark(x, y))
                })
                .count()
                < (height / 10).max(2) as usize
            || (end..b).any(|y| (l..r).any(|x| dark(x, y)))
            || (t..end).any(|y| {
                dark(l - 1, y)
                    || (l..stop).any(|x| {
                        let p = image.get_pixel(x, y).0;
                        px_sat(p) > 12
                            || (x >= r && luma(p).abs_diff(tone) > 50)
                            || edges.binary_search(&(x, y)).is_ok()
                    })
            })
        {
            continue;
        }
        for y in t..end {
            for x in l..stop {
                image.put_pixel(x, y, Rgb(canvas));
            }
        }
    }
}

// The only overlapping annotation allowed is an automatic, uncertain
// zero-like token spanning both glyphs. Explicit choices always win.
fn collision(
    page: &Page,
    number: &Region,
    (w, h): (u32, u32),
    (l, t, r, b): (u32, u32, u32, u32),
) -> Option<(u32, u32)> {
    let height = b - t;
    let local = |v: &Region| {
        v.rect
            .clipped_local(page.crop)
            .map(|q| q.to_pixel_rect(w, h))
    };
    let mut signs = page
        .regions
        .iter()
        .filter(|u| {
            u.kind == Kind::Unit
                && !u.remove
                && !u.manual
                && u.text.trim() == "%"
                && u.independently_confirmed
                && u.confidence.unwrap_or_default() >= 0.90
        })
        .filter_map(local)
        .filter(|&(left, top, _, bottom)| {
            left >= r
                && left - r <= height / 4
                && top.abs_diff(t) <= height / 5
                && bottom.abs_diff(b) <= height / 5
        });
    let (stop, _, unit_right, _) = signs.next()?;
    if signs.next().is_some() {
        return None;
    }
    let mut valve = false;
    let mut end = None;
    for v in &page.regions {
        if std::ptr::eq(number, v) {
            continue;
        }
        let Some((a, top, c, d)) = local(v) else {
            continue;
        };
        if d <= t
            && t - d <= height * 8
            && (a + c).abs_diff(l + r) <= height * 14
            && v.kind == Kind::Tag
            && v.confidence.unwrap_or_default() >= 0.90
            && crate::model::is_control_valve_tag(&v.text.to_ascii_uppercase())
        {
            valve = true;
        }
        if c <= l || a >= stop || d <= t || top >= b {
            continue;
        }
        if end.is_some()
            || v.kind != Kind::Label
            || v.manual
            || v.review_choice.is_some()
            || v.confidence.unwrap_or(1.) >= 0.60
            || v.text.trim().chars().count() > 4
            || v.text
                .chars()
                .filter(|&c| matches!(c, '0' | 'O' | 'o'))
                .count()
                < 2
            || a < l.saturating_sub(height / 4)
            || a > (l + r) / 2
            || c <= stop
            || c > unit_right + height / 4
            || top.abs_diff(t) > height / 4
            || !(t + height / 3..=t + height * 3 / 4).contains(&d)
        {
            return None;
        }
        end = Some(d);
    }
    if valve {
        end.map(|d| (stop, d))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlapping_zero() -> (Page, RgbImage, RgbImage) {
        let mut page = Page::new(
            0,
            "Valve".into(),
            crate::model::Source::Image("test".into()),
        );
        let token = |kind, text: &str, x: f32, y: f32, width: f32, height: f32| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: x / 512.,
                y: y / 256.,
                w: width / 512.,
                h: height / 256.,
            },
            manual: false,
            remove: kind == Kind::Value,
            numeric_only: kind == Kind::Value,
            removal_requested: kind == Kind::Value,
            independently_confirmed: matches!(kind, Kind::Value | Kind::Unit),
            confidence: Some(if kind == Kind::Label { 0.52 } else { 0.99 }),
            number_bbox: None,
            review_choice: match kind {
                Kind::Unit => Some(ReviewChoice::Keep),
                Kind::Value => Some(ReviewChoice::Remove),
                _ => None,
            },
        };
        page.regions = vec![
            token(Kind::Value, "0", 128., 126., 22., 32.),
            token(Kind::Unit, "%", 154., 126., 33., 32.),
            token(Kind::Label, "n00", 132., 125., 47., 19.),
            token(Kind::Tag, "FV-1133-06A", 215., 24., 202., 37.),
        ];
        let mut expected = RgbImage::from_pixel(512, 256, Rgb([192; 3]));
        // A percent touching the faded right fringe. Also protect the
        // instrument line immediately below the original number.
        for y in 0..30 {
            for x in 0..33 {
                let ring = |cx: i32, cy: i32| {
                    let d = (x as i32 - cx).pow(2) + (y as i32 - cy).pow(2);
                    (10..=49).contains(&d)
                };
                if ring(7, 7) || ring(25, 22) || (52..=59).contains(&(2 * x + y)) {
                    expected.put_pixel(154 + x, 126 + y, Rgb([40; 3]));
                }
            }
        }
        for x in 76..149 {
            expected.put_pixel(x, 158, Rgb([0; 3]));
        }
        let mut masked = expected.clone();
        for y in 128..144 {
            for x in 132..154 {
                if (y < 132 && (136..146).contains(&x)) || (y >= 132 && !(138..146).contains(&x)) {
                    masked.put_pixel(x, y, Rgb([if x < 150 { 30 } else { 166 }; 3]));
                }
            }
        }
        (page, masked, expected)
    }

    #[test]
    fn split_zero_clears_arch_without_touching_percent_or_rail() {
        let (page, mut masked, expected) = overlapping_zero();
        super::super::gauge::erase_unread(&mut masked, &page, [192; 3], &[]);
        assert!(masked == expected);
    }

    #[test]
    fn split_zero_respects_vetoes_and_does_not_erase_an_unproved_arch() {
        let (page, masked, _) = overlapping_zero();
        for reason in [
            "keep",
            "manual",
            "label",
            "unit",
            "tag",
            "protect",
            "incomplete",
            "rail",
            "edge",
        ] {
            let mut p = page.clone();
            let mut img = masked.clone();
            match reason {
                "keep" => p.regions[0].review_choice = Some(ReviewChoice::Keep),
                "manual" => p.regions[2].manual = true,
                "label" => p.regions[2].confidence = Some(0.99),
                "unit" => p.regions[1].independently_confirmed = false,
                "tag" => {
                    p.regions.pop();
                }
                "protect" => {
                    let mut pin = p.regions[2].clone();
                    pin.kind = Kind::Protect;
                    p.regions.push(pin);
                }
                "incomplete" => {
                    for y in 128..132 {
                        img.put_pixel(139, y, Rgb([192; 3]));
                    }
                }
                "rail" => {
                    for x in 100..154 {
                        img.put_pixel(x, 130, Rgb([22; 3]));
                    }
                }
                _ => {}
            }
            let before = img.clone();
            let edges: &[(u32, u32)] = if reason == "edge" { &[(139, 129)] } else { &[] };
            erase(&mut img, &p, [192; 3], edges);
            assert!(img == before, "unexpected cleanup for {reason}");
        }
    }
}
