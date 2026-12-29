//! Cleanup of a complete source-proved status frame, rather than a text box.
use super::*;
mod dashed_timer;

/// These spellings are values only in an independently located readout.
/// Keep them out of the global vocabulary for captions and alarm legends.
pub(super) fn condition(text: &str) -> bool {
    [
        "HEALTHY", "HEALTY", "INACTVE", "ICSS", "N RELSD", "N_RELSD", "N PERM", "N_PERM",
    ]
    .iter()
    .any(|word| text.trim().eq_ignore_ascii_case(word))
        || limit_switch(text).is_some()
}

pub(super) fn controller_mode(text: &str) -> bool {
    matches!(text.trim(), "MAN" | "AUTO")
}

/// A negative position indication belongs to its corresponding limit switch.
/// OCR may turn the printed underscore into a space.
pub(super) fn limit_switch(text: &str) -> Option<&'static str> {
    match text.trim() {
        "N_CLOSE" | "N CLOSE" => Some("ZIC-"),
        "N_OPEN" | "N OPEN" => Some("ZIO-"),
        _ => None,
    }
}

pub(super) struct Reference {
    bounds: (u32, u32, u32, u32),
    background: [u8; 3],
    external_color: Vec<bool>,
    descenders: Vec<(u32, u32, [u8; 3])>,
}

// The border classifier may see a colored subpixel of a letter as a tiny
// border and sample adjacent black ink for restoration. Give the proved
// status frame sole ownership there. Reference::erase still checks source
// contours, hard protections and units. Exterior color stays with borders.
pub(super) fn reserve_text(
    borders: &mut crate::experion_theme::BorderReference,
    frames: &[Option<Reference>],
    page: &Page,
    (w, h): (u32, u32),
) {
    let fields = frames
        .iter()
        .zip(&page.regions)
        .filter_map(|(frame, r)| {
            let frame = frame.as_ref()?;
            let rect = if r.text == "BAD" {
                frame.bounds
            } else {
                if !condition(&r.text) {
                    crate::numeric::discrete_state_key(&r.text)?;
                }
                r.rect.clipped_local(page.crop)?.to_pixel_rect(w, h)
            };
            Some((frame, rect))
        })
        .collect::<Vec<_>>();
    if fields.is_empty() {
        return;
    }
    borders.exclude(|x, y| {
        fields.iter().any(|&(frame, (a, b, c, d))| {
            let (l, t, r, u) = frame.bounds;
            x >= a
                && x < c
                && y >= b
                && y < d
                && x >= l
                && x < r
                && y >= t
                && y < u
                && !frame.external_color[((y - t) * (r - l) + x - l) as usize]
        })
    });
}

