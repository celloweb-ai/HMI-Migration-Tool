//! Original pixels for explicit Keep/Protect decisions, independent of cleanup.
use super::*;

pub(super) struct Reference {
    x: u32,
    y: u32,
    pixels: RgbImage,
    mask: Vec<bool>,
    checked: usize,
}

impl Reference {
    pub fn capture(image: &RgbImage, page: &Page) -> Option<Self> {
        let (w, h) = image.dimensions();
        let rects: Vec<_> = page
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Protect || (r.manual && !r.remove))
            .filter_map(|r| r.rect.clipped_local(page.crop))
            .map(|r| r.to_pixel_rect(w, h))
            .collect();
        let x = rects.iter().map(|r| r.0).min()?;
        let y = rects.iter().map(|r| r.1).min()?;
        let right = rects.iter().map(|r| r.2).max()?;
        let bottom = rects.iter().map(|r| r.3).max()?;
        if right <= x || bottom <= y {
            return None;
        }
        let pixels = imageops::crop_imm(image, x, y, right - x, bottom - y).to_image();
        let width = (right - x) as usize;
        let mut mask = vec![false; width * (bottom - y) as usize];
        for (a, b, c, d) in rects {
            for yy in b..d {
                let start = (yy - y) as usize * width + (a - x) as usize;
                mask[start..start + (c - a) as usize].fill(true);
            }
        }
        let checked = mask.iter().filter(|&&v| v).count();
        Some(Self {
            x,
            y,
            pixels,
            mask,
            checked,
        })
    }
    pub fn checked(&self) -> usize {
        self.checked
    }
    pub fn damaged(&self, image: &RgbImage) -> usize {
        let width = self.pixels.width() as usize;
        self.mask
            .iter()
            .enumerate()
            .filter(|&(i, &keep)| {
                keep && self
                    .pixels
                    .get_pixel((i % width) as u32, (i / width) as u32)
                    != image.get_pixel(self.x + (i % width) as u32, self.y + (i / width) as u32)
            })
            .count()
    }
    pub fn restore(&self, image: &mut RgbImage) {
        let width = self.pixels.width() as usize;
        for (i, &keep) in self.mask.iter().enumerate() {
            if keep {
                let (x, y) = ((i % width) as u32, (i / width) as u32);
                image.put_pixel(self.x + x, self.y + y, *self.pixels.get_pixel(x, y));
            }
        }
    }
}
