//! Captured meter cells can arrive as a single label, e.g. an "O" in
//! place of zero. Locate both spans in the raster before assigning roles.
use super::*;
use crate::model::ReviewChoice;

fn expected_unit(caption: &str) -> Option<&'static str> {
    match caption
        .trim()
        .to_ascii_uppercase()
        .replace([' ', '.'], "")
        .as_str()
    {
        "PHASEANGLE" => Some("DEGRE"),
        "DIFFVOLTS" => Some("V"),
        "DIFFFREQ" | "DIFFFREO" | "GENFREQUENCY" | "BUSFREQUENCY" => Some("Hz"),
        "SPEED" | "SPEEDREF" => Some("RPM"),
        "GENVOLTAGE" | "BUSVOLTAGE" => Some("KV"),
        "REACTIVEPOWER" => Some("MVAR"),
        _ => None,
    }
}
fn number(text: &str, unit: &str) -> Option<String> {
    let raw = text
        .split_whitespace()
        .collect::<String>()
        .to_ascii_uppercase();
    let u = unit.to_ascii_uppercase();
    let s = raw
        .strip_suffix(&u)
        .or_else(|| (u == "HZ").then(|| raw.strip_suffix('Z')).flatten())?;
    let s = s.replace('O', "0");
    (numeric::is_standalone_numeric(&s) && s.bytes().any(|b| b.is_ascii_digit())).then_some(s)
}
fn split(rgb: &RgbImage, area: BoxN) -> Option<(BoxN, BoxN)> {
    let (w, h) = rgb.dimensions();
    let (x, y, c, b) = area.to_pixel_rect(w, h);
    let g = b - y;
    if !(16..=110).contains(&g)
        || c - x < g
        || c - x > g * 8
        || x < 6
        || c + 6 > w
        || y < g / 3
        || b + g / 3 > h
    {
        return None;
    }
    let light = |i, j| {
        let p = rgb.get_pixel(i, j).0;
        crate::pixel_ops::px_sat(p) <= 16 && crate::pixel_ops::luma(p) >= 202
    };
    if !(y - g / 3..=y + g / 5).any(|j| (x..c).all(|i| light(i, j)))
        || !(b - g / 5..b + g / 3).any(|j| (x..c).all(|i| light(i, j)))
    {
        return None;
    }
    let cols: Vec<u32> = (x..c)
        .filter(|&i| {
            (y..b)
                .filter(|&j| crate::pixel_ops::luma(rgb.get_pixel(i, j).0) < 127)
                .count()
                >= 2
        })
        .collect();
    let left = *cols.first()?;
    let right = cols.last()? + 1;
    let pair = cols
        .windows(2)
        .filter(|v| v[0] - left >= g / 3 && right - v[1] >= g / 3)
        .max_by_key(|v| v[1] - v[0])?;
    if pair[1] - pair[0] < g / 5 || pair[1] - pair[0] < 6 || pair[1] - pair[0] > g {
        return None;
    }
    let cut = (pair[0] + pair[1]) / 2;
    let rect = |a, d| BoxN {
        x: a as f32 / w as f32,
        y: area.y,
        w: (d - a) as f32 / w as f32,
        h: area.h,
    };
    Some((rect(left - 3, cut), rect(cut + 1, right + 3)))
}

