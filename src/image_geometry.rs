//! One geometry definition for rendering, comparison, QA and inventory coordinates.
use crate::model::BoxN;
use image::{DynamicImage, Rgb, RgbImage};
use serde::{Deserialize, Serialize};

pub fn crop(img: &DynamicImage, b: BoxN) -> DynamicImage {
    let (x, y, w, h) = crop_pixels((img.width(), img.height()), b);
    img.crop_imm(x, y, w, h)
}

pub fn crop_pixels(size: (u32, u32), rect: BoxN) -> (u32, u32, u32, u32) {
    let (w, h) = size;
    if w == 0 || h == 0 {
        return (0, 0, w, h);
    }
    let finite = |v: f32, default| if v.is_finite() { v } else { default };
    let x = (finite(rect.x, 0.) * w as f32)
        .round()
        .clamp(0., (w - 1) as f32) as u32;
    let y = (finite(rect.y, 0.) * h as f32)
        .round()
        .clamp(0., (h - 1) as f32) as u32;
    let cw = (finite(rect.w, 1.) * w as f32).round().max(1.) as u32;
    let ch = (finite(rect.h, 1.) * h as f32).round().max(1.) as u32;
    (x, y, cw.min(w - x), ch.min(h - y))
}

pub fn fit_rect(native: (u32, u32), output: (u32, u32)) -> (u32, u32, u32, u32) {
    let (ow, oh) = (output.0.max(1), output.1.max(1));
    let scale = (ow as f64 / native.0.max(1) as f64).min(oh as f64 / native.1.max(1) as f64);
    let w = (native.0 as f64 * scale).round().clamp(1., ow as f64) as u32;
    let h = (native.1 as f64 * scale).round().clamp(1., oh as f64) as u32;
    ((ow - w) / 2, (oh - h) / 2, w, h)
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImageGeometry {
    pub source_size: (u32, u32),
    /// Actual source pixels after user crop and Station trim, before rotation.
    pub crop: (u32, u32, u32, u32),
    pub rotation: f32,
    pub rotated_size: (u32, u32),
    pub output_size: (u32, u32),
    pub fitted: (u32, u32, u32, u32),
    /// Source heading box and horizontal source-normalized displacement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_relocation: Option<(BoxN, f32)>,
    /// Exact source area actually erased after Station pagination and guard checks.
    #[serde(skip)]
    pub cleared_navigation: Option<BoxN>,
    /// Native title ink comparison before resampling or trimming.
    #[serde(skip)]
    pub damaged_title: bool,
}

impl ImageGeometry {
    pub fn new(
        source_size: (u32, u32),
        crop: (u32, u32, u32, u32),
        rotation: f32,
        output_size: (u32, u32),
    ) -> Self {
        let (sin, cos) = rotation.to_radians().sin_cos();
        let rotated_size = if rotation.abs() < 0.001 {
            (crop.2, crop.3)
        } else {
            (
                (crop.3 as f32 * sin.abs() + crop.2 as f32 * cos.abs()).ceil() as u32,
                (crop.3 as f32 * cos.abs() + crop.2 as f32 * sin.abs()).ceil() as u32,
            )
        };
        Self {
            source_size,
            crop,
            rotation,
            rotated_size,
            output_size,
            fitted: fit_rect(rotated_size, output_size),
            title_relocation: None,
            cleared_navigation: None,
            damaged_title: false,
        }
    }

    pub fn source_crop(&self) -> BoxN {
        BoxN {
            x: self.crop.0 as f32 / self.source_size.0.max(1) as f32,
            y: self.crop.1 as f32 / self.source_size.1.max(1) as f32,
            w: self.crop.2 as f32 / self.source_size.0.max(1) as f32,
            h: self.crop.3 as f32 / self.source_size.1.max(1) as f32,
        }
    }

    fn point(&self, x: f32, y: f32, inverse: bool) -> (f32, f32) {
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        let sx = self.fitted.2 as f32 / self.rotated_size.0.max(1) as f32;
        let sy = self.fitted.3 as f32 / self.rotated_size.1.max(1) as f32;
        if inverse {
            let dx = (x - self.fitted.0 as f32) / sx - self.rotated_size.0 as f32 / 2.;
            let dy = (y - self.fitted.1 as f32) / sy - self.rotated_size.1 as f32 / 2.;
            (
                self.crop.0 as f32 + self.crop.2 as f32 / 2. + dx * cos + dy * sin,
                self.crop.1 as f32 + self.crop.3 as f32 / 2. - dx * sin + dy * cos,
            )
        } else {
            let dx = x - self.crop.0 as f32 - self.crop.2 as f32 / 2.;
            let dy = y - self.crop.1 as f32 - self.crop.3 as f32 / 2.;
            (
                (dx * cos - dy * sin + self.rotated_size.0 as f32 / 2.) * sx + self.fitted.0 as f32,
                (dx * sin + dy * cos + self.rotated_size.1 as f32 / 2.) * sy + self.fitted.1 as f32,
            )
        }
    }

    pub fn map_point(&self, point: (f32, f32)) -> (f32, f32) {
        let point = if let Some((source, dx)) = self.title_relocation {
            if source.contains(point.0, point.1) {
                (point.0 + dx, point.1)
            } else {
                point
            }
        } else {
            point
        };
        let (x, y) = self.point(
            point.0 * self.source_size.0 as f32,
            point.1 * self.source_size.1 as f32,
            false,
        );
        (
            x / self.output_size.0.max(1) as f32,
            y / self.output_size.1.max(1) as f32,
        )
    }
    pub fn unmap_point(&self, point: (f32, f32)) -> (f32, f32) {
        let (x, y) = self.point(
            point.0 * self.output_size.0 as f32,
            point.1 * self.output_size.1 as f32,
            true,
        );
        let source_point = (
            x / self.source_size.0.max(1) as f32,
            y / self.source_size.1.max(1) as f32,
        );
        if let Some((source, dx)) = self.title_relocation {
            if (BoxN {
                x: source.x + dx,
                ..source
            })
            .contains(source_point.0, source_point.1)
            {
                return (source_point.0 - dx, source_point.1);
            }
        }
        source_point
    }
    pub fn map_rect(&self, rect: BoxN) -> Option<BoxN> {
        let source = rect
            .clipped_local(self.source_crop())?
            .global(self.source_crop());
        let source = if let Some((title, dx)) = self.title_relocation {
            if title.contains_center(source) {
                BoxN {
                    x: source.x + dx,
                    ..source
                }
            } else {
                source
            }
        } else {
            source
        };
        self.transform_box(source, false)
    }

    pub fn unmap_rect(&self, rect: BoxN) -> Option<BoxN> {
        if !rect.valid() {
            return None;
        }
        let source = self.transform_box(rect, true)?;
        let source = if let Some((title, dx)) = self.title_relocation {
            if (BoxN {
                x: title.x + dx,
                ..title
            })
            .contains_center(source)
            {
                BoxN {
                    x: source.x - dx,
                    ..source
                }
            } else {
                source
            }
        } else {
            source
        };
        source
            .clipped_local(self.source_crop())
            .map(|r| r.global(self.source_crop()))
    }

    /// Invert an edit of a projected AABB, rather than bounding that AABB again.
    /// Delta inversion keeps translation dimensions exact, including clipped originals.
    pub fn unmap_edit(&self, original: BoxN, edited: BoxN) -> Option<BoxN> {
        if !edited.valid() {
            return None;
        }
        let baseline = self.map_rect(original)?;
        let center = |r: BoxN| {
            self.point(
                (r.x + r.w / 2.) * self.output_size.0 as f32,
                (r.y + r.h / 2.) * self.output_size.1 as f32,
                true,
            )
        };
        let old = center(baseline);
        let new = center(edited);
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        let (sin, cos) = (sin.abs(), cos.abs());
        let dw = (edited.w - baseline.w) * self.output_size.0 as f32 * self.rotated_size.0 as f32
            / self.fitted.2 as f32;
        let dh = (edited.h - baseline.h) * self.output_size.1 as f32 * self.rotated_size.1 as f32
            / self.fitted.3 as f32;
        let determinant = cos * cos - sin * sin;
        if determinant.abs() < 0.001 {
            return None;
        }
        let w = original.w + (cos * dw - sin * dh) / determinant / self.source_size.0 as f32;
        let h = original.h + (cos * dh - sin * dw) / determinant / self.source_size.1 as f32;
        let result = BoxN {
            x: original.x + (new.0 - old.0) / self.source_size.0 as f32 + (original.w - w) / 2.,
            y: original.y + (new.1 - old.1) / self.source_size.1 as f32 + (original.h - h) / 2.,
            w,
            h,
        };
        result.valid().then_some(result)
    }

    pub fn valid(&self) -> bool {
        let (w, h) = self.source_size;
        w > 0
            && h > 0
            && w <= 16000
            && h <= 16000
            && u64::from(w) * u64::from(h) <= crate::ingest::MAX_PIXELS
            && self.crop.2 > 0
            && self.crop.3 > 0
            && u64::from(self.crop.0) + u64::from(self.crop.2) <= u64::from(w)
            && u64::from(self.crop.1) + u64::from(self.crop.3) <= u64::from(h)
            && self.rotation.is_finite()
            && self.rotation.abs() <= 5.
            && self
                .cleared_navigation
                .is_none_or(|nav| nav.valid() && nav.clipped_local(self.source_crop()).is_some())
            && self.title_relocation.is_none_or(|(title, dx)| {
                let crop = self.source_crop();
                title.valid()
                    && dx.is_finite()
                    && title.y >= crop.y
                    && title.y + title.h <= crop.y + crop.h / 3.
                    && title.clipped_local(crop).is_some()
                    && (BoxN {
                        x: title.x + dx,
                        ..title
                    })
                    .valid()
                    && (dx - (crop.x + crop.w * 0.5 - title.x - title.w * 0.5)).abs()
                        <= 1. / self.source_size.0.max(1) as f32
            })
            && crate::model::OutputResolution::ALL
                .iter()
                .any(|r| r.size() == self.output_size)
            && {
                let canonical =
                    Self::new(self.source_size, self.crop, self.rotation, self.output_size);
                canonical.rotated_size == self.rotated_size && canonical.fitted == self.fitted
            }
    }

    fn transform_box(&self, rect: BoxN, inverse: bool) -> Option<BoxN> {
        let from = if inverse {
            self.output_size
        } else {
            self.source_size
        };
        let to = if inverse {
            self.source_size
        } else {
            self.output_size
        };
        let points = [
            (rect.x, rect.y),
            (rect.x + rect.w, rect.y),
            (rect.x, rect.y + rect.h),
            (rect.x + rect.w, rect.y + rect.h),
        ]
        .map(|(x, y)| self.point(x * from.0 as f32, y * from.1 as f32, inverse));
        let x0 = points
            .iter()
            .map(|p| p.0)
            .fold(f32::INFINITY, f32::min)
            .clamp(0., to.0 as f32);
        let y0 = points
            .iter()
            .map(|p| p.1)
            .fold(f32::INFINITY, f32::min)
            .clamp(0., to.1 as f32);
        let x1 = points
            .iter()
            .map(|p| p.0)
            .fold(f32::NEG_INFINITY, f32::max)
            .clamp(0., to.0 as f32);
        let y1 = points
            .iter()
            .map(|p| p.1)
            .fold(f32::NEG_INFINITY, f32::max)
            .clamp(0., to.1 as f32);
        let result = BoxN {
            x: x0 / to.0.max(1) as f32,
            y: y0 / to.1.max(1) as f32,
            w: (x1 - x0) / to.0.max(1) as f32,
            h: (y1 - y0) / to.1.max(1) as f32,
        };
        result.valid().then_some(result)
    }

    pub fn title_end(&self, height: u32) -> u32 {
        if height == 0 {
            return 0;
        }
        [
            self.point(self.crop.0 as f32, (self.crop.1 + height) as f32, false)
                .1,
            self.point(
                (self.crop.0 + self.crop.2) as f32,
                (self.crop.1 + height) as f32,
                false,
            )
            .1,
        ]
        .into_iter()
        .fold(0., f32::max)
        .ceil()
        .clamp(0., self.output_size.1 as f32) as u32
    }

    pub fn comparison(&self, source: &DynamicImage, bg: [u8; 3]) -> RgbImage {
        let (x, y, w, h) = self.crop;
        let cropped = source.crop_imm(x, y, w, h).to_rgb8();
        let rotated = if self.rotation.abs() >= 0.001 {
            crate::pixel_ops::rotate(&cropped, self.rotation, bg)
        } else {
            cropped
        };
        let fitted = crate::pixel_ops::resize_exact(&rotated, (self.fitted.2, self.fitted.3));
        let mut canvas = RgbImage::from_pixel(self.output_size.0, self.output_size.1, Rgb(bg));
        image::imageops::replace(
            &mut canvas,
            &fitted,
            self.fitted.0.into(),
            self.fitted.1.into(),
        );
        canvas
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn centered_title_geometry_roundtrips_and_does_not_move_process_regions() {
        let mut geometry = ImageGeometry::new((1200, 800), (100, 80, 900, 600), 0., (1920, 1080));
        let title = BoxN {
            x: 300. / 1200.,
            y: 100. / 800.,
            w: 300. / 1200.,
            h: 40. / 800.,
        };
        let point = (title.x + title.w * 0.5, title.y + title.h * 0.5);
        let process = BoxN {
            x: 0.3,
            y: 0.5,
            w: 0.1,
            h: 0.1,
        };
        let process_before = geometry.map_rect(process);
        geometry.title_relocation = Some((title, 100. / 1200.));
        assert!(geometry.valid());
        let mapped = geometry.map_point(point);
        assert!((mapped.0 - 0.5).abs() < 1e-5);
        let back = geometry.unmap_point(mapped);
        assert!((back.0 - point.0).abs() < 1e-5 && (back.1 - point.1).abs() < 1e-5);
        let rect = geometry.map_rect(title).unwrap();
        assert!((rect.x + rect.w * 0.5 - 0.5).abs() < 1e-5);
        assert!(geometry.unmap_rect(rect).unwrap().contains_center(title));
        assert_eq!(geometry.map_rect(process), process_before);
        geometry.title_relocation = Some((title, 0.3));
        assert!(!geometry.valid());
    }
    #[test]
    fn crop_rotation_and_letterbox_map_known_points_and_keep_corners() {
        let geometry = ImageGeometry::new((1200, 800), (100, 80, 900, 600), 2., (1920, 1080));
        let (x, y) = geometry.point(550., 380., false);
        assert!((x - (geometry.fitted.0 as f32 + geometry.fitted.2 as f32 / 2.)).abs() < 0.01);
        assert!((y - (geometry.fitted.1 as f32 + geometry.fitted.3 as f32 / 2.)).abs() < 0.01);
        let source = geometry.point(x, y, true);
        assert!((source.0 - 550.).abs() < 0.01 && (source.1 - 380.).abs() < 0.01);
        for (x, y) in [(100., 80.), (1000., 80.), (100., 680.), (1000., 680.)] {
            let (x, y) = geometry.point(x, y, false);
            assert!((0. ..=1920.).contains(&x) && (0. ..=1080.).contains(&y));
        }
        assert!(geometry
            .map_rect(BoxN {
                x: 0.,
                y: 0.,
                w: 0.01,
                h: 0.01
            })
            .is_none());
        let original = BoxN {
            x: 0.3,
            y: 0.3,
            w: 0.1,
            h: 0.1,
        };
        let mapped = geometry.map_rect(original).unwrap();
        assert!(geometry
            .unmap_rect(mapped)
            .unwrap()
            .contains_center(original));
    }
}
