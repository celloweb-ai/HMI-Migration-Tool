//! A Station PSD may have its white lettering printed across the black top
//! rail. The green channel is the original glyph coverage on *both* red and
//! black. Recover that coverage only for an exact, closed source compartment.
use image::RgbImage;

#[derive(Clone, Copy)]
pub(super) struct RedSeal {
    pub bounds: (u32, u32, u32, u32),
    stroke: u32,
    ink_top: u32,
    ink_height: u32,
    target_top: u32,
    target_height: u32,
    vertical: bool,
}

impl RedSeal {
    pub fn read(image: &RgbImage, mask: &[bool], core: (u32, u32, u32, u32)) -> Option<Self> {
        if core.3 - core.1 > core.2 - core.0 {
            let (w, h) = image.dimensions();
            if !(18..=256).contains(&w) || !(32..=768).contains(&h) {
                return None;
            }
            // Station also uses vertical valves. Rotate the source and its
            // ownership mask together, retaining the original stroke coverage.
            let rotated = image::imageops::rotate90(image);
            let mut owned = vec![false; mask.len()];
            for y in 0..h {
                for x in 0..w {
                    owned[(x * h + h - 1 - y) as usize] = mask[(y * w + x) as usize];
                }
            }
            let mut seal =
                Self::horizontal(&rotated, &owned, (h - core.3, core.0, h - core.1, core.2))?;
            let (l, t, r, b) = seal.bounds;
            seal.bounds = (t, h - r, b, h - l);
            seal.vertical = true;
            return Some(seal);
        }
        Self::horizontal(image, mask, core)
    }

    fn horizontal(image: &RgbImage, mask: &[bool], core: (u32, u32, u32, u32)) -> Option<Self> {
        let (w, h) = image.dimensions();
        if !(18..=256).contains(&h) || !(32..=768).contains(&w) {
            return None;
        }
        // Exact palette on the original raster only. A JPEG, an unrelated
        // indicator or a black-on-red plate falls back to ordinary handling.
        let black = |x, y| image.get_pixel(x, y).0 == [0; 3];
        let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
        for (x, y, p) in image.enumerate_pixels() {
            if p.0 == [255, 0, 0] {
                l = l.min(x);
                r = r.max(x + 1);
                t = t.min(y);
                b = b.max(y + 1);
            }
        }
        if l >= r || t >= b || l == 0 || r >= w || t == 0 || b >= h {
            return None;
        }
        let (cx, cy) = ((core.0 + core.2) / 2, (core.1 + core.3) / 2);
        if !(l..r).contains(&cx) || !(t..b).contains(&cy) {
            return None;
        }
        let side = |y| black(l - 1, y) && black(r, y);
        let mut top = t;
        while top > 0 && side(top - 1) {
            top -= 1;
        }
        let mut bottom = b;
        while bottom < h && side(bottom) {
            bottom += 1;
        }
        let height = bottom - top;
        if top == 0
            || bottom >= h
            || !(18..=96).contains(&height)
            || r - l < height
            || r - l > height * 3
        {
            return None;
        }
        let mut left = l;
        while left > 0 && (top..bottom).all(|y| black(left - 1, y)) {
            left -= 1;
        }
        let mut right = r;
        while right < w && (top..bottom).all(|y| black(right, y)) {
            right += 1;
        }
        let sides = [l - left, right - r, t - top, bottom - b];
        if left == 0
            || right >= w
            || sides.iter().any(|&s| s < 2 || s > height / 5)
            || sides.iter().max()? - sides.iter().min()? > 2
        {
            return None;
        }
        let mut ink_top = bottom;
        let mut ink_end = top;
        let mut white = 0;
        for y in top..bottom {
            for x in left..right {
                if !mask[(y * w + x) as usize] {
                    return None;
                }
                if x < l || x >= r {
                    continue;
                }
                let [red, green, blue] = image.get_pixel(x, y).0;
                // The base is solid. The top is a black rail with possible
                // monochrome overprint. No process lead may cross the face.
                if green != blue
                    || (y < t && red != green)
                    || (y >= b && red != 0)
                    || ((t..b).contains(&y) && red != 255)
                {
                    return None;
                }
                if green > 0 {
                    ink_top = ink_top.min(y);
                    ink_end = ink_end.max(y + 1);
                    white += u32::from(green == 255);
                }
            }
        }
        if white * 20 < (r - l) * height || ink_end.saturating_sub(ink_top) < height / 2 {
            return None;
        }
        let stroke = *sides.iter().min()?;
        let ink_height = ink_end - ink_top;
        let target_height = ink_height.min(height - 2 * (stroke + (stroke / 2).max(2)));
        let target_top = top + (height - target_height) / 2;
        Some(Self {
            bounds: (left, top, right, bottom),
            stroke,
            ink_top,
            ink_height,
            target_top,
            target_height,
            vertical: false,
        })
    }

    pub fn pixel(self, image: &RgbImage, x: u32, y: u32) -> [u8; 3] {
        let (left, top, right, bottom) = self.bounds;
        if x < left + self.stroke
            || x + self.stroke >= right
            || y < top + self.stroke
            || y + self.stroke >= bottom
        {
            return [32; 3];
        }
        let row = if self.vertical { x } else { y };
        if !(self.target_top..self.target_top + self.target_height).contains(&row) {
            return [221; 3];
        }
        // Preserve the measured letter coverage. Only resample vertically
        // when the face is too short for both rails and the full lettering.
        let lo = (row - self.target_top) * self.ink_height;
        let hi = lo + self.ink_height;
        let mut ink = 0;
        for row in lo / self.target_height..hi.div_ceil(self.target_height) {
            let weight = hi.min((row + 1) * self.target_height) - lo.max(row * self.target_height);
            let src = self.ink_top + row;
            let p = if self.vertical {
                image.get_pixel(src, y)
            } else {
                image.get_pixel(x, src)
            };
            ink += weight * u32::from(p[1]);
        }
        let total = 255 * self.ink_height;
        [((221 * (total - ink) + total / 2) / total) as u8; 3]
    }
}
