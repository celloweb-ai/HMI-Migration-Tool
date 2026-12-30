//! Reconcile an inverse numeric cell and the adjacent light engineering suffix.
//! State is reconciled in OCR. The independent source audit stays intact.
use super::*;
use crate::model::ReviewChoice;

// The light suffix can share a thin halo with the inverse cell. Its connected
// component is then not rectangular. Prove its own straight outer bevel and
// source plane instead of using the hull of that larger connected component.
fn source_unit_field(rgb: &RgbImage, black: Bounds, proposal: BoxN) -> Option<Bounds> {
    let (_, t, u, d) = black;
    let g = d - t;
    let (x, y, r, b) = proposal.to_pixel_rect(rgb.width(), rgb.height());
    if (x + r) / 2 < u
        || (y + b).abs_diff(t + d) > g
        || g < 16
        || d + g / 8 >= rgb.height()
        || u + g / 12 >= rgb.width()
    {
        return None;
    }
    let plane = rgb.get_pixel(u + (g / 12).max(1), t + g / 8).0;
    if plane != [plane[0]; 3] || !(180..=235).contains(&plane[0]) {
        return None;
    }
    let end = (u + 6 * g).min(rgb.width().saturating_sub(6));
    for right in r.saturating_sub(g / 6).max(u + g)..end {
        let canvas = rgb.get_pixel(u, t - 1).0;
        if canvas != [canvas[0]; 3]
            || !(180..=235).contains(&canvas[0])
            || canvas == plane
            || !outer_wall(rgb, right, t + g / 6, d - g / 6, canvas)
            || !(u..right).all(|i| {
                rgb.get_pixel(i, t - 1).0 == canvas && rgb.get_pixel(i, d + g / 8).0 == canvas
            })
        {
            continue;
        }
        let flat = |j| (u..right).all(|i| rgb.get_pixel(i, j).0 == plane);
        let Some(top) = (t..t + g / 4).find(|&j| flat(j)) else {
            continue;
        };
        let Some(bottom) = (d - g / 4..d).rev().find(|&j| flat(j)).map(|j| j + 1) else {
            continue;
        };
        return Some((u, top, right, bottom));
    }
    None
}

// A thin signal may leave a light readout to the right. It must meet an
// uninterrupted bevel, continue horizontally and never enter the readout.
// This only establishes the unit surface. No pixel of the signal is edited.
fn outer_wall(rgb: &RgbImage, x: u32, t: u32, d: u32, canvas: [u8; 3]) -> bool {
    let mut crossing = None;
    let mut thickness = 0;
    for j in t..d {
        let wall = rgb.get_pixel(x, j).0;
        if wall != [wall[0]; 3] || !(80..=180).contains(&wall[0]) {
            return false;
        }
        let p = rgb.get_pixel(x + 5, j).0;
        if p == canvas {
            continue;
        }
        thickness += 1;
        if thickness * 6 > d - t
            || p != [p[0]; 3]
            || p[0] >= wall[0]
            || crossing.is_some_and(|previous| previous != (j - 1, p))
            || x + 8 >= rgb.width()
            || !(x + 4..=x + 8).all(|i| rgb.get_pixel(i, j).0 == p)
        {
            return false;
        }
        crossing = Some((j, p));
    }
    true
}

fn source_unit_glyph(rgb: &RgbImage, (l, t, r, b): Bounds) -> Option<Bounds> {
    let plane = rgb.get_pixel(l, t).0;
    let (mut x, mut y, mut end, mut bottom) = (r, b, l, t);
    let mut ink = 0;
    for j in t..b {
        for i in l..r {
            let p = rgb.get_pixel(i, j).0;
            if p == plane {
                continue;
            }
            if crate::pixel_ops::px_sat(p) > 18 || crate::pixel_ops::luma(p) >= plane[0] {
                return None;
            }
            ink += 1;
            x = x.min(i);
            y = y.min(j);
            end = end.max(i + 1);
            bottom = bottom.max(j + 1);
        }
    }
    // An upright stem (e.g. b in barg) can start exactly on the seam.
    // The neighboring column must be the independently sealed black wall.
    let left_closed = x > l || (l > 0 && (y..bottom).all(|j| rgb.get_pixel(l - 1, j).0 == [0; 3]));
    (ink >= (b - t) / 2 && left_closed && y > t && end < r && bottom < b)
        .then_some((x, y, end, bottom))
}

