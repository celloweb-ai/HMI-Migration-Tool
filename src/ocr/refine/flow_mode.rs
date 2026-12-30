//! Shared source proof for the mode above the engineering unit on a three-row FIC.
use super::*;

impl Region {
    /// Return the adjacent unit and the paper tone only for isolated, confirmed
    /// setpoint modes. The same proof applies before and after the review merge.
    pub(crate) fn flow_mode_unit(
        &self,
        src: &RgbImage,
        rows: &[Region],
        crop: BoxN,
    ) -> Option<(usize, u8)> {
        if self.kind != Kind::Status
            || self.text.trim() != "M"
            || !reliable(self)
            || !self.independently_confirmed
            || !self.remove
            || self.review_choice == Some(ReviewChoice::Keep)
        {
            return None;
        }
        let (w, h) = src.dimensions();
        let (l, t, r, b) = self.rect.clipped_local(crop)?.to_pixel_rect(w, h);
        let g = b - t;
        if !(16..=96).contains(&g) || !(g / 2..=g * 3 / 2).contains(&(r - l)) {
            return None;
        }
        let paper = src.get_pixel(l, t).0;
        if paper != [paper[0]; 3]
            || !(205..=235).contains(&paper[0])
            || !(l..r).all(|x| [t, b - 1].iter().all(|&y| src.get_pixel(x, y).0 == paper))
            || !(t..b).all(|y| [l, r - 1].iter().all(|&x| src.get_pixel(x, y).0 == paper))
        {
            return None;
        }
        let mut unit = None;
        let (mut tag, mut output) = (false, false);
        for (i, row) in rows.iter().enumerate() {
            if row.uid == self.uid {
                continue;
            }
            let Some(rect) = row.rect.clipped_local(crop) else {
                continue;
            };
            let (x, y, u, v) = rect.to_pixel_rect(w, h);
            let overlaps = x < r && l < u && y < b && t < v;
            if reliable(row) && (x + u).abs_diff(l + r) <= 4 * g {
                if row.kind == Kind::Unit
                    && !row.remove
                    && matches!(row.text.trim(), "m3/h" | "m³/h" | "m3/hr")
                    && y >= t + g / 2
                    && y <= b + g
                    && v >= b + g / 2
                {
                    if unit.replace(i).is_some() {
                        return None;
                    }
                    continue;
                }
                tag |= row.kind == Kind::Tag
                    && row.text.starts_with("FIC-")
                    && v <= t
                    && t - v <= g * 3;
                output |=
                    row.kind == Kind::Unit && row.text.trim() == "%" && y >= b && y - b <= g * 4;
            }
            if overlaps {
                return None;
            }
        }
        (tag && output).then_some((unit?, paper[0]))
    }
}

/// Only trim excess padding above an automatic unit when all ink there
/// belongs to the preceding mode and a full-width blank gap separates them.
pub(super) fn trim_unit_padding(src: &RgbImage, rows: &mut [Region]) {
    let (w, h) = src.dimensions();
    for idx in 0..rows.len() {
        let mode = &rows[idx];
        let Some((i, paper)) = mode.flow_mode_unit(src, rows, BoxN::default()) else {
            continue;
        };
        let unit = &rows[i];
        let (l, t, r, b) = mode.rect.to_pixel_rect(w, h);
        let (x, y, u, v) = unit.rect.to_pixel_rect(w, h);
        let g = b - t;
        let margin = (g / 10).max(2);
        if y >= b
            || b - y > g / 3
            || x > l
            || u < r
            || u - x > g * 5
            || !unit.independently_confirmed
            || rows.iter().any(|a| a.manual && a.rect.iou(unit.rect) > 0.)
        {
            continue;
        }
        let ink = |i, j| src.get_pixel(i, j).0 != [paper; 3];
        if !(y..b).any(|j| (l..r).any(|i| ink(i, j)))
            || (y..b).any(|j| (x..l).chain(r..u).any(|i| ink(i, j)))
            || (b - margin..b + margin).any(|j| (x..u).any(|i| ink(i, j)))
            || !(b + margin..v).any(|j| (x..u).filter(|&i| ink(i, j)).count() >= g as usize / 2)
        {
            continue;
        }
        let rect = &mut rows[i].rect;
        let bottom = rect.y + rect.h;
        rect.y = b as f32 / h as f32;
        rect.h = bottom - rect.y;
    }
}

