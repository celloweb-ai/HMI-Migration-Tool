//! An explicit decision on a QA component changes chromatic pixels only.
//! Unit/label ink, neutral contours and protected regions remain untouched.
use super::*;

pub(super) fn apply(image: &mut RgbImage, page: &Page, requests: &[crate::model::PixelCleanup]) {
    let (w, h) = image.dimensions();
    let background = dominant(image);
    let protected: Vec<_> = page
        .regions
        .iter()
        .filter(|r| {
            matches!(
                r.kind,
                Kind::Protect | Kind::Tag | Kind::Label | Kind::Unit | Kind::Interlock
            ) || crate::safety::preserved_alarm_limit(r)
                || r.manual && !r.remove
        })
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .map(|r| r.to_pixel_rect(w, h))
        .collect();
    for request in requests {
        let Some(rect) = request.rect.clipped_local(page.crop) else {
            continue;
        };
        let (x0, y0, x1, y1) = rect.to_pixel_rect(w, h);
        let surface = fills::light_surface(image, (x0, y0, x1, y1), background);
        for y in y0..y1 {
            for x in x0..x1 {
                if protected
                    .iter()
                    .any(|&(a, b, c, d)| x >= a && x < c && y >= b && y < d)
                {
                    continue;
                }
                let p = image.get_pixel(x, y).0;
                let [r, g, b] = p;
                let matches = match request.reason.as_str() {
                    "pixels vermelhos residuais" => {
                        r > g.saturating_add(25) && r > b.saturating_add(25)
                    }
                    "pixels amarelos residuais" => {
                        r > 130 && g > 100 && b.saturating_add(25) < r.min(g)
                    }
                    "pixels ciano residuais" => {
                        g > r.saturating_add(20) && b > r.saturating_add(20)
                    }
                    _ => false,
                };
                if matches {
                    // The dominant channel retains antialiasing at a dark rim.
                    let coverage = f32::from(*p.iter().max().unwrap()) / 255.;
                    image.put_pixel(
                        x,
                        y,
                        Rgb(surface.map(|c| (f32::from(c) * coverage).round() as u8)),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Region;
    #[test]
    fn a_located_cleanup_changes_pixels_but_never_black_contours_or_units() {
        let mut image = RgbImage::from_pixel(80, 60, Rgb([192; 3]));
        for y in 20..35 {
            for x in 15..30 {
                image.put_pixel(x, y, Rgb([255, 0, 0]));
            }
        }
        image.put_pixel(20, 25, Rgb([0; 3]));
        let mut page = Page::new(
            0,
            "QA".into(),
            crate::model::Source::Image("qa-fixture".into()),
        );
        page.regions.push(Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Unit,
            text: "bar".into(),
            rect: BoxN {
                x: 0.3,
                y: 0.3,
                w: 0.15,
                h: 0.3,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        });
        // Source proof is checked by the caller; use a real temporary file to
        // construct this fixture's version without inventing metadata.
        let file =
            std::env::temp_dir().join(format!("qa-cleanup-{}.png", crate::model::new_region_id()));
        image.save(&file).unwrap();
        let source = crate::model::Source::Image(file.clone());
        let request = crate::model::PixelCleanup {
            rect: BoxN {
                x: 0.1,
                y: 0.2,
                w: 0.5,
                h: 0.5,
            },
            reason: "pixels vermelhos residuais".into(),
            version: source.version().unwrap(),
            source,
            crop: BoxN::default(),
        };
        apply(&mut image, &page, &[request]);
        assert_eq!(image.get_pixel(18, 24).0, [192; 3]);
        assert_eq!(image.get_pixel(20, 25).0, [0; 3]);
        assert_eq!(image.get_pixel(26, 24).0, [255, 0, 0]);
        std::fs::remove_file(file).unwrap();
    }
}
