//! Native, read-only QA for a single Station heading. The translation reported
//! by the renderer is deliberately not an input to this check.
use super::{luma, BoxN, Kind, Page, RgbImage};

pub(super) struct Reference {
    size: (u32, u32),
    window: (u32, u32, u32, u32),
    midpoint_twice: u32,
    ink: Vec<(u32, u32, [u8; 3])>,
}

/// Capture before toolbar cleanup. Require physical controls with pagination,
/// one line of print, and clear margins. No OCR box defines the ink boundary.
pub(super) fn capture(img: &RgbImage, page: &Page, end: u32) -> Option<Reference> {
    let (w, h) = img.dimensions();
    let row = crate::experion_theme::navigation(img, end)?;
    let height = row.bottom - row.top;
    let inset = (height / 12).max(2);
    let (x0, x1) = (w / 30, row.left);
    if height < 14 || x1 <= x0 || u64::from(x1 - x0) * u64::from(height) > 4_000_000 {
        return None;
    }
    let (y0, y1) = (row.top + inset, row.bottom - inset);
    let (mut left, mut right, mut top, mut bottom) = (x1, x0, y1, y0);
    let mut columns = vec![false; (x1 - x0) as usize];
    let mut ink = Vec::new();
    for y in y0..y1 {
        let previous = ink.len();
        for x in x0..x1 {
            let p = img.get_pixel(x, y).0;
            if luma(p) < 120 {
                left = left.min(x);
                right = right.max(x + 1);
                columns[(x - x0) as usize] = true;
                ink.push((x, y, p));
            }
        }
        if ink.len() != previous {
            if previous != 0 && y != bottom {
                return None;
            }
            top = top.min(y);
            bottom = y + 1;
        }
    }
    if left <= x0 || right >= x1 || top <= y0 || bottom >= y1 || ink.is_empty() {
        return None;
    }
    let (width, line) = (right - left, bottom - top);
    let area = (width * line) as usize;
    if width < w / 25
        || line < (height / 5).max(8)
        || line > height * 4 / 5
        || (top + bottom).abs_diff(row.top + row.bottom) > height / 2
        || ink.len() < area / 10
        || ink.len() > area * 3 / 4
        || columns[(left - x0) as usize..(right - x0) as usize]
            .split(|&occupied| occupied)
            .any(|gap| gap.len() > line as usize)
    {
        return None;
    }
    // A long heading can legitimately occupy the former controls. Stay
    // outside the pagination well and any explicitly retained content.
    let limit = x1.max((w + width) / 2 + inset);
    if limit >= row.number_span.0 {
        return None;
    }
    let band = BoxN {
        x: x0 as f32 / w as f32,
        y: row.top as f32 / h as f32,
        w: (limit - x0) as f32 / w as f32,
        h: height as f32 / h as f32,
    };
    if page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect || r.manual || r.review_choice.is_some())
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .any(|r| r.iou(band) > 0.)
    {
        return None;
    }
    Some(Reference {
        size: (w, h),
        window: (x0, y0, limit, y1),
        midpoint_twice: left + right,
        ink,
    })
}

