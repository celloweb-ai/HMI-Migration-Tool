use super::*;

fn toolbar_pixel([r, g, b]: [u8; 3]) -> bool {
    r >= 100 && u16::from(b) >= u16::from(r) + 10 && u16::from(g) >= u16::from(r) + 4
}

pub(crate) fn residual_title_toolbar_pixels(img: &RgbImage, end: u32, protect: &[BoxN]) -> usize {
    let (w, h) = img.dimensions();
    if end == 0 || end >= h || end > h / 3 {
        return 0;
    }
    (0..end)
        .flat_map(|y| ((w * 68 / 100)..w).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            !is_protected_pixel(x as usize, y as usize, w as usize, h as usize, protect)
                && toolbar_pixel(img.get_pixel(x, y).0)
        })
        .count()
}

/// Repeated Station icons are not necessarily returned as text. Require the
/// heading surface, a row of equally spaced controls, two pairs of pagination
/// arrows and a separate page number. An individual blue symbol is insufficient.
pub(crate) struct Navigation {
    pub left: u32,
    pub number_span: (u32, u32),
    right: u32,
    pub top: u32,
    pub bottom: u32,
    fill: [u8; 3],
}

pub(crate) fn navigation(img: &RgbImage, end: u32) -> Option<Navigation> {
    let (w, h) = img.dimensions();
    if w < 800 || end < 8 || end > h / 4 {
        return None;
    }
    // In a full window the row of tabs above the title can also contain
    // blue glyphs. Count icons only on the contiguous, pale heading band.
    // A thin viewport border can separate that band from the canvas.
    let pale = |y| {
        (0..80)
            .filter(|i| {
                let p = img.get_pixel(w * i / 80, y).0;
                sat(p) <= 12 && (204..=240).contains(&luma(p))
            })
            .count()
            >= 36
    };
    let limit = end.saturating_sub(w / 35);
    let mut start = (limit..end).rev().find(|&y| pale(y))?;
    while start > limit && pale(start - 1) {
        start -= 1;
    }
    let mut groups: Vec<(u32, u32)> = Vec::new();
    let gap = (w / 255).max(2);
    for x in w * 2 / 3..w {
        let count = (start..end)
            .filter(|&y| toolbar_pixel(img.get_pixel(x, y).0))
            .count();
        if count < (w / 1600).max(1) as usize {
            continue;
        }
        if let Some(g) = groups.last_mut().filter(|g| x - g.1 <= gap) {
            g.1 = x;
        } else {
            groups.push((x, x));
        }
    }
    // Subpixel rendering of the page number can make a thin blue stroke
    // between the two arrow pairs. The digit must also have dark ink and
    // sit at the middle of a double pitch. Keep all twelve icon checks.
    let mut index = 10;
    while index + 2 < groups.len() {
        let mid = |i: usize| (groups[i].0 + groups[i].1) / 2;
        let pitch = (mid(index - 7) - mid(index - 10)) / 3;
        let (a, b) = groups[index];
        if pitch >= w / 60
            && pitch <= w / 38
            && b - a < pitch / 10
            && (mid(index + 1) - mid(index - 1)).abs_diff(2 * pitch) < pitch / 3
            && mid(index).abs_diff((mid(index - 1) + mid(index + 1)) / 2) < pitch / 6
            && (start..end).any(|y| {
                (a.saturating_sub(pitch / 12)..(b + pitch / 12).min(w))
                    .any(|x| luma(img.get_pixel(x, y).0) < 95)
            })
        {
            groups.remove(index);
        }
        index += 1;
    }
    for icons in groups.windows(12) {
        let center = |i: usize| (icons[i].0 + icons[i].1) / 2;
        let pitch = (center(3) - center(0)) / 3;
        if pitch < w / 60 || pitch > w / 38 || center(11) < w * 93 / 100 {
            continue;
        }
        let regular = |i| (center(i + 1) - center(i)).abs_diff(pitch) <= pitch / 3;
        if !(0..11).all(|i| {
            if i == 9 {
                (center(10) - center(9)).abs_diff(2 * pitch) < pitch / 3
            } else {
                regular(i)
            }
        }) || icons.iter().any(|&(a, b)| b - a > pitch * 2 / 3)
        {
            continue;
        }
        let (mut y0, mut y1) = (end, 0);
        for y in start..end {
            let aligned = icons
                .iter()
                .filter(|&&(a, b)| (a..=b).any(|x| toolbar_pixel(img.get_pixel(x, y).0)))
                .count();
            if aligned >= 4 {
                y0 = y0.min(y);
                y1 = y1.max(y + 1);
            }
        }
        if y1 <= y0 || y1 - y0 < pitch / 6 || y1 - y0 > pitch * 2 / 3 {
            continue;
        }
        let middle = (y0 + y1) / 2;
        let left = icons[0].0.saturating_sub(pitch / 2);
        let right = (icons[11].1 + pitch / 5).min(w);
        let field = (center(9) + center(10)) / 2;
        // Only the pagination well may contain dark text. A nearby process
        // caption, or a toolbar-shaped group without a page number, vetoes it.
        let mut number = false;
        let mut foreign = false;
        for y in y0..y1 {
            for x in left..right {
                if luma(img.get_pixel(x, y).0) < 95 {
                    if x.abs_diff(field) < pitch / 2 {
                        number = true;
                    } else {
                        foreign = true;
                    }
                }
            }
        }
        if !number || foreign {
            continue;
        }
        let fill = img.get_pixel(left, middle).0;
        if sat(fill) > 8 || !(205..=245).contains(&luma(fill)) {
            continue;
        }
        // The two sides of the heading must be on the same neutral surface.
        let on_banner = |y| {
            let mut matches = 0;
            for i in 0..80 {
                let px = img.get_pixel(w * i / 80, y).0;
                if px.iter().zip(fill).all(|(a, b)| a.abs_diff(b) <= 4) {
                    matches += 1;
                }
            }
            matches >= 32
        };
        if !on_banner(middle) {
            continue;
        }
        let mut top = middle;
        let mut bottom = middle + 1;
        // A following group header can push the search window into the
        // title text. Trace the full banner independently of that window.
        while top > middle.saturating_sub(pitch) && on_banner(top - 1) {
            top -= 1;
        }
        while bottom < end && on_banner(bottom) {
            bottom += 1;
        }
        // Tabs can share a few antialiased rows with the heading. Only
        // discard a fringe above the icons with no dark heading ink.
        let upper = (top + pitch / 8).min(y0);
        let first_banner_row = top;
        for y in first_banner_row..upper {
            if (0..left).any(|x| {
                let p = img.get_pixel(x, y).0;
                // A red tab divider is as dark as text. Only a stroke
                // continuing vertically out of the tabs above the banner
                // can be trimmed. Isolated dark glyphs still veto the cut.
                let depth = (pitch / 16).max(2);
                luma(p) < 100
                    && !(crate::cv::is_red(p)
                        && first_banner_row >= depth
                        && (first_banner_row - depth..y).all(|yy| img.get_pixel(x, yy).0 == p))
            }) {
                break;
            }
            if (0..left).any(|x| sat(img.get_pixel(x, y).0) > 24) {
                top = y + 1;
            }
        }
        if top > y0
            || bottom < y1
            || bottom - top > pitch * 3 / 2
            || (top..bottom).any(|y| {
                (left..right)
                    .any(|x| x.abs_diff(field) >= pitch / 2 && luma(img.get_pixel(x, y).0) < 95)
            })
        {
            continue;
        }
        return Some(Navigation {
            left,
            number_span: (field - pitch / 2, (field + pitch / 2).min(w)),
            right,
            top,
            bottom,
            fill,
        });
    }
    None
}

