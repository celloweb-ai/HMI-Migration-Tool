//! Confirm a fixed pump-head identifier that can be mistaken for a mode B.
//! A command, an alarm or a handwritten review cannot be cleared by this rule.
use super::*;
use crate::model::ReviewChoice;
use image::GenericImageView;

pub(super) fn confirm(original: &DynamicImage, page: &mut Page) {
    for i in 0..page.regions.len() {
        let r = &page.regions[i];
        if r.kind != Kind::Label
            || r.manual
            || r.remove
            || r.removal_requested
            || r.review_choice != Some(ReviewChoice::Pending)
            || r.confidence.unwrap_or_default() < 0.99
            || r.text.trim() != "B"
            || r.rect.clipped_local(page.crop).is_none()
        {
            continue;
        }
        let b = r.rect;
        let caption = |word: &str, lo: f32, hi: f32| {
            page.regions.iter().any(|s| {
                let offset = (b.y - s.rect.y) / b.h;
                s.kind == Kind::Label
                    && !s.manual
                    && !s.remove
                    && s.text.trim().eq_ignore_ascii_case(word)
                    && s.confidence.unwrap_or_default() >= 0.95
                    && (lo..hi).contains(&offset)
                    && (b.x + b.w / 2. - s.rect.x - s.rect.w / 2.).abs() < b.w
            })
        };
        if caption("PUMP HEAD", 3.5, 5.2)
            && caption("ELEMENT", 2.3, 3.7)
            && !page
                .regions
                .iter()
                .any(|s| s.uid != r.uid && s.rect.iou(b) > 0.)
            && fixed_b(original, b)
        {
            page.regions[i].review_choice = Some(ReviewChoice::Keep);
            page.touch_review();
        }
    }
}

fn fixed_b(src: &DynamicImage, b: BoxN) -> bool {
    let (w, h) = src.dimensions();
    let (l, t, r, d) = b.to_pixel_rect(w, h);
    let (x, y, s) = ((l + r) / 2, (t + d) / 2, d - t);
    if !(16..=120).contains(&s)
        || r - l < s / 2
        || r - l > s + s / 3
        || x < 3 * s
        || x + 3 * s >= w
        || y < 3 * s
        || y + 8 * s >= h
    {
        return false;
    }
    let dark = |i, j| src.get_pixel(i, j).0[..3].iter().all(|v| *v < 80);
    let fill = |i, j| {
        src.get_pixel(i, j).0[..3]
            .iter()
            .all(|v| (196..=225).contains(v))
    };
    // An upright B has a continuous spine and two enclosed counters.
    let spine = (l..x).any(|i| (t + s / 5..d - s / 5).all(|j| dark(i, j)));
    let gaps = (t..d).map(|j| dark(x, j)).collect::<Vec<_>>();
    let bars = gaps
        .split(|v| !*v)
        .filter(|row| row.len() >= ((s / 14).max(1) as usize))
        .count();
    if !spine || bars != 3 {
        return false;
    }
    // Prove the four rails independently for each of the stacked blocks.
    let square = |cy: u32| {
        let (Some(a), Some(c), Some(top), Some(bottom)) = (
            (x - 3 * s..x - s).rev().find(|&i| dark(i, cy - s)),
            (x + s..=x + 3 * s).find(|&i| dark(i, cy - s)),
            (cy - 3 * s..cy - s).rev().find(|&j| dark(x - s, j)),
            (cy + s..=cy + 3 * s).find(|&j| dark(x - s, j)),
        ) else {
            return None;
        };
        // A centre connection can overprint the lower line. Require its
        // native signal tone to continue below the block at the same x.
        let outlet = |i: u32| {
            cy > y
                && i.abs_diff((a + c) / 2) <= s / 8
                && bottom + s / 5 < h
                && (bottom..=bottom + s / 5).all(|j| src.get_pixel(i, j).0[..3] == [95; 3])
        };
        if (c - a).abs_diff(bottom - top) > s / 3
            || c - a < 3 * s
            || !(a..=c).all(|i| dark(i, top) && (dark(i, bottom) || outlet(i)))
            || !(top..=bottom).all(|j| dark(a, j) && dark(c, j))
            || ![a + s / 3, c - s / 3].into_iter().all(|i| {
                [top + s / 3, bottom - s / 3]
                    .into_iter()
                    .all(|j| fill(i, j))
            })
        {
            return None;
        }
        Some((a, c, top, bottom))
    };
    let Some((a, c, top, bottom)) = square(y) else {
        return false;
    };
    let Some((aa, cc, tt, bb)) = square(y + 5 * s) else {
        return false;
    };
    a.abs_diff(aa) <= 2
        && c.abs_diff(cc) <= 2
        && (bb - tt).abs_diff(bottom - top) <= 2
        && tt > bottom + s
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};
    #[test]
    fn double_block_requires_spine_two_counters_and_closed_rails() {
        let mut img = RgbImage::from_pixel(400, 550, Rgb([192; 3]));
        for top in [120, 336] {
            for j in top..=top + 150 {
                for i in 125..=275 {
                    let tone = if [125, 275].contains(&i) || [top, top + 150].contains(&j) {
                        0
                    } else {
                        210
                    };
                    img.put_pixel(i, j, Rgb([tone; 3]));
                }
            }
        }
        for j in 178..=212 {
            for i in 188..=212 {
                if !(194..=207).contains(&i) || !(184..=206).contains(&j) || (192..198).contains(&j)
                {
                    img.put_pixel(i, j, Rgb([0; 3]));
                }
            }
        }
        let b = BoxN {
            x: 0.455,
            y: 175. / 550.,
            w: 0.09,
            h: 40. / 550.,
        };
        assert!(fixed_b(&DynamicImage::ImageRgb8(img.clone()), b));
        img.put_pixel(200, 486, Rgb([95; 3]));
        assert!(!fixed_b(&DynamicImage::ImageRgb8(img.clone()), b));
        for j in 487..500 {
            img.put_pixel(200, j, Rgb([95; 3]));
        }
        assert!(fixed_b(&DynamicImage::ImageRgb8(img.clone()), b));
        img.put_pixel(125, 377, Rgb([192; 3]));
        assert!(!fixed_b(&DynamicImage::ImageRgb8(img), b));
    }
}
