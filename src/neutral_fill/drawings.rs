//! Source proofs for oversized non-fill components. These never draw pixels.
//! The complete 8-connected component stays outside the inference window.
use super::*;
use crate::pixel_ops::{luma, px_sat};

/// Sequence diagrams end in a step reference below a downward arrow. The
/// reference can be absent from OCR. Only certify an already cleared face
/// with the original bevel, arrow and both printed glyphs still present.
pub(super) fn sequence_exit(source: &RgbImage, current: &RgbImage, [x, y, w, h]: [u32; 4]) -> bool {
    if !(40..=160).contains(&h)
        || !(5 * h / 2..=7 * h / 2).contains(&w)
        || y < h
        || x + w >= source.width()
        || y + h >= source.height()
    {
        return false;
    }
    let retained = |i, j, tone| {
        source.get_pixel(i, j).0 == [tone; 3] && current.get_pixel(i, j).0 == [tone; 3]
    };
    if !(x..x + w).all(|i| retained(i, y, 144) && retained(i, y + h, 48))
        || !(y..y + h).all(|j| retained(x, j, 144) && retained(x + w, j, 48))
    {
        return false;
    }
    // A narrow stem widens abruptly into a stepped, tapering head.
    // Require clear space between its tip and the top of the bevel.
    let center = x + w / 2;
    let mut widths = Vec::with_capacity(h as usize);
    for j in y - h..y {
        let mut width = 0;
        let mut end = 0;
        for i in center - h / 4..=center + h / 4 {
            if retained(i, j, 95) {
                if width > 0 && end != i {
                    return false;
                }
                end = i + 1;
                width += 1;
            } else if !retained(i, j, 192) {
                return false;
            }
        }
        if width > 0 && (end - width / 2).abs_diff(center) > h / 12 {
            return false;
        }
        widths.push(width);
    }
    let Some(head) = widths.iter().position(|&width| width > h / 6) else {
        return false;
    };
    let stem = widths[0];
    if !(1..=h / 12).contains(&stem)
        || !(h / 2..=h * 3 / 4).contains(&(head as u32))
        || !widths[..head].iter().all(|&n| n == stem)
        || widths[head] < 3 * stem
        || widths[head..].windows(2).any(|pair| pair[0] < pair[1])
        || !widths[head..].iter().any(|&n| n > stem && n < widths[head])
        || widths[(h * 4 / 5) as usize] == 0
        || widths.last() != Some(&0)
    {
        return false;
    }
    let mut glyphs = 0;
    let mut in_glyph = false;
    let (mut top, mut bottom) = (h, 0);
    for i in 0..w {
        let mut dark = false;
        for j in 0..h {
            let p = source.get_pixel(x + i, y + j).0;
            let q = current.get_pixel(x + i, y + j).0;
            if p == [144; 3] && (i < h / 10 || j < h / 10) && p == q {
                continue;
            }
            if p == [128; 3] && q == [192; 3] {
                continue;
            }
            // Permit only the earlier grayscale conversion of ClearType
            // fringes. The interior fill itself must already be neutral.
            if p == [128; 3]
                || p.iter().any(|&v| v > 128)
                || i.abs_diff(w / 2) > h / 3
                || j.abs_diff(h / 2) > h / 4
                || (p != q && q != [luma(p); 3])
            {
                return false;
            }
            if luma(p) < 65 {
                dark = true;
                top = top.min(j);
                bottom = bottom.max(j);
            }
        }
        if dark && !in_glyph {
            glyphs += 1;
        }
        in_glyph = dark;
    }
    glyphs == 2 && bottom >= top + h / 4
}

/// Compressed background plans have interleaved light and dark strokes
/// along both axes. A narrow segment needs longitudinal detail as well
/// as transverse contrast to distinguish it from an unbroken flat bar.
pub(super) fn grid(source: &RgbImage, current: &RgbImage, [x, y, w, h]: [u32; 4]) -> bool {
    let thin = (6..=18).contains(&w.min(h)) && w.max(h) >= 9 * w.min(h);
    if w.max(h) > 640 || (!thin && w.min(h) < 80) {
        return false;
    }
    let mut low = 255;
    let mut high = 0;
    for j in y..y + h {
        for i in x..x + w {
            let p = source.get_pixel(i, j);
            if p != current.get_pixel(i, j) || px_sat(p.0) > 4 {
                return false;
            }
            let l = luma(p.0);
            low = low.min(l);
            high = high.max(l);
        }
    }
    if low < 128 || high > 194 || high - low < 30 {
        return false;
    }
    for horizontal in [true, false] {
        let (len, count) = if horizontal { (w, h) } else { (h, w) };
        let mut details = 0;
        let mut contrast = 0;
        for v in 0..count {
            let (mut lo, mut hi, mut transitions) = (255, 0, 0);
            let mut dark = false;
            for u in 0..len {
                let (i, j) = if horizontal {
                    (x + u, y + v)
                } else {
                    (x + v, y + u)
                };
                let tone = luma(source.get_pixel(i, j).0);
                lo = lo.min(tone);
                hi = hi.max(tone);
                if u > 0 && dark != (tone < 180) {
                    transitions += 1;
                }
                dark = tone < 180;
            }
            if lo > 188 {
                return false;
            }
            if hi - lo >= 8 {
                contrast += 1
            }
            if transitions >= 6 {
                details += 1
            }
        }
        if contrast * 10 < count * 9
            || if thin {
                len > count && details < 2
            } else {
                details * 4 < count * 3
            }
        {
            return false;
        }
    }
    true
}

