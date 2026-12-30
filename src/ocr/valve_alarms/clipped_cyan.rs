//! A black inverse readout can cover most of a downward warning triangle.
//! Only its cyan tip and enclosing rim outside the plate may be cleared.
use super::*;

pub(super) fn detect(
    image: &RgbImage,
    reading: BoxN,
    regions: &[crate::model::Region],
    crop: BoxN,
) -> Option<Icon> {
    let (w, h) = image.dimensions();
    let bounds @ (_, t, end, b) = crate::ocr::inverse_fields::sealed_bounds(image, reading)?;
    if !regions.iter().any(|r| {
        r.kind == Kind::Unit
            && !r.manual
            && !r.remove
            && r.confidence.unwrap_or_default() >= 0.95
            && r.text.trim() == "%"
            && r.rect.clipped_local(crop).is_some_and(|rect| {
                let (x, y, _, bottom) = rect.to_pixel_rect(w, h);
                x.abs_diff(end) <= 2 && y <= t && bottom >= b
            })
    }) {
        return None;
    }
    let icon = tip(image, bounds)?;
    (!regions.iter().any(|r| {
        r.rect
            .clipped_local(crop)
            .is_some_and(|area| area.iou(icon.bounds) > 0.)
    }))
    .then_some(icon)
}

fn tip(image: &RgbImage, (left, top, _, bottom): (u32, u32, u32, u32)) -> Option<Icon> {
    let height = bottom - top;
    if height < 24 || left <= height / 4 + 2 {
        return None;
    }
    let pixel = |x, y| image.get_pixel(x, y).0;
    let cyan = |[r, g, b]: [u8; 3]| r == 0 && g == b && (120..=215).contains(&g);
    let start = (top..bottom).find(|&y| cyan(pixel(left - 1, y)))?;
    let stop = (start..bottom).find(|&y| !cyan(pixel(left - 1, y)))?;
    let rim = |y| pixel(left - 1, y) == [0; 3];
    let t = (top..start).rfind(|&y| !rim(y))? + 1;
    let b = (stop..bottom).find(|&y| !rim(y))?;
    if start < t + 2
        || stop + 2 > b
        || !(3..=height / 4).contains(&(stop - start))
        || !(height / 4..=height / 2).contains(&(b - t))
    {
        return None;
    }
    let paper = [221; 3];
    let mut pixels = Vec::new();
    let mut l = left;
    let mut core = None;
    for y in t - 1..=b {
        let mut x = left;
        if (t..b).contains(&y) {
            while x > left - height / 4 && cyan(pixel(x - 1, y)) {
                x -= 1;
            }
            if (start..stop).contains(&y) {
                let width = left - x;
                if width == 0 || width > height / 8 || *core.get_or_insert(width) != width {
                    return None;
                }
            } else if x != left {
                return None;
            }
            let edge = x;
            while x > left - height / 4 && pixel(x - 1, y) == [0; 3] {
                x -= 1;
            }
            if edge - x < 2 {
                return None;
            }
            l = l.min(x);
            pixels.extend((x..left).map(|i| (i, y)));
        }
        if pixel(x - 1, y) != paper || pixel(x - 2, y) != paper {
            return None;
        }
    }
    if !(l..left).all(|x| pixel(x, t - 1) == paper && pixel(x, b) == paper) {
        return None;
    }
    let (w, h) = image.dimensions();
    Some(Icon {
        bounds: BoxN {
            x: l as f32 / w as f32,
            y: t as f32 / h as f32,
            w: (left - l) as f32 / w as f32,
            h: (b - t) as f32 / h as f32,
        },
        pixels,
        background: paper,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn clipped_alarm_tip_stops_at_the_plate_and_rejects_an_attached_line() {
        let mut image = RgbImage::from_pixel(256, 96, Rgb([221; 3]));
        let plate = (40, 16, 216, 76);
        for y in 16..76 {
            for x in 40..216 {
                image.put_pixel(x, y, Rgb([0; 3]));
            }
            image.put_pixel(26, y, Rgb([150; 3]));
        }
        let expected = image.clone();
        for y in 22..46 {
            let edge = if (26..40).contains(&y) { 34 } else { 37 };
            for x in edge..40 {
                let p = if (30..37).contains(&y) && x >= 37 {
                    [0, 171, 171]
                } else {
                    [0; 3]
                };
                image.put_pixel(x, y, Rgb(p));
            }
        }
        let mut with_line = image.clone();
        for x in 0..35 {
            with_line.put_pixel(x, 32, Rgb([0; 3]));
        }
        assert!(tip(&with_line, plate).is_none());
        let icon = tip(&image, plate).unwrap();
        icon.erase(&mut image);
        assert_eq!(image, expected);
    }
}
