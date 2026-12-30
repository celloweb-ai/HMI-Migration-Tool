//! The lower trip threshold can exist without an upper one. Prove the
//! complete lower row, readout and rim before rereading its isolated ink.
use super::*;
use crate::domain_profile::is_suo;

pub(super) fn candidate(rgb: &RgbImage, rows: &[Region], value: &Region) -> Option<BoxN> {
    if value.kind != Kind::Value
        || !trusted(value)
        || value.confidence? < 0.95
        || value.remove
        || value.removal_requested
        || value.review_choice.is_some()
        || value.independently_confirmed
        || !value.numeric_only
        || !value.text.contains('.')
        || !numeric::is_standalone_numeric(&value.text)
    {
        return None;
    }
    let (w, h) = rgb.dimensions();
    let (x, y, r, b) = value.effective_numeric_rect().to_pixel_rect(w, h);
    let g = b - y;
    if !(16..=96).contains(&g)
        || !(g..=g * 5).contains(&(r - x))
        || x < g
        || y < g * 5
        || r + g >= w
        || b + g >= h
    {
        return None;
    }
    let find = |kind, test: &dyn Fn(&Region, f32, f32) -> bool| {
        unique((0..rows.len()).filter(|&i| {
            let a = &rows[i];
            if a.kind != kind || !trusted(a) {
                return false;
            }
            let (l, t, _, _) = a.rect.to_pixel_rect(w, h);
            test(
                a,
                (l as f32 - x as f32) / g as f32,
                (t as f32 - y as f32) / g as f32,
            )
        }))
    };
    let mode = find(Kind::Status, &|a, _, dy| {
        let (left, _, _, _) = a.rect.to_pixel_rect(w, h);
        a.independently_confirmed
            && !a.remove
            && is_suo(a.text.as_str())
            && dy.abs() < 0.4
            && (r..=r + g / 2).contains(&left)
    })?;
    let (_, _, right, _) = rows[mode].rect.to_pixel_rect(w, h);
    find(Kind::Status, &|a, _, dy| {
        let (left, _, _, _) = a.rect.to_pixel_rect(w, h);
        numeric::is_dynamic_timer_text(&a.text)
            && dy.abs() < 0.4
            && (right..=right + g * 3).contains(&left)
    })?;
    find(Kind::Tag, &|a, dx, dy| {
        measuring_point(&a.text) && (3.0..7.0).contains(&dx) && (-4.5..-2.0).contains(&dy)
    })?;
    let unit = find(Kind::Unit, &|a, dx, dy| {
        a.independently_confirmed
            && !a.remove
            && numeric::is_known_unit(&a.text)
            && (4.0..8.5).contains(&dx)
            && (-2.8..-1.0).contains(&dy)
    })?;
    let (ul, ut, _, ub) = rows[unit].rect.to_pixel_rect(w, h);
    find(Kind::Value, &|a, _, _| {
        let (_, t, end, d) = a.rect.to_pixel_rect(w, h);
        a.remove
            && a.independently_confirmed
            && a.numeric_only
            && end <= ul
            && ul - end < g
            && t < ub
            && d > ut
    })?;

    // The colored bottom rim may fall inside the OCR padding. A clear
    // channel must separate it from a single run of neutral ink on gray.
    let rim = (y - g / 2..y + g / 4).rev().find(|&j| {
        (x..r)
            .filter(|&i| crate::pixel_ops::px_sat(rgb.get_pixel(i, j).0) >= 100)
            .count()
            * 2
            >= (r - x) as usize
    })?;
    let (mut l, mut t, mut end, mut bottom) = (r, b, x, y);
    for j in (rim + 1).max(y)..b {
        for i in x.saturating_sub(3)..r + 3 {
            if rgb.get_pixel(i, j).0.into_iter().all(|v| v < 180) {
                l = l.min(i);
                t = t.min(j);
                end = end.max(i + 1);
                bottom = bottom.max(j + 1);
            }
        }
    }
    if t <= rim + 2 || bottom < t + g / 2 || end < l + g || l < x || end > r {
        return None;
    }
    let paper = rgb.get_pixel(l - 2, t - 2).0;
    if paper != [paper[0]; 3] || !(184..=205).contains(&paper[0]) {
        return None;
    }
    for j in t - 2..bottom + 2 {
        for i in l - 2..end + 2 {
            let p = rgb.get_pixel(i, j).0;
            if p != paper
                && (i < l || i >= end || j < t || j >= bottom || p != [p[0]; 3] || p[0] >= paper[0])
            {
                return None;
            }
        }
    }
    let area = bounds((w, h), l - 2, t - 2, end + 2, bottom + 2);
    if rows
        .iter()
        .any(|a| a.uid != value.uid && a.rect.iou(area) > 0.)
    {
        return None;
    }
    Some(area)
}

pub(super) fn verify(
    rgb: &RgbImage,
    rows: &mut [Region],
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    let mut budget = 24;
    for idx in 0..rows.len() {
        let Some(area) = candidate(rgb, rows, &rows[idx]) else {
            continue;
        };
        if budget == 0 {
            break;
        }
        budget -= 1;
        check_cancel(cancel)?;
        let (x, y, r, b) = area.to_pixel_rect(rgb.width(), rgb.height());
        let patch = image::imageops::crop_imm(rgb, x, y, r - x, b - y).to_image();
        // Pad the isolated text with its own background. Enlarging the
        // source rectangle would introduce a rim or the protected badge.
        for pad in [0, (b - y) / 8, (b - y) / 4] {
            let mut sample =
                RgbImage::from_pixel(r - x + 2 * pad, b - y + 2 * pad, *patch.get_pixel(0, 0));
            image::imageops::replace(&mut sample, &patch, pad.into(), pad.into());
            let Some((word, _)) = field_checks::reread_crop(models, &sample, cancel)? else {
                continue;
            };
            if word == rows[idx].text {
                rows[idx].number_bbox = Some(area);
                rows[idx].independently_confirmed = true;
                rows[idx].remove = true;
            }
            break;
        }
    }
    Ok(())
}

#[test]
#[ignore = "Requires private native three-screen SUO corpus and OCR models"]
fn native_lower_trip_thresholds() -> Result<()> {
    let root = PathBuf::from(std::env::var("HMI_NUMERIC_REPLAY_ROOT")?);
    let models = models_dir().unwrap();
    for (case, expected) in [
        ("topside209", "3.20"),
        ("topside240", "412.00"),
        ("vendor127", "15.00"),
    ] {
        let folder = root.join(case);
        let raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(folder.join("review-session.pivision"))?)?;
        let mut page: Page = serde_json::from_value(raw["pages"][0].clone())?;
        for r in &mut page.regions {
            r.rect = r.rect.local(page.crop);
            r.number_bbox = r.number_bbox.map(|a| a.local(page.crop));
        }
        let source = image::open(folder.join("original-crop.png"))?.into_rgb8();
        let before = page.regions.clone();
        let i =
            unique((0..before.len()).filter(|&j| before[j].text == expected && !before[j].remove))
                .expect("one outstanding lower trip field");
        assert!(
            candidate(&source, &before, &before[i]).is_some(),
            "geometry {case}"
        );
        verify(&source, &mut page.regions, &models, &AtomicBool::new(false))?;
        for (j, row) in page.regions.iter().enumerate() {
            if i == j {
                assert!(row.remove && row.independently_confirmed, "reread {case}");
                assert_eq!(row.text, before[i].text);
            } else {
                assert_eq!(*row, before[j], "{case}");
            }
        }
    }
    Ok(())
}
