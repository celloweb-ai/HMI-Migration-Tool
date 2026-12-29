//! Reconcile two OCR boxes on a single status before protecting labels.
//! The full word must already be an independently confirmed recognition.
use super::*;

fn same_readout(rgb: &RgbImage, rows: &[Region], word: &Region, shadow: &Region) -> bool {
    let a = word.rect;
    let b = shadow.rect;
    let prefix = match (word.text.trim(), shadow.text.trim()) {
        ("AUTO", "AUT") => !shadow.independently_confirmed && b.w < 0.85 * a.w,
        ("INACTIVE", "INACTVE") => a.iou(b) >= 0.85,
        ("NORMAL", "NORMAI") | ("ALARM", "ALARN") => {
            !shadow.independently_confirmed
                && word.confidence.unwrap_or_default() > shadow.confidence.unwrap_or_default()
                && a.iou(b) >= 0.75
                && b.w < a.w
        }
        _ => false,
    };
    if !prefix || a.iou(b) < 0.55 || (a.x - b.x).abs() > a.w * 0.08 {
        return false;
    }
    let Some(field) = discrete_fields::bright_frame(rgb, a) else {
        return false;
    };
    field.contains_center(b)
        && a.x >= field.x + field.w * 0.25
        && (field.x + field.w - a.x - a.w).abs() < field.w * 0.12
        && rows.iter().any(|r| {
            r.kind == Kind::Tag
                && reliable(r)
                && normalize_tag(&r.text).is_some()
                && (0.0..=field.h).contains(&(field.y - r.rect.y - r.rect.h))
                && (r.rect.x + 0.5 * r.rect.w - field.x - 0.5 * field.w).abs() <= 0.35 * field.w
        })
        && !rows
            .iter()
            .any(|r| r.uid != word.uid && r.uid != shadow.uid && r.rect.iou(field) > 0.)
}

/// DTY/SBY and the U command sometimes arrive as a single line. The gray
/// badge and the separate red tile must span the same rows. Preserve the
/// tile in its own original position, including its border.
fn command_tile(rgb: &RgbImage, badge: &Region, merged: &Region) -> Option<BoxN> {
    if badge.kind != Kind::Status
        || !badge.remove
        || merged.independently_confirmed
        || !matches!(
            (badge.text.trim(), merged.text.trim()),
            ("DTY", "DTYU") | ("SBY", "SBYU")
        )
    {
        return None;
    }
    let (w, h) = rgb.dimensions();
    let (l, t, r, b) = badge.rect.to_pixel_rect(w, h);
    let (x, y, end, bottom) = merged.rect.to_pixel_rect(w, h);
    let g = b - t;
    if !(18..=112).contains(&g)
        || !(g * 3 / 2..=g * 3).contains(&(r - l))
        || x.abs_diff(l) > g / 5
        || y.abs_diff(t) > g / 3
        || bottom.abs_diff(b) > g / 3
        || !(g / 2..=g * 3 / 2).contains(&end.checked_sub(r)?)
    {
        return None;
    }
    let gray = |i, j| rgb.get_pixel(i, j).0 == [128; 3];
    let red = |i, j| rgb.get_pixel(i, j).0 == [255, 0, 0];
    let mid = (t + b) / 2;
    let left = (r..end).find(|&i| red(i, mid))?;
    let right = (left..end).rfind(|&i| red(i, mid))? + 1;
    if left - r > g / 2
        || left <= r + 1
        || !(g / 2..=g * 5 / 4).contains(&(right - left))
        || !(l + 2..r - 2).all(|i| gray(i, t + 1) && gray(i, b - 2))
        || !(t + 1..b - 1).all(|j| red(left, j) && red(right - 1, j))
        || !(left..right).all(|i| red(i, t + 1) && red(i, b - 2))
        || !(r + 1..left).all(|i| (t + 1..b - 1).all(|j| rgb.get_pixel(i, j).0 == [192; 3]))
        || !(left + 1..right - 1).any(|i| rgb.get_pixel(i, mid)[1] > 180)
    {
        return None;
    }
    Some(BoxN {
        x: left as f32 / w as f32,
        w: (right - left) as f32 / w as f32,
        ..badge.rect
    })
}

