//! Preserve a heading even when a native OCR tile boundary splits a long text line.
use super::*;

/// Reclaim only demonstrably blank outer rows left after Station cleanup.
/// Content is fitted once by the shared geometry; no symbol is stretched.
pub(super) fn leading_blank_rows(
    image: &RgbImage,
    page: &Page,
    end: u32,
    heading: Option<BoxN>,
) -> u32 {
    let Some(heading) = heading else {
        return 0;
    };
    let (w, h) = image.dimensions();
    let (_, top, _, bottom) = heading.to_pixel_rect(w, h);
    let cut = top
        .saturating_sub(((bottom - top) / 10).clamp(2, 6))
        .min(end.saturating_sub(1));
    if cut == 0 {
        return 0;
    }
    let area = BoxN {
        x: 0.,
        y: 0.,
        w: 1.,
        h: cut as f32 / h as f32,
    };
    if page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect || (r.manual && !r.remove))
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .any(|r| r.iou(area) > 0.)
    {
        return 0;
    }
    let fill = image.get_pixel(0, 0).0;
    (0..cut)
        .take_while(|&y| {
            (0..w).all(|x| {
                image
                    .get_pixel(x, y)
                    .0
                    .iter()
                    .zip(fill)
                    .all(|(a, b)| a.abs_diff(b) <= 2)
            })
        })
        .count() as u32
}

pub(super) fn heading_box(image: &RgbImage, page: &Page, end: u32) -> Option<BoxN> {
    let h = image.height();
    let semantic = page
        .regions
        .iter()
        .filter(|r| {
            matches!(r.kind, Kind::Label | Kind::Tag)
                && r.confidence.unwrap_or(1.) >= 0.6
                && r.text.chars().filter(|c| c.is_alphabetic()).count() >= 5
        })
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .filter(|r| {
            (r.y + r.h * 0.5) * (h as f32) < end as f32
                && (r.w >= 0.04
                    || r.w >= 0.03
                        && (0.25..=0.6).contains(&r.x)
                        && r.h * h as f32 >= end as f32 * 0.35)
        })
        .max_by(|a, b| a.h.total_cmp(&b.h).then(a.w.total_cmp(&b.w)));
    let raster = fallback_title(image, end);
    match (semantic, raster) {
        (Some(a), Some(b))
            if (a.y + a.h * 0.5 - b.y - b.h * 0.5).abs() <= a.h.max(b.h)
                && b.w > a.w
                && b.x <= a.x + a.h * 0.1
                && b.x + b.w >= a.x + a.w - a.h * 0.1 =>
        {
            Some(b)
        }
        (Some(a), _) => Some(a),
        (_, b) => b,
    }
}

