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
        .filter(|r| (r.y + r.h * 0.5) * (h as f32) < end as f32 && r.w >= 0.04)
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
        .any(|r| {
            (r.y + r.h * 0.5) * h as f32 >= end as f32
                && !heading.contains_center(r)
                && r.iou(destination) > 0.
        });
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
