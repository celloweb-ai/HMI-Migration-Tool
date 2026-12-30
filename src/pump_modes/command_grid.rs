use super::*;

impl ModeBlock {
    /// A PDF rasterizer may round the second row of red commands one pixel
    /// taller. Include that row before overlap and protection checks, only
    /// when it belongs to the tile and the other three margins are blank.
    pub(crate) fn complete_red_row(self, image: &RgbImage) -> Self {
        if self.pitch_y <= self.height || self.y + self.pitch_y + self.height + 1 >= image.height()
        {
            return self;
        }
        let red = [255, 0, 0];
        let mut extended = false;
        for (x, y) in self.cells() {
            let bottom = y + self.height;
            let row = |j, color| (x..x + self.width).all(|i| image.get_pixel(i, j).0 == color);
            if row(bottom, [192; 3]) {
                continue;
            }
            if extended
                || !row(bottom, red)
                || !row(bottom - 1, red)
                || !row(bottom + 1, [192; 3])
                || !row(y, red)
            {
                return self;
            }
            extended = true;
        }
        if extended && self.source_grid(image) {
            Self {
                height: self.height + 1,
                ..self
            }
        } else {
            self
        }
    }

    /// Three commands have one red tile, its gray companion and an
    /// unboxed O below. Do not add a fourth tile on the empty canvas.
    pub(crate) fn trio(image: &RgbImage, x: u32, y: u32, width: u32, height: u32) -> Option<Self> {
        let pitch_y = height + height / 10;
        if width.min(height) < 14
            || x + width > image.width()
            || y + pitch_y + height > image.height()
            || image.get_pixel(x + 1, y + 1).0 != [255, 0, 0]
        {
            return None;
        }
        // The O always sits below the red U. Its gray companion can be
        // on either side. Accept a single closed pair with a blank fourth
        // position, including a one-column rounding difference on the outside.
        let mut found = None;
        for mirror_x in [false, true] {
            let Some(pitch_x) = (width..=width + width / 3).find(|&k| {
                let edge = if mirror_x {
                    x.checked_sub(k - width + 1)
                } else {
                    (x + k + width <= image.width()).then_some(x + k)
                };
                edge.is_some_and(|i| image.get_pixel(i, y + 1).0 == [128; 3])
            }) else {
                continue;
            };
            if mirror_x && x < pitch_x {
                continue;
            }
            let block = Self {
                x,
                y,
                width,
                height,
                pitch_x,
                pitch_y,
                count: 3,
                cols: 2,
                mirror_x,
            };
            let gray = block.column_x(1);
            let outer = if mirror_x { gray } else { gray + width - 1 };
            let margin = image.get_pixel(outer, y).0 == [192; 3];
            if !(y..y + height).all(|j| {
                (gray..gray + width).all(|i| {
                    let p = image.get_pixel(i, j).0;
                    if i == outer && margin {
                        return p == [192; 3];
                    }
                    let edge = j == y
                        || j + 1 == y + height
                        || i == gray
                        || i + 1 == gray + width
                        || (margin && i.abs_diff(outer) == 1);
                    // source_grid checks the ink on the interior separately.
                    !edge || p == [128; 3]
                })
            }) || !block.source_grid(image)
                || !block.lower_loop(image)
            {
                continue;
            }
            if found.replace(block).is_some() {
                return None;
            }
        }
        found
    }

