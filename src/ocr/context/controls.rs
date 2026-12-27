//! Captions and readbacks can contain the same words. Identify the caption
//! column from its neighbours before considering any feedback field.
use super::*;

fn reliable(r: &Region) -> bool {
    !r.manual
        && r.rect.valid()
        && r.confidence.unwrap_or_default() >= 0.90
        && r.review_choice.is_none()
}

pub(super) fn protect_captions(rows: &mut [Region], size: (u32, u32)) {
    let legend = rows.iter().any(|r| {
        reliable(r)
            && matches!(r.kind, Kind::Tag | Kind::Label)
            && r.text.split_whitespace().any(|word| {
                matches!(
                    word.trim_matches(|c: char| !c.is_alphabetic())
                        .to_ascii_uppercase()
                        .as_str(),
                    "LEGEND" | "LEGENDS" | "LEGENDA" | "LEGENDAS"
                )
            })
    });
    for i in 0..rows.len() {
        let v = &rows[i];
        if !reliable(v) || v.removal_requested || !matches!(v.kind, Kind::Status | Kind::Label) {
            continue;
        }
        let b = v.rect;
        let glyph = b.h * size.1 as f32 / size.0 as f32;
        let dx = |r: &Region| (r.rect.x - b.x) / glyph;
        let dy = |r: &Region| (r.rect.y - b.y) / b.h;
        let labels = || {
            rows.iter()
                .filter(|r| reliable(r) && r.kind == Kind::Label && !r.remove)
        };
        let aligned = |s: &str, lo: f32, hi: f32| {
            labels().any(|r| r.text.trim() == s && dx(r).abs() < 0.35 && (lo..hi).contains(&dy(r)))
        };
        let caption = match v.text.trim() {
            // Both options appear concurrently under one title. Neither
            // caption is the changing state of the neighbouring selector.
            "AUTO" if v.kind == Kind::Label && !v.remove => labels().any(|manual| {
                manual.text.trim() == "MANUAL"
                    && dy(manual).abs() < 0.25
                    && (5.0..20.).contains(&dx(manual))
                    && labels().any(|heading| {
                        heading.text.trim().ends_with(" SELECTION")
                            && (-4.0..-1.0).contains(&dy(heading))
                            && dx(heading).abs() < 1.
                            && heading.rect.x + heading.rect.w >= manual.rect.x + manual.rect.w
                    })
            }),
            "BAD" if legend => {
                // A caption column spans multiple rows of descriptive text.
                // Do not infer its column from an instrument state on its right.
                let described = |lo: f32, hi: f32| {
                    labels().any(|r| {
                        dx(r).abs() < 0.35
                            && (lo..hi).contains(&dy(r))
                            && r.text.chars().filter(|c| c.is_alphabetic()).count() >= 5
                            && r.rect.w >= b.w
                    })
                };
                described(-13., -1.5) && described(1.5, 13.)
            }
            "Error" if legend => aligned("Configuration", -1.6, -0.6),
            "Alarm" if legend => {
                aligned("Disabled", 0.6, 1.6)
                    || (aligned("PV Normal", -4.5, -2.) && aligned("BadPV", 2., 4.5))
            }
            _ => false,
        };
        if caption {
            let r = &mut rows[i];
            r.kind = Kind::Label;
            r.review_choice = Some(ReviewChoice::Keep);
            r.remove = false;
        }
    }
}

