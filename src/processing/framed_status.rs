//! Cleanup of a complete source-proved status frame, rather than a text box.
use super::*;

pub(super) struct Reference {
    bounds: (u32, u32, u32, u32),
    background: [u8; 3],
    external_color: Vec<bool>,
}

impl Reference {
    /// Account bytes as eight-byte reference points, preserving the existing
    /// audit budget without storing every cell pixel as (x,y,RGB) twice.
    pub(super) fn storage_points(&self) -> usize {
        self.external_color.len().div_ceil(8) + 8
    }

    pub(super) fn exclude(&mut self, mut protected: impl FnMut(u32, u32) -> bool) {
        let (a, b, c, d) = self.bounds;
        for y in b..d {
            for x in a..c {
                if protected(x, y) {
                    self.external_color[((y - b) * (c - a) + x - a) as usize] = true;
                }
            }
        }
    }

    pub(super) fn remaining(&self, image: &RgbImage) -> bool {
        let (a, b, c, d) = self.bounds;
        fringes::coherent(
            (b..d)
                .flat_map(|y| (a..c).map(move |x| (x, y)))
                .filter(|&(x, y)| {
                    !self.external_color[((y - b) * (c - a) + x - a) as usize]
                        && color_dist(image.get_pixel(x, y).0, self.background) >= 12.
                }),
            ((d - b) / 8).max(3) as usize,
        )
    }

    pub(super) fn capture(source: &RgbImage, rect: BoxN, text: &str) -> Option<Self> {
        let (frame, background) = crate::ocr::canvas_override_frame(source, rect, text)?;
        let bounds = frame.to_pixel_rect(source.width(), source.height());
        let (x0, y0, x1, y1) = bounds;
        let (width, height) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut external_color = vec![false; width * height];
        let mut queue = std::collections::VecDeque::new();
        let colored =
            |x: usize, y: usize| px_sat(source.get_pixel(x0 + x as u32, y0 + y as u32).0) >= 12;
        for y in 0..height {
            for x in 0..width {
                if (x == 0 || y == 0 || x + 1 == width || y + 1 == height) && colored(x, y) {
                    external_color[y * width + x] = true;
                    queue.push_back((x, y));
                }
            }
        }
        // A colored border crossing this compartment belongs to an outer
        // indicator. Keep it complete for the subsequent border classifier.
        while let Some((x, y)) = queue.pop_front() {
            for ny in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    let index = ny * width + nx;
                    if !external_color[index] && colored(nx, ny) {
                        external_color[index] = true;
                        queue.push_back((nx, ny));
                    }
                }
            }
        }
        Some(Self {
            bounds,
            background,
            external_color,
        })
    }

    pub(super) fn erase(
        &self,
        image: &mut RgbImage,
        hard: &[BoxN],
        units: &[BoxN],
        static_points: &[(u32, u32)],
    ) {
        let (x0, y0, x1, y1) = self.bounds;
        let width = (x1 - x0) as usize;
        for y in y0..y1 {
            for x in x0..x1 {
                if !self.external_color[(y - y0) as usize * width + (x - x0) as usize]
                    && static_points.binary_search(&(x, y)).is_err()
                    && !px_protected(
                        x as usize,
                        y as usize,
                        image.width() as usize,
                        image.height() as usize,
                        hard,
                        units,
                    )
                {
                    image.put_pixel(x, y, Rgb(self.background));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_frame_cleanup_preserves_external_color_and_guards_but_removes_internal_color() {
        let mut source = RgbImage::from_pixel(360, 320, Rgb([192; 3]));
        for y in 95..149 {
            for x in 60..190 {
                if matches!(y, 95 | 148) || matches!(x, 60 | 189) {
                    source.put_pixel(x, y, Rgb([150; 3]));
                }
            }
        }
        for y in 105..141 {
            for x in [80, 100, 120, 140, 160] {
                source.put_pixel(x, y, Rgb([150; 3]));
            }
        }
        for x in 80..170 {
            source.put_pixel(x, 110, Rgb([0, 160, 160]));
        }
        for x in 45..121 {
            source.put_pixel(x, 125, Rgb([0, 160, 160]));
        }
        let rect = BoxN {
            x: 60. / 360.,
            y: 95. / 320.,
            w: 130. / 360.,
            h: 54. / 320.,
        };
        let reference = Reference::capture(&source, rect, "MSUO").expect("full source frame");
        let mut after = source.clone();
        let unit = BoxN {
            x: 99. / 360.,
            y: 130. / 320.,
            w: 3. / 360.,
            h: 5. / 320.,
        };
        let hard = BoxN {
            x: 139. / 360.,
            y: 130. / 320.,
            w: 3. / 360.,
            h: 5. / 320.,
        };
        reference.erase(&mut after, &[hard], &[unit], &[(120, 136)]);
        for x in 45..121 {
            assert_eq!(after.get_pixel(x, 125), source.get_pixel(x, 125));
        }
        for x in 80..170 {
            assert_eq!(after.get_pixel(x, 110).0, [192; 3]);
        }
        for (x, y) in [(100, 132), (140, 132), (120, 136)] {
            assert_eq!(after.get_pixel(x, y), source.get_pixel(x, y));
        }
        for (x, y) in [(80, 135), (160, 135), (60, 96), (189, 147)] {
            assert_eq!(after.get_pixel(x, y).0, [192; 3]);
        }
        for (x, y, pixel) in source.enumerate_pixels() {
            if !(60..190).contains(&x) || !(95..149).contains(&y) {
                assert_eq!(after.get_pixel(x, y), pixel);
            }
        }
    }
}