fn clean_navigation(img: &mut RgbImage, page: &Page, end: u32, heading: Option<BoxN>) {
    let Some(nav) = navigation(img, end) else {
        return;
    };
    let (w, h) = img.dimensions();
    let bounds = BoxN {
        x: nav.left as f32 / w as f32,
        y: nav.top as f32 / h as f32,
        w: (nav.right - nav.left) as f32 / w as f32,
        h: (nav.bottom - nav.top) as f32 / h as f32,
    };
    // Station icon rows occasionally OCR as a circled pictogram and several
    // isolated letters. Only a complete pagination pattern and a box entirely
    // in the icon strip can override that automatic label, never a caption.
    let icon_fragments = |r: &crate::model::Region| {
        let mut words = r.text.split_whitespace();
        r.kind == Kind::Label
            && r.review_choice.is_none()
            && words.next().is_some_and(|s| {
                s.chars().count() == 1 && s.starts_with(|c: char| ('①'..='⑳').contains(&c))
            })
            && words.clone().count() >= 3
            && words.all(|s| s.len() <= 2 && s.chars().all(|c| c.is_ascii_uppercase()))
            && r.rect.clipped_local(page.crop).is_some_and(|a| {
                bounds.contains_center(a) && a.x >= bounds.x && a.x + a.w <= bounds.x + bounds.w
            })
    };
    if heading.is_some_and(|h| h.iou(bounds) > 0.)
        || page.regions.iter().any(|r| {
            (r.manual
                || matches!(
                    r.kind,
                    Kind::Tag | Kind::Interlock | Kind::Protect | Kind::Alarm
                )
                || r.text.chars().filter(|c| c.is_alphabetic()).count() >= 4 && !icon_fragments(r))
                && r.rect
                    .clipped_local(page.crop)
                    .is_some_and(|rect| rect.iou(bounds) > 0.)
        })
    {
        return;
    }
    for y in nav.top..nav.bottom {
        for x in nav.left..nav.right {
            img.put_pixel(x, y, Rgb(nav.fill));
        }
    }
}