// On a level loop, an over-wide percent box may span the empty area up
// to the mode badge. Require the two tags to identify the same loop,
// a verified number, a compact reversed cell and the original blank
// separator. Only trim empty background from the automatic unit box.
fn level_cell(rgb: &RgbImage, rows: &[Region], i: usize) -> Option<(BoxN, usize, f32)> {
    let v = &rows[i];
    let (w, h) = rgb.dimensions();
    let b = v.rect;
    let g = b.h * h as f32;
    if !(16.0..=88.).contains(&g) || b.w * w as f32 > 1.5 * g {
        return None;
    }
    let dx = |r: &Region| (r.rect.x - b.x) * w as f32 / g;
    let dy = |r: &Region| (r.rect.y - b.y) / b.h;
    let tags = || {
        rows.iter()
            .filter(|r| reliable(r) && r.kind == Kind::Tag && !r.remove)
    };
    let mut loops = tags().filter(|tag| {
        (-2.4..-1.0).contains(&dy(tag))
            && (-4.0..0.).contains(&dx(tag))
            && tag.rect.x + tag.rect.w > b.x
            && tag.text.strip_prefix("LIC-").is_some_and(|id| {
                id.len() >= 7
                    && normalize_tag(&tag.text).is_some()
                    && tags().any(|valve| {
                        (1.5..3.2).contains(&dy(valve))
                            && (-8.0..-2.0).contains(&dx(valve))
                            && valve.text.strip_prefix("LV-") == Some(id)
                    })
            })
    });
    loops.next()?;
    if loops.next().is_some() {
        return None;
    }
    let cell = crate::cv::mode_cell::gray_cell(rgb, b)?;
    if cell.iou(b) < 0.55 || crate::cv::mode_cell::adjacent_star(rgb, cell).is_some() {
        return None;
    }
    let mut units = rows.iter().enumerate().filter(|(_, r)| {
        !r.manual
            && !r.remove
            && r.rect.valid()
            && r.kind == Kind::Unit
            && r.text.trim() == "%"
            && r.confidence.unwrap_or_default() >= 0.90
            && matches!(r.review_choice, None | Some(ReviewChoice::Keep))
            && dy(r).abs() < 0.35
            && (-5.0..-2.).contains(&dx(r))
            && ((r.rect.x + r.rect.w - cell.x) * w as f32).abs() < g * 0.2
    });
    let (idx, u) = units.next()?;
    if units.next().is_some()
        || !rows.iter().any(|r| {
            !r.manual
                && r.kind == Kind::Value
                && r.numeric_only
                && r.independently_confirmed
                && r.remove
                && r.confidence.unwrap_or_default() >= 0.9
                && dy(r).abs() < 0.3
                && (0.0..0.75).contains(&((u.rect.x - r.rect.x - r.rect.w) * w as f32 / g))
        })
    {
        return None;
    }
    if rows
        .iter()
        .enumerate()
        .any(|(j, r)| j != i && j != idx && r.rect.iou(cell) > 0.)
    {
        return None;
    }
    let (start, top, _, bottom) = u.rect.to_pixel_rect(w, h);
    let end = (cell.x * w as f32).round() as u32;
    let blank = |x| (top..bottom).all(|y| rgb.get_pixel(x, y).0 == [221; 3]);
    let ink = (start..end).rev().find(|&x| !blank(x))?;
    let pad = (g / 6.).ceil() as u32;
    if end - ink < g as u32 || ink - start < pad * 2 || ink - start > g as u32 * 2 {
        return None;
    }
    Some((cell, idx, (ink + 1 + pad) as f32 / w as f32 - u.rect.x))
}

pub(in crate::ocr) fn level_modes(
    rgb: &RgbImage,
    rows: &mut [Region],
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    let mut budget = 16;
    for i in 0..rows.len() {
        let v = &rows[i];
        if v.manual
            || v.kind != Kind::Label
            || v.remove
            || v.removal_requested
            || !v.rect.valid()
            || v.review_choice != Some(ReviewChoice::Pending)
            || v.confidence.unwrap_or_default() < 0.95
            || v.text.trim() != "M"
        {
            continue;
        }
        let Some((cell, idx, width)) = level_cell(rgb, rows, i) else {
            continue;
        };
        if budget == 0 {
            break;
        }
        budget -= 1;
        let Some((word, score)) = field_checks::reread(models, rgb, cell, cancel)? else {
            continue;
        };
        if word != "M" {
            continue;
        }
        rows[idx].rect.w = width;
        let mode = &mut rows[i];
        mode.rect = cell;
        mode.kind = Kind::Status;
        mode.confidence = Some(score);
        mode.independently_confirmed = true;
        mode.remove = true;
        mode.review_choice = None;
    }
    Ok(())
}

// An alarm limit belongs outside the valve frame. A weak H entirely
// inside the percent glyph is only a candidate for deduplication. Require
// the original valve boundary on both sides of the lower-right corner,
// its tag and a fresh two-pass read of the whole position.
fn position_shadow(rgb: &RgbImage, rows: &[Region], v: &Region) -> Option<BoxN> {
    if v.kind != Kind::Alarm
        || v.text.trim() != "H"
        || v.independently_confirmed
        || v.manual
        || v.review_choice.is_some()
        || v.remove
        || v.removal_requested
        || !v.confidence.is_some_and(|c| (0.0..0.6).contains(&c))
        || !v.rect.valid()
    {
        return None;
    }
    let (w, h) = rgb.dimensions();
    let mut hits = rows.iter().filter(|r| {
        reliable(r)
            && r.kind == Kind::Status
            && r.remove
            && r.independently_confirmed
            && r.confidence.unwrap_or_default() >= 0.98
            && r.text.trim() == "0%"
            && v.rect.x >= r.rect.x + 0.4 * r.rect.w
            && v.rect.y >= r.rect.y
            && v.rect.x + v.rect.w <= r.rect.x + r.rect.w
            && v.rect.y + v.rect.h <= r.rect.y + r.rect.h
    });
    let whole = hits.next()?;
    if hits.next().is_some()
        || rows
            .iter()
            .any(|r| (r.manual || r.kind == Kind::Protect) && r.rect.iou(whole.rect) > 0.)
    {
        return None;
    }
    let b = whole.rect;
    let (x, y, r, d) = b.to_pixel_rect(w, h);
    let g = d - y;
    if !(16..=64).contains(&g)
        || !(g..=g * 5 / 2).contains(&(r - x))
        || !rows.iter().any(|t| {
            reliable(t)
                && t.kind == Kind::Tag
                && t.text.starts_with("PV-")
                && normalize_tag(&t.text).is_some()
                && (4.0..8.).contains(&((b.y - t.rect.y) / b.h))
                && t.rect.x < b.x
                && t.rect.x + t.rect.w > b.x + b.w
        })
    {
        return None;
    }
    let rim = |a, j| rgb.get_pixel(a, j).0 == [255, 198, 39];
    let right = (r..(r + g * 2).min(w)).find(|&i| (y..d).all(|j| rim(i, j)))?;
    let bottom = (d..(d + g * 2).min(h)).find(|&j| (x..r).all(|i| rim(i, j)))?;
    (right - r >= g / 4 && bottom - d >= g / 4).then_some(b)
}

