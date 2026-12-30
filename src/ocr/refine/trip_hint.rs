//! A partial letter inside a digital alarm is only a hint. Recover the
//! word from the field itself, separately from its red annunciator.
use super::*;

fn word_box(img: &RgbImage, field: BoxN) -> Option<BoxN> {
    let (w, h) = img.dimensions();
    let (a, t, b, d) = field.to_pixel_rect(w, h);
    let g = d - t;
    if !(18..=108).contains(&g) || !(4 * g..=8 * g).contains(&(b - a)) {
        return None;
    }
    let red_count = (t..d)
        .flat_map(|y| (a..a + g * 2).map(move |x| (x, y)))
        .filter(|&(x, y)| crate::cv::is_red(img.get_pixel(x, y).0))
        .count() as u32;
    if !(g * g / 5..g * g).contains(&red_count) {
        return None;
    }
    let (mut left, mut top, mut right, mut bottom) = (b, d, a, t);
    for y in t + 2..d - 2 {
        for x in a + 2 * g..b - 2 {
            if crate::pixel_ops::luma(img.get_pixel(x, y).0) < 170 {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x + 1);
                bottom = bottom.max(y + 1);
            }
        }
    }
    let gh = bottom.checked_sub(top)?;
    let gw = right.checked_sub(left)?;
    if gh < g / 2
        || gh * 5 > g * 4
        || !(2 * gh..=4 * gh).contains(&gw)
        || left < a + 3 * g
        || b - right > g / 2
        || (top + bottom).abs_diff(t + d) > g / 4
    {
        return None;
    }
    let pad = gh / 6;
    let x = left - pad;
    let y = (top - pad).max(t + 1);
    let stop = (right + pad).min(b - 1);
    let end = (bottom + pad).min(d - 1);
    Some(BoxN {
        x: (x as f32 + 0.2) / w as f32,
        y: (y as f32 + 0.2) / h as f32,
        w: ((stop - x) as f32 - 0.4) / w as f32,
        h: ((end - y) as f32 - 0.4) / h as f32,
    })
}

pub(super) fn verify(
    img: &RgbImage,
    rows: &mut [Region],
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    let mut budget = 12;
    for i in 0..rows.len() {
        let r = &rows[i];
        if r.manual
            || r.review_choice.is_some()
            || r.remove
            || r.removal_requested
            || r.kind != Kind::Label
            || r.independently_confirmed
            || r.confidence.is_none_or(|s| s >= 0.8)
            || !matches!(r.text.trim(), "I" | "T" | "R" | "P")
            || !r.rect.valid()
        {
            continue;
        }
        let Some(tag) = rows.iter().find(|v| {
            reliable(v)
                && v.kind == Kind::Tag
                && v.text.starts_with("XY-")
                && v.rect.x < r.rect.x
                && r.rect.x < v.rect.x + v.rect.w
                && v.rect.y + v.rect.h <= r.rect.y
                && r.rect.y - v.rect.y < 3. * v.rect.h
        }) else {
            continue;
        };
        check_cancel(cancel)?;
        if budget == 0 {
            break;
        }
        budget -= 1;
        let g = tag.rect.h.max(r.rect.h);
        let seed = BoxN {
            y: (r.rect.y + (r.rect.h - g) * 0.5).max(0.),
            h: g,
            ..r.rect
        };
        let Some(field) = discrete_fields::bright_frame(img, seed) else {
            continue;
        };
        if rows
            .iter()
            .enumerate()
            .any(|(j, v)| i != j && v.rect.iou(field) > 0.)
        {
            continue;
        }
        let Some(word) = word_box(img, field).filter(|b| b.contains_center(r.rect)) else {
            continue;
        };
        let Some((text, score)) = field_checks::reread(models, img, word, cancel)? else {
            continue;
        };
        if text != "TRIP" {
            continue;
        }
        let r = &mut rows[i];
        r.text = text;
        r.kind = Kind::Status;
        r.confidence = Some(score);
        r.rect = word;
        r.independently_confirmed = true;
        r.remove = true;
        r.removal_requested = true;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_box_excludes_the_alarm_and_requires_a_red_indicator() {
        let mut img = RgbImage::from_pixel(300, 50, image::Rgb([221; 3]));
        for y in 10..40 {
            for x in 200..294 {
                img.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
        assert!(word_box(&img, BoxN::default()).is_none());
        for y in 5..45 {
            for x in 10..50 {
                img.put_pixel(x, y, image::Rgb([214, 44, 32]));
            }
        }
        let word = word_box(&img, BoxN::default()).unwrap();
        assert!(word.x > 0.6 && word.x + word.w < 1.);
    }

    #[test]
    #[ignore = "Requires a private native discrete alarm and OCR models"]
    fn native_trip_hint() -> Result<()> {
        let folder = PathBuf::from(std::env::var("HMI_TEST_TRIP_CASE")?);
        let raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(folder.join("review-session.pivision"))?)?;
        let mut page: Page = serde_json::from_value(raw["pages"][0].clone())?;
        for r in &mut page.regions {
            r.rect = r.rect.local(page.crop);
        }
        let source = image::open(folder.join("original-crop.png"))?.into_rgb8();
        let before = page.regions.clone();
        verify(
            &source,
            &mut page.regions,
            &models_dir().unwrap(),
            &AtomicBool::new(false),
        )?;
        let changed: Vec<_> = before
            .iter()
            .zip(&page.regions)
            .filter(|(a, b)| a != b)
            .collect();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].1.text, "TRIP");
        assert!(changed[0].1.independently_confirmed && changed[0].1.remove);
        Ok(())
    }
}