/// The selected Station viewport can have a cyan perimeter even when the
/// supplied crop stops before its bottom edge. Require pagination, a wide top
/// rail and both long outer rails; recolor only their matching source pixels.
fn clean_viewport_frame(img: &mut RgbImage, page: &Page, end: u32) {
    let Some(nav) = navigation(img, end) else {
        return;
    };
    let (w, h) = img.dimensions();
    let scale = crate::cv::Scale::for_viewport(w as usize, h as usize);
    let margin = (scale.pixels(16.) as u32).max(4).min(w / 20);
    let stroke = (scale.pixels(4.) as u32).max(2);
    let cyan = |p: [u8; 3]| p[0] < 90 && p[1] > 100 && p[2] > 100 && p[1].abs_diff(p[2]) <= 32;
    let Some((top, color)) = (nav.bottom.saturating_sub(scale.pixels(2.) as u32)
        ..(nav.bottom + scale.pixels(8.) as u32).min(h))
        .find_map(|y| {
            let color = img.get_pixel(w / 2, y).0;
            let matches = |p: [u8; 3]| p.iter().zip(color).all(|(a, b)| a.abs_diff(b) <= 6);
            (cyan(color)
                && (0..w).filter(|&x| matches(img.get_pixel(x, y).0)).count() * 100
                    >= w as usize * 90)
                .then_some((y, color))
        })
    else {
        return;
    };
    let matches = |p: [u8; 3]| p.iter().zip(color).all(|(a, b)| a.abs_diff(b) <= 6);
    let row =
        |y| (0..w).filter(|&x| matches(img.get_pixel(x, y).0)).count() * 100 >= w as usize * 90;
    let rail = |x| {
        (top..h).filter(|&y| matches(img.get_pixel(x, y).0)).count() * 100
            >= (h - top) as usize * 90
    };
    let Some(left) = (0..margin).find(|&x| rail(x)) else {
        return;
    };
    let Some(right) = (w - margin..w).rev().find(|&x| rail(x)) else {
        return;
    };
    let mut left_end = left + 1;
    while left_end < margin && rail(left_end) {
        left_end += 1;
    }
    let mut right_start = right;
    while right_start > w - margin && rail(right_start - 1) {
        right_start -= 1;
    }
    let mut top_end = top + 1;
    while top_end < h && top_end - top <= stroke && row(top_end) {
        top_end += 1;
    }
    if left_end - left > stroke || right + 1 - right_start > stroke || top_end - top > stroke {
        return;
    }
    let canvas = station_canvas(img);
    let mut bands = vec![
        (left, top, left_end, h),
        (right_start, top, right + 1, h),
        (left, top, right + 1, top_end),
    ];
    // The lower rail can sit above the status strip. Require both joins
    // to the already proved side rails before neutralizing that row.
    if let Some(bottom) = (h.saturating_sub(margin.max(h * 3 / 100))..h).find(|&y| {
        row(y) && matches(img.get_pixel(left, y).0) && matches(img.get_pixel(right, y).0)
    }) {
        let mut bottom_end = bottom + 1;
        while bottom_end < h && bottom_end - bottom <= stroke && row(bottom_end) {
            bottom_end += 1;
        }
        if bottom_end - bottom <= stroke {
            bands.push((left, bottom, right + 1, bottom_end));
        }
    } else {
        // A row of tanks can cover most of the bottom rail. Require both
        // side rails to end together. Each interruption must sit exactly
        // above a dark tank floor, with bare canvas below every visible run.
        let ends = |x| {
            (h.saturating_sub(margin.max(h * 3 / 100))..h)
                .rev()
                .find(|&y| matches(img.get_pixel(x, y).0))
        };
        if let Some(last) = ends(left).filter(|&y| y + 1 < h && Some(y) == ends(right)) {
            let mut start = last;
            let joined = |y| {
                matches(img.get_pixel(left_end, y).0)
                    && matches(img.get_pixel(right_start - 1, y).0)
            };
            while start > top_end && last + 1 - start <= stroke && joined(start - 1) {
                start -= 1;
            }
            let mut gaps = 0;
            let mut visible = 0;
            let mut in_gap = false;
            if joined(last)
                && last + 1 - start <= stroke
                && (left..=right).all(|x| {
                    let segment = matches(img.get_pixel(x, last).0);
                    let below = img.get_pixel(x, last + 1).0;
                    if segment {
                        visible += 1;
                        if below.iter().zip(canvas).any(|(&a, b)| a.abs_diff(b) > 6) {
                            return false;
                        }
                    } else {
                        gaps += u32::from(!in_gap);
                        if below != [0; 3] {
                            return false;
                        }
                    }
                    in_gap = !segment;
                    (start..last).all(|y| matches(img.get_pixel(x, y).0) == segment)
                })
                && gaps >= 2
                && visible >= w / 3
            {
                bands.push((left, start, right + 1, last + 1));
            }
        }
    }
    let explicit: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect || r.manual && !r.remove)
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .map(|r| r.to_pixel_rect(w, h))
        .collect();
    if bands.iter().any(|&(x, y, r, b)| {
        explicit
            .iter()
            .any(|&(a, c, d, e)| x < d && r > a && y < e && b > c)
    }) {
        return;
    }
    let semantic: Vec<_> = page
        .regions
        .iter()
        .filter(|r| {
            matches!(r.kind, Kind::Tag | Kind::Unit | Kind::Interlock)
                || crate::safety::is_safety(r)
        })
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .map(|r| r.to_pixel_rect(w, h))
        .collect();
    for (x, y, r, b) in bands {
        for j in y..b {
            for i in x..r {
                if matches(img.get_pixel(i, j).0)
                    && !semantic
                        .iter()
                        .any(|&(a, c, d, e)| a <= i && i < d && c <= j && j < e)
                {
                    img.put_pixel(i, j, Rgb(canvas));
                }
            }
        }
    }
}

