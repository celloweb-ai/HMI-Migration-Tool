//! Integer trip settings can be outside an inactive PV field. Require the
//! complete instrument layout and a separate MOS plate on the same row.
use super::*;
use crate::domain_profile::{is_suo, MOS};

type Well = (usize, usize, usize, usize);

fn slots(rgb: &RgbImage, rows: &[Region], wells: &[Well]) -> Vec<BoxN> {
    let (w, h) = rgb.dimensions();
    let mut result = Vec::new();
    let center = |r: &Region| {
        let (l, t, u, d) = r.rect.to_pixel_rect(w, h);
        ((l + u) / 2, (t + d) / 2)
    };
    for &(a, t, b, d) in wells {
        let (a, t, b, d) = (a as u32, t as u32, b as u32, d as u32);
        let g = d - t;
        if !(20..=108).contains(&g) || !(g * 5..=g * 8).contains(&(b - a)) || t < g || d + g >= h {
            continue;
        }
        let has = |kind: Kind, x: u32, y: u32, x2: u32, y2: u32, pred: &dyn Fn(&Region) -> bool| {
            rows.iter().any(|r| {
                if r.kind != kind || !trusted(r) {
                    return false;
                }
                let (u, v) = center(r);
                (x..x2).contains(&u) && (y..y2).contains(&v) && pred(r)
            })
        };
        let mid = (a + b) / 2;
        if !has(Kind::Tag, mid, t - g, b, t, &|r| measuring_point(&r.text))
            || !has(Kind::Unit, mid, t, b, d, &|r| {
                r.independently_confirmed && numeric::is_known_unit(&r.text)
            })
            || !has(Kind::Value, a, t, b, d, &|r| {
                r.numeric_only && r.independently_confirmed && r.remove
            })
        {
            continue;
        }
        for y in [t - g, d] {
            if !has(Kind::Status, b, y, b + 2 * g, y + g, &|r| {
                r.text == MOS && !r.remove
            }) {
                continue;
            }
            let mut edge = a + g * 3 / 2;
            if let Some(m) = rows.iter().find(|r| {
                r.kind == Kind::Status && is_suo(r.text.as_str()) && {
                    let (x, v) = center(r);
                    (y..y + g).contains(&v) && (a..mid).contains(&x)
                }
            }) {
                edge = edge.min(m.rect.to_pixel_rect(w, h).0.saturating_sub(2));
            }
            if edge > a + g / 2 {
                result.push(bounds((w, h), a, y, edge, y + g));
            }
        }
    }
    result
}

pub(super) fn verify(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    if !rows
        .iter()
        .any(|r| r.kind == Kind::Status && r.text == MOS && trusted(r))
    {
        return Ok(());
    }
    let wells = detect_indicator_pill_boxes(rgb);
    let (w, h) = rgb.dimensions();
    for area in slots(rgb, rows, &wells) {
        check_cancel(cancel)?;
        let mut parts: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| area.contains_center(r.rect).then_some(i))
            .collect();
        if parts.len() > 2
            || parts.iter().any(|&i| {
                let r = &rows[i];
                r.kind != Kind::Value
                    || !trusted(r)
                    || r.review_choice.is_some()
                    || !r.numeric_only
                    || r.remove
                    || r.confidence.unwrap_or_default() < 0.95
                    || !r.text.bytes().all(|c| c.is_ascii_digit())
            })
        {
            continue;
        }
        let (l, t, u, d) = area.to_pixel_rect(w, h);
        let g = d - t;
        if g < 18 || l < 3 || t < 2 {
            continue;
        }
        let mut left = u;
        let mut right = l;
        let mut top = d;
        let mut bottom = t;
        for y in t + 2..d - 2 {
            for x in l..u {
                if crate::pixel_ops::luma(rgb.get_pixel(x, y).0) < 75 {
                    left = left.min(x);
                    right = right.max(x + 1);
                    top = top.min(y);
                    bottom = bottom.max(y + 1);
                }
            }
        }
        if left >= right
            || !(g / 2..=g * 3 / 2).contains(&(right - left))
            || !(g / 3..=g * 2 / 3).contains(&(bottom - top))
            || right + 2 > u
            || left < l + 2
            || bottom + 2 > d
            || top < t + 2
        {
            continue;
        }
        // Subpixel rasterization leaves coloured strokes beyond the black
        // core. Keep the quiet margin inside the slot for the mask and the
        // line detector, including when two OCR boxes became one reading.
        let pad = (g / 6).max(4);
        let rect = bounds(
            (w, h),
            left.saturating_sub(pad),
            top.saturating_sub(pad).max(t),
            (right + pad).min(u),
            (bottom + pad).min(d),
        );
        if rows
            .iter()
            .enumerate()
            .any(|(i, r)| !parts.contains(&i) && r.rect.iou(rect) > 0.)
        {
            continue;
        }
        parts.sort_by_key(|&i| rows[i].rect.to_pixel_rect(w, h).0);
        let expected = parts
            .iter()
            .map(|&i| rows[i].text.as_str())
            .collect::<String>();
        // Only attempt a missing number in the dedicated slot preceding an
        // independently confirmed SUO marker. Other unlabelled ink stays put.
        if parts.is_empty()
            && !rows.iter().any(|r| {
                r.kind == Kind::Status
                    && r.independently_confirmed
                    && trusted(r)
                    && !r.remove
                    && is_suo(r.text.as_str())
                    && {
                        let (a, y, _, b) = r.rect.to_pixel_rect(w, h);
                        (t..d).contains(&((y + b) / 2)) && (right..right + g / 2).contains(&a)
                    }
            })
        {
            continue;
        }
        if parts.iter().any(|&i| !rect.contains_center(rows[i].rect)) {
            continue;
        }
        let mut reading = None;
        for pad in [2, 5, 8] {
            let probe = bounds(
                (w, h),
                left.saturating_sub(pad).max(l),
                top.saturating_sub(pad).max(t),
                (right + pad).min(u),
                (bottom + pad).min(d),
            );
            if let Some((word, score)) = field_checks::reread(models, rgb, probe, cancel)? {
                if (2..=3).contains(&word.len())
                    && word.bytes().all(|c| c.is_ascii_digit())
                    && (expected.is_empty() || word == expected)
                {
                    reading = Some((word, score));
                }
                break;
            }
        }
        let Some((text, score)) = reading else {
            continue;
        };
        let item = Region {
            uid: parts
                .first()
                .map_or_else(crate::model::new_region_id, |&i| rows[i].uid),
            text,
            rect,
            number_bbox: Some(rect),
            confidence: Some(score),
            kind: Kind::Value,
            manual: false,
            numeric_only: true,
            independently_confirmed: true,
            remove: true,
            removal_requested: true,
            review_choice: None,
        };
        if let Some(&i) = parts.first() {
            rows[i] = item;
            if let Some(&j) = parts.get(1) {
                rows.remove(j);
            }
        } else {
            rows.push(item)
        }
    }
    Ok(())
}

