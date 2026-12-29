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
    let (w, h) = image.dimensions();
    let mut navigation = None;
    let semantic = page
        .regions
        .iter()
        .filter(|r| {
            matches!(r.kind, Kind::Label | Kind::Tag)
                && r.confidence.unwrap_or(1.) >= 0.6
                && r.text.chars().filter(|c| c.is_alphabetic()).count() >= 5
        })
        .filter_map(|r| {
            let rect = r.rect.clipped_local(page.crop)?;
            if rect.x >= 2. / 3.
                && r.kind == Kind::Label
                && !r.manual
                && r.review_choice.is_none()
                && !r.independently_confirmed
                && r.confidence.unwrap_or(1.) < 0.7
                && rect.y * (h as f32) < end as f32
                && w > 0
                && h > 0
            {
                // The first pass sees the original controls. When centering
                // runs again a cleared, uniform rectangle cannot be a title.
                let (l, t, right, b) = rect.to_pixel_rect(w, h);
                let fill = image.get_pixel(l, t);
                if (t..b).all(|y| (l..right).all(|x| image.get_pixel(x, y) == fill))
                    || navigation
                        .get_or_insert_with(|| crate::experion_theme::navigation(image, end))
                        .as_ref()
                        .is_some_and(|row| row.arrow_label(image, r, rect))
                {
                    return None;
                }
            }
            Some(rect)
        })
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

fn align_top(image: &mut RgbImage, page: &Page, heading_y: u32) {
    let h = image.height();
    if heading_y < 5 || heading_y > h / 8 {
        return;
    }
    let top = BoxN {
        x: 0.,
        y: 0.,
        w: 1.,
        h: (heading_y - 3).min(20) as f32 / h as f32,
    }
    .global(page.crop);
    if page.regions.iter().any(|r| {
        (r.manual || r.kind == Kind::Protect || r.review_choice.is_some()) && r.rect.iou(top) > 0.
    }) {
        return;
    }
    align_tab_edge(image, heading_y);
}

