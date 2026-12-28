//! Separate the narrow tip of a valve from the complete position readout
//! below. The caller requires an independently confirmed number next to %.
use super::*;

pub(super) fn prove(
    img: &RgbImage,
    (x, y, r, b): (u32, u32, u32, u32),
    digits: &str,
) -> Option<Vec<(u32, u32)>> {
    let (w, h) = (r - x, b - y);
    if !(2..=3).contains(&digits.len())
        || !digits.bytes().all(|c| c.is_ascii_digit())
        || digits.parse::<u8>().ok()? > 100
        || !(50..=110).contains(&h)
        || !(h * 2 / 5..=h * 5 / 4).contains(&w)
        || y < h / 3
    {
        return None;
    }
    let ink = |i, j, threshold| {
        let p = img.get_pixel(i, j).0;
        px_sat(p) <= 24 && luma(p) <= threshold
    };
    // An OCR box can start at the last few pixels of the tip. In that case
    // the full-width body is too high to sample. Require a continuous black
    // side just outside the box and a solid taper ending on that side.
    let shallow = x >= 2
        && (y - h / 3..=y).all(|j| ink(x - 2, j, 50) && ink(x - 1, j, 50))
        && ink(x, y, 50)
        && (x + w / 4..r).all(|i| !ink(i, y, 145));
    let body = if shallow {
        y - h / 3
    } else {
        (y - h / 3..y)
            .rev()
            .find(|&j| (x..r).all(|i| ink(i, j, 155)))?
    };
    let mut tip = Vec::new();
    let mut last = w;
    let mut start = 0;
    let mut gap = None;
    for j in body..y + h / 3 {
        let n = (x..r).filter(|&i| ink(i, j, 145)).count() as u32;
        if n == 0 {
            gap = Some(j);
            break;
        }
        if n > last + 2 {
            return None;
        }
        if shallow
            && (n > last
                || (j == body && n < w / 3)
                || !(x..x + n).all(|i| ink(i, j, 145))
                || !ink(x + n - 1, j, 50))
        {
            return None;
        }
        last = n;
        if j < y {
            continue;
        }
        if j == y {
            start = n;
        }
        if !(x..x + 6).any(|i| ink(i, j, 145)) {
            return None;
        }
        for i in x..r {
            let p = img.get_pixel(i, j).0;
            if px_sat(p) > 24 {
                return None;
            }
            if luma(p) <= 150 && (!shallow || i < x + n) {
                tip.push((i, j));
            }
        }
    }
    let gap = gap?;
    if shallow {
        if gap <= y
            || gap > y + h / 8
            || !(y..gap).all(|j| ink(x - 1, j, 50) && ink(x - 2, j, 50))
            || !(gap..gap + h / 8).any(|j| !ink(x - 1, j, 145))
        {
            return None;
        }
    } else if gap < y + h / 8 || start < w / 4 || last * 4 > start {
        return None;
    }
    let top = (gap..y + h / 2).find(|&j| (x..r).any(|i| ink(i, j, 139)))?;
    if top < gap + 3
        || (gap..top).any(|j| {
            (x..r).any(|i| {
                let p = img.get_pixel(i, j).0;
                px_sat(p) > 24 || luma(p) < 145
            })
        })
    {
        return None;
    }

    // Count every lower component. Fully formed digits must have matching
    // heights and baselines, and must not touch the upper body or each other.
    let dims = (w as usize, (b - top) as usize);
    let mut seen = vec![false; dims.0 * dims.1];
    let mut fill = crate::cv::components::FloodFill::default();
    let mut spans = Vec::new();
    let digit = |i: usize, j: usize| ink(x + i as u32, top + j as u32, 139);
    for j in 0..dims.1 {
        for i in 0..dims.0 {
            if seen[j * dims.0 + i] || !digit(i, j) {
                continue;
            }
            let cc = fill.take(dims, (i, j), &mut seen, 1, |a, c, _, _| digit(a, c));
            let (a, t, u, d) = cc.bounds;
            let (sw, sh) = (u + 1 - a, d + 1 - t);
            if spans.len() >= digits.len()
                || t > 3
                || d + 4 >= dims.1
                || !(h as usize / 4..=h as usize * 3 / 5).contains(&sh)
                || !(sh / 3..=sh * 4 / 5).contains(&sw)
                || cc.points.len() * 5 < sw * sh
                || cc.points.len() * 5 > sw * sh * 4
            {
                return None;
            }
            spans.push((a, u, d));
        }
    }
    spans.sort_unstable();
    (spans.len() == digits.len()
        && spans
            .windows(2)
            .all(|z| z[0].1 < z[1].0 && z[0].2.abs_diff(z[1].2) <= 3))
    .then_some(tip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shallow_tip_requires_a_solid_taper_and_every_digit_of_the_position() {
        let mut img = RgbImage::from_pixel(144, 128, Rgb([192; 3]));
        let rect = (40, 40, 99, 93);
        // Two six-pixel rows from the valve corner enter the OCR box of
        // "100", followed by a clean gap before the complete number.
        for y in 23..45 {
            for x in 37..40 {
                img.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        for y in 23..42 {
            let width = 6 + 4 * ((41 - y) / 3);
            for x in 40..40 + width {
                let lum = if x + 5 >= 40 + width || y >= 39 {
                    0
                } else {
                    128
                };
                img.put_pixel(x, y, Rgb([lum; 3]));
            }
        }
        for y in 54..81 {
            for x in 40..53 {
                if x >= 46 || (60..63).contains(&y) {
                    img.put_pixel(x, y, Rgb([26; 3]));
                }
            }
            for x in [59, 82] {
                for i in 0..16 {
                    if !(4..12).contains(&i) || !(57..78).contains(&y) {
                        img.put_pixel(x + i, y, Rgb([26; 3]));
                    }
                }
            }
        }
        let tip = prove(&img, rect, "100").unwrap();
        assert_eq!(tip.len(), 12);
        assert!(tip.iter().all(|&(x, y)| x < 46 && y < 42));
        assert!(prove(&img, rect, "00").is_none());
        for (x, y, v) in [(39, 31, 192), (46, 30, 192), (43, 45, 0), (86, 87, 0)] {
            let mut broken = img.clone();
            broken.put_pixel(x, y, Rgb([v; 3]));
            assert!(prove(&broken, rect, "100").is_none(), "({x}, {y})");
        }
    }

    #[test]
    fn proved_tip_never_owns_a_digit_or_a_connected_readout() {
        let mut img = RgbImage::from_pixel(192, 160, Rgb([192; 3]));
        for y in 28..40 {
            for x in 28..120 {
                img.put_pixel(x, y, Rgb([92; 3]));
            }
        }
        for j in 0..16 {
            for x in 32..(72 - 2 * j) {
                img.put_pixel(x, 40 + j, Rgb([92; 3]));
            }
        }
        for x in [48, 73] {
            for i in 0..18 {
                for j in 0..32 {
                    if !(4..14).contains(&i) || !(5..27).contains(&j) {
                        img.put_pixel(x + i, 66 + j, Rgb([24; 3]));
                    }
                }
            }
        }
        let rect = (40, 40, 100, 120);
        let tip = prove(&img, rect, "00").unwrap();
        assert_eq!(tip.len(), 272);
        assert!(tip.iter().all(|&(x, y)| x >= 40 && y < 56));
        assert!(prove(&img, rect, "100").is_none());
        assert!(prove(&img, rect, "-0").is_none());
        for scenario in 0..4 {
            let mut test = img.clone();
            match scenario {
                0 => {
                    for x in 40..100 {
                        for y in 10..40 {
                            test.put_pixel(x, y, Rgb([192; 3]));
                        }
                    }
                }
                1 => {
                    for y in 43..72 {
                        test.put_pixel(48, y, Rgb([80; 3]));
                    }
                }
                2 => test.put_pixel(64, 60, Rgb([0; 3])),
                _ => test.put_pixel(46, 42, Rgb([255, 0, 0])),
            }
            assert!(prove(&test, rect, "00").is_none(), "scenario {scenario}");
        }
    }

    #[test]
    #[ignore = "Requires private, matching OCR and native pixel traces"]
    fn native_valve_tip_pixel_audit() {
        let path = std::path::PathBuf::from(std::env::var("HMI_TIP_QA_CASE").unwrap());
        let raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path.join("quality.json")).unwrap()).unwrap();
        let mut page: Page = serde_json::from_slice::<crate::session::Session>(
            &std::fs::read(path.join("review-session.pivision")).unwrap(),
        )
        .unwrap()
        .pages
        .remove(0);
        page.regions = serde_json::from_value(raw["regions"].clone()).unwrap();
        let source = &raw["geometry"]["source_size"];
        let view = &raw["geometry"]["crop"];
        let dim = |s: &serde_json::Value, i: usize| s[i].as_u64().unwrap() as f32;
        page.crop = BoxN {
            x: dim(view, 0) / dim(source, 0),
            y: dim(view, 1) / dim(source, 1),
            w: dim(view, 2) / dim(source, 0),
            h: dim(view, 3) / dim(source, 1),
        };
        let read = |file: &str| image::open(path.join(file)).unwrap().into_rgb8();
        let src = read("stage-captured-audit.png");
        let out = read("stage-neutral-fill-v12.png");
        let mut checked = 0;
        for r in page.regions.iter().filter(|r| r.authorized_for_removal()) {
            let Some(area) = r.effective_numeric_rect().clipped_local(page.crop) else {
                continue;
            };
            let Some(tip) = prove(&src, area.to_pixel_rect(src.width(), src.height()), &r.text)
            else {
                continue;
            };
            if canvas_contours(&src, &page, r) != tip {
                continue;
            }
            assert!(tip
                .iter()
                .all(|&(x, y)| src.get_pixel(x, y) == out.get_pixel(x, y)));
            checked += tip.len();
            eprintln!("verified tip uid={} count={}", r.uid, tip.len());
        }
        assert!(checked > 0);
    }
}