pub(in crate::ocr) fn dedup_positions(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    let mut redundant = Vec::new();
    let mut budget = 8;
    for (i, v) in rows.iter().enumerate() {
        if budget == 0 {
            break;
        }
        let Some(field) = position_shadow(rgb, rows, v) else {
            continue;
        };
        budget -= 1;
        if field_checks::reread(models, rgb, field, cancel)?
            .is_some_and(|(text, conf)| text == "0%" && conf >= 0.98)
        {
            redundant.push(i);
        }
    }
    for i in redundant.into_iter().rev() {
        rows.remove(i);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn token(s: &str, k: Kind, x: u32, y: u32, w: u32, h: u32) -> Region {
        serde_json::from_value(
            serde_json::json!({"text":s,"kind":k,"confidence":0.99,"remove":false,
    "rect":{"x":x as f32/512.,"y":y as f32/512.,"w":w as f32/512.,"h":h as f32/512.}}),
        )
        .unwrap()
    }
    #[test]
    fn example_caption_needs_a_legend_and_an_aligned_column() {
        let mut rows = [
            token("BAD", Kind::Status, 90, 300, 40, 20),
            token("High Alarm", Kind::Label, 91, 110, 90, 20),
            token("Execution", Kind::Label, 92, 400, 80, 20),
            token("BAD", Kind::Status, 290, 300, 40, 20),
            token("LEGEND PAGE", Kind::Label, 40, 20, 180, 20),
        ];
        let original = rows.clone();
        protect_captions(&mut rows[..4], (512, 512));
        assert_eq!(rows, original);
        protect_captions(&mut rows, (512, 512));
        assert_eq!(rows[0].kind, Kind::Label);
        assert_eq!(rows[0].review_choice, Some(ReviewChoice::Keep));
        assert_eq!(rows[1..], original[1..]);
    }
    #[test]
    fn selection_title_needs_both_options() {
        let mut rows = [
            token("AUTO", Kind::Label, 60, 140, 60, 20),
            token("UCP SELECTION", Kind::Label, 56, 90, 350, 20),
            token("MANUAL", Kind::Label, 320, 141, 80, 20),
        ];
        let original = rows.clone();
        protect_captions(&mut rows[..2], (512, 512));
        assert_eq!(rows, original);
        protect_captions(&mut rows, (512, 512));
        assert_eq!(rows[0].review_choice, Some(ReviewChoice::Keep));
        assert_eq!(rows[1..], original[1..]);
    }
    #[test]
    fn extended_unit_requires_the_same_loop_and_an_unbroken_gap() {
        let mut rgb = RgbImage::from_pixel(512, 512, Rgb([221; 3]));
        for j in 190..238 {
            for i in 300..344 {
                rgb.put_pixel(i, j, Rgb([128; 3]));
            }
            for i in 140..172 {
                rgb.put_pixel(i, j, Rgb([0; 3]));
            }
        }
        let mut rows = [
            token("M", Kind::Label, 300, 196, 42, 42),
            token("LIC-1234-04", Kind::Tag, 180, 130, 200, 40),
            token("LV-1234-04", Kind::Tag, 80, 292, 180, 40),
            token("%", Kind::Unit, 134, 190, 166, 52),
            token("7", Kind::Value, 90, 196, 38, 40),
        ];
        rows[0].review_choice = Some(ReviewChoice::Pending);
        rows[4].numeric_only = true;
        rows[4].independently_confirmed = true;
        rows[4].remove = true;
        let (_, idx, width) = level_cell(&rgb, &rows, 0).unwrap();
        assert_eq!(idx, 3);
        assert!((40.0..60.).contains(&(width * 512.)));
        for case in 0..5 {
            let mut changed = rows.clone();
            match case {
                0 => changed[2].text = "LV-1234-05".into(),
                1 => changed[3].manual = true,
                2 => changed[4].independently_confirmed = false,
                3 => changed[3].review_choice = Some(ReviewChoice::Pending),
                _ => rgb.put_pixel(280, 204, Rgb([95; 3])),
            }
            assert!(level_cell(&rgb, &changed, 0).is_none());
        }
    }
    #[test]
    fn high_limit_outside_the_percent_sign_is_not_a_shadow() {
        let mut rgb = RgbImage::from_pixel(512, 512, Rgb([192; 3]));
        let mut rows = [
            token("H", Kind::Alarm, 230, 310, 24, 20),
            token("0%", Kind::Status, 200, 300, 56, 32),
            token("PV-1234-10A", Kind::Tag, 80, 120, 220, 40),
        ];
        rows[0].confidence = Some(0.54);
        rows[1].remove = true;
        rows[1].independently_confirmed = true;
        assert!(position_shadow(&rgb, &rows, &rows[0]).is_none());
        for x in 165..276 {
            rgb.put_pixel(x, 354, Rgb([255, 198, 39]));
        }
        for y in 270..354 {
            rgb.put_pixel(276, y, Rgb([255, 198, 39]));
        }
        assert_eq!(position_shadow(&rgb, &rows, &rows[0]), Some(rows[1].rect));
        for case in 0..8 {
            let mut changed = rows.clone();
            match case {
                0 => changed[0].confidence = Some(0.96),
                1 => changed[0].manual = true,
                2 => changed[0].review_choice = Some(ReviewChoice::Keep),
                3 => changed[0].independently_confirmed = true,
                4 => changed[0].rect.x += 0.08,
                5 => changed[1].independently_confirmed = false,
                6 => changed[2].text = "PI-1234-10A".into(),
                _ => changed[0].text = "HH".into(),
            }
            assert!(position_shadow(&rgb, &changed, &changed[0]).is_none());
        }
    }

    #[test]
    fn continuation_label_requires_the_arrow_and_safety_marker() {
        let mut rgb = RgbImage::from_pixel(512, 512, Rgb([192; 3]));
        let mut rows = [
            token("B", Kind::Label, 256, 128, 30, 36),
            token("SDV-1010-03", Kind::Tag, 40, 225, 226, 40),
            token("PSD", Kind::Interlock, 109, 282, 84, 40),
        ];
        rows[0].review_choice = Some(ReviewChoice::Pending);
        for i in 0..6 {
            for x in 116 + i * 20..122 + i * 20 {
                for y in 154..160 {
                    rgb.put_pixel(x, y, Rgb([128; 3]));
                }
            }
        }
        resolve(&mut rows, &rgb);
        assert_eq!(rows[0].review_choice, Some(ReviewChoice::Pending));
        for y in 0..32 {
            let width = 18 - y / 2;
            for x in 119 - width..=119 + width {
                rgb.put_pixel(x, 188 + y, Rgb([128; 3]));
            }
        }
        resolve(&mut rows[..2], &rgb);
        assert_eq!(rows[0].review_choice, Some(ReviewChoice::Pending));
        resolve(&mut rows, &rgb);
        assert_eq!(rows[0].review_choice, Some(ReviewChoice::Keep));
        assert!(!rows[0].remove);
    }
    #[test]
    fn dashed_motor_feed_requires_matching_tags_and_end_caps() {
        let mut rgb = RgbImage::from_pixel(512, 512, Rgb([192; 3]));
        let mut rows = [
            token("M", Kind::Label, 232, 256, 48, 44),
            token("CM-1010A", Kind::Tag, 160, 28, 190, 36),
            token("XY-1010B-01", Kind::Tag, 175, 351, 230, 40),
        ];
        rows[0].review_choice = Some(ReviewChoice::Pending);
        for y in 230..326 {
            for x in 142..370 {
                let fill = if (145..367).contains(&x) && (233..323).contains(&y) {
                    210
                } else {
                    0
                };
                rgb.put_pixel(x, y, Rgb([fill; 3]));
            }
        }
        for y in 205..227 {
            rgb.put_pixel(256, y, Rgb([95; 3]));
        }
        for y in 266..290 {
            for x in [120, 391] {
                rgb.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        resolve(&mut rows, &rgb);
        assert_eq!(rows[0].review_choice, Some(ReviewChoice::Pending));
        rows[2].text = "XY-1010A-01".into();
        resolve(&mut rows, &rgb);
        assert_eq!(rows[0].review_choice, Some(ReviewChoice::Keep));
        rows[0].review_choice = Some(ReviewChoice::Pending);
        for y in 266..290 {
            rgb.put_pixel(120, y, Rgb([192; 3]));
        }
        resolve(&mut rows, &rgb);
        assert_eq!(rows[0].review_choice, Some(ReviewChoice::Pending));
    }
}