// A split SP line may leave its decimal unconfirmed while the same number
// is already verified on the PV line. Require the two isolated bitmaps to
// agree, not just the spelling or a nearby unit.
fn repeated_decimal(src: &RgbImage, upper: BoxN, lower: BoxN, paper: u8) -> Option<BoxN> {
    let (w, h) = src.dimensions();
    let (l, t, r, b) = upper.to_pixel_rect(w, h);
    let (x, y, u, v) = lower.to_pixel_rect(w, h);
    let g = b - t;
    if !(18..=110).contains(&g)
        || r - l > 8 * g
        || l.abs_diff(x) > g / 3
        || y <= b
        || y - b > g
        || (v - y).abs_diff(g) > g / 2
        || u.abs_diff(r) > g
        || l < g / 4
        || r + g / 4 >= w
    {
        return None;
    }
    let left = l - g / 4;
    let right = r + g / 4;
    let ink = |i, j| src.get_pixel(i, j).0 != [paper; 3];
    let span = |start: u32, stop: u32| {
        let mut ys = (start..stop).filter(|&j| (left..right).any(|i| ink(i, j)));
        let a = ys.next()?;
        let z = ys.next_back()? + 1;
        Some((a, z))
    };
    let (a, z) = span(t, b)?;
    let (p, q) = span(y, v)?;
    if z - a != q - p || (z - a) * 2 < g || a <= t || z >= b || z + 2 >= p {
        return None;
    }
    let mut columns = (left..right).filter(|&i| (a..z).any(|j| ink(i, j)));
    let first = columns.next()?;
    let end = columns.next_back()? + 1;
    if first < left + 3 || end + 3 > right || end - first < g {
        return None;
    }

    let mut dark = 0;
    let mut errors = 0;
    for j in a..z {
        for i in left..right {
            let pixel = src.get_pixel(i, j).0;
            if crate::pixel_ops::px_sat(pixel) > 14 {
                return None;
            }
            dark += usize::from(crate::pixel_ops::luma(pixel) < 150);
            errors += usize::from(ink(i, j) != ink(i, j - a + p));
        }
    }
    if dark < g as usize || dark * 2 > ((end - first) * (z - a)) as usize || errors * 10 > dark {
        return None;
    }
    Some(BoxN {
        x: (first - 2) as f32 / w as f32,
        y: (a - 1) as f32 / h as f32,
        w: (end - first + 4) as f32 / w as f32,
        h: (z - a + 2) as f32 / h as f32,
    })
}

pub(super) fn confirm_setpoints(src: &RgbImage, rows: &mut [Region]) {
    for i in 0..rows.len() {
        let sp = &rows[i];
        if sp.kind != Kind::Value
            || !reliable(sp)
            || sp.independently_confirmed
            || !sp.numeric_only
            || sp.remove
            || sp.removal_requested
            || sp.review_choice.is_some()
            || !sp.text.contains('.')
            || !numeric::is_standalone_numeric(&sp.text)
        {
            continue;
        }
        let rect = sp.rect;
        let same_row =
            |r: &Region| ((r.rect.y - rect.y) + (r.rect.h - rect.h) / 2.).abs() < rect.h * 0.3;
        if !rows.iter().any(|r| {
            reliable(r)
                && r.kind == Kind::Label
                && r.text == "SP"
                && same_row(r)
                && r.rect.x + r.rect.w < rect.x
                && rect.x - r.rect.x < rect.w * 3.
        }) {
            continue;
        }
        let Some((mode, paper)) = rows.iter().find_map(|r| {
            let gap = r.rect.x - rect.x - rect.w;
            if !same_row(r) || gap <= 0. || gap > rect.w {
                return None;
            }
            r.flow_mode_unit(src, rows, BoxN::default())
                .map(|(_, paper)| (r, paper))
        }) else {
            continue;
        };
        let Some(pv) = rows.iter().find(|v| {
            reliable(v)
                && v.authorized_for_removal()
                && v.independently_confirmed
                && v.text == sp.text
                && v.confidence.unwrap_or_default() >= 0.95
                && v.effective_numeric_rect().y > rect.y
                && (v.rect.x - rect.x).abs() < 0.2 * rect.w
        }) else {
            continue;
        };
        let Some(area) = repeated_decimal(src, rect, pv.effective_numeric_rect(), paper) else {
            continue;
        };
        if area.x + area.w >= mode.rect.x
            || rows
                .iter()
                .any(|v| v.uid != sp.uid && v.uid != pv.uid && area.iou(v.rect) > 0.)
        {
            continue;
        }
        let sp = &mut rows[i];
        sp.rect = area;
        sp.number_bbox = Some(area);
        sp.independently_confirmed = true;
        sp.remove = true;
        sp.removal_requested = true;
    }
}

