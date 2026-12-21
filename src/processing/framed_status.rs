//! Cleanup of a complete source-proved status frame, rather than a text box.
use super::*;

pub(super) struct Reference {
    bounds: (u32, u32, u32, u32),
    background: [u8; 3],
    external_color: Vec<bool>,
    descenders: Vec<(u32, u32, [u8; 3])>,
}

impl Reference {
    /// Account bytes as eight-byte reference points, preserving the existing
    /// audit budget without storing every cell pixel as (x,y,RGB) twice.
    pub(super) fn storage_points(&self) -> usize {
        self.external_color.len().div_ceil(8) + self.descenders.len() * 2 + 8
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
        self.descenders.retain(|&(x, y, _)| !protected(x, y));
    }

    pub(super) fn is_descender(&self, point: (u32, u32)) -> bool {
        self.descenders
            .binary_search_by_key(&point, |&(x, y, _)| (x, y))
            .is_ok()
    }

    pub(super) fn protect_descenders(&self, mask: &mut image::GrayImage) {
        for &(x, y, _) in &self.descenders {
            mask.put_pixel(x, y, image::Luma([255]));
        }
    }

    pub(super) fn remaining(&self, image: &RgbImage) -> bool {
        let (a, b, c, d) = self.bounds;
        self.descenders
            .iter()
            .any(|&(x, y, expected)| color_dist(image.get_pixel(x, y).0, expected) > 16.)
            || fringes::coherent(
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
        let bounds_and_surface = if crate::numeric::discrete_state_key(text).is_some() {
            crate::ocr::discrete_fields::bright_frame(source, rect).map(|frame| {
                // This component is the light interior, excluding the real
                // frame. Recover its integral edges without an OCR rounding
                // halo, including a short underscore on its final row.
                let (w, h) = source.dimensions();
                let (x, y) = (
                    (frame.x * w as f32).round() as u32,
                    (frame.y * h as f32).round() as u32,
                );
                let (width, height) = (
                    (frame.w * w as f32).round() as u32,
                    (frame.h * h as f32).round() as u32,
                );
                let bounds = (x, y, (x + width).min(w), (y + height).min(h));
                let patch = imageops::crop_imm(source, x, y, bounds.2 - x, bounds.3 - y).to_image();
                (bounds, dominant(&patch))
            })
        } else {
            None
        };
        let (bounds, background) = bounds_and_surface.or_else(|| {
            crate::ocr::canvas_override_frame(source, rect, text).map(|(frame, background)| {
                (
                    frame.to_pixel_rect(source.width(), source.height()),
                    background,
                )
            })
        })?;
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
        let descenders = underscore_descenders(source, rect, text, bounds);
        Some(Self {
            bounds,
            background,
            external_color,
            descenders,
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
        for &(x, y, expected) in &self.descenders {
            if static_points.binary_search(&(x, y)).is_err()
                && !px_protected(
                    x as usize,
                    y as usize,
                    image.width() as usize,
                    image.height() as usize,
                    hard,
                    units,
                )
            {
                image.put_pixel(x, y, Rgb(expected));
            }
        }
    }
}

/// Discrete-state separators can sit on or just below a field rim.
/// A short, detached horizontal source stroke is reconstructed from the same
/// row of the proved frame; long process lines and explicit guards survive.
fn underscore_descenders(
    source: &RgbImage,
    rect: BoxN,
    text: &str,
    (left, _, right, bottom): (u32, u32, u32, u32),
) -> Vec<(u32, u32, [u8; 3])> {
    if !matches!(
        crate::numeric::discrete_state_key(text).as_deref(),
        Some("NRUN" | "NAVAILABLE" | "ESTOP" | "SELA" | "SELB" | "SELC" | "NACK" | "NSEL")
    ) {
        return Vec::new();
    }
    let (w, h) = source.dimensions();
    let (a, b, c, d) = rect.to_pixel_rect(w, h);
    let glyph = (d - b).max(4);
    let (a, b, c, d) = (
        a.max(left),
        bottom.saturating_sub(2),
        c.min(right),
        (bottom + glyph / 4 + 2).min(h),
    );
    let (sw, sh) = (
        (c.saturating_sub(a)) as usize,
        (d.saturating_sub(b)) as usize,
    );
    if sw == 0 || sh == 0 || sw * sh > 65_536 {
        return Vec::new();
    }
    let dark = |x: usize, y: usize| {
        let p = source.get_pixel(a + x as u32, b + y as u32).0;
        px_sat(p) <= 18 && luma(p) <= 80
    };
    let mut seen = vec![false; sw * sh];
    let mut fill = crate::cv::components::FloodFill::default();
    let mut result = Vec::new();
    for y in 0..sh {
        for x in 0..sw {
            if seen[y * sw + x] || !dark(x, y) {
                continue;
            }
            let cc = fill.take((sw, sh), (x, y), &mut seen, 1, |x, y, _, _| dark(x, y));
            let (l, _, r, bot) = cc.bounds;
            let width = r - l + 1;
            let height = bot - cc.bounds.1 + 1;
            if l == 0
                || r + 1 == sw
                || bot + 1 == sh
                || width < height * 2
                || width > glyph as usize
                || height > (glyph as usize / 5).max(2)
                || cc.points.len() < 3
            {
                continue;
            }
            let mut row_colors = std::collections::HashMap::new();
            for (x, y) in cc.points {
                let (x, y) = (a + x as u32, b + y as u32);
                let expected = *row_colors.entry(y).or_insert_with(|| {
                    let samples: Vec<_> = (left..right)
                        .filter(|&xx| xx < a + l as u32 || xx > a + r as u32)
                        .map(|xx| source.get_pixel(xx, y).0)
                        .filter(|p| px_sat(*p) <= 18)
                        .collect();
                    (samples.len() >= 8).then(|| median_rgb_of(&samples, [192; 3]))
                });
                if let Some(expected) = expected {
                    if color_dist(source.get_pixel(x, y).0, expected) > 16. {
                        result.push((x, y, expected));
                    }
                }
            }
        }
    }
    result.sort_unstable_by_key(|&(x, y, _)| (x, y));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_confirmed_discrete_field_clears_its_low_underscore_and_keeps_the_complete_frame() {
        let mut source = RgbImage::from_pixel(600, 260, Rgb([192; 3]));
        for y in 110..161 {
            for x in 80..460 {
                source.put_pixel(
                    x,
                    y,
                    Rgb([if x == 80 || x == 459 || y == 110 || y == 160 {
                        128
                    } else {
                        221
                    }; 3]),
                );
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(&mut source, Rgb([0; 3]), 230, 125, 24., &font, "N_RUN");
        for y in 157..164 {
            for x in 250..266 {
                source.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        for x in 150..400 {
            source.put_pixel(x, 166, Rgb([0; 3]));
        }
        let rect = BoxN {
            x: 225. / 600.,
            y: 120. / 260.,
            w: 105. / 600.,
            h: 35. / 260.,
        };
        let reference = Reference::capture(&source, rect, "N_RUN").unwrap();
        let mut after = source.clone();
        reference.erase(&mut after, &[], &[], &[]);
        assert!(!reference.remaining(&after));
        let selection = Reference::capture(&source, rect, "SEL_B").unwrap();
        let mut selected = source.clone();
        selection.erase(&mut selected, &[], &[], &[]);
        assert_eq!(
            selected, after,
            "Selection separators obey the same field and pipe limits"
        );
        for y in 0..260 {
            for x in 0..600 {
                if (81..459).contains(&x) && (111..160).contains(&y) {
                    assert_eq!(after.get_pixel(x, y).0, [221; 3]);
                } else if (250..266).contains(&x) && (160..164).contains(&y) {
                    assert_eq!(
                        after.get_pixel(x, y).0,
                        [if y == 160 { 128 } else { 192 }; 3],
                        "Reconstructed rim/descender {x},{y}"
                    );
                } else {
                    assert_eq!(
                        after.get_pixel(x, y),
                        source.get_pixel(x, y),
                        "Frame or neighbor at {x},{y}"
                    );
                }
            }
        }
        let mut page = Page::new(
            0,
            "status descender".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            text: "N_RUN".into(),
            rect,
            kind: Kind::Status,
            confidence: Some(0.99),
            manual: false,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        });
        let report =
            super::super::validation::Audit::capture(&source, &page, &Settings::default(), 0)
                .finish(&after);
        assert_eq!(report.remaining_status, 0);
        assert_eq!(
            report.damaged_edges, 0,
            "The source-proved separator is not a structural edge"
        );
        let frame = super::super::render_final(
            &DynamicImage::ImageRgb8(source.clone()),
            &page,
            &Settings {
                trim_system_chrome: false,
                deskew: false,
                ..Default::default()
            },
        );
        assert!(frame.qa.passed, "{:?}", frame.qa.reasons);
        let protected = BoxN {
            x: 250. / 600.,
            y: 160. / 260.,
            w: 16. / 600.,
            h: 4. / 260.,
        };
        let mut kept = source.clone();
        reference.erase(&mut kept, &[protected], &[], &[]);
        for y in 160..164 {
            for x in 250..266 {
                assert_eq!(kept.get_pixel(x, y), source.get_pixel(x, y));
            }
        }
        for y in 161..164 {
            for x in 250..266 {
                after.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        assert!(
            reference.remaining(&after),
            "A restored underscore must block the field's QA"
        );
        let report =
            super::super::validation::Audit::capture(&source, &page, &Settings::default(), 0)
                .finish(&after);
        assert!(
            report.remaining_status > 0,
            "A separator restored outside the field must block export"
        );
        assert!(Reference::capture(
            &RgbImage::from_pixel(600, 260, Rgb([221; 3])),
            rect,
            "N_RUN"
        )
        .is_none());
    }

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
