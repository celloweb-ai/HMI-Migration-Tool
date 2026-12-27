//! Invalid red readout markers may contain no OCR text. Source field geometry
//! and an adjacent instrument tag authorize removing their colored pixels only.
use super::*;

#[derive(Default)]
pub(super) struct Plan {
    groups: Vec<Marker>,
    pub limited: bool,
}
struct Marker {
    rect: BoxN,
    points: Vec<(u32, u32, [u8; 3])>,
}
impl Plan {
    pub fn capture(image: &RgbImage, page: &Page) -> Self {
        let mut result = Self::default();
        if !image.pixels().any(|p| crate::cv::is_red(p.0)) {
            return result;
        }
        let (w, h) = image.dimensions();
        let protected: Vec<_> = page
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Unit || region_is_hard_protected(r, &Settings::default()))
            .filter_map(|r| r.rect.clipped_local(page.crop))
            .collect();
        let anchors: Vec<_> = page
            .regions
            .iter()
            .filter(|r| {
                r.kind == Kind::Tag
                    && r.confidence.unwrap_or(0.) >= 0.85
                    && (crate::ocr::is_measurement_tag(&r.text)
                        || crate::ocr::is_digital_state_tag(&r.text))
            })
            .filter_map(|r| r.rect.clipped_local(page.crop))
            .collect();
        let mut frames = crate::ocr::detect_indicator_pill_boxes(image);
        // Small native fields may be below the global detector's viewport-size
        // floor. A horizontal red seed below a real instrument tag can prove its
        // local light field without weakening the global detector or using OCR
        // coordinates as permission to erase unrelated process geometry.
        for anchor in anchors.iter().take(256) {
            let (a, _, c, b) = anchor.to_pixel_rect(w, h);
            let glyph = (anchor.h * h as f32).round().max(8.) as u32;
            let (left, right, bottom) = (
                a.saturating_sub(glyph * 2),
                (c + glyph * 2).min(w),
                (b + glyph * 3).min(h),
            );
            let mut seed: Option<(u32, u32, u32, u32)> = None;
            for y in b..bottom {
                let xs: Vec<_> = (left..right)
                    .filter(|&x| crate::cv::is_red(image.get_pixel(x, y).0))
                    .collect();
                if xs.len() >= 8 && xs.last().unwrap() - xs[0] >= glyph {
                    let (l, t, r, d) = seed.unwrap_or((xs[0], y, *xs.last().unwrap() + 1, y + 1));
                    seed = Some((
                        l.min(xs[0]),
                        t,
                        r.max(*xs.last().unwrap() + 1),
                        (y + 1).max(d),
                    ));
                }
            }
            let Some((left, top, right, bottom)) = seed else {
                continue;
            };
            if bottom - top > glyph / 3 {
                continue;
            }
            let cy = (top + bottom) / 2;
            let seed = BoxN {
                x: left as f32 / w as f32,
                y: cy.saturating_sub(glyph / 2) as f32 / h as f32,
                w: (right - left) as f32 / w as f32,
                h: glyph as f32 / h as f32,
            };
            if let Some(frame) = crate::ocr::discrete_fields::bright_frame(image, seed) {
                let (a, b, c, d) = frame.to_pixel_rect(w, h);
                let frame = (
                    a.saturating_sub(1) as usize,
                    b.saturating_sub(1) as usize,
                    (c + 1).min(w) as usize,
                    (d + 1).min(h) as usize,
                );
                if !frames.contains(&frame) {
                    frames.push(frame);
                }
            }
        }
        result.limited = frames.len() > 128;
        let mut total = 0;
        for (a, b, c, d) in frames.into_iter().take(128) {
            let (fw, fh) = (c - a, d - b);
            if fw < fh * 2 || fw > fh * 20 {
                continue;
            }
            let rect = BoxN {
                x: a as f32 / w as f32,
                y: b as f32 / h as f32,
                w: fw as f32 / w as f32,
                h: fh as f32 / h as f32,
            };
            if !anchors.iter().any(|t| {
                t.y + t.h <= rect.y + rect.h * 0.2
                    && rect.y - t.y - t.h <= t.h * 3.
                    && (t.x + t.w * 0.5 - rect.x - rect.w * 0.5).abs() <= rect.w * 0.6
                    && rect.h <= t.h * 3.
            }) {
                continue;
            }
            let mut red = Vec::new();
            for y in b + 2..d.saturating_sub(2) {
                for x in a + 2..c.saturating_sub(2) {
                    if crate::cv::is_red(image.get_pixel(x as u32, y as u32).0) {
                        red.push((x, y));
                    }
                }
            }
            if red.len() < 12 {
                continue;
            }
            let (left, right, top, bottom) = (
                red.iter().map(|p| p.0).min().unwrap(),
                red.iter().map(|p| p.0).max().unwrap(),
                red.iter().map(|p| p.1).min().unwrap(),
                red.iter().map(|p| p.1).max().unwrap(),
            );
            if (right - left) * 4 < fh * 5
                || bottom - top + 1 > fh / 3
                || top < b + fh / 4
                || bottom >= d - fh / 5
            {
                continue;
            }
            let surface: Vec<_> = (b + 3..d - 3)
                .flat_map(|y| [a + 3, c - 4].map(move |x| (x, y)))
                .map(|(x, y)| image.get_pixel(x as u32, y as u32).0)
                .filter(|p| px_sat(*p) <= 14 && luma(*p) >= 180)
                .collect();
            if surface.len() < 8 {
                continue;
            }
            let background = median_rgb_of(&surface, [221; 3]);
            let mut points = Vec::new();
            let fringe = (fh / 8).clamp(2, 12);
            for y in top.saturating_sub(fringe).max(b + 2)..=(bottom + fringe).min(d - 3) {
                for x in left.saturating_sub(fringe).max(a + 2)..=(right + fringe).min(c - 3) {
                    let p = image.get_pixel(x as u32, y as u32).0;
                    if p[0] > p[1].saturating_add(4)
                        && p[0] > p[2].saturating_add(4)
                        && !protected.iter().any(|r| {
                            r.contains((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32)
                        })
                    {
                        points.push((x as u32, y as u32, background));
                    }
                }
            }
            if total + points.len() <= 65_536 {
                total += points.len();
                if !points.is_empty() {
                    result.groups.push(Marker {
                        rect: rect.global(page.crop),
                        points,
                    });
                }
            } else {
                result.limited = true;
            }
        }
        result
    }
    pub fn erase(&self, image: &mut RgbImage) {
        for marker in &self.groups {
            for &(x, y, bg) in &marker.points {
                image.put_pixel(x, y, Rgb(bg));
            }
        }
    }
    pub fn point_count(&self) -> usize {
        self.groups.iter().map(|marker| marker.points.len()).sum()
    }
    pub fn remaining(&self, image: &RgbImage) -> Vec<(BoxN, usize)> {
        self.groups
            .iter()
            .filter_map(|marker| {
                let count = marker
                    .points
                    .iter()
                    .filter(|&&(x, y, bg)| color_dist(image.get_pixel(x, y).0, bg) >= 12.)
                    .count();
                (count >= 3 && count * 100 >= marker.points.len() * 12)
                    .then_some((marker.rect, count))
            })
            .collect()
    }
}

