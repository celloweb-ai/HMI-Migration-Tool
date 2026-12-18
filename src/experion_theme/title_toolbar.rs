use super::*;

fn toolbar_pixel([r, g, b]: [u8; 3]) -> bool {
    r >= 100 && b >= r.saturating_add(10) && g >= r.saturating_add(4)
}

pub(crate) fn residual_title_toolbar_pixels(img: &RgbImage, end: u32, protect: &[BoxN]) -> usize {
    let (w, h) = img.dimensions();
    if end == 0 || end >= h || end > h / 3 {
        return 0;
    }
    (0..end)
        .flat_map(|y| ((w * 68 / 100)..w).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            !is_protected_pixel(x as usize, y as usize, w as usize, h as usize, protect)
                && toolbar_pixel(img.get_pixel(x, y).0)
        })
        .count()
}

/// Remove controls sharing the retained title band, preserving static text and
/// explicit user decisions. A blue-grey icon signature is required first.
pub(crate) fn clean_title_toolbar(img: &mut RgbImage, page: &Page, end: u32) {
    let (w, h) = img.dimensions();
    let tone = crate::cv::Tone::new(img);
    if end == 0 || end >= h || end > h / 3 {
        return;
    }
    let protect: Vec<_> = page
        .regions
        .iter()
        .filter(|r| {
            r.kind == Kind::Protect
                || r.kind == Kind::Tag
                || (r.manual && !r.remove)
                || (r.kind == Kind::Label
                    && r.text.chars().filter(|c| c.is_alphabetic()).count() >= 3)
        })
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .collect();
    if residual_title_toolbar_pixels(img, end, &protect) < 6 {
        return;
    }
    let mut samples = Vec::new();
    for y in 0..end {
        for x in (0..w).step_by((w as usize / 160).max(1)) {
            let p = img.get_pixel(x, y).0;
            if sat(p) <= 8 && (130..=245).contains(&tone.luma(p)) {
                samples.push(p);
            }
        }
    }
    let fill = median_rgb_of(&samples, tone.native([221; 3]));
    for y in 0..end {
        for x in (w * 68 / 100)..w {
            if !is_protected_pixel(x as usize, y as usize, w as usize, h as usize, &protect) {
                img.put_pixel(x, y, Rgb(fill));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Region, Source};
    #[test]
    fn retained_title_loses_toolbar_icons_but_keeps_static_header_labels() {
        let mut img = RgbImage::from_pixel(1000, 400, Rgb([192; 3]));
        for y in 0..32 {
            for x in 0..1000 {
                img.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        for y in 8..22 {
            for x in 300..480 {
                img.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        for y in 8..22 {
            for x in 740..790 {
                img.put_pixel(x, y, Rgb([40; 3]));
            }
        }
        for x in [700, 850, 910] {
            for y in 10..18 {
                for xx in x..x + 8 {
                    img.put_pixel(xx, y, Rgb([140, 165, 180]));
                }
            }
        }
        let mut page = Page::new(0, "neutral".into(), Source::Image("neutral.png".into()));
        page.regions.push(Region {
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: true,
            text: "MODULE".into(),
            kind: Kind::Label,
            rect: BoxN {
                x: 0.74,
                y: 0.02,
                w: 0.05,
                h: 0.035,
            },
        });
        assert!(residual_title_toolbar_pixels(&img, 32, &[]) > 0);
        clean_title_toolbar(&mut img, &page, 32);
        assert_eq!(residual_title_toolbar_pixels(&img, 32, &[]), 0);
        assert_eq!(img.get_pixel(710, 14).0, [221; 3]);
        assert_eq!(img.get_pixel(400, 14).0, [20; 3]);
        assert_eq!(img.get_pixel(760, 14).0, [40; 3]);
        assert_eq!(img.get_pixel(710, 70).0, [192; 3]);
    }
}
