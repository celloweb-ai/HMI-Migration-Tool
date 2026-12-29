//! A number may be missing from OCR altogether, or its box may include the
//! light rim around an inverted field. Locate the dark plate independently of
//! the value using an adjacent unit. This reference never authorizes painting.
use super::*;
mod recessed;

#[derive(Default)]
pub(super) struct Reference {
    plates: Vec<Plate>,
    pub points: usize,
    pub limited: bool,
}
struct Plate {
    bounds: (u32, u32, u32, u32),
    ink: Vec<(u32, u32)>,
    sample: (u32, u32),
    sealed: bool,
    light_face: bool,
    // Sealed fields are checked pixel for pixel. Keep the exact horizontal
    // runs of the source ink for overlap queries, rather than one entry
    // per digit pixel. Unsealed fields still need their individual samples.
    runs: Vec<(u32, u32, u32)>,
}

fn plate(image: &RgbImage, unit: BoxN) -> Option<Plate> {
    let (w, h) = image.dimensions();
    let (a, b, _, d) = unit.to_pixel_rect(w, h);
    let glyph = d - b;
    if !(8..=128).contains(&glyph) {
        return None;
    }
    let dark = |x, y| {
        let p = image.get_pixel(x, y).0;
        px_sat(p) <= 16 && luma(p) <= 60
    };
    let mid = (b + d) / 2;
    // The unused leading part of a right-aligned reading supplies both
    // vertical limits. A digit stroke alone cannot establish the surface.
    for distance in [2 * glyph, 3 * glyph, 3 * glyph / 2] {
        let Some(seed) = a.checked_sub(distance) else {
            continue;
        };
        if !dark(seed, mid) {
            continue;
        }
        let mut top = mid;
        let mut bottom = mid + 1;
        while top > mid.saturating_sub(glyph * 2) && dark(seed, top - 1) {
            top -= 1;
        }
        while bottom < h.min(mid + glyph * 2) && dark(seed, bottom) {
            bottom += 1;
        }
        let height = bottom - top;
        if top == 0 || bottom == h || height < 8 || height * 2 < glyph || height > glyph * 2 {
            continue;
        }
        let rim =
            |x| dark(x, top) && dark(x, top + 1) && dark(x, bottom - 1) && dark(x, bottom - 2);
        let mut left = seed;
        let mut right = seed;
        while left > a.saturating_sub(10 * glyph) && rim(left - 1) {
            left -= 1;
        }
        while right < w.min(a + glyph) && rim(right) {
            right += 1;
        }
        let width = right - left;
        if left == 0
            || right == w
            || left == a.saturating_sub(10 * glyph)
            || right == a + glyph
            || right.abs_diff(a) > glyph / 2
            || width < height * 2
            || width > height * 9
            || width * height > 65536
            || seed - left < height / 4
        {
            continue;
        }
        let background = image.get_pixel(seed, mid).0;
        let mut ink = Vec::new();
        let mut flat = 0;
        for y in top..bottom {
            for x in left..right {
                let pixel = image.get_pixel(x, y).0;
                if color_dist(pixel, background) <= 8. {
                    flat += 1;
                } else if luma(pixel) >= luma(background) + 24 && px_sat(pixel) <= 24 {
                    ink.push((x, y));
                }
            }
        }
        if flat * 10 < width * height * 7
            || !fringes::coherent(ink.iter().copied(), (height / 5).max(3) as usize)
        {
            continue;
        }
        return Some(Plate {
            bounds: (left, top, right, bottom),
            ink,
            sample: (seed, mid),
            sealed: false,
            light_face: false,
            runs: vec![],
        });
    }
    None
}

// Some centered timers have no unit adjoining the black plate, while other
// numerical boxes extend into its light surround. Establish both rails from
// source pixels, independently of the result of the eraser.
fn number_plate(src: &RgbImage, rect: BoxN) -> Option<Plate> {
    let (x, y, r, b) = rect.to_pixel_rect(src.width(), src.height());
    let glyph = b - y;
    let (l, t, u, d) = crate::ocr::inverse_fields::sealed_bounds(src, rect)?;
    if d - t > glyph * 4 / 3 {
        return None;
    }
    let mut ink = vec![];
    for yy in t..d {
        for xx in l..u {
            let p = src.get_pixel(xx, yy).0;
            if px_sat(p) > 15 {
                return None;
            }
            if luma(p) > 12 {
                if xx + glyph / 8 < x
                    || xx >= r + glyph / 8
                    || yy + glyph / 8 < y
                    || yy >= b + glyph / 8
                {
                    return None;
                }
                ink.push((xx, yy));
            }
        }
    }
    let area = ((u - l) * (d - t)) as usize;
    if ink.len() * 30 < area
        || ink.len() * 5 > area * 2
        || !fringes::coherent(ink.iter().copied(), (glyph / 5) as usize)
    {
        return None;
    }
    Some(Plate {
        bounds: (l, t, u, d),
        ink,
        sample: (l, t),
        sealed: true,
        light_face: false,
        runs: vec![],
    })
}