pub(super) fn apply(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    let (w, h) = rgb.dimensions();
    let mut extra = vec![];
    let mut budget = 24;
    for i in 0..rows.len() {
        let r = &rows[i];
        if r.kind != Kind::Label
            || r.manual
            || r.review_choice.is_some()
            || r.remove
            || r.removal_requested
            || r.confidence.unwrap_or_default() < 0.82
            || !r
                .text
                .trim()
                .starts_with(|v: char| v.is_ascii_digit() || v == 'O')
        {
            continue;
        }
        let a = r.rect;
        let align = |b: BoxN| ((b.y - a.y) + (b.h - a.h) * 0.5).abs() < a.h * 0.55;
        let timer = r.text.ends_with(" SEC")
            && rows.iter().any(|u| {
                u.text == "TIMER"
                    && !u.manual
                    && u.confidence.unwrap_or_default() >= 0.9
                    && (a.x - u.rect.x) * w as f32 > 0.
                    && (a.x - u.rect.x) * (w as f32) < a.h * h as f32 * 15.
                    && (1.0..10.).contains(&((a.y - u.rect.y) / a.h))
            });
        let required = if timer {
            Some("SEC")
        } else {
            rows.iter()
                .filter(|u| {
                    u.kind == Kind::Label
                        && !u.manual
                        && u.confidence.unwrap_or_default() >= 0.88
                        && align(u.rect)
                        && u.rect.x + u.rect.w < a.x
                        && (a.x - u.rect.x) * w as f32 <= a.h * h as f32 * 26.
                })
                .find_map(|u| expected_unit(&u.text))
        };
        let Some(unit) = required else {
            continue;
        };
        let Some(expected) = number(&r.text, unit) else {
            continue;
        };
        let Some((digits, suffix)) = split(rgb, a) else {
            continue;
        };
        if rows
            .iter()
            .any(|m| m.uid != r.uid && (m.rect.iou(digits) > 0. || m.rect.iou(suffix) > 0.))
        {
            continue;
        }
        if budget == 0 {
            break;
        }
        budget -= 1;
        let Some((text, score)) = field_checks::reread(models, rgb, digits, cancel)? else {
            continue;
        };
        if text != expected {
            continue;
        }
        // If both the original unit and caption agree, keep that unit verbatim.
        // For a clipped suffix demand a new reading as well as the caption.
        let complete = r
            .text
            .trim()
            .to_ascii_uppercase()
            .ends_with(&unit.to_ascii_uppercase());
        if !complete {
            let read = paddle::lines_cancellable(models, rgb, &[suffix], cancel)?;
            if !matches!(read.as_slice(),[u] if u.confidence>=0.90&&u.text.trim().eq_ignore_ascii_case(unit))
            {
                continue;
            }
        }
        let mut u = r.clone();
        u.uid = crate::model::new_region_id();
        u.kind = Kind::Unit;
        u.text = unit.into();
        u.rect = suffix;
        u.review_choice = Some(ReviewChoice::Keep);
        u.numeric_only = false;
        u.number_bbox = None;
        extra.push(u);
        let v = &mut rows[i];
        v.kind = Kind::Value;
        v.text = text;
        v.rect = digits;
        v.numeric_only = true;
        v.number_bbox = Some(digits);
        v.remove = true;
        v.independently_confirmed = true;
        v.confidence = Some(score);
    }
    rows.extend(extra);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_bounded_number_followed_by_the_meter_unit_is_eligible() {
        assert_eq!(number("0.OMVAR", "MVAR").as_deref(), Some("0.0"));
        assert_eq!(number("O RPM", "RPM").as_deref(), Some("0"));
        assert!(number("ON", "RPM").is_none());
        assert!(number("0.0 Hz", "V").is_none());
        assert!(expected_unit("MOTOR READY").is_none());
    }
    #[test]
    fn touching_characters_and_unframed_text_are_not_split() {
        use image::Rgb;
        let b = BoxN {
            x: 0.2,
            y: 0.3,
            w: 0.6,
            h: 0.4,
        };
        let mut rgb = RgbImage::from_pixel(200, 100, Rgb([221; 3]));
        for x in (50..81).chain(94..130) {
            for y in 36..66 {
                rgb.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        let (a, u) = split(&rgb, b).unwrap();
        assert!(a.x + a.w < u.x && u.x * 200. < 94.);
        for x in 81..94 {
            for y in 36..66 {
                rgb.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        assert_eq!(split(&rgb, b), None);
        for p in rgb.pixels_mut() {
            if p[0] == 221 {
                p.0 = [192; 3];
            }
        }
        assert_eq!(split(&rgb, b), None);
    }
}
