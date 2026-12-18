use super::*;
use crate::model::ValuePlaceholder;

pub(super) fn draw(image: &mut RgbImage, page: &Page, settings: &Settings, protected: &[BoxN]) {
    if !settings.remove_values || settings.value_placeholder == ValuePlaceholder::Off {
        return;
    }
    let (w, h) = (image.width() as usize, image.height() as usize);
    let line = ((h as f32 / 1806.).round() as usize).max(1);
    let shade = luma(settings.placeholder_color);
    for region in page.regions.iter().filter(|r| r.authorized_for_removal()) {
        let Some(rect) = region.effective_numeric_rect().clipped_local(page.crop) else {
            continue;
        };
        let (x0, y0, x1, y1) = rect.to_pixel_rect(w as u32, h as u32);
        for y in y0 as usize..y1 as usize {
            for x in x0 as usize..x1 as usize {
                let edge = x < x0 as usize + line
                    || x + line >= x1 as usize
                    || y < y0 as usize + line
                    || y + line >= y1 as usize;
                if (settings.value_placeholder == ValuePlaceholder::Filled || edge)
                    && !px_protected(x, y, w, h, protected, &[])
                {
                    image.put_pixel(x as u32, y as u32, Rgb([shade; 3]));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Region, Source};
    #[test]
    fn placeholders_remain_inside_confirmed_value_and_preserve_overlapping_labels() {
        let mut image = RgbImage::from_pixel(100, 100, Rgb([192; 3]));
        let mut page = Page::new(0, "demo".into(), Source::Image("demo.png".into()));
        page.regions.push(Region {
            manual: true,
            remove: true,
            numeric_only: true,
            number_bbox: None,
            confidence: None,
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "12.5".into(),
            rect: BoxN {
                x: 0.2,
                y: 0.2,
                w: 0.3,
                h: 0.2,
            },
            kind: Kind::Value,
        });
        let protected = BoxN {
            x: 0.2,
            y: 0.2,
            w: 0.05,
            h: 0.2,
        };
        draw(
            &mut image,
            &page,
            &Settings {
                value_placeholder: ValuePlaceholder::Outline,
                ..Settings::default()
            },
            &[protected],
        );
        assert_eq!(image.get_pixel(20, 25).0, [192; 3]);
        assert_eq!(image.get_pixel(35, 20).0, [150; 3]);
        assert_eq!(image.get_pixel(35, 30).0, [192; 3]);
        assert_eq!(image.get_pixel(60, 30).0, [192; 3]);
    }
}