#[test]
fn repeated_decimal_requires_matching_ink_and_clear_margins() {
    use image::Rgb;
    let mut src = RgbImage::from_pixel(256, 256, Rgb([221; 3]));
    let rect = |y: f32| BoxN {
        x: 0.25,
        y: y / 256.,
        w: 0.375,
        h: 0.1875,
    };
    for y in [48, 108] {
        for x in [68, 93, 109, 134] {
            for j in y..y + 32 {
                for i in x..x + 6 {
                    src.put_pixel(i, j, Rgb([25; 3]));
                }
            }
        }
    }
    let matched = |image: &RgbImage| repeated_decimal(image, rect(40.), rect(100.), 221).is_some();
    assert!(matched(&src));
    let mut crossed = src.clone();
    for x in 1..200 {
        crossed.put_pixel(x, 65, Rgb([33; 3]));
    }
    assert!(!matched(&crossed));
    for y in 108..140 {
        for x in 134..140 {
            src.put_pixel(x, y, Rgb([221; 3]));
        }
    }
    assert!(!matched(&src));
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    #[ignore = "Requires a native controller crop and its unrefined automatic OCR rows"]
    fn native_repeated_sp_and_verified_unit() -> Result<()> {
        let src = image::open(std::env::var("HMI_FLOW_CROP")?)?.into_rgb8();
        let data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(std::env::var("HMI_FLOW_ROWS")?)?)?;
        let mut rows: Vec<Region> = serde_json::from_value(data["regions"].clone())?;
        let sp = rows
            .iter()
            .find(|v| v.text == "0.02" && !v.remove && !v.independently_confirmed)
            .unwrap()
            .uid;
        let unit = rows
            .iter()
            .find(|v| {
                v.text == "m3/h"
                    && v.kind == Kind::Unit
                    && (v.rect.x - rows.iter().find(|x| x.uid == sp).unwrap().rect.x).abs() < 0.03
                    && (v.rect.y - rows.iter().find(|x| x.uid == sp).unwrap().rect.y).abs() < 0.03
            })
            .unwrap()
            .clone();
        super::super::apply(
            &src,
            &mut rows,
            models_dir().as_deref(),
            &AtomicBool::new(false),
        )?;
        let u = rows.iter().find(|r| r.uid == unit.uid).unwrap();
        assert!(
            u.rect.y > unit.rect.y
                && (u.rect.y + u.rect.h - unit.rect.y - unit.rect.h).abs() < 1e-6
        );
        assert_eq!(u.text, unit.text);
        assert!(!u.remove);
        let idx = rows.iter().position(|v| v.uid == sp).unwrap();
        let value = &rows[idx];
        assert!(value.authorized_for_removal() && value.independently_confirmed);
        assert!(value.rect.x + value.rect.w < u.rect.x);
        assert_eq!(value.text, "0.02");
        let before = rows.clone();
        confirm_setpoints(&src, &mut rows);
        assert_eq!(rows, before);
        Ok(())
    }

    #[test]
    fn flow_unit_keeps_its_ink_and_rejects_manual_or_connected_fields() {
        let row = |kind, text: &str, top, bottom| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: 0.25,
                y: top as f32 / 256.,
                w: 0.25,
                h: (bottom - top) as f32 / 256.,
            },
            confidence: Some(0.99),
            independently_confirmed: true,
            manual: false,
            remove: kind == Kind::Status,
            removal_requested: kind == Kind::Status,
            numeric_only: false,
            number_bbox: None,
            review_choice: None,
        };
        let mut rows = vec![
            row(Kind::Status, "M", 64, 96),
            row(Kind::Unit, "m3/h", 89, 132),
            row(Kind::Tag, "FIC-1234-01", 16, 42),
            row(Kind::Unit, "%", 145, 172),
        ];
        rows[1].review_choice = Some(ReviewChoice::Keep);
        let mut src = RgbImage::from_pixel(128, 256, Rgb([221; 3]));
        for y in 70..92 {
            src.put_pixel(40, y, Rgb([0; 3]));
        }
        for x in 36..58 {
            src.put_pixel(x, 110, Rgb([0; 3]));
        }
        for i in 0..rows.len() {
            let mut manual = rows.clone();
            manual[i].manual = true;
            trim_unit_padding(&src, &mut manual);
            assert_eq!(manual[1].rect, rows[1].rect);
        }
        for choice in [ReviewChoice::Pending, ReviewChoice::Keep] {
            let mut kept = rows.clone();
            kept[0].review_choice = Some(choice);
            trim_unit_padding(&src, &mut kept);
            assert_eq!(kept[1].rect, rows[1].rect);
        }
        let mut crossing = src.clone();
        crossing.put_pixel(40, 97, Rgb([121; 3]));
        let before = rows[1].rect;
        trim_unit_padding(&crossing, &mut rows);
        assert_eq!(rows[1].rect, before);
        trim_unit_padding(&src, &mut rows);
        assert_eq!(rows[1].rect.to_pixel_rect(128, 256), (32, 96, 64, 132));
    }
}