/// Station chrome can be cropped through the last few rows of the tab
/// strip. Require repeating pairs of equal-width cells, intact coloured
/// sides, several independent navigation labels above the crop and a
/// blank gap before the heading. Copy the proven backing by column so
/// the heading, crop and all process coordinates remain unchanged.
fn clear_tab_ends(image: &mut RgbImage, page: &Page, title_top: u32) {
    let (w, h) = image.dimensions();
    if w < 800 || title_top < 6 || title_top >= h || title_top > h / 8 {
        return;
    }
    let side = |p: [u8; 3]| matches!(p, [255, 198, 39] | [0, 191, 191]);
    let blank = |p: [u8; 3]| p == [192; 3] || p == [221; 3];
    let pixel = |x, y| image.get_pixel(x, y).0;
    let mut bars = Vec::new();
    let mut i = 0;
    while i < w {
        let c = pixel(i, 0);
        if blank(c) {
            i += 1;
            continue;
        }
        if !side(c) || bars.len() >= 64 {
            return;
        }
        let start = i;
        while i < w && pixel(i, 0) == c {
            i += 1;
        }
        if !(2..=10).contains(&(i - start)) {
            return;
        }
        bars.push((start, i, c));
    }
    if bars.len() < 8 || !bars.len().is_multiple_of(2) {
        return;
    }
    let span = bars[1].1 - bars[0].0;
    if span < w / 30 || span > w / 8 || bars.last().unwrap().1 - bars[0].0 < w / 3 {
        return;
    }
    let mut previous: Option<u32> = None;
    for pair in bars.as_chunks::<2>().0 {
        let [(a, b, p), (c, d, q)] = [pair[0], pair[1]];
        if p != q || (d - a).abs_diff(span) > span / 16 || (b - a).abs_diff(d - c) > 2 {
            return;
        }
        if let Some(last) = previous {
            let step = a - last;
            if step.abs_diff(span) > span / 8 && step.abs_diff(2 * span) > span / 8 {
                return;
            }
        }
        previous = Some(a);
    }
    let Some(depth) = (1..=24.min(title_top - 3)).find(|&j| !side(pixel(bars[0].0, j))) else {
        return;
    };
    if depth < 3 || !(0..w * 9 / 10).all(|x| pixel(x, depth) == [221; 3]) {
        return;
    }
    for x in 0..w {
        let first = pixel(x, 0);
        let backing = pixel(x, depth);
        if !blank(backing) || pixel(x, depth + 1) != backing || pixel(x, depth + 2) != backing {
            return;
        }
        for y in 0..depth {
            let p = pixel(x, y);
            if (side(first) && p != first) || (!side(first) && !blank(p)) {
                return;
            }
        }
    }
    let mut aligned = 0;
    for r in &page.regions {
        let b = r.rect;
        if b.clipped_local(page.crop)
            .is_some_and(|local| local.y * (h as f32) < depth as f32)
            && (r.manual
                || r.review_choice.is_some()
                || !matches!(r.kind, Kind::Label | Kind::Tag)
                || b.y + b.h * 0.75 > page.crop.y)
        {
            return;
        }
    }
    for pair in bars.as_chunks::<2>().0 {
        if page.regions.iter().any(|r| {
            let b = r.rect;
            let cx = (b.x + b.w * 0.5 - page.crop.x) * w as f32 / page.crop.w;
            let distance = (page.crop.y - b.y - b.h * 0.5) * h as f32 / page.crop.h;
            !r.manual
                && matches!(r.kind, Kind::Tag | Kind::Label)
                && r.confidence.unwrap_or_default() >= 0.9
                && cx > pair[0].1 as f32
                && cx < pair[1].0 as f32
                && distance > 0.
                && distance < span as f32 / 3.
                && b.w * w as f32 / page.crop.w < span as f32
        }) {
            aligned += 1;
        }
    }
    if aligned < 3 {
        return;
    }
    for x in 0..w {
        let backing = *image.get_pixel(x, depth);
        for y in 0..depth {
            image.put_pixel(x, y, backing);
        }
    }
}

// The bottom of a row of unselected Station tabs can be flush with the
// title. Match shallow canvas-coloured notches that terminate on the same
// uninterrupted title surface. Leave the actual margin and heading alone.
fn align_top(image: &mut RgbImage, page: &Page, heading_y: u32) {
    let (w, h) = image.dimensions();
    if w < 800 || heading_y < 5 || heading_y >= h || heading_y > h / 8 {
        return;
    }
    let mut spans = Vec::new();
    let mut x = 0;
    while x < w {
        if image.get_pixel(x, 0).0 != [192; 3] {
            x += 1;
            continue;
        }
        let start = x;
        while x < w && image.get_pixel(x, 0).0 == [192; 3] {
            x += 1
        }
        if (w / 40..=w / 8).contains(&(x - start)) {
            spans.push((start, x));
        }
    }
    if spans.len() < 2 || spans.len() > 24 {
        return;
    }
    let width = spans[0].1 - spans[0].0;
    if spans
        .iter()
        .any(|(a, b)| (b - a).abs_diff(width) > width / 12)
    {
        return;
    }
    let Some(depth) =
        (1..=(heading_y - 3).min(20)).find(|&y| image.get_pixel(spans[0].0, y).0 == [221; 3])
    else {
        return;
    };
    let top = BoxN {
        x: 0.,
        y: 0.,
        w: 1.,
        h: depth as f32 / h as f32,
    }
    .global(page.crop);
    if page
        .regions
        .iter()
        .any(|r| (r.manual || r.kind == Kind::Protect) && r.rect.iou(top) > 0.)
    {
        return;
    }
    if !(0..w * 9 / 10).all(|x| (depth..depth + 3).all(|y| image.get_pixel(x, y).0 == [221; 3])) {
        return;
    }
    for &(a, b) in &spans {
        if !(a..b).all(|x| {
            (0..depth).all(|y| image.get_pixel(x, y).0 == [192; 3])
                && (depth..depth + 3).all(|y| image.get_pixel(x, y).0 == [221; 3])
        }) {
            return;
        }
    }
    for (a, b) in spans {
        for i in a..b {
            for j in 0..depth {
                image.put_pixel(i, j, image::Rgb([221; 3]));
            }
        }
    }
}