// An isolated C can have the same ink proportions as the alarm. Check the
// whole inverted triangle in the left slot, with its outlined exclamation
// mark. Collapse runs across each row to avoid depending on the raster scale.
fn cyan_warning_under_c(rgb: &RgbImage, frame: BoxN, rect: BoxN) -> bool {
    let (w, h) = rgb.dimensions();
    let (l, t, r, b) = rect.to_pixel_rect(w, h);
    let (left, top, right, bottom) = frame.to_pixel_rect(w, h);
    let depth = bottom - top;
    if !(16..=256).contains(&depth) {
        return false;
    }
    let end = right.min(left + depth * 5 / 4);
    let mut runs = Vec::with_capacity(11);
    let (mut bar, mut shaft, mut dot) = (false, false, false);
    for y in top + 1..bottom - 1 {
        runs.clear();
        let (mut start, mut stop) = (end, left);
        for x in left + 1..end {
            let color = match rgb.get_pixel(x, y).0 {
                [0, 0, 0] => b'#',
                [0, 191, 191] => b'c',
                [221, 221, 221] => b' ',
                _ => return false,
            };
            if color != b' ' {
                start = start.min(x);
                stop = x + 1;
            }
            if runs.last() != Some(&color) {
                runs.push(color);
            }
        }
        if stop <= start {
            continue;
        }
        let span = stop - start;
        let center = (start + stop) / 2;
        if !(l..r).contains(&center) {
            return false;
        }
        match runs.as_slice() {
            // Wide cyan bar above the OCR box. Two sloping sides
            // surround an isolated black-outlined cyan shaft below.
            b" #c# " if y < t && span * 5 >= depth * 3 => bar = true,
            b" #c #c# c# " if bar && y < t && span * 2 >= depth => shaft = true,
            // The dot must be inside the OCR box, flanked by both
            // sides of the triangle, ending in a narrow black tip.
            b" #c#c#c# "
                if shaft
                    && (t..b).contains(&y)
                    && start < l
                    && stop > r
                    && rgb.get_pixel(center, y).0 == [0, 191, 191] =>
            {
                dot = true
            }
            b" # " if dot && y >= b && span * 4 <= depth => return true,
            _ => (),
        }
    }
    false
}

// A tiny C from the OCR detector can sit on the bevel of a connector
// or inside the cyan alarm icon. Never retire a normal printed unit.
fn false_c(rgb: &RgbImage, rows: &[Region], r: &Region) -> bool {
    if r.kind != Kind::Unit
        || r.text.trim() != "C"
        || r.manual
        || r.review_choice.is_some()
        || r.independently_confirmed
        || r.remove
        || r.removal_requested
        || !r.confidence.is_some_and(|s| s < 0.25)
        || !r.rect.valid()
    {
        return false;
    }
    let (w, h) = rgb.dimensions();
    let (l, t, end, b) = r.rect.to_pixel_rect(w, h);
    let (width, height) = (end - l, b - t);
    if width > 24
        || height > 24
        || rows.iter().any(|p| {
            p.uid != r.uid
                && p.rect.iou(r.rect) > 0.
                && (p.manual || p.kind == Kind::Protect || p.review_choice.is_some())
        })
    {
        return false;
    }
    let mut cyan = 0;
    let mut black = 0;
    let mut highlight = 0;
    let mut panel = 0;
    for x in l..end {
        for y in t..b {
            match rgb.get_pixel(x, y).0 {
                [0, 191, 191] => cyan += 1,
                [0, 0, 0] => black += 1,
                [255, 255, 255] => highlight += 1,
                [212, 208, 200] => panel += 1,
                [221, 221, 221] | [192, 192, 192] | [193, 193, 193] => (),
                _ => return false,
            }
        }
    }
    if width <= 7 && height <= 7 && highlight > 0 && panel > 0 {
        return cyan == 0 && black == 0;
    }
    let area = width * height;
    if area < 64 || cyan * 6 < area || black * 4 < area || (cyan + black) * 3 < area * 2 {
        return false;
    }
    // The actual temperature unit and its confirmed reading must be
    // present together on the right of this same recessed field.
    rows.iter().any(|unit| {
        if unit.kind != Kind::Unit
            || !unit.text.eq_ignore_ascii_case("DegC")
            || !reliable(unit)
            || !unit.independently_confirmed
            || unit.rect.x <= r.rect.x
            || !((unit.rect.y..unit.rect.y + unit.rect.h).contains(&(r.rect.y + 0.5 * r.rect.h)))
        {
            return false;
        }
        let Some(frame) = discrete_fields::bright_frame(rgb, unit.rect) else {
            return false;
        };
        frame.contains_center(r.rect)
            && r.rect.x + r.rect.w < frame.x + frame.w * 0.2
            && cyan_warning_under_c(rgb, frame, r.rect)
            && rows.iter().any(|v| {
                v.kind == Kind::Value
                    && reliable(v)
                    && v.independently_confirmed
                    && v.authorized_for_removal()
                    && frame.contains_center(v.rect)
                    && v.rect.x > frame.x + frame.w * 0.3
                    && v.rect.x + v.rect.w <= unit.rect.x
            })
    })
}