// Limit any finishing pass to verified, isolated numeric cells. Do not use
// the presence of an adjacent unit as a removal request. In particular a
// bright legend on a dark background never qualifies on its own.
pub(super) fn finish_numbers(
    src: &RgbImage,
    dst: &mut RgbImage,
    mask: &image::GrayImage,
    page: &Page,
    settings: &Settings,
) {
    if !settings.remove_values || src.dimensions() != dst.dimensions() {
        return;
    }
    let (w, h) = src.dimensions();
    let guards: Vec<_> = page
        .regions
        .iter()
        .filter(|r| {
            r.manual
                || matches!(
                    r.kind,
                    Kind::Protect | Kind::Unit | Kind::Label | Kind::Tag | Kind::Interlock
                )
                || !region_is_removable(r, page, settings)
        })
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .map(|r| r.to_pixel_rect(w, h))
        .collect();
    for r in page
        .regions
        .iter()
        .filter(|r| {
            r.kind == Kind::Value
                && !r.manual
                && r.independently_confirmed
                && region_is_removable(r, page, settings)
                && crate::numeric::is_standalone_numeric(r.text.trim())
        })
        .take(512)
    {
        let Some(rect) = r.effective_numeric_rect().clipped_local(page.crop) else {
            continue;
        };
        if recessed::restore_empty(src, dst, mask, page, rect, &guards, false)
            || (r.text.trim() == "0"
                && recessed::single_probe(src, rect).is_some_and(|probe| {
                    recessed::restore_empty(src, dst, mask, page, probe, &guards, true)
                }))
        {
            continue;
        }
        let Some(plate) = number_plate(src, rect) else {
            continue;
        };
        let (l, t, u, d) = plate.bounds;
        // All of this field's source ink must be in the removable area.
        // Reject other labels/units even if the output currently looks empty.
        if guards
            .iter()
            .any(|&(a, b, c, e)| l < c && u > a && t < e && d > b)
            || plate.ink.iter().any(|&(x, y)| mask.get_pixel(x, y)[0] != 0)
            || ![(l, t), (u - 1, t), (l, d - 1), (u - 1, d - 1)]
                .iter()
                .all(|&(x, y)| dst.get_pixel(x, y).0 == [0; 3])
        {
            continue;
        }
        // The prior cleaner can leave bright islands inside the counters of
        // a zero. Those are not ink pixels of the source and need repainting too.
        for y in t + 1..d - 1 {
            for x in l + 1..u - 1 {
                if mask.get_pixel(x, y)[0] == 0 && px_sat(dst.get_pixel(x, y).0) <= 15 {
                    dst.put_pixel(x, y, Rgb([0; 3]));
                }
            }
        }
        // A trapped counter can prevent the initial empty-face proof.
        // Recheck the complete face after filling it, including its guards.
        recessed::restore_empty(src, dst, mask, page, rect, &guards, false);
    }
}

// An alarm triangle can be merged into the reading by OCR. Anti-aliased
// strokes can also contain both red and blue fringes on the black plate.
// Audit the entire cell in either case, never authorize a fill with it.
fn colored_reference(src: &RgbImage, rect: BoxN) -> Option<Plate> {
    let bounds @ (l, t, u, d) = crate::ocr::inverse_fields::sealed_bounds(src, rect)?;
    let (x, y, r, b) = rect.to_pixel_rect(src.width(), src.height());
    let pad = (d - t) / 8;
    let mut red = 0;
    let mut blue = 0;
    let mut neutral = 0;
    let mut contained = true;
    let mut ink = Vec::new();
    for yy in t..d {
        for xx in l..u {
            let p @ [rr, gg, bb] = src.get_pixel(xx, yy).0;
            if rr.max(gg).max(bb) <= 12 {
                continue;
            }
            ink.push((xx, yy));
            red += usize::from(rr > gg && gg > bb);
            blue += usize::from(bb > gg && gg > rr);
            neutral += usize::from(px_sat(p) <= 15 && luma(p) >= 96);
            contained &= xx + pad >= x && xx < r + pad && yy + pad >= y && yy < b + pad;
        }
    }
    let area = ((u - l) * (d - t)) as usize;
    let paired_fringes =
        contained && red >= ink.len() / 12 && blue >= ink.len() / 12 && neutral >= 8;
    if ink.len() * 30 < area
        || ink.len() * 5 > area * 2
        || !fringes::coherent(ink.iter().copied(), ((d - t) / 5) as usize)
        || (!paired_fringes && crate::ocr::inverse_fields::alarm_end(src, bounds).is_none())
    {
        return None;
    }
    Some(Plate {
        bounds,
        ink,
        sample: (l, t),
        sealed: true,
        light_face: false,
        runs: vec![],
    })
}