#[test]
fn level_station_tab_notches_without_touching_text_or_margin() {
    let mut img = RgbImage::from_pixel(1200, 600, image::Rgb([221; 3]));
    let page = Page::new(0, "heading".into(), crate::model::Source::Image("".into()));
    for i in (80..143).chain(146..209).chain(1188..1200) {
        for y in 0..6 {
            img.put_pixel(i, y, image::Rgb([192; 3]));
        }
    }
    img.put_pixel(500, 13, image::Rgb([15; 3]));
    let mut with_line = img.clone();
    with_line.put_pixel(189, 3, image::Rgb([50; 3]));
    let src = with_line.clone();
    align_top(&mut with_line, &page, 13);
    assert_eq!(with_line, src);
    align_top(&mut img, &page, 13);
    assert!((0..1188).all(|i| (0..6).all(|y| img.get_pixel(i, y).0 == [221; 3])));
    assert_eq!(img.get_pixel(1190, 2).0, [192; 3]);
    assert_eq!(img.get_pixel(500, 13).0, [15; 3]);
}

/// Translate the existing heading pixels, without resampling or substituting a
/// font. Return its source box and integer horizontal displacement for geometry.
pub(super) fn center_title(image: &mut RgbImage, page: &Page, end: u32) -> Option<(BoxN, i32)> {
    let (w, h) = image.dimensions();
    if end == 0 || end >= h || end > h / 3 {
        return None;
    }
    let tone = crate::cv::Tone::new(image);
    let heading = heading_box(image, page, end)?;
    let (x0, y0, x1, y1) = heading.to_pixel_rect(w, h);
    clear_tab_ends(image, page, y0);
    align_top(image, page, y0);
    let pad = ((y1 - y0) / 10).clamp(1, 6);
    let (x0, y0, x1, y1) = (
        x0.saturating_sub(pad),
        y0.saturating_sub(pad),
        (x1 + pad).min(w),
        (y1 + pad).min(end),
    );
    let mut samples = Vec::new();
    for y in y0..y1 {
        for x in (0..w).step_by((w / 200).max(1) as usize) {
            let p = image.get_pixel(x, y).0;
            if px_sat(p) <= 12 && tone.luma(p) >= 140 {
                samples.push(p);
            }
        }
    }
    let bg = median_rgb_of(&samples, tone.native([221; 3]));
    let mut ink = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let p = image.get_pixel(x, y).0;
            if tone.luma(p) < tone.luma(bg).saturating_sub(3) {
                ink.push((x, y, p));
            }
        }
    }
    let left = ink.iter().map(|p| p.0).min()?;
    let right = ink.iter().map(|p| p.0).max()? + 1;
    let top = ink.iter().map(|p| p.1).min()?;
    let bottom = ink.iter().map(|p| p.1).max()? + 1;
    let dx = ((w as f32 - left as f32 - right as f32) * 0.5).round() as i32;
    if dx == 0 {
        return None;
    }
    let source = BoxN {
        x: left as f32 / w as f32,
        y: top as f32 / h as f32,
        w: (right - left) as f32 / w as f32,
        h: (bottom - top) as f32 / h as f32,
    };
    let destination = BoxN {
        x: source.x + dx as f32 / w as f32,
        ..source
    };
    let blocked = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect || (r.manual && !r.remove))
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .any(|r| r.iou(source) > 0. || r.iou(destination) > 0.);
    let collision = page
        .regions
        .iter()
        .filter(|r| matches!(r.kind, Kind::Label | Kind::Tag) && r.confidence.unwrap_or(1.) >= 0.7)
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .any(|r| !heading.contains_center(r) && r.iou(destination) > 0.);
    if blocked || collision || !destination.valid() {
        return None;
    }
    // Copy before clearing so overlapping source/destination boxes are safe.
    for &(x, y, _) in &ink {
        image.put_pixel(x, y, Rgb(bg));
    }
    for (x, y, p) in ink {
        image.put_pixel((x as i32 + dx) as u32, y, Rgb(p));
    }
    Some((source, dx))
}