// Locate the spare black space to the left of a right-aligned number. The
// seed only proposes a box. Both full rails and both side walls must pass
// the same sealed_bounds proof used by the independent numeric audit.
fn black_at_unit(rgb: &RgbImage, unit: BoxN) -> Option<Bounds> {
    let (x, y, _, b) = unit.to_pixel_rect(rgb.width(), rgb.height());
    let gh = b - y;
    if !(16..=112).contains(&gh) {
        return None;
    }
    let mid = (y + b) / 2;
    for offset in [2 * gh, 3 * gh, 4 * gh, 5 * gh, gh * 5 / 2] {
        let Some(seed) = x.checked_sub(offset) else {
            continue;
        };
        let dark = |i, j| rgb.get_pixel(i, j).0 == [0; 3];
        if !dark(seed, mid) {
            continue;
        }
        let (mut t, mut d) = (mid, mid + 1);
        while t > mid.saturating_sub(112) && dark(seed, t - 1) {
            t -= 1;
        }
        while d < rgb.height().min(mid + 112) && dark(seed, d) {
            d += 1;
        }
        let g = d - t;
        if !(24..=112).contains(&g) || g * 2 < gh || g > gh * 3 {
            continue;
        }
        let (mut l, mut u) = (seed, seed + 1);
        while l > seed.saturating_sub(6 * g) && dark(l - 1, t) {
            l -= 1;
        }
        while u < rgb.width().min(seed + 6 * g) && dark(u, t) {
            u += 1;
        }
        if x.abs_diff(u) > g || !(2 * g..=6 * g).contains(&(u - l)) {
            continue;
        }
        let bounds = (l, t, u, d);
        if sealed_bounds(rgb, rect(rgb, bounds)) == Some(bounds) {
            return Some(bounds);
        }
    }
    None
}

fn number_ink(rgb: &RgbImage, (l, t, u, d): Bounds) -> Option<Bounds> {
    let mut left = u;
    let mut right = l;
    let mut count = 0;
    for y in t..d {
        for x in l..u {
            let p = rgb.get_pixel(x, y).0;
            if crate::pixel_ops::px_sat(p) > 15 {
                return None;
            }
            if crate::pixel_ops::luma(p) > 12 {
                left = left.min(x);
                right = right.max(x + 1);
                count += 1;
            }
        }
    }
    let area = (u - l) * (d - t);
    let g = d - t;
    (count * 30 >= area
        && count * 5 <= area * 2
        && left >= l + g / 2
        && right >= left + g
        && right < u
        && u - right <= g)
        .then_some((left, t, right, d))
}

// A full-table OCR can miss the number or read the bevel as a trailing
// bracket. Never create a reading without a separate, aligned instrument tag.
fn instrument_above(rgb: &RgbImage, rows: &[Region], (l, t, u, d): Bounds) -> bool {
    let g = d - t;
    rows.iter().any(|a| {
        if a.kind != Kind::Tag
            || a.manual
            || a.review_choice.is_some()
            || !a.confidence.is_some_and(|score| score >= 0.95)
            || !a.text.chars().any(|c| c.is_ascii_digit())
        {
            return false;
        }
        let (x, y, r, b) = a.rect.to_pixel_rect(rgb.width(), rgb.height());
        b <= t && t - y <= 2 * g && x >= l && x <= u + g && r >= u && r <= u + 4 * g
    })
}

// Tighten only the geometry of a machine-detected unit. A retained user
// decision, any other unit, a tag or a protected companion vetoes the cell.
#[derive(Clone, Copy, PartialEq)]
enum Probe {
    Unit,
    Number,
    Joint,
}