/// Require both the legend heading and the examples caption in the
/// station header above the content crop, never a filename or page ID.
pub(super) fn legend(
    page: &crate::model::Page,
    geometry: &crate::image_geometry::ImageGeometry,
) -> bool {
    let mut heading = false;
    let mut examples = false;
    for r in &page.regions {
        if r.confidence.unwrap_or_default() < 0.95
            || r.manual
            || r.remove
            || (r.rect.y + r.rect.h) * geometry.source_size.1 as f32 > geometry.crop.1 as f32
        {
            continue;
        }
        let text = r.text.trim().to_ascii_uppercase();
        heading |= text
            .split_whitespace()
            .zip(text.split_whitespace().skip(1))
            .any(|(a, b)| a == "LEGEND" && (b == "PAGE" || b.starts_with("PAGE-")));
        examples |= text.split_whitespace().any(|word| word == "TYPICALS");
    }
    heading && examples
}

pub(super) fn sample(source: &RgbImage, current: &RgbImage, [x, y, w, h]: [u32; 4]) -> bool {
    let p = |i, j| source.get_pixel(x + i, y + j).0;
    let q = |i, j| current.get_pixel(x + i, y + j).0;
    // A compressed, low-contrast caption immediately above a coloured
    // frame. Ink must be unchanged, separated into several characters
    // and absent from the top and bottom margins.
    if (24..=64).contains(&h) && (4 * h..=10 * h).contains(&w) {
        let mut gaps = 0;
        let mut strokes = 0;
        let mut in_stroke = false;
        let mut framed = 0;
        for i in 0..w {
            let mut ink = 0;
            for j in 0..h {
                let src = p(i, j);
                if src != q(i, j) || luma(src) < 100 || luma(src) > 220 {
                    return false;
                }
                if j < h * 4 / 5 && px_sat(src) > 40 {
                    return false;
                }
                if j < h * 9 / 10 && luma(src) < 158 {
                    if j == 0 {
                        return false;
                    }
                    ink += 1;
                }
            }
            if ink >= h / 3 {
                strokes += 1
            }
            if ink == 0 && in_stroke {
                gaps += 1
            }
            in_stroke = ink != 0;
            if px_sat(p(i, h - 1)) >= 50 {
                framed += 1
            }
        }
        return gaps >= 4 && strokes >= w / 5 && framed * 4 >= w * 3;
    }
    // The neutral side of a vertical alarm border can connect to its
    // chromatic fringe. The dark side must remain intact. Only the
    // exterior antialiasing may have been desaturated by border cleanup.
    if (6..=16).contains(&w) && (12 * w..=384).contains(&h) {
        let mut stripe = 0;
        for j in 0..h {
            if px_sat(p(w - 1, j)) > 30 {
                stripe += 1
            }
            for i in 0..w {
                let (a, b) = (p(i, j), q(i, j));
                if luma(a) < 150
                    || luma(b) < 150
                    || (a != b && (i < w / 3 || px_sat(a) < 10 || px_sat(b) > 18))
                {
                    return false;
                }
            }
        }
        return stripe * 10 >= h * 9;
    }
    if !(32..=72).contains(&w) || !(4 * w..=320).contains(&h) {
        return false;
    }
    // Graduated legend symbols: two continuous dark rails, top and
    // bottom closures and a major division on the left. Only compressed
    // colour fringe beyond the ends of the symbol may change.
    for j in 0..h {
        for i in 0..w {
            let (a, b) = (p(i, j), q(i, j));
            if a != b
                && ((4..h - 4).contains(&j) || px_sat(a) < 12 || luma(a) < 130 || luma(b) < 130)
            {
                return false;
            }
        }
    }
    let rail = |i| (10..h - 10).all(|j| luma(p(i, j)) < 145);
    let Some(left) = (w / 4..w / 2).find(|&i| rail(i)) else {
        return false;
    };
    let Some(right) = (2 * w / 3..w).rev().find(|&i| rail(i)) else {
        return false;
    };
    let tick = (h / 2 - 8..=h / 2 + 8)
        .any(|j| (0..left - 3).filter(|&i| luma(p(i, j)) < 135).count() >= 5);
    let cap = |j| {
        (left..=right).filter(|&i| luma(p(i, j)) < 145).count() * 4
            >= (right - left + 1) as usize * 3
    };
    tick && (0..12).any(cap) && (h - 12..h).any(cap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BoxN, Kind, Page, Region, Source};
    use image::Rgb;

    #[test]
    fn plan_requires_two_axes_stroke_texture_and_no_changes() {
        let area = [10, 10, 180, 112];
        let mut chart = RgbImage::from_pixel(200, 140, Rgb([192; 3]));
        for y in 10..122 {
            for x in 10..190 {
                if (x / 8 + y / 8) % 2 == 1 {
                    chart.put_pixel(x, y, Rgb([146; 3]));
                }
            }
        }
        assert!(grid(&chart, &chart, area));
        let mut changed = chart.clone();
        changed.put_pixel(60, 77, Rgb([150; 3]));
        assert!(!grid(&chart, &changed, area));
        let flat = RgbImage::from_pixel(200, 140, Rgb([132; 3]));
        assert!(!grid(&flat, &flat, area));
        for y in 10..122 {
            for x in 10..190 {
                chart.put_pixel(x, y, Rgb([if y % 2 == 1 { 146 } else { 190 }; 3]));
            }
        }
        assert!(!grid(&chart, &chart, area));
    }

    #[test]
    fn symbol_proof_requires_both_header_tokens_above_the_crop() {
        let geometry = crate::image_geometry::ImageGeometry::new(
            (1000, 1000),
            (0, 100, 1000, 900),
            0.,
            (3072, 1806),
        );
        let mut page = Page::new(
            0,
            "LEGEND PAGE-02 TYPICALS".into(),
            Source::Image("legend.png".into()),
        );
        for (text, x) in [("PLANT LEGEND PAGE-02", 0.05), ("PCS TYPICALS", 0.6)] {
            assert!(!legend(&page, &geometry));
            page.regions.push(Region {
                text: text.into(),
                rect: BoxN {
                    x,
                    y: 0.01,
                    w: 0.2,
                    h: 0.025,
                },
                kind: Kind::Label,
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
            });
        }
        assert!(legend(&page, &geometry));
        page.regions[1].confidence = Some(0.75);
        assert!(!legend(&page, &geometry));
        page.regions[1].confidence = Some(0.99);
        page.regions[0].rect.y = 0.15;
        assert!(!legend(&page, &geometry));
    }

    #[test]
    fn graduated_examples_require_two_continuous_rails_caps_and_a_division() {
        let mut src = RgbImage::from_pixel(64, 240, Rgb([190; 3]));
        let area = [10, 10, 44, 220];
        for y in 10..230 {
            for x in 10..54 {
                src.put_pixel(x, y, Rgb([185; 3]));
                if ((16..224).contains(&y) && ((26..29).contains(&x) || (46..49).contains(&x)))
                    || ((y == 16 || y == 223) && (26..49).contains(&x))
                {
                    src.put_pixel(x, y, Rgb([85; 3]));
                }
            }
        }
        assert!(!sample(&src, &src, area));
        for x in 12..26 {
            src.put_pixel(x, 120, Rgb([85; 3]));
        }
        assert!(sample(&src, &src, area));
        let mut broken = src.clone();
        for x in 26..29 {
            broken.put_pixel(x, 101, Rgb([190; 3]));
        }
        assert!(!sample(&src, &broken, area));
        assert!(!sample(&broken, &broken, area));
        assert!(
            controller::visit_page(&src, &src, &GrayImage::new(64, 240), false, |_| Ok(()))
                .is_err()
        );
        let report =
            controller::visit_page(&src, &src, &GrayImage::new(64, 240), true, |_| panic!())
                .unwrap();
        assert_eq!(report.static_symbols.len(), 1);
    }

    #[test]
    fn faint_caption_and_border_never_authorize_ink_loss() {
        let mut src = RgbImage::from_pixel(230, 220, Rgb([185; 3]));
        let tag = [10, 10, 180, 32];
        for i in 10..190 {
            if i % 24 < 8 {
                for j in 14..36 {
                    src.put_pixel(i, j, Rgb([140; 3]));
                }
            }
        }
        assert!(!sample(&src, &src, tag));
        for i in 10..190 {
            src.put_pixel(i, 41, Rgb([215, 130, 215]));
        }
        assert!(sample(&src, &src, tag));
        let edge = [194, 10, 10, 190];
        assert!(!sample(&src, &src, edge));
        for j in 10..200 {
            src.put_pixel(203, j, Rgb([210, 173, 210]));
        }
        let mut dst = src.clone();
        for j in 10..200 {
            dst.put_pixel(203, j, Rgb([178; 3]));
        }
        assert!(sample(&src, &dst, edge));
        dst.put_pixel(195, 60, Rgb([165; 3]));
        assert!(!sample(&src, &dst, edge));
        dst.put_pixel(25, 30, Rgb([190; 3]));
        assert!(!sample(&src, &dst, tag));
    }
}