/// Input starts at the visible banner after the Station crop. A short
/// top strip suffices as long as it includes the start of the heading.
/// Only shallow, flat tab ends above a clean backing may change.
pub(super) fn align_tab_edge(image: &mut RgbImage, heading_y: u32) -> bool {
    let (w, h) = image.dimensions();
    if w < 800 || heading_y < 5 || heading_y >= h {
        return false;
    }
    let mut spans = Vec::new();
    let mut sides = Vec::new();
    let mut x = 0;
    while x < w {
        let color = image.get_pixel(x, 0).0;
        let side = matches!(color, [255, 198, 39] | [0, 191, 191] | [238, 49, 36]);
        if !side && color != [192; 3] {
            x += 1;
            continue;
        }
        let start = x;
        while x < w && image.get_pixel(x, 0).0 == color {
            x += 1
        }
        if side {
            if x - start > w / 200 || sides.len() >= 64 {
                return false;
            }
            sides.push((start, x, color));
        } else if (w / 40..=w / 8).contains(&(x - start)) {
            spans.push((start, x));
        }
    }
    if spans.len() > 24 {
        return false;
    }
    let (width, probe) = match spans.iter().map(|(a, b)| b - a).min() {
        Some(width) => (width, spans[0].0),
        None if sides.len() == 2 => (sides[1].0 - sides[0].1, sides[0].0),
        None => return false,
    };
    if !(w / 40..=w / 8).contains(&width)
        || spans
            .iter()
            .any(|(a, b)| b - a > width * 3 / 2 && (b - a).abs_diff(2 * width) > width / 8)
    {
        return false;
    }
    let Some(depth) =
        (1..=(heading_y - 3).min(20)).find(|&y| image.get_pixel(probe, y).0 == [221; 3])
    else {
        return false;
    };
    // A narrow outer rail can precede the banner. Prove it remains flat
    // through the backing, leaving its pixels untouched. In this layout a
    // selected tab may account for one missing notch in the repeating row.
    let left = (0..w / 100)
        .take_while(|&x| {
            let p = image.get_pixel(x, 0).0;
            (p == [208; 3] || p == [192; 3]) && (1..depth + 3).all(|y| image.get_pixel(x, y).0 == p)
        })
        .count() as u32;
    if left > 0
        && spans.windows(2).any(|pair| {
            let gap = pair[1].0 - pair[0].1;
            gap > width / 8 && gap.abs_diff(width) > width / 6
        })
    {
        return false;
    }
    let right = w
        - (0..w / 40)
            .take_while(|&i| (0..depth + 3).all(|y| image.get_pixel(w - 1 - i, y).0 == [192; 3]))
            .count() as u32;
    // Without repetition, require an intact outer gutter, the typical
    // aspect of an unselected tab, and a completely flat surrounding strip.
    if spans.len() == 1
        && sides.is_empty()
        && (w - right < w / 400
            || !(w / 25..=w / 12).contains(&width)
            || depth > w / 300
            || 2 * depth > heading_y
            || probe > w / 2)
    {
        return false;
    }
    if !(left..right).all(|x| {
        let top = image.get_pixel(x, 0).0;
        (top == [221; 3]
            || top == [192; 3]
            || matches!(top, [255, 198, 39] | [0, 191, 191] | [238, 49, 36]))
            && (1..depth).all(|y| image.get_pixel(x, y).0 == top)
            && (depth..depth + 3).all(|y| image.get_pixel(x, y).0 == [221; 3])
    }) {
        return false;
    }
    // A selected tab can be light inside. Each coloured side must face a
    // matching side one tab away across a flat cell. Adjacent sides may
    // share the same vertical strip.
    for &(a, b, color) in &sides {
        let paired = sides.iter().any(|&(l, r, other)| {
            let (start, end) = if b < l {
                (b, l)
            } else if r < a {
                (r, a)
            } else {
                return false;
            };
            let fill = image.get_pixel(start, 0).0;
            color == other
                && (end - start).abs_diff(width) <= width / 12
                && (fill == [221; 3] || fill == [192; 3])
                && (start..end).all(|x| (0..depth).all(|y| image.get_pixel(x, y).0 == fill))
        });
        if !paired
            || !(a..b).all(|x| {
                (0..depth).all(|y| image.get_pixel(x, y).0 == color)
                    && (depth..depth + 3).all(|y| image.get_pixel(x, y).0 == [221; 3])
            })
        {
            return false;
        }
    }
    for &(a, b) in &spans {
        if !(a..b).all(|x| {
            (0..depth).all(|y| image.get_pixel(x, y).0 == [192; 3])
                && (depth..depth + 3).all(|y| image.get_pixel(x, y).0 == [221; 3])
        }) {
            return false;
        }
    }
    for (a, b) in spans
        .into_iter()
        .chain(sides.into_iter().map(|(a, b, _)| (a, b)))
    {
        for i in a..b {
            for j in 0..depth {
                image.put_pixel(i, j, image::Rgb([221; 3]));
            }
        }
    }
    true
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
    let (x0, y0, x1, mut y1) = (
        x0.saturating_sub(pad),
        y0.saturating_sub(pad),
        (x1 + pad).min(w),
        (y1 + pad).min(end),
    );
    // The row-density threshold used to locate a title can stop above a
    // descender or the bottom of parentheses. Follow sparse, connected
    // strokes before collecting the pixels for the single translation.
    // Subpixel antialiasing can leave only coloured pixels at the tip.
    // Every separate dark run must connect back to the preceding row.
    let dark = |x, y| tone.luma(image.get_pixel(x, y).0) <= 120;
    let limit = end.min(y1 + (y1 - y0) / 2);
    while y1 < limit {
        let mut count = 0;
        let mut connected = true;
        let mut in_run = false;
        for x in x0..x1 {
            if dark(x, y1) {
                count += 1;
                if !in_run {
                    connected = false;
                    in_run = true;
                }
                connected |= (x.saturating_sub(1)..=(x + 1).min(w - 1)).any(|i| dark(i, y1 - 1));
            } else if in_run {
                if !connected {
                    break;
                }
                in_run = false;
            }
        }
        if !connected || count == 0 || count > (w / 250).max(3) {
            break;
        }
        y1 += 1;
    }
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
        .map(|(top, bottom, mut x0, x1)| {
            // The search margin can intersect a long heading. Walk back
            // through its glyphs only until a word-sized blank or a side rail.
            if x0 - left <= (bottom - top) / 3 {
                for x in (width / 20..x0).rev() {
                    if x0 - x > (bottom - top) / 2 {
                        break;
                    }
                    let ink = (top..bottom).any(|y| {
                        let p = image.get_pixel(x, y).0;
                        tone.luma(p) <= 120 && px_sat(p) <= 45
                    });
                    if ink {
                        x0 = x;
                    }
                }
            }
            BoxN {
                x: x0 as f32 / width as f32,
                y: top as f32 / height as f32,
                w: (x1 - x0) as f32 / width as f32,
                h: (bottom - top) as f32 / height as f32,
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ab_glyph::FontRef;
    use imageproc::drawing::draw_text_mut;

    #[test]
    fn taller_arrow_label_does_not_move_instead_of_the_heading() {
        let mut image = RgbImage::from_pixel(2000, 1000, Rgb([192; 3]));
        for y in 10..46 {
            for x in 0..2000 {
                image.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        for i in (0..13).filter(|&i| i != 10) {
            for y in 20..35 {
                for x in 1430 + 40 * i..1442 + 40 * i {
                    image.put_pixel(x, y, Rgb([150, 166, 172]));
                }
            }
        }
        image.put_pixel(1835, 28, Rgb([0; 3]));
        let mut page = Page::new(
            0,
            "controls".into(),
            crate::model::Source::Image("fixture.png".into()),
        );
        page.regions.push(
            serde_json::from_value(serde_json::json!({
                "text":"R R G R T=","kind":"Label","confidence":0.61,
                "rect":{"x":0.704,"y":0.015,"w":0.13,"h":0.025}
            }))
            .unwrap(),
        );
        assert!(heading_box(&image, &page, 46).is_none());
        for y in 22..34 {
            for x in 620..750 {
                image.put_pixel(x, y, Rgb([31; 3]));
            }
        }
        page.regions.push(
            serde_json::from_value(serde_json::json!({
                "text":"PUMP CONTROL","kind":"Label","confidence":0.99,
                "rect":{"x":0.30,"y":0.02,"w":0.09,"h":0.016}
            }))
            .unwrap(),
        );
        let heading = heading_box(&image, &page, 46);
        assert!(heading.unwrap().x < 0.4);
        assert!(
            crate::experion_theme::clean_title_toolbar(&mut image, &page, 46, heading).is_some()
        );
        let (source, dx) = center_title(&mut image, &page, 46).unwrap();
        assert!(source.x < 0.4);
        assert_eq!(dx, 315);
        assert_eq!(image.get_pixel(1000, 28).0, [31; 3]);
        assert_eq!(image.get_pixel(1835, 28).0, [221; 3]);
    }

    #[test]
    fn sparse_descender_moves_with_the_title_but_a_separate_mark_stays() {
        let mut image = RgbImage::from_pixel(1000, 400, Rgb([221; 3]));
        for y in 20..44 {
            for x in 275..505 {
                image.put_pixel(x, y, Rgb([35; 3]));
            }
        }
        for y in 44..52 {
            for x in 311..314 {
                image.put_pixel(x, y, Rgb(if y < 50 { [35; 3] } else { [86, 0, 0] }));
            }
        }
        image.put_pixel(311, 54, Rgb([35; 3]));
        let page = Page::new(
            0,
            "title".into(),
            crate::model::Source::Image("fixture.png".into()),
        );
        let (_, dx) = center_title(&mut image, &page, 60).unwrap();
        assert_eq!(dx, 110);
        assert_eq!(image.get_pixel(311, 54).0, [35; 3]);
        for y in 44..52 {
            assert_eq!(image.get_pixel(311, y).0, [221; 3]);
            assert_eq!(
                image.get_pixel(421, y).0,
                if y < 50 { [35; 3] } else { [86, 0, 0] }
            );
        }
    }

    #[test]
    fn heading_crossing_the_search_margin_keeps_prefix_but_not_an_isolated_marker() {
        let mut image = RgbImage::from_pixel(1000, 400, Rgb([221; 3]));
        for y in 20..44 {
            for x in (52..57).chain(78..91).chain(94..99).chain(103..380) {
                image.put_pixel(x, y, Rgb([35; 3]));
            }
        }
        let title = fallback_title(&image, 60).unwrap();
        assert!((title.x * 1000. - 78.).abs() < 0.01);
        let page = Page::new(
            0,
            "title".into(),
            crate::model::Source::Image("fixture.png".into()),
        );
        let (_, dx) = center_title(&mut image, &page, 60).unwrap();
        assert_eq!(dx, 271);
        assert_eq!(image.get_pixel(52, 30).0, [35; 3]);
        assert_eq!(image.get_pixel(78, 30).0, [221; 3]);
        assert_eq!(image.get_pixel(349, 30).0, [35; 3]);
    }

    #[test]
    fn title_edge_matches_adjacent_coloured_tabs_but_rejects_unpaired_or_crossed_sides() {
        let mut clean = RgbImage::from_pixel(1600, 32, Rgb([221; 3]));
        for y in 0..32 {
            clean.put_pixel(0, y, Rgb([208; 3]));
        }
        for colour in [[255, 198, 39], [0, 191, 191], [238, 49, 36]] {
            let mut strip = clean.clone();
            for y in 0..3 {
                for x in 90..170 {
                    strip.put_pixel(x, y, Rgb([192; 3]));
                }
                for x in 3..5 {
                    strip.put_pixel(x, y, Rgb(colour));
                    strip.put_pixel(x + 82, y, Rgb(colour));
                }
            }
            for x in [3, 51, 85, 124] {
                let mut crossed = strip.clone();
                crossed.put_pixel(x, 1, Rgb([95; 3]));
                let before = crossed.clone();
                assert!(!align_tab_edge(&mut crossed, 11));
                assert_eq!(crossed, before);
            }
            let mut unpaired = strip.clone();
            for y in 0..3 {
                for x in 85..87 {
                    unpaired.put_pixel(x, y, Rgb([221; 3]));
                }
            }
            let before = unpaired.clone();
            assert!(!align_tab_edge(&mut unpaired, 11));
            assert_eq!(unpaired, before);
            assert!(align_tab_edge(&mut strip, 11));
            assert_eq!(strip, clean);
        }
    }

    #[test]
    fn solitary_tab_requires_a_continuous_outer_gutter() {
        let mut strip = RgbImage::from_pixel(1600, 32, Rgb([221; 3]));
        for y in 0..4 {
            for x in 80..160 {
                strip.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        let original = strip.clone();
        assert!(!align_tab_edge(&mut strip, 11));
        assert_eq!(strip, original);
        let mut expected = RgbImage::from_pixel(1600, 32, Rgb([221; 3]));
        for y in 0..32 {
            for x in 1590..1600 {
                strip.put_pixel(x, y, Rgb([192; 3]));
                expected.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        assert!(align_tab_edge(&mut strip, 11));
        assert_eq!(strip, expected);
    }

    #[test]
    fn title_edge_keeps_rail_margin_heading_and_selected_tab_gap() {
        for (rail, depth) in [(1, 3), (3, 5), (4, 7)] {
            // Use only the top strip. It has neither the full canvas height
            // nor the original document's aspect ratio.
            let mut expected = RgbImage::from_pixel(1600, 44, Rgb([221; 3]));
            for y in 0..44 {
                for x in 0..rail {
                    expected.put_pixel(x, y, Rgb([208; 3]));
                }
                for x in 1590..1600 {
                    expected.put_pixel(x, y, Rgb([192; 3]));
                }
            }
            for x in 560..860 {
                expected.put_pixel(x, 15, Rgb([0; 3]));
            }
            let mut strip = expected.clone();
            for start in [8, 93, 178, 348, 433] {
                for x in start..start + 80 {
                    for y in 0..depth {
                        strip.put_pixel(x, y, Rgb([192; 3]));
                    }
                }
            }
            for (x, y) in [(0, 2), (25, 1), (45, depth), (590, depth + 2)] {
                let mut guarded = strip.clone();
                guarded.put_pixel(x, y, Rgb([95; 3]));
                let before = guarded.clone();
                assert!(!align_tab_edge(&mut guarded, 15));
                assert_eq!(guarded, before);
            }
            let mut close = strip.clone();
            assert!(!align_tab_edge(&mut close, depth + 2));
            assert_eq!(close, strip);
            assert!(align_tab_edge(&mut strip, 15));
            assert_eq!(strip, expected);
            assert!(!align_tab_edge(&mut strip, 15));
        }
    }

    #[test]
    fn title_edge_rejects_an_explicit_protection_and_irregular_spacing() {
        let mut page = Page::new(0, "heading".into(), crate::model::Source::Image("".into()));
        let mut source = RgbImage::from_pixel(1200, 320, Rgb([221; 3]));
        for y in 0..24 {
            source.put_pixel(0, y, Rgb([208; 3]));
        }
        for x in (8..71).chain(74..137) {
            for y in 0..6 {
                source.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        let mut irregular = source.clone();
        for x in 170..233 {
            for y in 0..6 {
                irregular.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        let before = irregular.clone();
        assert!(!align_tab_edge(&mut irregular, 15));
        assert_eq!(irregular, before);
        page.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Protect,
            text: String::new(),
            rect: BoxN {
                x: 0.05,
                y: 0.,
                w: 0.05,
                h: 0.1,
            },
            manual: false,
            remove: false,
            removal_requested: false,
            number_bbox: None,
            numeric_only: false,
            independently_confirmed: false,
            confidence: None,
            review_choice: None,
        });
        let mut guarded = source.clone();
        align_top(&mut guarded, &page, 15);
        assert_eq!(guarded, source);
        page.regions.clear();
        align_top(&mut guarded, &page, 15);
        assert_ne!(guarded, source);
    }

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

#[cfg(test)]
#[test]
#[ignore = "Requires native Station samples with off-centre headings and navigation"]
fn station_title_preserves_source_ink_and_clears_pagination() -> anyhow::Result<()> {
    let cases = std::env::var_os("HMI_TITLE_SAMPLES").unwrap();
    assert!(!cases.is_empty());
    let mut errors = Vec::new();
    for path in std::env::split_paths(&cases) {
        let data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path.join("quality.json"))?)?;
        let mut page = Page::new(
            0,
            "station".into(),
            crate::model::Source::Image(path.join("original-crop.png")),
        );
        page.regions = serde_json::from_value(data["regions"].clone())?;
        page.crop = serde_json::from_value(data["source_crop"].clone())?;
        let size: (u32, u32) = serde_json::from_value(data["geometry"]["source_size"].clone())?;
        let mut img = image::open(path.join("original-crop.png"))?.into_rgb8();
        let (trim, end) = station_bounds_with_title(&img, &page);
        let (a, b, _, _) = geometry::crop_pixels(size, page.crop);
        let g = ImageGeometry::new(
            size,
            (a + trim.0, b + trim.1, trim.2, trim.3),
            0.,
            Settings::default().size(),
        );
        page.crop = g.source_crop();
        img = imageops::crop_imm(&img, trim.0, trim.1, trim.2, trim.3).to_image();
        let heading = heading_box(&img, &page, end);
        let nav = crate::experion_theme::clean_title_toolbar(&mut img, &page, end, heading);
        let ink = |img: &RgbImage| {
            let mut data = Vec::new();
            for y in 0..end {
                for x in 0..img.width() {
                    let p = img.get_pixel(x, y).0;
                    if luma(p) < 110 && px_sat(p) < 25 {
                        data.push((x as i32, y, p));
                    }
                }
            }
            data
        };
        // The Station crop can extend into an adjacent panel. Only the
        // heading is translated. Verify the panel below it separately.
        let (_, _, _, title_bottom) = nav
            .and_then(|n| n.clipped_local(page.crop))
            .unwrap()
            .to_pixel_rect(img.width(), img.height());
        let (mut before, panel): (Vec<_>, Vec<_>) =
            ink(&img).into_iter().partition(|p| p.1 < title_bottom);
        let dx = center_title(&mut img, &page, end)
            .map(|(_, dx)| dx)
            .unwrap_or(0);
        let (after, current_panel): (Vec<_>, Vec<_>) =
            ink(&img).into_iter().partition(|p| p.1 < title_bottom);
        assert_eq!(panel, current_panel, "adjacent panel changed in {path:?}");
        for (x, _, _) in &mut before {
            *x += dx;
        }
        let mid = after.iter().map(|p| p.0).min().unwrap_or(0)
            + after.iter().map(|p| p.0).max().unwrap_or(0);
        eprintln!(
            "{:?} toolbar={} dx={dx} delta={} ink={}/{} equal={}",
            path.file_name(),
            nav.is_some(),
            mid - img.width() as i32,
            before.len(),
            after.len(),
            before == after
        );
        if !(nav.is_some()
            && before.len() > 100
            && before == after
            && mid.abs_diff(img.width() as i32) <= 5)
        {
            errors.push(path);
        }
    }
    assert!(errors.is_empty(), "{errors:?}");
    Ok(())
}
