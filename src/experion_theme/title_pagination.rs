//! Independent check on the delivered title. If OCR mistook the left icons
//! for the heading, the whole twelve-icon pattern can no longer be detected.
//! Never use this shorter witness for removal or determining the crop.
use super::*;

#[derive(Clone, Copy)]
struct Group {
    l: u32,
    r: u32,
    t: u32,
    b: u32,
}
impl Group {
    fn center(self) -> u32 {
        (self.l + self.r) / 2
    }
    fn width(self) -> u32 {
        self.r - self.l
    }
    fn height(self) -> u32 {
        self.b - self.t
    }
}

pub(super) fn residue(img: &RgbImage, end: u32, protect: &[BoxN]) -> usize {
    let (w, h) = img.dimensions();
    if w < 800 || end < 8 || end > h / 4 {
        return 0;
    }
    let pale = |y| {
        (0..32)
            .filter(|i| {
                let p = img.get_pixel(i * w / 32, y).0;
                sat(p) <= 2 && (209..=240).contains(&luma(p))
            })
            .count()
            >= 18
    };
    let Some(top) = (0..end).find(|&y| pale(y)) else {
        return 0;
    };
    let bottom = (top..end).find(|&y| !pale(y)).unwrap_or(end);
    if !(w / 90..=w / 27).contains(&(bottom - top)) {
        return 0;
    }
    let pad = (bottom - top) / 14;
    let ink = |x, y| {
        let p = img.get_pixel(x, y).0;
        sat(p) <= 2 && luma(p) < 207
    };
    let mut runs = Vec::<Group>::new();
    for x in w * 85 / 100..w {
        let mut t = bottom;
        let mut b = top;
        let mut n = 0;
        for y in top + pad..bottom - pad {
            if ink(x, y) {
                t = t.min(y);
                b = y + 1;
                n += 1;
            }
        }
        if n < (w / 1400).max(1) {
            continue;
        }
        if let Some(last) = runs.last_mut().filter(|run| x - run.r <= w / 510) {
            last.r = x + 1;
            last.t = last.t.min(t);
            last.b = last.b.max(b);
        } else {
            runs.push(Group {
                l: x,
                r: x + 1,
                t,
                b,
            });
        }
    }
    for row in runs.windows(6) {
        let well = row[3];
        let pitch = (row[4].center() - row[2].center()) / 2;
        let divider = row[0];
        if !(w / 60..=w / 38).contains(&pitch)
            || well.center() < w * 90 / 100
            || !(pitch..=pitch * 3 / 2).contains(&well.width())
            || !(pitch / 3..=pitch * 2 / 3).contains(&well.height())
            || divider.width() > pitch / 10
            || divider.height() < pitch / 2
            || (row[1].center() - divider.center()).abs_diff(pitch * 3 / 5) > pitch / 6
        {
            continue;
        }
        let arrow = |index: usize, steps: u32| {
            let a = row[index];
            let expected = if steps == 2 { pitch / 3 } else { pitch / 6 };
            well.center().abs_diff(a.center()).abs_diff(steps * pitch) <= pitch / 6
                && a.width().abs_diff(expected) <= pitch / 11
                && (pitch / 6..=pitch / 3).contains(&a.height())
                && (a.b + a.t).abs_diff(well.b + well.t) <= pitch / 6
                && (a.l..a.r).all(|x| (a.t..a.b).all(|y| luma(img.get_pixel(x, y).0) >= 120))
        };
        if !(arrow(1, 2) && arrow(2, 1) && arrow(4, 1) && arrow(5, 2)) {
            continue;
        }
        // A neutral page well can be empty. Verify its physical surface,
        // including both ends, independently of any OCR digit.
        let surface = (well.l..well.r)
            .flat_map(|x| (well.t..well.b).map(move |y| (x, y)))
            .filter(|&(x, y)| ink(x, y) && luma(img.get_pixel(x, y).0) >= 155)
            .count() as u32;
        if surface * 5 < well.width() * well.height() * 4 {
            continue;
        }
        return row
            .iter()
            .map(|a| {
                (a.l..a.r)
                    .flat_map(|x| (a.t..a.b).map(move |y| (x, y)))
                    .filter(|&(x, y)| {
                        ink(x, y)
                            && !is_protected_pixel(
                                x as usize, y as usize, w as usize, h as usize, protect,
                            )
                    })
                    .count()
            })
            .sum();
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;
    #[test]
    #[ignore = "Requires rendered samples with a surviving Station page selector"]
    fn incomplete_station_row_must_fail_the_final_gate() {
        let inputs = std::env::var_os("HMI_RESIDUAL_PAGINATION").unwrap();
        assert!(!inputs.is_empty());
        for path in std::env::split_paths(&inputs) {
            let img = image::open(&path).unwrap().into_rgb8();
            let end = img.height() / 5;
            let pixels = residue(&img, end, &[]);
            eprintln!("Residual selector pixels {pixels}");
            assert!(pixels > 6, "{path:?}");
            let gate = run_qa_gate(&img, img.dimensions(), end);
            assert!(gate.residual_toolbar_pixels >= pixels && !gate.passed);
        }
    }
    #[test]
    fn pagination_requires_four_arrows_a_well_and_divider_within_the_title() {
        let mut img = RgbImage::from_pixel(1600, 900, Rgb([192; 3]));
        let paint = |img: &mut RgbImage, l, r, t, b, tone| {
            for y in t..b {
                for x in l..r {
                    img.put_pixel(x, y, Rgb([tone; 3]));
                }
            }
        };
        paint(&mut img, 0, 1600, 32, 64, 221);
        paint(&mut img, 1411, 1412, 38, 58, 186);
        paint(&mut img, 1482, 1520, 40, 56, 192);
        for (x, width) in [(1432, 10), (1466, 5), (1536, 5), (1570, 10)] {
            paint(&mut img, x - width / 2, x + width / 2, 44, 52, 172);
        }
        assert!(residue(&img, 64, &[]) > 500);
        assert_eq!(residue(&img, 64, &[BoxN::default()]), 0);
        paint(&mut img, 1501, 1504, 43, 53, 0);
        assert!(residue(&img, 64, &[]) > 500);
        for (l, r) in [
            (1400, 1420),
            (1425, 1440),
            (1460, 1470),
            (1478, 1525),
            (1530, 1541),
            (1562, 1579),
        ] {
            let mut bad = img.clone();
            paint(&mut bad, l, r, 32, 64, 221);
            assert_eq!(residue(&bad, 64, &[]), 0);
        }
        assert_eq!(residue(&img, 30, &[]), 0);
    }
}