#[test]
fn numeric_setting_needs_measuring_point_verified_pv_unit_and_same_row_mos() {
    use super::tests::row;
    let image = RgbImage::new(1000, 800);
    let sample = [
        row("PI-1111-01", Kind::Tag, 420, 140, 170),
        row("0", Kind::Value, 417, 210, 31),
        row("Barg", Kind::Unit, 464, 210, 111),
        row("MOS", Kind::Status, 628, 140, 80),
    ];
    let proof = |rows: &[Region]| slots(&image, rows, &[(225, 200, 610, 260)]);
    assert_eq!(proof(&sample).len(), 1);
    for i in 0..sample.len() {
        let mut rows = sample.clone();
        rows[i].manual = true;
        assert!(proof(&rows).is_empty());
        rows[i].manual = false;
        rows[i].rect.y += 0.3;
        assert!(proof(&rows).is_empty());
    }
    for (i, text) in [(0, "PUMP"), (2, "CAPTION"), (3, "UCP")] {
        let mut rows = sample.clone();
        rows[i].text = text.into();
        assert!(proof(&rows).is_empty());
    }
    let mut rows = sample.clone();
    rows[1].independently_confirmed = false;
    assert!(proof(&rows).is_empty());
    rows[1].independently_confirmed = true;
    rows[2].independently_confirmed = false;
    assert!(proof(&rows).is_empty());
}

#[test]
#[ignore = "Requires local native crop, session and OCR models"]
fn native_integer_trip_slots() -> Result<()> {
    for (case, n) in [("topside199", 8), ("marine80", 1)] {
        let dir = PathBuf::from(std::env::var("HMI_LIMIT_TEST")?).join(case);
        let raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("review-session.pivision"))?)?;
        let mut page: Page = serde_json::from_value(raw["pages"][0].clone())?;
        let src = image::open(dir.join("original-crop.png"))?.into_rgb8();
        for r in &mut page.regions {
            r.rect = r.rect.local(page.crop);
            r.number_bbox = r.number_bbox.map(|v| v.local(page.crop));
        }
        let before = page.regions.clone();
        verify(
            &src,
            &mut page.regions,
            &models_dir().unwrap(),
            &AtomicBool::new(false),
        )?;
        let delta: Vec<_> = page
            .regions
            .iter()
            .filter(|r| !before.contains(r))
            .map(|r| r.text.clone())
            .collect();
        eprintln!("{case} {delta:?}");
        assert_eq!(delta.len(), n);
        for value in page
            .regions
            .iter()
            .filter(|r| !before.contains(r) && r.text == "315")
        {
            let mut local = Page::new(
                0,
                "Limit and signal".into(),
                crate::model::Source::Image("unused".into()),
            );
            let (w, h) = src.dimensions();
            let (a, t, _, _) = value.rect.to_pixel_rect(w, h);
            let (x, y) = (a - 128, t - 215);
            let area = bounds((w, h), x, y, x + 640, y + 512);
            let signal = image::imageops::crop_imm(&src, x, y, 640, 512).to_image();
            for r in &page.regions {
                if r.uid != value.uid && (r.kind != Kind::Tag || !area.contains_center(r.rect)) {
                    continue;
                }
                let mut new = r.clone();
                new.rect = r.rect.local(area);
                new.number_bbox = r.number_bbox.map(|b| b.local(area));
                local.regions.push(new);
            }
            let cleaned = processing::clean(
                &image::DynamicImage::ImageRgb8(signal.clone()),
                &local,
                &crate::model::Settings {
                    remove_values: true,
                    trim_system_chrome: false,
                    deskew: false,
                    ..Default::default()
                },
            );
            let mut residue = 0;
            let mut losses = 0;
            for j in 2456..2483 {
                for i in 2182..2249 {
                    let (u, v) = (i - x, j + 385 - y);
                    let p = cleaned.get_pixel(u, v).0;
                    if signal.get_pixel(u, v).0 == [95; 3] && p != [95; 3] {
                        losses += 1
                    }
                    if !(2193..2196).contains(&i) && p != [192; 3] {
                        residue += 1
                    }
                }
            }
            assert_eq!((residue, losses), (0, 0));
        }
    }
    Ok(())
}