// Signal drawn through the middle of a timer. A clear continuation on
// both sides of the glyphs must identify every interrupted column. Audit
// the reconstructed stroke independently of the erased timer surface.
fn crossed_timer(src: &RgbImage, rect: BoxN, text: &str) -> Option<Reference> {
    if text.len() == 5 {
        return dashed_timer::capture(src, rect, text);
    }
    if text.len() != 8
        || text.split(':').count() != 3
        || !text
            .split(':')
            .all(|p| p.len() == 2 && p.bytes().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let (x, y, r, b) = rect.to_pixel_rect(src.width(), src.height());
    let (w, h) = (r - x, b - y);
    if !(24..=80).contains(&h) || !(3 * h..=6 * h).contains(&w) {
        return None;
    }
    let mut strokes = vec![];
    let mut skip = vec![false; (w * h) as usize];
    let mut flat = 0;
    let mut count = 0;
    let mut prev = None;
    for i in x..r {
        let line = |j| src.get_pixel(i, j).0 == [95; 3];
        let ink = |j| src.get_pixel(i, j).0.into_iter().all(|c| c <= 95);
        if (y..b).any(|j| px_sat(src.get_pixel(i, j).0) > 0) {
            return None;
        }
        flat += (y..b)
            .filter(|&j| src.get_pixel(i, j).0 == [192; 3])
            .count();
        let Some(t) = (y..y + h / 4).find(|&j| line(j)) else {
            continue;
        };
        let Some(d) = (b - h / 4..b).rev().find(|&j| line(j)) else {
            continue;
        };
        if !(t..=d).all(ink) || !(t..t + h / 10).all(line) || !(d + 1 - h / 10..=d).all(line) {
            return None;
        }
        if prev.is_some_and(|p| i != p + 1) {
            return None;
        }
        prev = Some(i);
        count += 1;
        for j in t..=d {
            skip[((j - y) * w + i - x) as usize] = true;
            strokes.push((i, j, [95; 3]));
        }
    }
    if !(2..=h / 6).contains(&count) || flat * 2 < (w * h) as usize {
        return None;
    }
    Some(Reference {
        bounds: (x, y, r, b),
        background: [192; 3],
        external_color: skip,
        descenders: strokes,
    })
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
        if let Some(frame) = (text == "BAD")
            .then(|| crate::ocr::discrete_fields::failed_readout(source, rect))
            .flatten()
        {
            let (w, h) = source.dimensions();
            let (l, t) = (
                (frame.x * w as f32).round() as u32,
                (frame.y * h as f32).round() as u32,
            );
            let (fw, fh) = (
                (frame.w * w as f32).round() as u32,
                (frame.h * h as f32).round() as u32,
            );
            return Some(Self {
                bounds: (l, t, l + fw, t + fh),
                background: source.get_pixel(l, t).0,
                external_color: vec![false; (fw * fh) as usize],
                descenders: Vec::new(),
            });
        }
        if text == "NORMAL" {
            if let Some(bounds @ (l, t, u, d)) =
                crate::ocr::inverse_fields::normal_cell(source, rect)
            {
                return Some(Self {
                    bounds,
                    background: [0; 3],
                    external_color: vec![false; ((u - l) * (d - t)) as usize],
                    descenders: vec![],
                });
            }
        }
        if let Some(timer) = crossed_timer(source, rect, text) {
            return Some(timer);
        }
        // Existing full-frame targets include their thin outline. A separately
        // proved inner target may erase only the interior next to a signal.
        if matches!(text, "MSUO" | "ASUO")
            && crate::ocr::canvas_override_frame(source, rect, text).is_none()
        {
            if let Some((bounds, fill)) = crate::ocr::badge_interior(source, rect) {
                let (l, t, r, b) = bounds;
                let (x, y, u, d) = rect.to_pixel_rect(source.width(), source.height());
                if [x.abs_diff(l), y.abs_diff(t), u.abs_diff(r), d.abs_diff(b)]
                    .into_iter()
                    .all(|v| v <= 2)
                {
                    let mut external_color = Vec::with_capacity(((r - l) * (b - t)) as usize);
                    let mut descenders = vec![];
                    for j in t..b {
                        for i in l..r {
                            let p = source.get_pixel(i, j).0;
                            let signal = fill == 192 && p[0] < 150;
                            external_color.push(signal);
                            if signal {
                                descenders.push((i, j, p));
                            }
                        }
                    }
                    descenders.sort_unstable();
                    return Some(Self {
                        bounds,
                        background: [192; 3],
                        external_color,
                        descenders,
                    });
                }
            }
        }
        let bounds_and_surface = if crate::numeric::discrete_state_key(text).is_some()
            || condition(text)
            || matches!(text.trim().to_ascii_uppercase().as_str(), "NONE" | "ALL")
        {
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
    fn border_restoration_cannot_repaint_antialias_ink_inside_a_confirmed_status() {
        let mut source = RgbImage::from_pixel(640, 260, Rgb([192; 3]));
        for y in 100..154 {
            for x in 80..440 {
                source.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        // A colored signal crosses the cell edge. The subpixel strokes
        // within the text are isolated from this signal.
        for x in 58..270 {
            source.put_pixel(x, 120, Rgb([0, 191, 191]));
        }
        for x in [222, 241, 262] {
            for y in 126..138 {
                source.put_pixel(x, y, Rgb([0, 45, 122]));
            }
        }
        let rect = BoxN {
            x: 210. / 640.,
            y: 106. / 260.,
            w: 200. / 640.,
            h: 41. / 260.,
        };
        let mut page = Page::new(
            0,
            "status and border".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            rect,
            kind: Kind::Status,
            text: "MANUAL".into(),
            remove: true,
            independently_confirmed: true,
            manual: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            review_choice: None,
            removal_requested: true,
        });
        let frames = [Some(
            Reference::capture(&source, rect, "MANUAL").expect("closed frame"),
        )];
        let frame = frames[0].as_ref().unwrap();
        let mut replacements = vec![(260, 120, [192; 3]), (50, 125, [150; 3])];
        for x in [222, 241, 262] {
            for y in 126..138 {
                replacements.push((x, y, [45; 3]));
            }
        }
        let mut borders = crate::experion_theme::BorderReference::test_replacements(replacements);
        reserve_text(&mut borders, &frames, &page, source.dimensions());
        assert_eq!(
            borders.coordinates().collect::<Vec<_>>(),
            vec![(260, 120), (50, 125)]
        );
        let mut cleaned = source.clone();
        frame.erase(&mut cleaned, &[], &[], &[]);
        borders.apply(&mut cleaned, &page);
        assert!(!frame.remaining(&cleaned));
        assert_eq!(cleaned.get_pixel(260, 120).0, [192; 3]);
        assert_eq!(cleaned.get_pixel(50, 125).0, [150; 3]);
        for y in 126..138 {
            cleaned.put_pixel(222, y, Rgb([45; 3]));
        }
        assert!(
            frame.remaining(&cleaned),
            "Restored status ink must still fail QA"
        );
        let mut guarded = source.clone();
        let unit = BoxN {
            x: 240. / 640.,
            y: 125. / 260.,
            w: 3. / 640.,
            h: 16. / 260.,
        };
        frame.erase(&mut guarded, &[], &[unit], &[(262, 130)]);
        borders.apply(&mut guarded, &page);
        assert_eq!(guarded.get_pixel(241, 130), source.get_pixel(241, 130));
        assert_eq!(guarded.get_pixel(262, 130), source.get_pixel(262, 130));
        assert_eq!(guarded.get_pixel(222, 130).0, [221; 3]);
    }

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

#[cfg(test)]
mod timer_tests {
    use super::*;
    #[test]
    fn bad_and_failed_readout_need_separate_dashes_intact_edges_and_clear_paper() {
        let mut image = RgbImage::from_pixel(640, 320, Rgb([192; 3]));
        let bbox = |x: f32, y: f32, w: f32, h: f32| BoxN {
            x: x / 640.,
            y: y / 320.,
            w: w / 640.,
            h: h / 320.,
        };
        let bad = bbox(384., 132., 110., 40.);
        let tag = bbox(304., 67., 192., 39.);
        for x in 96..504 {
            for y in 118..184 {
                let tone = if (100..500).contains(&x) && (121..181).contains(&y) {
                    221
                } else {
                    150
                };
                image.put_pixel(x, y, Rgb([tone; 3]));
            }
        }
        for x in [390, 425, 460] {
            for i in x..x + 24 {
                for y in 137..167 {
                    image.put_pixel(i, y, Rgb([0; 3]));
                }
            }
        }
        for x in [180, 212, 244, 276] {
            for i in x..x + 32 {
                for y in 157..160 {
                    let p = if i < x + 4 {
                        [228, 122, 45]
                    } else if i >= x + 28 {
                        [255, 86, 157]
                    } else {
                        [255, 0, 0]
                    };
                    image.put_pixel(i, y, Rgb(p));
                }
            }
        }
        let proven = |im: &RgbImage| crate::ocr::proven_bad_field(im, bad, std::iter::once(tag));
        assert!(proven(&image).is_some());
        assert!(crate::ocr::proven_bad_field(&image, bad, std::iter::empty()).is_none());
        let proof = Reference::capture(&image, bad, "BAD").unwrap();
        assert!(proof.remaining(&image));
        let mut after = image.clone();
        proof.erase(&mut after, &[], &[], &[]);
        assert!(!proof.remaining(&after));
        for (x, y, p) in image.enumerate_pixels() {
            if (100..500).contains(&x) && (121..181).contains(&y) {
                assert_eq!(after.get_pixel(x, y).0, [221; 3]);
            } else {
                assert_eq!(after.get_pixel(x, y), p);
            }
        }
        let mut guarded = image.clone();
        proof.erase(
            &mut guarded,
            &[bbox(390., 134., 25., 35.)],
            &[bbox(210., 152., 32., 12.)],
            &[(269, 158)],
        );
        for (x, y) in [(400, 150), (222, 158), (269, 158)] {
            assert_eq!(guarded.get_pixel(x, y), image.get_pixel(x, y));
        }
        for variant in 0..5 {
            let mut changed = image.clone();
            match variant {
                0 => {
                    for x in 180..308 {
                        changed.put_pixel(x, 158, Rgb([255, 0, 0]));
                    }
                }
                1 => {
                    for y in 96..210 {
                        changed.put_pixel(162, y, Rgb([95; 3]));
                    }
                }
                2 => changed.put_pixel(206, 120, Rgb([192; 3])),
                3 => {
                    for x in 182..335 {
                        changed.put_pixel(x, 142, Rgb([90; 3]));
                    }
                }
                _ => {
                    for y in 153..165 {
                        for x in 180..308 {
                            changed.put_pixel(x, y, Rgb([255, 0, 0]));
                        }
                    }
                }
            }
            assert!(proven(&changed).is_none(), "variant {variant}");
            assert!(
                Reference::capture(&changed, bad, "BAD").is_none(),
                "variant {variant}"
            );
        }
    }
    #[test]
    fn crossing_requires_continuation_and_rejects_text_over_the_wire() {
        let mut im = RgbImage::from_pixel(256, 128, Rgb([192; 3]));
        let area = BoxN {
            x: 0.25,
            y: 0.375,
            w: 0.5,
            h: 0.25,
        };
        for x in 64..192 {
            for y in 60..68 {
                im.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        for x in 100..104 {
            for y in (30..60).chain(68..96) {
                im.put_pixel(x, y, Rgb([95; 3]));
            }
        }
        assert!(crossed_timer(&im, area, "04:00").is_none());
        let proof = crossed_timer(&im, area, "04:00:00").unwrap();
        assert!(proof.remaining(&im));
        let mut after = im.clone();
        proof.erase(&mut after, &[], &[], &[]);
        assert!(!proof.remaining(&after));
        for y in 30..96 {
            assert_eq!(after.get_pixel(100, y).0, [95; 3]);
        }
        after.put_pixel(100, 65, Rgb([0; 3]));
        assert!(proof.remaining(&after));
        for x in 100..104 {
            for y in 68..96 {
                im.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        assert!(crossed_timer(&im, area, "04:00:00").is_none());
    }
}
