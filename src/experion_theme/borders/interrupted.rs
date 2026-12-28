use super::*;

/// Admit a solid cyan run only when it continues across two narrow,
/// uninterrupted signal strokes. Keep the strokes out of the colour mask.
pub(super) fn between_signals(
    src: &RgbImage,
    scale: crate::cv::Scale,
    [left, top, right, bottom]: [usize; 4],
) -> bool {
    let width = right - left + 1;
    let height = bottom - top + 1;
    let lead = scale.pixels(2.);
    let gap = scale.pixels(3.) - 1;
    if height > lead
        || width < scale.pixels(8.)
        || left <= gap + lead
        || right + gap + lead >= src.width() as usize
        || top < lead
        || bottom + lead >= src.height() as usize
    {
        return false;
    }
    let at = |x: usize, y: usize| src.get_pixel(x as u32, y as u32).0;
    let cyan = at(left, top);
    let [r, g, b] = cyan;
    if g.abs_diff(b) > 12 || g.min(b).saturating_sub(r) < 65 {
        return false;
    }
    for step in [-1isize, 1] {
        let column = |d: usize| if step < 0 { left - d } else { right + d };
        let Some(end) = (1..=gap + 1).find(|&d| at(column(d), top) == cyan) else {
            return false;
        };
        if end == 1
            || !(1..end).all(|d| {
                let x = column(d);
                let ink = at(x, top);
                sat(ink) <= 8
                    && luma(ink) <= 120
                    && (top - lead..=bottom + lead).all(|y| at(x, y) == ink)
            })
            || !(end..end + lead).all(|d| (top..=bottom).all(|y| at(column(d), y) == cyan))
        {
            return false;
        }
    }
    (top..=bottom).all(|y| (left..=right).all(|x| at(x, y) == cyan))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_signal_crossings_split_one_open_readout_frame_into_three() {
        let mut source = RgbImage::from_pixel(1024, 360, Rgb([192; 3]));
        let cyan = [0, 191, 191];
        for y in 100..184 {
            for x in 100..521 {
                let edge = match y {
                    100..=102 => (106..514).contains(&x),
                    103..=105 | 178..=180 => (103..106).contains(&x) || (514..517).contains(&x),
                    181..=183 => (106..198).contains(&x) || (327..514).contains(&x),
                    _ => !(103..517).contains(&x),
                };
                if edge {
                    source.put_pixel(x, y, Rgb(cyan));
                }
            }
        }
        for x in (159..162).chain(248..251) {
            for y in 80..112 {
                source.put_pixel(x, y, Rgb([95; 3]));
            }
        }
        for x in 198..327 {
            source.put_pixel(x, 181, Rgb([100; 3]));
        }
        for x in 360..411 {
            source.put_pixel(x, 141, Rgb([0; 3]));
        }
        let mut page = Page::new(
            0,
            "crossings".into(),
            crate::model::Source::Image("test".into()),
        );
        page.regions.push(
            serde_json::from_value(serde_json::json!({
                "kind":"Unit", "text":"m3/hr", "confidence":1.,
                "rect":{"x":0.35,"y":0.34,"w":0.05,"h":38./360.}
            }))
            .unwrap(),
        );
        assert_eq!(source.pixels().filter(|p| p.0 == cyan).count(), 2583);
        let mut cleaned = source.clone();
        remove_colored_borders(&mut cleaned, &page, &Settings::default());
        for (x, y, p) in source.enumerate_pixels() {
            let expected = if p.0 == cyan { [192; 3] } else { p.0 };
            assert_eq!(cleaned.get_pixel(x, y).0, expected, "at {x},{y}");
        }
        let scale = crate::cv::Scale::for_page(1024, 360, &page);
        source.put_pixel(160, 99, Rgb([192; 3]));
        assert!(!between_signals(&source, scale, [162, 100, 247, 102]));
    }
}