    /// The inactive A/R pair sits above an unboxed O on some pump layouts.
    /// Only these two neutral, light-on-gray cells with an isolated loop and
    /// a blank fourth position share the O's unframed presentation.
    pub(crate) fn ar_over_o(self, image: &RgbImage) -> Option<Self> {
        let (w, h) = (self.width, self.height);
        if self.count != 2 || self.cols != 2 || w.min(h) < 14 {
            return None;
        }
        let block = Self {
            pitch_y: h + h / 10,
            count: 3,
            ..self
        };
        if block.x + block.pitch_x + w > image.width()
            || block.y + block.pitch_y + h > image.height()
            || !block.lower_loop(image)
        {
            return None;
        }
        let (x, y) = (block.x, block.y + block.pitch_y);
        if !(y..y + h).all(|j| {
            (x..x + w).all(|i| {
                let p = image.get_pixel(i, j).0;
                let edge = i == x || i + 1 == x + w || j == y || j + 1 == y + h;
                p == [192; 3] || (!edge && px_sat(p) == 0 && p[0] < 192)
            })
        }) {
            return None;
        }
        for (x, y) in self.cells() {
            // As on the red trio, the companion can be one column narrower.
            // The exposed column must be canvas and its neighbour solid.
            let outer = x + w - 1;
            let margin = x != self.x && image.get_pixel(outer, y).0 == [192; 3];
            if !(y..y + h).all(|j| {
                (x..x + w).all(|i| {
                    let p = image.get_pixel(i, j).0;
                    if margin && i == outer {
                        return p == [192; 3];
                    }
                    let edge = i == x
                        || i == outer
                        || (margin && i + 1 == outer)
                        || j == y
                        || j + 1 == y + h;
                    p == [128; 3] || (!edge && px_sat(p) == 0 && p[0] > 128)
                })
            }) {
                return None;
            }
        }
        Some(block)
    }

    /// OCR sometimes reports just A. Require a separate, aligned R, an
    /// unboxed O and otherwise empty canvas before extending that command.
    pub(crate) fn adjacent_ar_over_o(self, image: &RgbImage, page: &Page) -> Option<Self> {
        let (x, y, w, h) = (self.x, self.y, self.width, self.height);
        if !self.isolated_a(image) || x + 2 * w >= image.width() {
            return None;
        }
        let right = (x + w + 1..=(x + w + w / 3).min(image.width() - w))
            .find(|&i| image.get_pixel(i, y).0 == [128; 3])?;
        let trio = Self {
            pitch_x: right - x,
            count: 2,
            cols: 2,
            ..self
        }
        .ar_over_o(image)?;
        if !(x + w..right).all(|i| (y..y + h).all(|j| image.get_pixel(i, j).0 == [192; 3])) {
            return None;
        }
        let ink = |i, j| image.get_pixel(right + i, y + j)[0] > 170;
        let middle = w / 2;
        // R has a continuous left stem, a closed upper bowl and a leg
        // on the lower right separated from the stem by a clear gap.
        let stem = (w / 8..w / 3).any(|i| (h / 4..3 * h / 4).all(|j| ink(i, j)));
        let bowl = (h / 3..h / 2).any(|j| {
            !ink(middle, j)
                && (middle + 1..w - w / 8).any(|i| ink(i, j))
                && (h / 8..j).any(|k| ink(middle, k))
                && (j + 1..h * 3 / 5).any(|k| ink(middle, k))
        });
        let leg = (h * 2 / 3..h * 4 / 5)
            .any(|j| !ink(middle, j) && (w * 2 / 3..w - w / 8).any(|i| ink(i, j)));
        if !(stem && bowl && leg) {
            return None;
        }
        let (iw, ih) = image.dimensions();
        let lower = y + trio.pitch_y;
        for region in &page.regions {
            let Some(rect) = region.rect.clipped_local(page.crop) else {
                continue;
            };
            let (a, b, c, d) = rect.to_pixel_rect(iw, ih);
            if a < right + w && c > right && b < y + h && d > y {
                return None;
            }
            if a < x + w
                && c > x
                && b < lower + h
                && d > lower
                && !(a >= x
                    && c <= x + w
                    && b >= lower
                    && d <= lower + h
                    && matches!(region.kind, Kind::Label | Kind::Value)
                    && region.text.trim() == "0"
                    && !region.manual
                    && !region.remove
                    && !region.removal_requested
                    && region.review_choice.is_none()
                    && !crate::model::seals::is_safety(region))
            {
                return None;
            }
        }
        Some(trio)
    }