impl Reference {
    /// Compare immediately after centering, before removing blank rows or
    /// resampling. One integer translation must explain every dark pixel,
    /// including isolated descenders and antialiased coloured strokes.
    pub(super) fn damaged(&self, img: &RgbImage) -> bool {
        if img.dimensions() != self.size {
            return false;
        }
        let (x0, y0, x1, y1) = self.window;
        let mut original = self.ink.iter();
        let mut shift = None;
        for y in y0..y1 {
            for x in x0..x1 {
                let p = img.get_pixel(x, y).0;
                if luma(p) >= 120 {
                    continue;
                }
                let Some(&(sx, sy, source)) = original.next() else {
                    return true;
                };
                let dx = i64::from(x) - i64::from(sx);
                if y != sy || p != source || dx != *shift.get_or_insert(dx) {
                    return true;
                }
            }
        }
        let center = i64::from(self.midpoint_twice) + 2 * shift.unwrap_or(0);
        // Antialiasing may extend a few pixels beyond the dark core used here.
        original.next().is_some()
            || center.abs_diff(i64::from(self.size.0)) > u64::from((self.size.0 / 512).max(4))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;
    use image::Rgb;

    fn station(start: u32) -> RgbImage {
        let mut img = RgbImage::from_pixel(2000, 500, Rgb([192; 3]));
        for y in 10..46 {
            for x in 0..2000 {
                img.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        for i in 0..13 {
            if i != 10 {
                for y in 20..35 {
                    for x in 1430 + 40 * i..1442 + 40 * i {
                        img.put_pixel(x, y, Rgb([150, 166, 172]));
                    }
                }
            }
        }
        img.put_pixel(1835, 28, Rgb([0; 3]));
        for x in start..start + 200 {
            for y in 20..36 {
                if (x - start) % 20 < 4 || (x - start) % 20 >= 16 || y == 27 {
                    img.put_pixel(x, y, Rgb([0; 3]));
                }
            }
        }
        img
    }

    #[test]
    fn one_translation_is_required_for_all_title_strokes() {
        let page = Page::new(0, "station".into(), Source::Image("unused".into()));
        let img = station(800);
        let proof = capture(&img, &page, 46).unwrap();
        assert!(proof.damaged(&img));
        let mut final_img = station(900);
        assert!(!proof.damaged(&final_img));
        final_img.put_pixel(950, 50, Rgb([0; 3]));
        assert!(!proof.damaged(&final_img), "process panel below the banner");
        final_img.put_pixel(901, 32, Rgb([221; 3]));
        assert!(proof.damaged(&final_img), "lost pixel");
        final_img.put_pixel(801, 32, Rgb([0; 3]));
        assert!(proof.damaged(&final_img), "same count but orphaned stroke");
        let mut overlap = station(900);
        for x in 950..1080 {
            for y in 20..36 {
                let p = *overlap.get_pixel(x + 11, y);
                overlap.put_pixel(x, y, p);
            }
        }
        assert!(proof.damaged(&overlap), "overlapping partial moves");
    }

    #[test]
    fn ambiguous_or_protected_titles_do_not_produce_evidence() {
        let mut page = Page::new(0, "station".into(), Source::Image("unused".into()));
        let mut img = station(800);
        img.put_pixel(1835, 28, Rgb([221; 3]));
        assert!(capture(&img, &page, 46).is_none());
        let mut img = station(800);
        img.put_pixel(300, 27, Rgb([0; 3]));
        assert!(capture(&img, &page, 46).is_none());
        let img = station(800);
        for (kind, manual, x) in [("Protect", false, 0.4), ("Label", true, 0.52)] {
            page.regions = vec![serde_json::from_value(serde_json::json!({
                "kind":kind,"manual":manual,"text":"keep",
                "rect":{"x":x,"y":0.045,"w":0.02,"h":0.02}
            }))
            .unwrap()];
            assert!(capture(&img, &page, 46).is_none());
        }
    }

    #[test]
    #[ignore = "HMI_TITLE_QA_DAMAGED and HMI_TITLE_QA_CLEAN hold native sample directories"]
    fn archived_station_headings() -> anyhow::Result<()> {
        use crate::processing::{geometry, station_bounds_with_title};
        let mut tested = 0;
        for (key, damaged) in [
            ("HMI_TITLE_QA_DAMAGED", true),
            ("HMI_TITLE_QA_CLEAN", false),
        ] {
            let Some(paths) = std::env::var_os(key) else {
                continue;
            };
            for path in std::env::split_paths(&paths) {
                let data: serde_json::Value =
                    serde_json::from_slice(&std::fs::read(path.join("quality.json"))?)?;
                let mut page = Page::new(
                    0,
                    "station".into(),
                    Source::Image(path.join("original-crop.png")),
                );
                page.regions = serde_json::from_value(data["regions"].clone())?;
                page.crop = serde_json::from_value(data["source_crop"].clone())?;
                let size: (u32, u32) =
                    serde_json::from_value(data["geometry"]["source_size"].clone())?;
                let (ox, oy, w, h): (u32, u32, u32, u32) =
                    serde_json::from_value(data["geometry"]["crop"].clone())?;
                let (a, b, _, _) = geometry::crop_pixels(size, page.crop);
                let full = image::open(path.join("original-crop.png"))?.into_rgb8();
                let (trim, end) = station_bounds_with_title(&full, &page);
                let source = image::imageops::crop_imm(&full, ox - a, oy - b, w, h).to_image();
                page.crop = BoxN {
                    x: ox as f32 / size.0 as f32,
                    y: oy as f32 / size.1 as f32,
                    w: w as f32 / size.0 as f32,
                    h: h as f32 / size.1 as f32,
                };
                let stage = image::open(path.join("stage-area-filter.png"))?.into_rgb8();
                assert_eq!(stage.dimensions(), source.dimensions());
                let proof = capture(&source, &page, (trim.1 + end).saturating_sub(oy - b));
                assert_eq!(proof.map(|p| p.damaged(&stage)), Some(damaged), "{path:?}");
                tested += 1;
            }
        }
        assert!(tested > 0, "supply at least one sample directory");
        Ok(())
    }
}