/// Preserve process captions in the heading band, including automatic labels.
pub(crate) fn clean_title_toolbar(
    img: &mut RgbImage,
    page: &Page,
    end: u32,
    heading: Option<BoxN>,
) {
    let (w, h) = img.dimensions();
    if end == 0 || end >= h || end > h / 3 {
        return;
    }
    clean_viewport_frame(img, page, end);
    clean_navigation(img, page, end, heading);
    let Some(heading) = heading else {
        return;
    };
    let tone = crate::cv::Tone::new(img);
    let (x0, y0, x1, y1) = heading.to_pixel_rect(w, h);
    let pad = ((y1 - y0) / 10).clamp(1, 6);
    let keep = BoxN {
        x: x0.saturating_sub(pad) as f32 / w as f32,
        y: y0.saturating_sub(pad) as f32 / h as f32,
        w: ((x1 + pad).min(w) - x0.saturating_sub(pad)) as f32 / w as f32,
        h: ((y1 + pad).min(end) - y0.saturating_sub(pad)) as f32 / h as f32,
    };
    let station_label = |r: &crate::model::Region| {
        let text = r.text.trim().to_ascii_uppercase();
        r.kind == Kind::Label
            && !r.manual
            && r.confidence.unwrap_or(0.) >= 0.85
            && (matches!(text.as_str(), "MODULE" | "STATION" | "SAFEVIEW")
                || text.starts_with("CTRL:"))
    };
    let actions: Vec<_> = page
        .regions
        .iter()
        .filter(|r| station_label(r))
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .map(|rect| rect.to_pixel_rect(w, h))
        .filter(|&(_, top, _, bottom)| top < end && bottom <= end)
        .collect();
    if actions.is_empty() {
        return;
    }
    let mut protected: Vec<_> = page
        .regions
        .iter()
        .filter(|r| {
            r.kind == Kind::Protect
                || (r.manual && !r.remove)
                || matches!(r.kind, Kind::Tag | Kind::Unit | Kind::Interlock)
                || r.kind == Kind::Label && !r.remove && !station_label(r)
        })
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .collect();
    protected.push(keep);
    let mut samples = Vec::new();
    for y in y0..y1.min(end) {
        for x in (0..w).step_by((w as usize / 160).max(1)) {
            let p = img.get_pixel(x, y).0;
            if sat(p) <= 8 && (140..=245).contains(&tone.luma(p)) {
                samples.push(p);
            }
        }
    }
    let fill = median_rgb_of(&samples, tone.native([221; 3]));
    for y in 0..end {
        for x in 0..w {
            let toolbar = toolbar_pixel(img.get_pixel(x, y).0);
            let supported = actions.iter().any(|&(left, top, right, bottom)| {
                let height = bottom - top;
                let margin = if toolbar { 10 * height } else { 0 };
                (top..bottom).contains(&y)
                    && (left.saturating_sub(margin)..right.saturating_add(margin)).contains(&x)
            });
            if supported
                && !is_protected_pixel(x as usize, y as usize, w as usize, h as usize, &protected)
            {
                img.put_pixel(x, y, Rgb(fill));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Region, Source};

    fn station_with_viewport_frame(bottom: bool) -> RgbImage {
        let mut image = RgbImage::from_pixel(2000, 1000, Rgb([192; 3]));
        for y in 10..46 {
            for x in 0..2000 {
                image.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        for i in 0..13 {
            if i == 10 {
                continue;
            }
            for x in 1430 + i * 40..1442 + i * 40 {
                for y in 20..35 {
                    image.put_pixel(x, y, Rgb([150, 166, 172]));
                }
            }
        }
        image.put_pixel(1835, 28, Rgb([0; 3]));
        for y in 46..1000 {
            for x in [8, 9, 1990, 1991] {
                image.put_pixel(x, y, Rgb([0, 128, 128]));
            }
        }
        for y in 46..48 {
            for x in 8..1992 {
                image.put_pixel(x, y, Rgb([0, 128, 128]));
            }
        }
        if bottom {
            for y in 978..980 {
                for x in 8..1992 {
                    image.put_pixel(x, y, Rgb([0, 128, 128]));
                }
            }
        }
        // Process geometry and an internal symbol can cross or share the
        // perimeter color. Neither is evidence for an external frame.
        for x in 0..2000 {
            image.put_pixel(x, 450, Rgb([30; 3]));
        }
        for y in 600..620 {
            for x in 1200..1220 {
                image.put_pixel(x, y, Rgb([0, 128, 128]));
            }
        }
        image
    }

    #[test]
    fn tabs_and_subpixel_digit_do_not_hide_a_complete_navigation_row() {
        let mut img = station_with_viewport_frame(false);
        for x in 1650..1950 {
            img.put_pixel(x, 5, Rgb([100, 150, 220]));
        }
        for y in 24..32 {
            img.put_pixel(1834, y, Rgb([112, 127, 139]));
        }
        assert!(navigation(&img, 48).is_some());
        img.put_pixel(1835, 28, Rgb([221; 3]));
        assert!(navigation(&img, 48).is_none());
    }

    #[test]
    fn viewport_under_tanks_requires_matching_ends_and_intact_floors() {
        let page = Page::new(0, "frame".into(), Source::Image("frame.png".into()));
        let mut source = station_with_viewport_frame(true);
        for x in [8, 9, 1990, 1991] {
            for y in 980..1000 {
                source.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        for x in (40..450).chain(510..1200) {
            for y in 978..980 {
                source.put_pixel(x, y, Rgb([210; 3]));
            }
            source.put_pixel(x, 980, Rgb([0; 3]));
        }
        let mut clean = source.clone();
        clean_viewport_frame(&mut clean, &page, 46);
        for y in 978..=980 {
            for x in 8..1992 {
                let before = source.get_pixel(x, y).0;
                let expected = if before == [0, 128, 128] {
                    [192; 3]
                } else {
                    before
                };
                assert_eq!(clean.get_pixel(x, y).0, expected);
            }
        }
        for (x, y, p) in [
            (320, 980, [192; 3]),
            (8, 980, [0, 128, 128]),
            (530, 978, [0, 128, 128]),
        ] {
            let mut test = source.clone();
            test.put_pixel(x, y, Rgb(p));
            clean_viewport_frame(&mut test, &page, 46);
            assert_eq!(test.get_pixel(1500, 979).0, [0, 128, 128]);
        }
    }

    #[test]
    fn station_viewport_frame_requires_all_three_rails_and_preserves_process_pixels() {
        let page = Page::new(0, "frame".into(), Source::Image("frame.png".into()));
        for bottom in [false, true] {
            let mut image = station_with_viewport_frame(bottom);
            let source = image.clone();
            clean_viewport_frame(&mut image, &page, 46);
            let mut changed = 0;
            for y in 0..1000 {
                for x in 0..2000 {
                    let before = source.get_pixel(x, y).0;
                    let after = image.get_pixel(x, y).0;
                    let rail = (46..1000).contains(&y)
                        && ([8, 9, 1990, 1991].contains(&x)
                            || (46..48).contains(&y) && (8..1992).contains(&x)
                            || bottom && (978..980).contains(&y) && (8..1992).contains(&x));
                    if rail && before == [0, 128, 128] {
                        assert_eq!(after, [192; 3], "frame at ({x}, {y})");
                        changed += 1;
                    } else {
                        assert_eq!(after, before, "process at ({x}, {y})");
                    }
                }
            }
            assert!(changed > 7000);
        }
        for defect in ["pagination", "left", "right", "top", "thick", "interior"] {
            let mut image = station_with_viewport_frame(false);
            match defect {
                "pagination" => image.put_pixel(1835, 28, Rgb([221; 3])),
                "left" | "right" => {
                    let x0 = if defect == "left" { 8 } else { 1990 };
                    for y in 48..1000 {
                        for x in x0..x0 + 2 {
                            image.put_pixel(x, y, Rgb([192; 3]));
                        }
                    }
                }
                "top" => {
                    for y in 46..48 {
                        for x in 10..1990 {
                            image.put_pixel(x, y, Rgb([192; 3]));
                        }
                    }
                }
                "thick" => {
                    for y in 46..60 {
                        for x in 8..1992 {
                            image.put_pixel(x, y, Rgb([0, 128, 128]));
                        }
                    }
                }
                "interior" => {
                    for y in 48..1000 {
                        for x in [8, 9, 1990, 1991] {
                            image.put_pixel(x, y, Rgb([192; 3]));
                        }
                        for x in [200, 201, 1798, 1799] {
                            image.put_pixel(x, y, Rgb([0, 128, 128]));
                        }
                    }
                }
                _ => unreachable!(),
            }
            let source = image.clone();
            clean_viewport_frame(&mut image, &page, 46);
            assert_eq!(image, source, "incomplete frame: {defect}");
        }
    }

    #[test]
    fn station_viewport_frame_respects_explicit_and_semantic_protection() {
        let source = station_with_viewport_frame(true);
        let region = |kind: Kind, manual: bool| -> Region {
            serde_json::from_value(serde_json::json!({
                "kind":kind,"manual":manual,"remove":false,"text":"keep",
                "rect":{"x":0.0035,"y":0.5,"w":0.002,"h":0.025}
            }))
            .unwrap()
        };
        for (kind, manual) in [(Kind::Protect, false), (Kind::Label, true)] {
            let mut page = Page::new(0, "frame".into(), Source::Image("frame.png".into()));
            page.regions.push(region(kind, manual));
            let mut image = source.clone();
            clean_viewport_frame(&mut image, &page, 46);
            assert_eq!(image, source, "explicit protection vetoes cleanup");
        }
        for kind in [Kind::Tag, Kind::Unit, Kind::Interlock, Kind::Alarm] {
            let mut page = Page::new(0, "frame".into(), Source::Image("frame.png".into()));
            page.regions.push(region(kind, false));
            let mut image = source.clone();
            clean_viewport_frame(&mut image, &page, 46);
            assert_eq!(image.get_pixel(8, 510), source.get_pixel(8, 510));
            assert_eq!(image.get_pixel(8, 550).0, [192; 3]);
            assert_eq!(image.get_pixel(1210, 610), source.get_pixel(1210, 610));
            assert_eq!(image.get_pixel(8, 450), source.get_pixel(8, 450));
        }
    }

    #[test]
    fn navigation_needs_a_complete_pattern_and_respects_protection() {
        let mut image = RgbImage::from_pixel(2000, 1000, Rgb([192; 3]));
        for y in 10..46 {
            for x in 0..2000 {
                image.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        let mut page = Page::new(0, "controls".into(), Source::Image("fixture.png".into()));
        let heading = BoxN {
            x: 0.3,
            y: 0.02,
            w: 0.1,
            h: 0.017,
        };
        image.put_pixel(613, 30, Rgb([0; 3]));
        for i in 0..13 {
            if i == 10 {
                continue;
            }
            for x in 1430 + i * 40..1442 + i * 40 {
                for y in 20..35 {
                    image.put_pixel(x, y, Rgb([150, 166, 172]));
                }
            }
        }
        assert!(navigation(&image, 46).is_none());
        image.put_pixel(1835, 28, Rgb([0; 3]));
        let original = image.clone();
        assert_eq!(navigation(&image, 46).unwrap().top, 10);
        // Thin red tab edges can be darker than the heading threshold.
        let mut tabs = image.clone();
        for y in 0..12 {
            for x in [110, 111, 440, 441] {
                tabs.put_pixel(x, y, Rgb([238, 49, 36]));
            }
        }
        assert_eq!(navigation(&tabs, 46).unwrap().top, 12);
        let mut isolated = image.clone();
        isolated.put_pixel(110, 10, Rgb([238, 49, 36]));
        assert_eq!(navigation(&isolated, 46).unwrap().top, 10);
        tabs.put_pixel(160, 10, Rgb([0; 3]));
        assert_eq!(navigation(&tabs, 46).unwrap().top, 10);
        // A second header increases the scan end and must never clip text.
        assert_eq!(navigation(&image, 73).unwrap().top, 10);
        for (text, removed) in [
            ("④ R G RR", true),
            ("④ R LCP RR", false),
            ("B R G RR", false),
        ] {
            let mut copy = image.clone();
            page.regions.push(serde_json::from_value(serde_json::json!({"text":text,"kind":"Label","rect":{"x":0.75,"y":0.02,"w":0.05,"h":0.015}})).unwrap());
            clean_navigation(&mut copy, &page, 46, Some(heading));
            assert_eq!(copy.get_pixel(1835, 28).0 == [221; 3], removed);
            page.regions.clear();
        }
        let mut no_ocr = image.clone();
        clean_title_toolbar(&mut no_ocr, &page, 46, None);
        assert_eq!(no_ocr.get_pixel(613, 30).0, [0; 3]);
        assert_eq!(no_ocr.get_pixel(1835, 28).0, [221; 3]);
        page.regions.push(serde_json::from_value(serde_json::json!({"text":"static","kind":"Protect","rect":{"x":0.71,"y":0.02,"w":0.05,"h":0.025}})).unwrap());
        clean_title_toolbar(&mut image, &page, 46, Some(heading));
        assert_eq!(image, original);
        page.regions.clear();
        clean_title_toolbar(&mut image, &page, 46, Some(heading));
        assert_eq!(image.get_pixel(1835, 28).0, [221; 3]);
        assert_eq!(image.get_pixel(613, 30).0, [0; 3]);
        assert_eq!(image.get_pixel(1450, 47).0, [192; 3]);
        assert_eq!(residual_title_toolbar_pixels(&image, 46, &[]), 0);
        let mut image = original.clone();
        image.put_pixel(1690, 27, Rgb([25; 3]));
        assert!(navigation(&image, 46).is_none());
    }

    #[test]
    fn toolbar_requires_real_channel_contrast_even_near_white() {
        for gray in 0..=255 {
            assert!(!toolbar_pixel([gray; 3]), "neutral {gray}");
        }
        for pixel in [
            [255; 3],
            [254, 255, 255],
            [251, 255, 255],
            [250, 254, 255],
            [246, 250, 255],
            [245, 249, 254],
            [245, 248, 255],
            [99, 120, 140],
        ] {
            assert!(!toolbar_pixel(pixel), "insufficient contrast: {pixel:?}");
        }
        for pixel in [
            [100, 104, 110],
            [140, 165, 180],
            [244, 248, 254],
            [245, 249, 255],
        ] {
            assert!(toolbar_pixel(pixel), "real blue contrast: {pixel:?}");
        }
    }

    #[test]
    fn toolbar_qa_counts_blue_residue_without_counting_white_title_antialiasing() {
        let mut image = RgbImage::from_pixel(100, 60, Rgb([192; 3]));
        for gray in 0u16..=255 {
            image.put_pixel(
                68 + u32::from(gray % 32),
                u32::from(gray / 32),
                Rgb([gray as u8; 3]),
            );
        }
        assert_eq!(residual_title_toolbar_pixels(&image, 12, &[]), 0);
        assert_eq!(
            run_qa_gate(&image, image.dimensions(), 12).residual_toolbar_pixels,
            0
        );
        for (x, color) in [
            (70, [140, 165, 180]),
            (71, [245, 249, 255]),
            (72, [100, 104, 110]),
        ] {
            image.put_pixel(x, 10, Rgb(color));
        }
        image.put_pixel(73, 10, Rgb([250, 254, 255]));
        image.put_pixel(20, 10, Rgb([140, 165, 180]));
        image.put_pixel(80, 30, Rgb([140, 165, 180]));
        assert_eq!(residual_title_toolbar_pixels(&image, 12, &[]), 3);
        let protected = BoxN {
            x: 0.7,
            y: 10. / 60.,
            w: 0.01,
            h: 1. / 60.,
        };
        assert_eq!(residual_title_toolbar_pixels(&image, 12, &[protected]), 2);
        assert_eq!(
            run_qa_gate(&image, image.dimensions(), 12).residual_toolbar_pixels,
            3
        );
        for x in 74..78 {
            image.put_pixel(x, 10, Rgb([140, 165, 180]));
        }
        let qa = run_qa_gate(&image, image.dimensions(), 12);
        assert_eq!(qa.residual_toolbar_pixels, 7);
        assert!(qa.experion_chrome_detected);
        assert!(!qa.passed);
    }

    #[test]
    fn confirmed_toolbar_preserves_group_labels_and_unclassified_header_ink() {
        let mut img = RgbImage::from_pixel(1000, 400, Rgb([192; 3]));
        for y in 0..32 {
            for x in 0..1000 {
                img.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        for y in 8..22 {
            for x in 300..480 {
                img.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        for y in 8..22 {
            for x in 740..790 {
                img.put_pixel(x, y, Rgb([40; 3]));
            }
        }
        for x in [700, 850, 910] {
            for y in 10..18 {
                for xx in x..x + 8 {
                    img.put_pixel(xx, y, Rgb([140, 165, 180]));
                }
            }
        }
        let mut page = Page::new(0, "neutral".into(), Source::Image("neutral.png".into()));
        page.regions.push(Region {
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "MODULE".into(),
            kind: Kind::Label,
            rect: BoxN {
                x: 0.74,
                y: 0.02,
                w: 0.05,
                h: 0.035,
            },
        });
        let mut group = page.regions[0].clone();
        group.uid = crate::model::new_region_id();
        group.text = "GROUP A".into();
        group.rect.x = 0.8;
        page.regions.push(group);
        img.put_pixel(805, 14, Rgb([30; 3]));
        img.put_pixel(54, 14, Rgb([30; 3]));
        assert!(residual_title_toolbar_pixels(&img, 32, &[]) > 0);
        clean_title_toolbar(
            &mut img,
            &page,
            32,
            Some(BoxN {
                x: 0.3,
                y: 0.02,
                w: 0.18,
                h: 0.035,
            }),
        );
        assert_eq!(residual_title_toolbar_pixels(&img, 32, &[]), 0);
        assert_eq!(img.get_pixel(710, 14).0, [221; 3]);
        assert_eq!(img.get_pixel(400, 14).0, [20; 3]);
        assert_eq!(img.get_pixel(760, 14).0, [221; 3]);
        assert_eq!(img.get_pixel(805, 14).0, [30; 3]);
        assert_eq!(img.get_pixel(54, 14).0, [30; 3]);
        assert_eq!(img.get_pixel(710, 70).0, [192; 3]);
    }
}
