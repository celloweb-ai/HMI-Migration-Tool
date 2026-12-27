use super::*;

impl Surface<'_> {
    // A short amber/red remnant can sit exactly at the inner elbow
    // of a magenta outline. Sample the local paper beside that corner.
    pub(super) fn corner(&mut self, x: u32, y: u32) -> bool {
        let p = self.src.get_pixel(x, y);
        if x < 6 || y < 6 || x + 12 >= self.src.width() || y + 12 >= self.src.height() {
            return false;
        }
        let magenta = |a, b| self.src.get_pixel(a, b).0 == [255, 0, 255];
        if !magenta(x - 5, y)
            || !magenta(x, y - 4)
            || !magenta(x + 10, y - 4)
            || !magenta(x - 5, y + 10)
        {
            return false;
        }
        let base = self.src.get_pixel(x + 6, y).0;
        if !matches!(base, [192, 192, 192] | [210, 210, 210])
            || self.src.get_pixel(x, y + 5).0 != base
            || self.src.get_pixel(x + 5, y) == p
        {
            return false;
        }
        self.set(x, y, base[0]);
        true
    }

    pub(super) fn frame(&mut self, [l, t, r, b]: BoxPx, rgb: [u8; 3]) {
        let (w, h) = (r - l, b - t);
        if !(48..=1400).contains(&h) || w > 650 {
            return;
        }
        let at = |i, j| self.src.get_pixel(i, j).0 == rgb;
        let vertical = |i| (t..b).filter(|&j| at(i, j)).count() as u32 * 10 >= h * 9;
        let horizontal = |j| (l..r).filter(|&i| at(i, j)).count() as u32 * 10 >= w * 9;
        let (left, right) = if w <= 12 {
            // An intervening table rule can separate both vertical rails.
            // Look for their mate and the box enclosed between them.
            let Some(other) = (l + 55..(l + 165).min(self.src.width()))
                .find(|&i| at(i, t + h / 2) && vertical(i))
            else {
                return;
            };
            (l, other + 1)
        } else {
            (l, r)
        };
        let width = right - left;
        if !vertical(left) || !vertical(right - 1) {
            return;
        }
        let (value, edge) = match rgb {
            [255, 0, 255]
                if (65..=230).contains(&w)
                    && h > w
                    && h < 4 * w
                    && horizontal(t)
                    && horizontal(b - 1) =>
            {
                // Black scale inside a closed coloured level outline.
                if !(l + w / 4..r - w / 4).any(|i| {
                    (t..b)
                        .filter(|&j| self.src.get_pixel(i, j).0 == [0; 3])
                        .count() as u32
                        > h / 2
                }) {
                    return;
                }
                (150, w / 10)
            }
            [238, 49, 36] if w > 3 * h && w < 6 * h && horizontal(t) => {
                // Open lower rim on a second, intact gray alarm plate.
                let middle = t + h / 2;
                let inner = |x| (x..x + h / 4).any(|i| self.src.get_pixel(i, middle).0 == [150; 3]);
                if !inner(l)
                    || !inner(r - h / 4)
                    || (l..r)
                        .filter(|&i| self.src.get_pixel(i, middle).0 == [221; 3])
                        .count() as u32
                        * 3
                        < w
                {
                    return;
                }
                if self
                    .annunciators
                    .iter()
                    .any(|&[a, _, c, d]| a >= l && c <= r && d <= t && t - d < h / 2)
                {
                    self.exclamation([l, t, r, b]);
                }
                (192, h / 10)
            }
            [255, 0, 0] | [0, 191, 191] if (55..=165).contains(&width) => {
                // The active colour straddles a *separate* gray square.
                // Never touch its border, internal fill or a table line.
                let gray = |i, j| {
                    matches!(
                        self.out.get_pixel(i, j).0,
                        [128, 128, 128] | [150, 150, 150]
                    )
                };
                if !(t..b).any(|j| (left..right).filter(|&i| gray(i, j)).count() as u32 * 2 > width)
                    || !(left + width / 10..left + width / 3)
                        .any(|i| (t..b).filter(|&j| gray(i, j)).count() as u32 * 3 > h)
                {
                    return;
                }
                (192, width / 8)
            }
            _ => return,
        };
        let stop = if w <= 12 {
            (right + 10).min(self.src.width())
        } else {
            r
        };
        for j in t..b {
            for i in l..stop {
                if (i < l + edge || i + edge >= right || j < t + edge || j + edge >= b)
                    && self.src.get_pixel(i, j).0 == rgb
                {
                    self.set(i, j, value);
                }
            }
        }
    }

    // Prove the inset icon separately from the text of an XY plate.
    // It has a closed black edge, red ground, and a detached dot under
    // a black stem. A dark letter, unit or adjacent line vetoes the patch.
    fn exclamation(&mut self, [l, t, _, b]: BoxPx) {
        let h = b - t;
        let y = t + h / 2;
        let src = self.src;
        let red = |x, y| src.get_pixel(x, y).0 == [214, 44, 32];
        let black = |x, y| src.get_pixel(x, y).0 == [0; 3];
        let Some(a) = (l..l + h).find(|&i| red(i, y)) else {
            return;
        };
        let Some(c) = (a..l + h).rev().find(|&i| red(i, y)) else {
            return;
        };
        let middle = (a + c) / 2;
        if c - a < h / 3 || c - a > h * 3 / 4 || !black(middle, y) {
            return;
        }
        let Some(top) = (t..y).find(|&j| black(middle, j)) else {
            return;
        };
        let Some(bottom) = (y..b).rev().find(|&j| black(middle, j)) else {
            return;
        };
        let Some(left) = (l..a).find(|&i| black(i, y)) else {
            return;
        };
        let Some(right) = (c..l + h).rev().find(|&i| black(i, y)) else {
            return;
        };
        if top == 0
            || left == 0
            || bottom + 1 >= b
            || right + 1 >= l + h
            || (right - left).abs_diff(bottom - top) > h / 8
        {
            return;
        }
        let groups = (top..=bottom)
            .filter(|&j| black(middle, j) && !black(middle, j - 1))
            .count();
        if groups != 4 || !(a..=c).all(|i| black(i, top) && black(i, bottom)) {
            return;
        }
        for j in top - 1..=bottom + 1 {
            for i in left - 1..=right + 1 {
                let blank = src.get_pixel(i, j).0 == [221; 3];
                let outer = i < left || i > right || j < top || j > bottom;
                if !blank && (outer || !black(i, j) && !red(i, j))
                    || self.guard.get_pixel(i, j)[0] != 0
                    || self
                        .keep
                        .iter()
                        .any(|&[a, b, c, d]| (a..c).contains(&i) && (b..d).contains(&j))
                    || self.out.get_pixel(i, j) != src.get_pixel(i, j)
                        && self.out.get_pixel(i, j).0 != [221; 3]
                {
                    return;
                }
            }
        }
        for j in top..=bottom {
            for i in left..=right {
                self.set(i, j, 221);
            }
        }
    }
}