#[cfg(test)]
pub(super) fn erase(image: &mut RgbImage, page: &Page) {
    Plan::capture(image, page).erase(image);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_field_markers_clear_without_touching_units_free_color_or_user_protection() {
        let mut source = RgbImage::from_pixel(800, 400, Rgb([192; 3]));
        for y in 150..202 {
            for x in 180..500 {
                source.put_pixel(
                    x,
                    y,
                    Rgb([if y == 150 || y == 201 || x == 180 || x == 499 {
                        150
                    } else {
                        221
                    }; 3]),
                );
            }
        }
        for y in 175..178 {
            for x in 244..436 {
                source.put_pixel(x, y, Rgb([228, 178, 178]));
            }
            for x in 250..430 {
                source.put_pixel(x, y, Rgb([255, 45, 45]));
            }
        }
        for x in 20..100 {
            source.put_pixel(x, 300, Rgb([255, 45, 45]));
        }
        let mut p = Page::new(
            0,
            "invalid field".into(),
            crate::model::Source::Image("unused".into()),
        );
        let anchor = crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Tag,
            text: "TI-1001-18".into(),
            rect: BoxN {
                x: 260. / 800.,
                y: 115. / 400.,
                w: 160. / 800.,
                h: 25. / 400.,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
            removal_requested: false,
            review_choice: None,
        };
        // Invalid placeholders also appear in digital status fields. The
        // instrument class only schedules the same four-sided field proof;
        // it never supplies a mask, a state name or an assumed value.
        for name in ["XY-1001A-99", "XA-1001-99", "XS-1001-99"] {
            let mut digital = p.clone();
            digital.regions.push(crate::model::Region {
                text: name.into(),
                ..anchor.clone()
            });
            let mut result = source.clone();
            let proof = Plan::capture(&source, &digital);
            assert!(proof.point_count() > 0, "{name}");
            proof.erase(&mut result);
            assert_eq!(result.get_pixel(300, 176).0, [221; 3]);
            for (x, y, pixel) in source.enumerate_pixels() {
                if !(244..436).contains(&x) || !(175..178).contains(&y) {
                    assert_eq!(result.get_pixel(x, y), pixel, "{name}");
                }
            }
            digital.regions[0].confidence = Some(0.6);
            assert_eq!(Plan::capture(&source, &digital).point_count(), 0);
        }
        p.regions.push(anchor.clone());
        let mut clean = source.clone();
        let reference = Plan::capture(&source, &p);
        assert!(!reference.remaining(&source).is_empty());
        reference.erase(&mut clean);
        assert!(reference.remaining(&clean).is_empty());
        let mut gray_residue = clean.clone();
        for y in 175..178 {
            for x in 250..430 {
                gray_residue.put_pixel(x, y, Rgb([140; 3]));
            }
        }
        assert!(
            !reference.remaining(&gray_residue).is_empty(),
            "Palette conversion cannot hide a retained invalid marker"
        );
        assert_eq!(clean.get_pixel(300, 176).0, [221; 3]);
        for (x, y, pixel) in source.enumerate_pixels() {
            if !(244..436).contains(&x) || !(175..178).contains(&y) {
                assert_eq!(clean.get_pixel(x, y), pixel);
            }
        }
        let mut protected = source.clone();
        p.regions.push(crate::model::Region {
            kind: Kind::Protect,
            manual: true,
            rect: BoxN {
                x: 240. / 800.,
                y: 170. / 400.,
                w: 200. / 800.,
                h: 15. / 400.,
            },
            ..anchor.clone()
        });
        erase(&mut protected, &p);
        assert_eq!(protected, source);
        p.regions.clear();
        let mut no_tag = source.clone();
        erase(&mut no_tag, &p);
        assert_eq!(no_tag, source);
        p.regions.push(crate::model::Region {
            text: "PBE-1001A".into(),
            ..anchor
        });
        assert_eq!(
            Plan::capture(&source, &p).point_count(),
            0,
            "Equipment identifiers cannot authorize field-marker erasure"
        );
    }
}
