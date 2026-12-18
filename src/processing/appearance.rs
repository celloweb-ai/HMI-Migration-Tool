//! Background adaptation with local text surfaces and bounded AA coverage.
use super::*;

pub(super) struct Transfer {
    original: [u8; 3],
    target: [u8; 3],
    invert: bool,
}
impl Transfer {
    pub fn new(original: [u8; 3], target: [u8; 3], contrast: bool) -> Self {
        Self {
            original,
            target,
            invert: contrast && luma(target) < 100,
        }
    }
    fn foreground(&self) -> f32 {
        if self.invert {
            235.
        } else {
            0.
        }
    }
    fn surface(&self, source: [u8; 3]) -> [u8; 3] {
        let old = luma(self.original) as f32;
        let level = luma(source) as f32;
        let (coverage, cap) = if level >= old {
            (
                (level - old) / (255. - old).max(1.),
                if self.invert { 110. } else { 255. },
            )
        } else {
            ((old - level) / old.max(1.), self.foreground())
        };
        self.target
            .map(|v| (v as f32 + (cap - v as f32) * coverage.clamp(0., 1.)).round() as u8)
    }
    pub fn pixel(&self, p: [u8; 3], background: [u8; 3]) -> [u8; 3] {
        let (level, surface) = (luma(p) as f32, luma(background) as f32);
        let light_ink = surface < 96. && level >= surface;
        let coverage = if light_ink {
            (level - surface) / (255. - surface).max(1.)
        } else {
            1. - level / surface.max(1.)
        }
        .clamp(0., 1.);
        let compatible = px_sat(p) <= 10
            || p.iter().zip(background).all(|(v, bg)| {
                let predicted = if light_ink {
                    bg as f32 + (255. - bg as f32) * coverage
                } else {
                    bg as f32 * (1. - coverage)
                };
                (v.to_owned() as f32 - predicted).abs() <= 6.
            });
        if !compatible {
            return p;
        }
        if !light_ink && level > surface {
            return self.surface(p);
        }
        let base = self.surface(background);
        base.map(|v| {
            (v as f32 + (self.foreground() - v as f32) * coverage)
                .round()
                .clamp(0., 255.) as u8
        })
    }
    pub fn apply(&self, img: &mut RgbImage) {
        for p in img.pixels_mut() {
            *p = Rgb(self.pixel(p.0, self.original));
        }
    }
}

pub(super) struct TextSurfaces(Vec<(u32, u32, RgbImage, [u8; 3])>);
impl TextSurfaces {
    pub fn capture(img: &RgbImage, page: &Page, settings: &Settings) -> Self {
        let mut patches = Vec::new();
        for r in page.regions.iter().filter(|r| {
            matches!(r.kind, Kind::Tag | Kind::Label | Kind::Unit | Kind::Value)
                && !region_is_removable(r, page, settings)
        }) {
            let Some(rect) = r.rect.clipped_local(page.crop) else {
                continue;
            };
            let (a, b, c, d) = rect.to_pixel_rect(img.width(), img.height());
            let (a, b) = (a.saturating_sub(2), b.saturating_sub(2));
            let patch = imageops::crop_imm(
                img,
                a,
                b,
                (c + 2).min(img.width()) - a,
                (d + 2).min(img.height()) - b,
            )
            .to_image();
            let mut samples = Vec::new();
            for y in 1..patch.height().saturating_sub(1) {
                for x in 1..patch.width().saturating_sub(1) {
                    let p = patch.get_pixel(x, y).0;
                    if px_sat(p) <= 24
                        && [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]
                            .iter()
                            .all(|&(xx, yy)| luma(p).abs_diff(luma(patch.get_pixel(xx, yy).0)) <= 5)
                    {
                        samples.push(p);
                    }
                }
            }
            let surface = median_rgb_of(&samples, dominant(&patch));
            patches.push((a, b, patch, surface));
        }
        Self(patches)
    }
    pub fn apply(&self, img: &mut RgbImage, transfer: &Transfer) {
        for (a, b, patch, surface) in &self.0 {
            for (x, y, p) in patch.enumerate_pixels() {
                img.put_pixel(a + x, b + y, Rgb(transfer.pixel(p.0, *surface)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tinted_source_strokes_and_faceplate_aa_remain_readable_on_dark_canvas() {
        let transfer = Transfer::new([195, 204, 211], [30; 3], true);
        assert_eq!(transfer.pixel([195, 204, 211], [195, 204, 211]), [30; 3]);
        assert!(luma(transfer.pixel([0; 3], [195, 204, 211])) > 220);
        let transfer = Transfer::new([192; 3], [30; 3], true);
        let surface = transfer.pixel([221; 3], [221; 3]);
        let aa = transfer.pixel([200; 3], [221; 3]);
        assert!(
            luma(aa) > luma(surface),
            "AA must approach the light ink rather than form a dark halo"
        );
        assert_eq!(transfer.pixel([20, 175, 45], [192; 3]), [20, 175, 45]);
    }
}