impl Plate {
    fn compress(&mut self) {
        let mut runs: Vec<(u32, u32, u32)> = vec![];
        for &(x, y) in &self.ink {
            if let Some((_, end, row)) = runs.last_mut() {
                if y == *row && x == *end {
                    *end += 1;
                    continue;
                }
            }
            runs.push((x, x + 1, y));
        }
        if runs.len() * 2 < self.ink.len() {
            self.runs = runs.into_boxed_slice().into_vec();
            self.ink = vec![];
        }
    }

    fn spans(&self) -> impl Iterator<Item = (u32, u32, u32)> + '_ {
        self.runs
            .iter()
            .copied()
            .chain(self.ink.iter().map(|&(x, y)| (x, x + 1, y)))
    }
}

impl Reference {
    pub fn capture(image: &RgbImage, page: &Page, budget: usize) -> Self {
        let mut result = Self::default();
        for r in page
            .regions
            .iter()
            .filter(|r| {
                r.kind == Kind::Value
                    && r.authorized_for_removal()
                    && !r.manual
                    && r.independently_confirmed
            })
            .take(512)
        {
            if let Some(mut field) = r
                .effective_numeric_rect()
                .clipped_local(page.crop)
                .and_then(|rect| {
                    if r.text.trim() == "0" {
                        if let Some(mut plate) = recessed::single_probe(image, rect)
                            .and_then(|probe| colored_reference(image, probe))
                        {
                            plate.light_face = true;
                            return Some(plate);
                        }
                    }
                    number_plate(image, rect).or_else(|| colored_reference(image, rect))
                })
            {
                if result.plates.iter().any(|p| p.bounds == field.bounds) {
                    continue;
                }
                // A run takes 12 bytes, charge two 8-byte points.
                field.compress();
                let cost = field.ink.len() + field.runs.len() * 2;
                if result.points + cost > budget {
                    result.limited = true;
                    break;
                }
                result.points += cost;
                result.plates.push(field);
            }
        }
        for (index, unit) in page
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Unit && crate::numeric::is_known_unit(&r.text))
            .filter_map(|r| r.rect.clipped_local(page.crop))
            .enumerate()
        {
            if index >= 512 {
                result.limited = true;
                break;
            }
            let Some(field) = plate(image, unit) else {
                continue;
            };
            if result.plates.iter().any(|p| p.bounds == field.bounds) {
                continue;
            }
            if result.points + field.ink.len() > budget {
                result.limited = true;
                break;
            }
            result.points += field.ink.len();
            result.plates.push(field);
        }
        for field in &mut result.plates {
            field.light_face |= recessed::has_bevel(image, field.bounds);
        }
        result
    }

    pub fn covers(&self, (x, y, r, b): (u32, u32, u32, u32)) -> bool {
        self.plates.iter().any(|field| {
            let (left, top, right, bottom) = field.bounds;
            let overlap = r.min(right).saturating_sub(x.max(left));
            let vertical = b.min(bottom).saturating_sub(y.max(top));
            (overlap * 10 >= (r - x) * 9
                || (field.sealed
                    && overlap * 5 >= (r - x) * 4
                    && field
                        .spans()
                        .all(|(lo, hi, _)| lo + ((b - y) / 8) >= x && hi <= r + ((b - y) / 8))))
                && vertical * 2 >= b - y
                && vertical * 2 >= bottom - top
                && field
                    .spans()
                    .any(|(lo, hi, py)| lo < r && hi > x && (y..b).contains(&py))
        })
    }

    pub fn remaining(self, image: &RgbImage, crop: BoxN) -> Vec<(BoxN, usize)> {
        let (w, h) = (image.width() as f32, image.height() as f32);
        self.plates
            .into_iter()
            .filter_map(|field| {
                let (sx, sy) = field.sample;
                let (a, b, c, d) = field.bounds;
                // A black rectangle without glyphs is still an active overlay
                // when both bevel shoulders prove a light instrument face.
                if field.light_face {
                    if recessed::intact(image, field.bounds) {
                        return None;
                    }
                    let rect = BoxN {
                        x: a as f32 / w,
                        y: b as f32 / h,
                        w: (c - a) as f32 / w,
                        h: (d - b) as f32 / h,
                    };
                    let dark = (b..d)
                        .map(|j| {
                            (a..c)
                                .filter(|&i| luma(image.get_pixel(i, j).0) < 100)
                                .count()
                        })
                        .sum::<usize>();
                    if dark > 0 {
                        return Some((rect.global(crop), dark));
                    }
                } else if field.sealed && recessed::intact(image, field.bounds) {
                    return None;
                }
                // A fill can leave light islands in previously black counters.
                // An inverse-field conversion may have deliberately lifted
                // both rails to the light faceplate. Demand a uniform neutral
                // surface on both independent rails, then check every pixel.
                let retained: Vec<_> = if field.sealed {
                    let tone = image.get_pixel(a, b).0;
                    let surface = if px_sat(tone) <= 12
                        && (180..=235).contains(&luma(tone))
                        && (a..c).all(|x| {
                            [b, d - 1]
                                .into_iter()
                                .all(|y| color_dist(image.get_pixel(x, y).0, tone) <= 8.)
                        }) {
                        tone
                    } else {
                        [0; 3]
                    };
                    (b..d)
                        .flat_map(|y| (a..c).map(move |x| (x, y)))
                        .filter(|&(x, y)| color_dist(image.get_pixel(x, y).0, surface) >= 12.)
                        .collect()
                } else {
                    let surface = image.get_pixel(sx, sy).0;
                    field
                        .ink
                        .into_iter()
                        .filter(|&(x, y)| color_dist(image.get_pixel(x, y).0, surface) >= 12.)
                        .collect()
                };
                if !fringes::coherent(retained.iter().copied(), 3) {
                    return None;
                }
                let rect = BoxN {
                    x: a as f32 / w,
                    y: b as f32 / h,
                    w: (c - a) as f32 / w,
                    h: (d - b) as f32 / h,
                };
                Some((rect.global(crop), retained.len()))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sealed_runs_preserve_exact_coverage_under_a_bounded_budget() {
        let mut image = RgbImage::from_pixel(512, 256, Rgb([192; 3]));
        for y in 96..144 {
            for x in 64..256 {
                image.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        let clean = image.clone();
        for y in 104..136 {
            for x in (100..110).chain(130..145) {
                image.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        let rect = BoxN {
            x: 92. / 512.,
            y: 96. / 256.,
            w: 70. / 512.,
            h: 48. / 256.,
        };
        let mut page = Page::new(
            0,
            "Numeric".into(),
            crate::model::Source::Image("field.png".into()),
        );
        page.regions.push(serde_json::from_value(serde_json::json!({
            "kind":"Value", "text":"12", "numeric_only":true, "independently_confirmed":true, "rect":rect
        })).unwrap());
        let capture = |budget| Reference::capture(&image, &page, budget);
        let compressed = capture(128);
        assert!(!compressed.limited);
        assert_eq!(compressed.points, 128);
        assert!(capture(127).limited);
        let points = compressed.plates[0]
            .spans()
            .flat_map(|(a, b, y)| (a..b).map(move |x| (x, y)))
            .collect::<Vec<_>>();
        assert_eq!(points, number_plate(&image, rect).unwrap().ink);
        assert!(compressed.covers((92, 96, 162, 144)));
        assert!(!compressed.covers((111, 96, 129, 144)));
        assert!(compressed.remaining(&clean, page.crop).is_empty());
        assert_eq!(capture(128).remaining(&image, page.crop)[0].1, 800);
    }

    #[test]
    fn leading_alarm_is_audited_with_entire_plate_but_cannot_trigger_a_fill() {
        let mut image = RgbImage::from_pixel(512, 256, Rgb([192; 3]));
        for y in 104..160 {
            for x in 64..292 {
                image.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        let clean = image.clone();
        for y in 112..152 {
            let half = (y - 112) / 2 + 1;
            for x in 90 - half..90 + half {
                image.put_pixel(x, y, Rgb([229, 178, 35]));
            }
            for x in 130..150 {
                image.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        let rect = BoxN {
            x: 64. / 512.,
            y: 104. / 256.,
            w: 230. / 512.,
            h: 56. / 256.,
        };
        assert!(number_plate(&image, rect).is_none());
        let refs = || Reference {
            plates: vec![colored_reference(&image, rect).unwrap()],
            ..Reference::default()
        };
        assert!(refs().covers((64, 104, 294, 160)));
        assert!(refs().remaining(&clean, BoxN::default()).is_empty());
        assert!(!refs().remaining(&image, BoxN::default()).is_empty());
        image.put_pixel(111, 136, Rgb([190; 3]));
        assert!(colored_reference(&image, rect).is_none());
    }
    #[test]
    fn opposite_subpixel_fringes_do_not_turn_the_black_surface_into_residual_ink() {
        let mut image = RgbImage::from_pixel(512, 256, Rgb([192; 3]));
        for y in 96..144 {
            for x in 64..256 {
                image.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        let mut clean = image.clone();
        for y in 106..136 {
            for x in (185..195).chain(205..215) {
                image.put_pixel(
                    x,
                    y,
                    Rgb(match x % 10 {
                        0 | 1 => [37, 102, 162],
                        8 | 9 => [162, 102, 37],
                        _ => [192; 3],
                    }),
                );
            }
        }
        let rect = BoxN {
            x: 175. / 512.,
            y: 96. / 256.,
            w: 58. / 512.,
            h: 48. / 256.,
        };
        assert!(number_plate(&image, rect).is_none());
        let refs = || Reference {
            plates: vec![colored_reference(&image, rect).unwrap()],
            ..Reference::default()
        };
        assert!(refs().covers((175, 96, 233, 144)));
        assert!(refs().remaining(&clean, BoxN::default()).is_empty());
        for y in 108..116 {
            clean.put_pixel(188, y, Rgb([37, 102, 162]));
        }
        assert_eq!(refs().remaining(&clean, BoxN::default())[0].1, 8);
    }

    #[test]
    fn audit_checks_counter_holes_and_rejects_mixed_ink_or_open_rails() {
        let mut img = RgbImage::from_pixel(256, 128, Rgb([192; 3]));
        for y in 40..88 {
            for x in 32..224 {
                img.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        let mut clean = img.clone();
        for y in 50..78 {
            for x in (80..88).chain(106..114) {
                img.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        let rect = BoxN {
            x: 76. / 256.,
            y: 40. / 128.,
            w: 72. / 256.,
            h: 48. / 128.,
        };
        let field = number_plate(&img, rect).unwrap();
        assert_eq!(field.bounds, (32, 40, 224, 88));
        let refs = Reference {
            plates: vec![field],
            ..Reference::default()
        };
        for y in 58..70 {
            for x in 94..100 {
                clean.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        assert_eq!(refs.remaining(&clean, BoxN::default())[0].1, 72);
        img.put_pixel(100, 50, Rgb([255, 0, 0]));
        assert!(number_plate(&img, rect).is_none());
        img.put_pixel(100, 50, Rgb([0; 3]));
        img.put_pixel(32, 64, Rgb([192; 3]));
        assert!(number_plate(&img, rect).is_none());
    }
    #[test]
    fn unit_locates_missed_inverse_reading_and_ignores_light_wrapper_after_cleanup() {
        let mut image = RgbImage::from_pixel(200, 80, Rgb([192; 3]));
        for y in 24..56 {
            for x in 10..141 {
                image.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        let clean = image.clone();
        for y in 30..50 {
            for x in 98..104 {
                image.put_pixel(x, y, Rgb([165; 3]));
            }
        }
        let mut page = Page::new(
            0,
            "Field".into(),
            crate::model::Source::Image("test.png".into()),
        );
        page.regions.push(serde_json::from_value(serde_json::json!({"kind":"Unit","text":"bar g","rect":{"x":0.71,"y":0.25,"w":0.2,"h":0.5}})).unwrap());
        let reference = || Reference::capture(&image, &page, 1024);
        assert!(reference().covers((94, 20, 144, 61)));
        assert!(!reference().covers((8, 18, 80, 62)));
        assert_eq!(reference().remaining(&image, page.crop)[0].1, 120);
        assert!(reference().remaining(&clean, page.crop).is_empty());
        assert!(Reference::capture(&image, &page, 25).limited);
        assert!(Reference::capture(&clean, &page, 1024).plates.is_empty());
    }
}