pub(super) fn fallback_title(image: &RgbImage, canvas_top: u32) -> Option<BoxN> {
    let (width, height) = image.dimensions();
    if canvas_top == 0 || width < 100 || height < 100 {
        return None;
    }
    let tone = crate::cv::Tone::new(image);
    let scale = crate::cv::Scale::for_viewport(width as usize, height as usize);
    let gap_limit = scale.pixels(2.) as u32;
    let minimum_height = (height / 150).max(3);
    let minimum_ink = (width / 250).max(3);
    let left = width / 10;
    let right = width * 85 / 100;
    let mut bands = Vec::new();
    let mut active: Option<(u32, u32, u32, u32)> = None;
    for y in 0..canvas_top.min(height) {
        let mut count = 0;
        let mut x0 = right;
        let mut x1 = left;
        for x in left..right {
            let pixel = image.get_pixel(x, y).0;
            if tone.luma(pixel) <= 120 && px_sat(pixel) <= 45 {
                count += 1;
                x0 = x0.min(x);
                x1 = x1.max(x + 1);
            }
        }
        // A uniform dark navigation band is a surface, not heading text.
        if count >= minimum_ink && count * 100 < (right - left) * 65 {
            let band = active.get_or_insert((y, y + 1, x0, x1));
            band.1 = y + 1;
            band.2 = band.2.min(x0);
            band.3 = band.3.max(x1);
        } else if active.is_some_and(|(_, bottom, _, _)| y >= bottom + gap_limit) {
            bands.push(active.take().unwrap());
        }
    }
    if let Some(band) = active {
        bands.push(band);
    }
    bands
        .into_iter()
        .filter(|&(top, bottom, x0, x1)| bottom - top >= minimum_height && x1 - x0 >= width / 25)
        .max_by_key(|&(top, bottom, _, _)| bottom - top)
        .map(|(top, bottom, x0, x1)| BoxN {
            x: x0 as f32 / width as f32,
            y: top as f32 / height as f32,
            w: (x1 - x0) as f32 / width as f32,
            h: (bottom - top) as f32 / height as f32,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ab_glyph::FontRef;
    use imageproc::drawing::draw_text_mut;
    #[test]
    fn clipped_tab_ends_require_matching_headers_and_a_clean_gap_above_the_title() {
        let mut page = Page::new(
            0,
            "station".into(),
            crate::model::Source::Image("station.png".into()),
        );
        page.crop = BoxN {
            x: 0.,
            y: 0.1,
            w: 1.,
            h: 0.9,
        };
        let mut src = RgbImage::from_pixel(1000, 450, Rgb([221; 3]));
        for y in 0..6 {
            for x in 0..1000 {
                src.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        for y in 0..45 {
            for x in 990..1000 {
                src.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        for a in [80, 185, 290, 500] {
            for x in [a, a + 96] {
                for j in 0..6 {
                    for i in x..x + 4 {
                        src.put_pixel(
                            i,
                            j,
                            if a < 300 {
                                Rgb([255, 198, 39])
                            } else {
                                Rgb([0, 191, 191])
                            },
                        );
                    }
                }
            }
            page.regions.push(crate::model::Region {
                text: "LT-1020".into(),
                rect: BoxN {
                    x: (a + 20) as f32 / 1000.,
                    y: 30. / 500.,
                    w: 0.06,
                    h: 10. / 500.,
                },
                kind: Kind::Tag,
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: true,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
            });
        }
        src.put_pixel(350, 20, Rgb([0; 3]));
        let mut dst = src.clone();
        clear_tab_ends(&mut dst, &page, 16);
        for (x, y, p) in dst.enumerate_pixels() {
            assert_eq!(p, src.get_pixel(x, y.max(6)));
        }
        for (x, y) in [(80, 1), (290, 5), (250, 8), (600, 3)] {
            let mut damaged = src.clone();
            damaged.put_pixel(x, y, Rgb([95; 3]));
            let mut unchanged = damaged.clone();
            clear_tab_ends(&mut unchanged, &page, 16);
            assert_eq!(damaged, unchanged);
        }
        for kind in [Kind::Protect, Kind::Tag, Kind::Value] {
            let mut process = page.clone();
            let mut region = process.regions[0].clone();
            region.rect.y = 0.102;
            region.kind = kind;
            process.regions.push(region);
            let mut unchanged = src.clone();
            clear_tab_ends(&mut unchanged, &process, 16);
            assert_eq!(unchanged, src);
        }
        let mut unchanged = src.clone();
        clear_tab_ends(&mut unchanged, &page, 8);
        assert_eq!(unchanged, src);
        page.regions.truncate(2);
        clear_tab_ends(&mut unchanged, &page, 16);
        assert_eq!(unchanged, src);
    }

    #[test]
    fn a_dark_source_heading_keeps_its_light_letters_and_native_surface() {
        let mut image = RgbImage::from_pixel(1000, 400, Rgb([30; 3]));
        for y in 0..80 {
            for x in 0..1000 {
                image.put_pixel(x, y, Rgb([55; 3]));
            }
        }
        let font =
            FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
                .unwrap();
        draw_text_mut(
            &mut image,
            Rgb([235; 3]),
            120,
            25,
            32.,
            &font,
            "OVERVIEW: TEST DISPLAY",
        );
        let original = image.clone();
        let page = Page::new(
            0,
            "heading".into(),
            crate::model::Source::Image("synthetic.png".into()),
        );
        let (source, dx) = center_title(&mut image, &page, 80).unwrap();
        let (x0, y0, x1, y1) = source.to_pixel_rect(1000, 400);
        for y in y0..y1 {
            for x in x0..x1 {
                let p = original.get_pixel(x, y);
                if luma(p.0) > 58 {
                    assert_eq!(image.get_pixel((x as i32 + dx) as u32, y), p);
                }
            }
        }
        assert_eq!(image.get_pixel(50, 50).0, [55; 3]);
        assert_eq!(image.get_pixel(50, 100).0, [30; 3]);
    }

    #[test]
    fn heading_centers_without_ocr_and_retains_every_original_glyph_pixel() {
        let mut image = RgbImage::from_pixel(1000, 400, Rgb([192; 3]));
        for y in 0..80 {
            for x in 0..1000 {
                image.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        let font =
            FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
                .unwrap();
        draw_text_mut(
            &mut image,
            Rgb([20; 3]),
            120,
            25,
            32.,
            &font,
            "OVERVIEW: TEST DISPLAY",
        );
        let original = image.clone();
        let page = Page::new(
            0,
            "heading".into(),
            crate::model::Source::Image("synthetic.png".into()),
        );
        let (source, dx) = center_title(&mut image, &page, 80).unwrap();
        let (x0, y0, x1, y1) = source.to_pixel_rect(1000, 400);
        assert!((((x0 + x1) as f32 * 0.5 + dx as f32) - 500.).abs() <= 0.5);
        for y in y0..y1 {
            for x in x0..x1 {
                let p = original.get_pixel(x, y);
                if luma(p.0) < 218 {
                    assert_eq!(
                        image.get_pixel((x as i32 + dx) as u32, y),
                        p,
                        "glyph {x},{y}"
                    );
                }
            }
        }
        assert_eq!(image.get_pixel(200, 100), original.get_pixel(200, 100));
    }
}
