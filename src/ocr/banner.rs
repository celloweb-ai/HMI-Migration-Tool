//! Recover a heading split across OCR tiles. Look for a single bold line
//! on the light Station strip, away from the right-hand toolbar.
use super::*;

fn strip(img: &RgbImage) -> Option<BoxN> {
    let (w, h) = img.dimensions();
    if w < 800 || h < 300 {
        return None;
    }
    let mut left = w;
    let mut right = 0;
    let mut top = h;
    let mut bottom = 0;
    for y in h / 20..h * 8 / 100 {
        let light = (w / 12..w * 2 / 3)
            .step_by(11)
            .filter(|&x| {
                let [r, g, b] = img.get_pixel(x, y).0;
                (210..=235).contains(&r) && g.abs_diff(r) < 4 && b.abs_diff(r) < 4
            })
            .count();
        if light * 11 < (w / 3) as usize {
            continue;
        }
        for x in w / 12..w * 2 / 3 {
            if img.get_pixel(x, y).0.iter().all(|&v| v < 95) {
                left = left.min(x);
                right = right.max(x + 1);
                top = top.min(y);
                bottom = bottom.max(y + 1);
            }
        }
    }
    if right <= left + w / 22
        || bottom <= top + h / 100
        || (left + right) < w / 2
        || (left + right) > w
    {
        return None;
    }
    let pad = ((bottom - top) / 5).min(left).min(w - right);
    Some(BoxN {
        x: (left - pad) as f32 / w as f32,
        y: (top - pad) as f32 / h as f32,
        w: (right - left + 2 * pad) as f32 / w as f32,
        h: (bottom - top + 2 * pad) as f32 / h as f32,
    })
}

pub(super) fn recover(
    models: &Path,
    img: &RgbImage,
    existing: &mut Vec<Detection>,
    cancel: &AtomicBool,
) -> Result<()> {
    let Some(area) = strip(img) else {
        return Ok(());
    };
    if existing
        .iter()
        .any(|r| area.contains_center(r.rect) && r.rect.w > area.w * 0.86 && r.confidence > 0.8)
    {
        return Ok(());
    }
    for mut line in paddle::lines_cancellable(models, img, &[area], cancel)? {
        if line.confidence >= 0.85
            && line.text.chars().filter(|c| c.is_alphabetic()).count() >= 6
            && !line.text.contains("..")
        {
            line.engine = Engine::Paddle;
            existing.push(line);
        }
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn a_partial_tab_and_toolbar_do_not_expand_the_title() {
    let mut img = RgbImage::from_pixel(1600, 900, image::Rgb([192; 3]));
    assert!(strip(&img).is_none());
    for y in 48..70 {
        for x in 0..1600 {
            let text = (51..67).contains(&y) && ((390..740).contains(&x) || x > 1200);
            img.put_pixel(x, y, image::Rgb([if text { 0 } else { 221 }; 3]));
        }
    }
    let (l, _, r, _) = strip(&img).unwrap().to_pixel_rect(1600, 900);
    assert!(l < 390 && r > 740 && r < 760);
}