fn confirm_sealed_units(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    mut read: impl FnMut(&RgbImage, BoxN, Probe) -> Result<Option<(String, f32)>>,
) -> Result<()> {
    let (w, h) = rgb.dimensions();
    let mut budget = 32;
    let mut retired = std::collections::HashSet::new();
    let mut seen = std::collections::HashSet::new();
    for i in 0..rows.len() {
        if budget == 0 {
            break;
        }
        let unit = &rows[i];
        if unit.kind != Kind::Unit
            || unit.manual
            || unit.remove
            || unit.removal_requested
            || matches!(
                unit.review_choice,
                Some(ReviewChoice::Pending | ReviewChoice::Remove)
            )
            || !unit.confidence.is_some_and(|v| v >= 0.95)
            || !unit.rect.valid()
            || !numeric::is_known_unit(&unit.text)
            || unit.text.trim() == "%"
        {
            continue;
        }
        let Some(black @ (l, t, u, d)) = black_at_unit(rgb, unit.rect) else {
            continue;
        };
        if !seen.insert(black) {
            continue;
        }
        let Some(surface) = source_unit_field(rgb, black, unit.rect) else {
            continue;
        };
        let Some(glyph @ (x, y, r, b)) = source_unit_glyph(rgb, surface) else {
            continue;
        };
        let tight = rect(rgb, glyph);
        if !unit.rect.contains_center(tight) || unit.rect.iou(tight) < 0.15 {
            continue;
        }
        let Some(digits @ (nx, _, nr, _)) = number_ink(rgb, black) else {
            continue;
        };
        let numeric_box = rect(rgb, digits);
        let full = rect(rgb, (l, t, surface.2, d));
        let mut number = None;
        let mut shadows = Vec::new();
        let conflict = rows.iter().enumerate().any(|(j, a)| {
            if i == j || a.rect.iou(full) == 0. {
                return false;
            }
            if a.manual
                || matches!(
                    a.review_choice,
                    Some(ReviewChoice::Keep | ReviewChoice::Pending)
                )
            {
                return true;
            }
            if a.kind == Kind::Value
                && ((a.independently_confirmed && a.authorized_for_removal())
                    || (!a.independently_confirmed
                        && a.review_choice.is_none()
                        && !a.remove
                        && !a.removal_requested
                        && a.numeric_only))
                && a.confidence.is_some_and(|s| s >= 0.95)
                && numeric::is_standalone_numeric(&a.text)
                && a.effective_numeric_rect().iou(numeric_box) >= 0.3
                && a.effective_numeric_rect().contains_center(numeric_box)
            {
                return number.replace(j).is_some();
            }
            // This automatic fragment lies entirely on the light side.
            // It remains protected, untouched and absent from our erasure.
            if a.kind == Kind::Value
                && !a.remove
                && !a.removal_requested
                && a.review_choice.is_none()
                && a.rect.to_pixel_rect(w, h).0 >= u
                && tight.contains_center(a.rect)
            {
                return false;
            }
            if a.kind == Kind::Label
                && !a.independently_confirmed
                && a.review_choice.is_none()
                && !a.remove
                && !a.removal_requested
                && full.contains_center(a.rect)
                && a.rect.iou(rect(rgb, black)) > 0.
            {
                shadows.push(j);
                return false;
            }
            true
        });
        if conflict || (number.is_none() && !instrument_above(rgb, rows, black)) {
            continue;
        }
        // Compare the two stored boxes directly. Intersecting identical
        // normalized rectangles can change the width by one float ULP.
        if number.is_some_and(|j| {
            rows[j].independently_confirmed
                && rows[j].rect == numeric_box
                && rows[j].number_bbox == Some(numeric_box)
        }) && unit.rect == tight
            && unit.independently_confirmed
            && shadows.is_empty()
        {
            continue;
        }
        budget -= 1;
        let pad = ((b - y) / 6).max(3);
        let unit_box = rect(
            rgb,
            if unit.text.trim().chars().count() == 1 {
                surface
            } else {
                (
                    x.saturating_sub(pad).max(surface.0),
                    y.saturating_sub(pad).max(surface.1),
                    (r + pad).min(surface.2),
                    (b + pad).min(surface.3),
                )
            },
        );
        let Some((suffix, us)) = read(rgb, unit_box, Probe::Unit)? else {
            continue;
        };
        if suffix.trim() != unit.text.trim() || us < 0.95 {
            continue;
        }
        let mut patch = image::imageops::crop_imm(rgb, nx - 5, t, u - (nx - 5), d - t).to_image();
        for p in patch.pixels_mut() {
            p.0 = [255 - crate::pixel_ops::luma(p.0); 3];
        }
        let Some((value, vs)) = read(&patch, BoxN::default(), Probe::Number)? else {
            continue;
        };
        if vs < 0.95
            || !numeric::is_standalone_numeric(&value)
            || !value.contains(['.', ','])
            || number.is_some_and(|j| rows[j].text.trim() != value.trim())
        {
            continue;
        }
        let Some((field, fs)) = read(rgb, full, Probe::Joint)? else {
            continue;
        };
        // The joint read uses the original contrast. Only a space at the
        // number/unit boundary is optional; signs and printed units are exact.
        if fs < 0.95
            || field
                .trim()
                .strip_prefix(value.trim())
                .is_none_or(|s| s.trim() != unit.text.trim())
        {
            continue;
        }
        let shadow_ok = |j: usize| {
            let a = &rows[j];
            let text = a.text.trim();
            let literal = text
                .strip_prefix(value.trim())
                .is_some_and(|s| s.trim() == unit.text.trim() || s.trim() == "]");
            // A single digit glued to a single letter is intentionally not
            // a numeric reading in the global grammar. Only retire that
            // detector fragment where it spans the proven digit ink and
            // suffix and an independently confirmed number already exists.
            let fragment = number.is_some()
                && a.confidence.is_some_and(|s| s < 0.82)
                && a.rect.iou(numeric_box) > 0.
                && a.rect.contains_center(tight)
                && unit.text.trim().len() == 1
                && unit.text.trim().as_bytes()[0].is_ascii_alphabetic()
                && text
                    .strip_suffix(unit.text.trim())
                    .is_some_and(|s| s.len() == 1 && s.as_bytes()[0].is_ascii_digit());
            if !literal && !fragment {
                return false;
            }
            let (x0, y0, x1, y1) = a.rect.to_pixel_rect(w, h);
            if x0 < l || x1 > surface.2 || y0 < t.saturating_sub(2) || y1 > d + 3 {
                return false;
            }
            let plane = rgb.get_pixel(surface.0, surface.1).0;
            let bevel = rgb.get_pixel(surface.2, (t + d) / 2).0;
            (y0..y1).all(|j| {
                (x0..x1).all(|i| {
                    (nx <= i && i < nr && t <= j && j < d)
                        || (x <= i && i < r && y <= j && j < b)
                        || rgb.get_pixel(i, j).0 == plane
                        || (i >= u && j >= t && j < surface.1 && rgb.get_pixel(i, j).0 == bevel)
                        || (i < u && t <= j && j < d && rgb.get_pixel(i, j).0 == [0; 3])
                })
            })
        };
        if !shadows.iter().copied().all(shadow_ok) {
            continue;
        }
        let score = us.min(vs).min(fs);
        retired.extend(shadows.into_iter().map(|j| rows[j].uid));
        let unit = &mut rows[i];
        unit.rect = tight;
        unit.independently_confirmed = true;
        unit.confidence = Some(unit.confidence.unwrap_or(score).min(score));
        if let Some(j) = number {
            // The isolated inverse digits, unit, and joint reread above
            // must all agree before promoting an unreviewed OCR candidate.
            if !rows[j].independently_confirmed {
                rows[j].independently_confirmed = true;
                rows[j].confidence = Some(score);
                rows[j].remove = true;
            }
            rows[j].rect = numeric_box;
            rows[j].number_bbox = Some(numeric_box);
        } else {
            rows.push(Region {
                uid: crate::model::new_region_id(),
                text: value,
                kind: Kind::Value,
                rect: numeric_box,
                confidence: Some(score),
                independently_confirmed: true,
                manual: false,
                remove: true,
                numeric_only: true,
                number_bbox: Some(numeric_box),
                review_choice: None,
                removal_requested: false,
            });
        }
    }
    rows.retain(|r| !retired.contains(&r.uid));
    Ok(())
}