    fn lower_loop(self, image: &RgbImage) -> bool {
        let Self {
            x,
            y,
            width,
            height,
            pitch_y,
            ..
        } = self;
        let other = self.column_x(1);
        let canvas = |a, b| image.get_pixel(a, b).0 == [192; 3];
        if !(y + pitch_y..y + pitch_y + height)
            .all(|b| (other..other + width).all(|a| canvas(a, b)))
        {
            return false;
        }
        // The lower command is an isolated loop with an open centre.
        let (cx, cy) = (x + width / 2, y + pitch_y + height / 2);
        let dark = |a, b| image.get_pixel(a, b)[0] < 110;
        canvas(cx, cy)
            && (x..cx).any(|a| dark(a, cy))
            && (cx..x + width).any(|a| dark(a, cy))
            && (y + pitch_y..cy).any(|b| dark(cx, b))
            && (cy..y + pitch_y + height).any(|b| dark(cx, b))
    }

    /// A mirrored pump command grid can lose all four OCR labels. Require
    /// two diagonal red cells, a dark companion above, the canvas below,
    /// and four compact glyphs on their own original surfaces.
    pub(crate) fn source_grid(self, image: &RgbImage) -> bool {
        let (w, h) = (self.width, self.height);
        if !matches!(self.count, 3 | 4)
            || self.cols != 2
            || w.min(h) < 14
            || !(w..=w + w / 3).contains(&self.pitch_x)
            || !(h..=h + h / 3).contains(&self.pitch_y)
        {
            return false;
        }
        let red = [255, 0, 0];
        let surfaces = if image.get_pixel(self.x + 1, self.y + 1).0 == red {
            [red, [128; 3], [192; 3], red]
        } else {
            [[128; 3], red, red, [192; 3]]
        };
        let mut subpixel_cells = 0;
        for ((left, top), base) in self.cells().zip(surfaces) {
            let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
            let (mut rising, mut falling, mut solid) = (0, 0, 0);
            let mut subpixel = false;
            for y in 1..h - 1 {
                for x in 1..w - 1 {
                    let p = image.get_pixel(left + x, top + y).0;
                    if p == base {
                        continue;
                    }
                    let neutral = p[1] == p[2]
                        && p[0] == if base == red { 255 } else { p[1] }
                        && if base == [192; 3] {
                            p[1] < 192
                        } else {
                            p[1] > base[1]
                        };
                    if neutral {
                        if p[1].abs_diff(base[1]) >= 64 {
                            solid += 1;
                        }
                    } else if self.count == 3
                        && match base {
                            [255, 0, 0] => p[0] == 255 && p[1].abs_diff(p[2]) <= 110,
                            [128, 128, 128] => p.iter().all(|v| (128..=221).contains(v)),
                            _ => p.iter().all(|&v| v <= 192),
                        }
                    {
                        subpixel = true;
                        rising += u32::from(p[1] < p[2]);
                        falling += u32::from(p[1] > p[2]);
                    } else {
                        return false;
                    }
                    l = l.min(x);
                    t = t.min(y);
                    r = r.max(x + 1);
                    b = b.max(y + 1);
                }
            }
            // A subpixel rasterizer leaves opposite colour fringes and a
            // neutral core on all three letters, never just one coloured spot.
            if subpixel {
                if rising.min(falling).min(solid) < 3 {
                    return false;
                }
                subpixel_cells += 1;
            }
            // A rasterized O may be a pixel off center. Only the lower
            // loop of a triangle has this tolerance, never a four-cell grid.
            let extra = u32::from(self.count == 3 && top != self.y);
            if l + extra < w / 10
                || t < h / 10
                || r > w - w / 10 + extra
                || b > h - h / 10
                || r.saturating_sub(l) < w / 3
                || b.saturating_sub(t) < h / 2
            {
                return false;
            }
        }
        matches!(subpixel_cells, 0 | 3)
    }
}