pub(super) fn resolve(rgb: &RgbImage, rows: &mut Vec<Region>) {
    let mut discard = HashSet::new();
    for i in 0..rows.len() {
        let shadow = &rows[i];
        if false_c(rgb, rows, shadow) {
            discard.insert(shadow.uid);
            continue;
        }
        if shadow.kind != Kind::Label
            || !reliable(shadow)
            || shadow.remove
            || shadow.removal_requested
            || shadow.review_choice.is_some()
            || !matches!(
                shadow.text.trim(),
                "AUT" | "INACTVE" | "DTYU" | "SBYU" | "NORMAI" | "ALARN"
            )
        {
            continue;
        }
        let mut overlaps = rows
            .iter()
            .filter(|r| r.uid != shadow.uid && r.rect.iou(shadow.rect) > 0.);
        let Some(word) = overlaps.next() else {
            continue;
        };
        if overlaps.next().is_some()
            || !matches!(word.kind, Kind::Label | Kind::Status)
            || !reliable(word)
            || !word.independently_confirmed
            || word.review_choice.is_some()
            || word.confidence.unwrap_or_default() < 0.95
        {
            continue;
        }
        if same_readout(rgb, rows, word, shadow) {
            discard.insert(shadow.uid);
        } else if let Some(rect) = command_tile(rgb, word, shadow) {
            rows[i].rect = rect;
            rows[i].text = "U".into();
        }
    }
    rows.retain(|r| !discard.contains(&r.uid));
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn label(text: &str, x: u32, y: u32, w: u32, h: u32) -> Region {
        Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Label,
            rect: BoxN {
                x: x as f32 / 512.,
                y: y as f32 / 256.,
                w: w as f32 / 512.,
                h: h as f32 / 256.,
            },
            text: text.into(),
            manual: false,
            remove: false,
            removal_requested: false,
            confidence: Some(0.999),
            independently_confirmed: false,
            review_choice: None,
            number_bbox: None,
            numeric_only: false,
        }
    }

    fn temperature_field() -> (RgbImage, Region, [Region; 2]) {
        let mut img = RgbImage::from_pixel(512, 256, Rgb([192; 3]));
        for x in 100..300 {
            for y in 110..142 {
                img.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        let mut c = label("C", 112, 124, 10, 10);
        c.kind = Kind::Unit;
        c.confidence = Some(0.2);
        let mut number = label("33", 205, 114, 28, 24);
        number.kind = Kind::Value;
        number.numeric_only = true;
        number.remove = true;
        number.independently_confirmed = true;
        let mut unit = label("DegC", 240, 114, 48, 24);
        unit.kind = Kind::Unit;
        unit.independently_confirmed = true;
        (img, c, [number, unit])
    }

    #[test]
    fn printed_c_on_cyan_is_kept_even_beside_a_confirmed_temperature() {
        let (mut img, c, [number, unit]) = temperature_field();
        // Black C on cyan passes the former area and color thresholds.
        for x in 0..10 {
            for y in 0..10 {
                let ink = (x < 2 && (2..8).contains(&y))
                    || ((2..8).contains(&x) && !(2..8).contains(&y))
                    || (x >= 8 && matches!(y, 2 | 7));
                img.put_pixel(
                    112 + x,
                    124 + y,
                    Rgb(if ink { [0; 3] } else { [0, 191, 191] }),
                );
            }
        }
        let mut rows = vec![number, unit, c];
        let expected = rows.clone();
        resolve(&img, &mut rows);
        assert_eq!(rows, expected);
    }

    #[test]
    fn weak_c_requires_an_empty_connector_bevel_or_a_proved_alarm_icon() {
        let mut img = RgbImage::from_pixel(512, 256, Rgb([192; 3]));
        let mut c = label("C", 34, 34, 5, 5);
        c.kind = Kind::Unit;
        c.confidence = Some(0.2);
        img.put_pixel(34, 34, Rgb([255; 3]));
        img.put_pixel(35, 34, Rgb([212, 208, 200]));
        assert!(false_c(&img, &[], &c));
        img.put_pixel(36, 34, Rgb([0; 3]));
        assert!(!false_c(&img, &[], &c));
        let (mut img, mut c, rows) = temperature_field();
        let icon = [
            "  ###########  ",
            " ##ccccccccc## ",
            " #c    #    c# ",
            " #c   #c#   c# ",
            " #c  #ccc#  c# ",
            "  #c #ccc# c#  ",
            "  #c  #c#  c#  ",
            "   #c ### c#   ",
            "   ##c#c#c##   ",
            "    #c#c#c#    ",
            "    ##c#c##    ",
            "     ##c##     ",
            "      ###      ",
            "       #       ",
        ];
        for (j, row) in icon.iter().enumerate() {
            for (i, mark) in row.bytes().enumerate() {
                let ink = match mark {
                    b'#' => [0; 3],
                    b'c' => [0, 191, 191],
                    _ => continue,
                };
                for x in 0..2 {
                    for y in 0..2 {
                        img.put_pixel(101 + i as u32 * 2 + x, 112 + j as u32 * 2 + y, Rgb(ink));
                    }
                }
            }
        }
        assert!(false_c(&img, &rows, &c));
        assert!(!false_c(&img, &rows[..1], &c));
        let mut broken = img.clone();
        for y in 114..116 {
            broken.put_pixel(116, y, Rgb([221; 3]));
        }
        assert!(!false_c(&broken, &rows, &c));
        c.review_choice = Some(ReviewChoice::Keep);
        assert!(!false_c(&img, &rows, &c));
    }

    #[test]
    fn status_shadow_needs_the_confirmed_full_word_in_a_tagged_field() {
        let mut img = RgbImage::from_pixel(512, 256, Rgb([192; 3]));
        for x in 100..300 {
            for y in 110..142 {
                img.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        for (word, frag, width) in [
            ("AUTO", "AUT", 56),
            ("INACTIVE", "INACTVE", 80),
            ("NORMAL", "NORMAI", 74),
            ("ALARM", "ALARN", 70),
        ] {
            let mut tag = label("XI-1000-03", 164, 80, 124, 20);
            tag.kind = Kind::Tag;
            let mut full = label(word, 214, 114, 80, 24);
            full.independently_confirmed = true;
            let mut partial = label(frag, 215, 115, width, 22);
            partial.confidence = Some(0.98);
            partial.independently_confirmed = frag == "INACTVE";
            for case in 0..6 {
                let mut rows = vec![tag.clone(), full.clone(), partial.clone()];
                match case {
                    1 => rows[2].manual = true,
                    2 => rows[2].review_choice = Some(ReviewChoice::Keep),
                    3 => rows[1].independently_confirmed = false,
                    4 => rows[0].kind = Kind::Label,
                    5 => rows.push(label("FIXED", 128, 115, 59, 20)),
                    _ => (),
                }
                let mut expected = rows.clone();
                if case == 0 {
                    expected.pop();
                }
                resolve(&img, &mut rows);
                assert_eq!(rows, expected, "{frag}, case {case}");
            }
        }
    }

    #[test]
    fn joined_duty_preserves_the_separate_red_command() {
        let mut img = RgbImage::from_pixel(512, 256, Rgb([192; 3]));
        for y in 100..148 {
            for x in 120..232 {
                img.put_pixel(x, y, Rgb([128; 3]));
            }
            for x in 240..280 {
                img.put_pixel(x, y, Rgb([255, 0, 0]));
            }
        }
        for y in 112..138 {
            img.put_pixel(250, y, Rgb([255; 3]));
        }
        let mut full = label("DTY", 120, 100, 112, 48);
        full.kind = Kind::Status;
        full.remove = true;
        full.independently_confirmed = true;
        let joined = label("DTYU", 116, 92, 170, 62);
        let mut rows = vec![full.clone(), joined.clone()];
        resolve(&img, &mut rows);
        assert_eq!(rows[0], full);
        assert_eq!(rows[1].text, "U");
        assert_eq!(rows[1].rect.to_pixel_rect(512, 256), (240, 100, 280, 148));
        assert!(!rows[1].remove);
        img.put_pixel(240, 121, Rgb([192; 3]));
        rows[1] = joined.clone();
        resolve(&img, &mut rows);
        assert_eq!(rows[1], joined);
    }
}