pub(super) fn apply(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    confirm_sealed_units(rgb, rows, |source, area, probe| {
        if probe != Probe::Joint {
            return field_checks::reread(models, source, area, cancel);
        }
        let raw = paddle::lines_cancellable(models, source, &[area], cancel)?;
        Ok(match raw.as_slice() {
            [only] if only.confidence >= 0.95 => Some((only.text.clone(), only.confidence)),
            _ => None,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a local native readout and the installed OCR models"]
    fn sealed_unit_native_replay() {
        let dir = std::path::PathBuf::from(std::env::var_os("HMI_INVERSE_CASE").unwrap());
        let source = image::open(dir.join("stage-captured-audit.png"))
            .unwrap()
            .into_rgb8();
        let input: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("quality.json")).unwrap()).unwrap();
        let g = &input["geometry"]["crop"];
        let size = &input["source_dimensions"];
        let crop = BoxN {
            x: g[0].as_f64().unwrap() as f32 / size[0].as_f64().unwrap() as f32,
            y: g[1].as_f64().unwrap() as f32 / size[1].as_f64().unwrap() as f32,
            w: g[2].as_f64().unwrap() as f32 / size[0].as_f64().unwrap() as f32,
            h: g[3].as_f64().unwrap() as f32 / size[1].as_f64().unwrap() as f32,
        };
        let rows: Vec<Region> = serde_json::from_value(input["regions"].clone()).unwrap();
        let mut rows = rows
            .into_iter()
            .filter_map(|mut r| {
                r.rect = r.rect.clipped_local(crop)?;
                r.number_bbox = r.number_bbox.and_then(|b| b.clipped_local(crop));
                Some(r)
            })
            .collect::<Vec<_>>();
        let expected = std::env::var("HMI_INVERSE_TOKEN").unwrap();
        let before = rows
            .iter()
            .find(|r| r.text == expected && r.kind == Kind::Value)
            .unwrap();
        let uid = before.uid;
        let area = before.rect;
        for unit in rows
            .iter()
            .filter(|r| r.kind == Kind::Unit && (r.rect.y - area.y).abs() < area.h)
        {
            if let Some(black) = black_at_unit(&source, unit.rect) {
                let side = source_unit_field(&source, black, unit.rect);
                eprintln!(
                    "bounds {black:?} number {:?} unit {side:?} glyph {:?}",
                    number_ink(&source, black),
                    side.and_then(|s| source_unit_glyph(&source, s))
                );
            }
        }
        let models = crate::ocr::models_dir().unwrap();
        let cancel = AtomicBool::new(false);
        confirm_sealed_units(&source, &mut rows, |img, area, probe| {
            let raw = paddle::lines_cancellable(&models, img, &[area], &cancel)?;
            let result = if probe == Probe::Joint {
                raw.first()
                    .filter(|_| raw.len() == 1)
                    .map(|r| (r.text.clone(), r.confidence))
            } else {
                field_checks::reread(&models, img, area, &cancel)?
            };
            eprintln!(
                "first {:?}, confirmed {result:?}",
                raw.iter()
                    .map(|r| (&r.text, r.confidence))
                    .collect::<Vec<_>>()
            );
            Ok(result)
        })
        .unwrap();
        let after = rows.iter().find(|r| r.uid == uid).unwrap();
        assert!(after.independently_confirmed && after.remove);
    }

    #[test]
    fn sealed_unit_accepts_one_outgoing_signal_but_never_a_missing_wall() {
        let (mut img, rows) = sealed_unit_sample();
        let rect = rows[1].rect;
        let black = black_at_unit(&img, rect).unwrap();
        let clean = source_unit_field(&img, black, rect).unwrap();
        for y in 173..176 {
            for x in 663..691 {
                img.put_pixel(x, y, image::Rgb([95; 3]));
            }
        }
        assert_eq!(source_unit_field(&img, black, rect), Some(clean));
        for y in 175..205 {
            img.put_pixel(480, y, image::Rgb([169; 3]));
        }
        assert_eq!(source_unit_glyph(&img, clean).unwrap().0, 480);
        img.put_pixel(479, 179, image::Rgb([200; 3]));
        assert!(source_unit_glyph(&img, clean).is_none());
        for x in [665, 660] {
            let prev = *img.get_pixel(x, 198);
            img.put_pixel(x, 198, image::Rgb([192; 3]));
            if x == 665 {
                img.put_pixel(x, 198, image::Rgb([95; 3]));
            }
            assert!(source_unit_field(&img, black, rect).is_none());
            img.put_pixel(x, 198, prev);
        }
    }

    fn sealed_unit_sample() -> (RgbImage, Vec<Region>) {
        let mut image = RgbImage::from_pixel(800, 400, image::Rgb([192; 3]));
        for j in 160..220 {
            for i in 200..480 {
                image.put_pixel(i, j, image::Rgb([0; 3]));
            }
            for i in 480..660 {
                image.put_pixel(i, j, image::Rgb([if j < 164 { 150 } else { 221 }; 3]));
            }
            if j >= 164 {
                for i in 660..663 {
                    image.put_pixel(i, j, image::Rgb([150; 3]));
                }
            }
        }
        for j in 220..224 {
            for i in 197..660 {
                image.put_pixel(i, j, image::Rgb([221; 3]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        // Three bounded zeros and the decimal point. The shadow must cover
        // only known strokes, including the edges of the last zero.
        for x in [377, 416, 446] {
            for j in 175..207 {
                for i in x..x + 21 {
                    if !(179..203).contains(&j) || !(x + 4..x + 17).contains(&i) {
                        image.put_pixel(i, j, image::Rgb([235; 3]));
                    }
                }
            }
        }
        for j in 202..207 {
            for i in 404..409 {
                image.put_pixel(i, j, image::Rgb([235; 3]));
            }
        }
        imageproc::drawing::draw_text_mut(
            &mut image,
            image::Rgb([0; 3]),
            515,
            165,
            52.,
            &font,
            "A",
        );
        let row = |kind, text: &str, (x, y, r, b): Bounds| {
            let area = rect(&image, (x, y, r, b));
            Region {
                uid: crate::model::new_region_id(),
                kind,
                text: text.into(),
                rect: area,
                manual: false,
                remove: kind == Kind::Value,
                numeric_only: kind == Kind::Value,
                number_bbox: (kind == Kind::Value).then_some(area),
                confidence: Some(0.99),
                independently_confirmed: kind == Kind::Value,
                removal_requested: kind == Kind::Value,
                review_choice: (kind == Kind::Unit).then_some(ReviewChoice::Keep),
            }
        };
        let mut rows = vec![
            row(Kind::Value, "0.00", (350, 150, 480, 230)),
            row(Kind::Unit, "A", (470, 170, 550, 215)),
            row(Kind::Label, "0.00A", (350, 170, 550, 215)),
            row(Kind::Label, "1A", (410, 180, 550, 210)),
        ];
        rows[3].confidence = Some(0.76);
        (image, rows)
    }

    fn read(p: Probe) -> Result<Option<(String, f32)>> {
        Ok(Some((
            match p {
                Probe::Unit => "A",
                Probe::Number => "0.00",
                Probe::Joint => "0.00 A",
            }
            .into(),
            0.99,
        )))
    }

    #[test]
    fn sealed_unit_rechecks_both_fields_before_retiring_shadows() {
        let (image, mut rows) = sealed_unit_sample();
        let before = rows.clone();
        let mut calls = 0;
        confirm_sealed_units(&image, &mut rows, |_, _, p| {
            calls += 1;
            read(p)
        })
        .unwrap();
        assert_eq!(calls, 3);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].uid, before[0].uid);
        assert_eq!(rows[0].text, before[0].text);
        assert_eq!(rows[1].uid, before[1].uid);
        assert_eq!(rows[1].text, "A");
        assert_eq!(rows[1].review_choice, Some(ReviewChoice::Keep));
        assert!(rows[1].independently_confirmed);
        assert!(rows[0].rect.to_pixel_rect(800, 400).2 < 480);
        assert!(rows[1].rect.to_pixel_rect(800, 400).0 > 480);
        let stable = rows.clone();
        confirm_sealed_units(&image, &mut rows, |_, _, _| panic!("Repeated OCR")).unwrap();
        assert_eq!(rows, stable);
    }

    #[test]
    fn missing_inverse_number_requires_an_independent_aligned_tag() {
        let (image, mut rows) = sealed_unit_sample();
        rows.remove(0);
        rows.truncate(1);
        let mut tag = rows[0].clone();
        tag.kind = Kind::Tag;
        tag.uid = crate::model::new_region_id();
        tag.text = "PI-1000".into();
        tag.rect = rect(&image, (420, 105, 555, 142));
        tag.review_choice = None;
        confirm_sealed_units(&image, &mut rows, |_, _, _| panic!("No tag")).unwrap();
        rows.push(tag);
        confirm_sealed_units(&image, &mut rows, |_, _, p| read(p)).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2].text, "0.00");
        assert!(rows[2].authorized_for_removal());
        assert!(rows[2].independently_confirmed);
    }

    #[test]
    fn sealed_unit_preserves_decisions_and_rejects_unproven_fields() {
        for variant in 0..23 {
            let (mut image, mut rows) = sealed_unit_sample();
            match variant {
                0 => rows[0].choose(ReviewChoice::Keep),
                1 => rows[1].choose(ReviewChoice::Keep),
                2 => rows[2].choose(ReviewChoice::Keep),
                3 => rows[2].review_choice = Some(ReviewChoice::Pending),
                4 => rows[1].kind = Kind::Tag,
                5 => rows[2].kind = Kind::Protect,
                6 => rows[0].confidence = Some(0.94),
                7 => rows[0].independently_confirmed = false,
                8 => {
                    for j in 164..220 {
                        for i in 480..660 {
                            image.put_pixel(i, j, image::Rgb([221; 3]));
                        }
                    }
                }
                9 => image.put_pixel(520, 185, image::Rgb([240, 10, 10])),
                10 => {
                    for j in 164..220 {
                        for i in 660..663 {
                            image.put_pixel(i, j, image::Rgb([192; 3]));
                        }
                    }
                }
                11..=13 => {}
                14 => rows[1].confidence = Some(0.8),
                15 => rows[0].remove = false,
                16 => rows[3].confidence = Some(0.999),
                17 => rows[2].text = "REFERENCE".into(),
                18 => rows[3].text = "11A".into(),
                19 => rows[3].text = "1V".into(),
                20 => rows[3].text = "TA".into(),
                21 => rows[3].rect = rect(&image, (479, 180, 550, 210)),
                _ => image.put_pixel(200, 199, image::Rgb([192; 3])),
            }
            let before = rows.clone();
            confirm_sealed_units(&image, &mut rows, |_, _, p| match (variant, p) {
                (11, Probe::Number) => Ok(Some(("0.01".into(), 0.99))),
                (12, Probe::Unit) => Ok(Some(("V".into(), 0.99))),
                (13, Probe::Joint) => Ok(Some(("0.00V".into(), 0.99))),
                _ => read(p),
            })
            .unwrap();
            assert_eq!(rows, before, "negative {variant}");
        }
    }
}
