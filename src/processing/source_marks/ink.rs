use super::*;

fn dash([r, g, b]: [u8; 3]) -> bool {
    r >= 160
        && g < 190
        && r.saturating_sub(g) > 40
        && (g == b || matches!([r, g, b], [228, 122, 45] | [255, 86, 157]))
}

impl Surface<'_> {
    // A rasterized placeholder can be interrupted by the dark stems of
    // a printed legend. Require repeated red cores, a short fixed baseline
    // and matching top/bottom paper. Neutral text strokes take precedence.
    pub(super) fn dashes(&mut self, x: u32, y: u32) -> bool {
        let (w, h) = self.src.dimensions();
        if y == 0 || y + 6 >= h || x == 0 || x + 6 >= w {
            return false;
        }
        let at = |i, j| self.src.get_pixel(i, j).0;
        if at(x - 1, y) == [255, 0, 0] || dash(at(x, y - 1)) {
            return false;
        }
        let Some(end) = (y + 1..=y + 6).find(|&j| !dash(at(x, j))) else {
            return false;
        };
        let start = (x.saturating_sub(12)..x)
            .rev()
            .find(|&i| !dash(at(i, y)))
            .map_or(x, |i| i + 1);
        let mut cores = 0;
        let mut gap = 0;
        let mut stop = start;
        let mut run = 0;
        for i in start..(start + 240).min(w) {
            let a = at(i, y);
            if dash(a) {
                gap = 0;
                stop = i + 1;
                if !(y..end).all(|j| at(i, j) == a) {
                    return false;
                }
            } else {
                if px_sat(a) > 6 || a[0] > 154 || a[0] < 90 {
                    break;
                }
                gap += 1;
                if gap > 36 {
                    break;
                }
            }
            if a == [255, 0, 0] {
                run += 1;
                if run == 4 {
                    cores += 1;
                }
                if run > 28 {
                    return false;
                }
            } else {
                run = 0;
            }
        }
        if cores < 3 || stop - start < 70 || stop - start > 230 {
            return false;
        }
        let paper = |p: [u8; 3]| px_sat(p) == 0 && (185..=230).contains(&p[0]);
        if (start..stop)
            .filter(|&i| paper(at(i, y - 1)) && paper(at(i, end)))
            .count() as u32
            * 2
            < stop - start
        {
            return false;
        }
        for i in start..stop {
            let p = self.src.get_pixel(i, y).0;
            if !dash(p) {
                continue;
            }
            let above = self.src.get_pixel(i, y - 1).0;
            let below = self.src.get_pixel(i, end).0;
            let value = if above == below && px_sat(above) == 0 {
                above[0]
            } else {
                luma(p)
            };
            for j in y..end {
                self.set(i, j, value);
            }
        }
        true
    }

    // Narrow RGB subpixel staircases of black ink. Test the original
    // neighbours even when an earlier cleanup already removed the stem.
    pub(super) fn fringe(&mut self, x: u32, y: u32, [r, g, b]: [u8; 3]) {
        if r.min(b) < 20 && g < 55
            || r.max(g).max(b) > 215
            || !(r < 90 && g > 100 && b > 100 || g < 95 && r > 135 && b < 95)
            || r.abs_diff(b) < 30
            || x < 6
            || x + 6 >= self.src.width()
        {
            return;
        }
        let at = |i| self.src.get_pixel(i, y).0;
        let Some(a) = (x - 6..x).rev().find(|&i| at(i) != [r, g, b]) else {
            return;
        };
        let Some(c) = (x + 1..=x + 6).find(|&i| at(i) != [r, g, b]) else {
            return;
        };
        if c - a > 6 {
            return;
        }
        let (dark, light) = if r < b { (a, c) } else { (c, a) };
        let ground = at(light);
        let ramp = r.min(b) < g && g < r.max(b) && g.abs_diff(r) >= 25 && g.abs_diff(b) >= 25;
        if ramp
            && at(dark) == [0; 3]
            && (px_sat(ground) <= 12
                || (ground[0] == ground[1] && ground[0] == r.max(b) && px_sat(ground) < 30))
            && ground[0] >= 170
        {
            let base = self.out.get_pixel(dark, y).0;
            self.set(
                x,
                y,
                if base == [ground[0]; 3] {
                    base[0]
                } else {
                    luma([r, g, b])
                },
            );
        } else if (matches!([r, g, b], [75, 116, 106] | [75, 106, 106])
            && matches!(at(a), [106, 39, 0] | [136, 75, 0])
            && matches!(at(c), [39, 39, 106] | [39, 0, 0]))
            || ([r, g, b] == [136, 75, 0] && at(a) == [136, 192, 192] && at(c) == [75, 106, 106])
        {
            self.set(x, y, luma([r, g, b]));
        }
    }
}
