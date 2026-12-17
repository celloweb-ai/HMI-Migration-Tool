//! Semantic safety policy shared by OCR, heuristic cleanup and optional segmentation.
use crate::model::{BoxN, Kind, Page, Region, Settings};
use image::{Rgb, RgbImage};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SealPolicy {
    #[default]
    Preserve,
    Neutralize,
}

pub fn semantic_kind(text: &str) -> Option<Kind> {
    match text
        .trim()
        .trim_matches(['[', ']', '(', ')'])
        .to_ascii_uppercase()
        .as_str()
    {
        "PSD" | "HIPPS" | "ESD" => Some(Kind::Interlock),
        "L" | "LL" | "H" | "HH" => Some(Kind::Alarm),
        _ => None,
    }
}

pub fn is_safety(region: &Region) -> bool {
    matches!(region.kind, Kind::Interlock | Kind::Alarm) || semantic_kind(&region.text).is_some()
}

pub fn confirmed(region: &Region) -> bool {
    region.manual || region.confidence.unwrap_or(0.) >= 0.85
}

pub fn removable(region: &Region, settings: &Settings) -> bool {
    // A seal identifier is never erased, including under explicit color neutralization.
    if region.kind == Kind::Interlock || semantic_kind(&region.text) == Some(Kind::Interlock) {
        return false;
    }
    !settings.preserve_static_labels
        && settings.remove_dynamic_status
        && region.remove
        && confirmed(region)
}

#[derive(Clone, Debug, Serialize)]
pub struct SafetyRecord {
    pub text: String,
    pub kind: Kind,
    pub rect: BoxN,
    pub action: &'static str,
}

pub struct Snapshot {
    region: Region,
    x: u32,
    y: u32,
    pixels: RgbImage,
    canvas: [u8; 3],
    mask: Vec<bool>,
}

// Keep only components belonging to the identifier or its enclosing frame.
// Padding is context for finding a frame, not permission to restore neighboring ink.
fn identifier_mask(pixels: &RgbImage, core: (u32, u32, u32, u32), canvas: [u8; 3]) -> Vec<bool> {
    let (w, h) = (pixels.width() as usize, pixels.height() as usize);
    let mut visited = vec![false; w * h];
    let mut mask = vec![false; w * h];
    let mut fill = crate::cv::components::FloodFill::default();
    let ink = |x: usize, y: usize| {
        pixels
            .get_pixel(x as u32, y as u32)
            .0
            .iter()
            .zip(canvas)
            .any(|(a, b)| a.abs_diff(b) > 4)
    };
    for y in 0..h {
        for x in 0..w {
            if visited[y * w + x] || !ink(x, y) {
                continue;
            }
            let component = fill.take((w, h), (x, y), &mut visited, 1, |nx, ny, _, _| ink(nx, ny));
            let hits_core = component.points.iter().any(|&(x, y)| {
                x >= core.0 as usize
                    && x < core.2 as usize
                    && y >= core.1 as usize
                    && y < core.3 as usize
            });
            let (x0, y0, x1, y1) = component.bounds;
            let encloses_core = x0 <= core.0 as usize
                && y0 <= core.1 as usize
                && x1 + 1 >= core.2 as usize
                && y1 + 1 >= core.3 as usize;
            if hits_core || encloses_core {
                for (x, y) in component.points {
                    mask[y * w + x] = true;
                }
            }
        }
    }
    mask
}

pub fn capture(image: &RgbImage, page: &Page) -> Vec<Snapshot> {
    let (w, h) = image.dimensions();
    let canvas = crate::processing::dominant(image);
    page.regions
        .iter()
        .filter(|r| is_safety(r))
        .filter_map(|r| {
            let rect = r.rect.clipped_local(page.crop)?;
            let (x0, y0, x1, y1) = rect.to_pixel_rect(w, h);
            // Keep the badge frame and AA fringe with the detected identifier.
            let pad = ((y1 - y0) / 2).max(2);
            let x = x0.saturating_sub(pad);
            let y = y0.saturating_sub(pad);
            let pixels = image::imageops::crop_imm(
                image,
                x,
                y,
                (x1 + pad).min(w) - x,
                (y1 + pad).min(h) - y,
            )
            .to_image();
            let mut mask = identifier_mask(&pixels, (x0 - x, y0 - y, x1 - x, y1 - y), canvas);
            for other in page.regions.iter().filter(|other| !std::ptr::eq(*other, r)) {
                let Some(other) = other.rect.clipped_local(page.crop) else {
                    continue;
                };
                let (ox0, oy0, ox1, oy1) = other.to_pixel_rect(w, h);
                for py in oy0.max(y)..oy1.min(y + pixels.height()) {
                    for px in ox0.max(x)..ox1.min(x + pixels.width()) {
                        if px < x0 || px >= x1 || py < y0 || py >= y1 {
                            mask[((py - y) * pixels.width() + px - x) as usize] = false;
                        }
                    }
                }
            }
            Some(Snapshot {
                region: r.clone(),
                x,
                y,
                pixels,
                canvas,
                mask,
            })
        })
        .collect()
}

pub fn restore(
    image: &mut RgbImage,
    snapshots: &[Snapshot],
    settings: &Settings,
) -> Vec<SafetyRecord> {
    let mut records = Vec::new();
    for snapshot in snapshots {
        let region = &snapshot.region;
        let safety = is_safety(region);
        if !safety {
            continue;
        }
        let interlock =
            region.kind == Kind::Interlock || semantic_kind(&region.text) == Some(Kind::Interlock);
        let neutralize = interlock
            && confirmed(region)
            && settings.remove_dynamic_status
            && settings.safety_seals == SealPolicy::Neutralize;
        if removable(region, settings) {
            continue;
        }
        let mut changed = false;
        for (x, y, pixel) in snapshot.pixels.enumerate_pixels() {
            if !snapshot.mask[(y * snapshot.pixels.width() + x) as usize] {
                continue;
            }
            let mut p = pixel.0;
            if p.iter()
                .zip(snapshot.canvas)
                .all(|(a, b)| a.abs_diff(b) <= 4)
            {
                continue;
            }
            if neutralize && crate::processing::px_sat(p) > 24 {
                // Preserve the luminance contrast of both the identifier and its frame.
                let gray = crate::processing::luma(p);
                p = [gray; 3];
                changed = true;
            }
            image.put_pixel(snapshot.x + x, snapshot.y + y, Rgb(p));
        }
        if safety {
            records.push(SafetyRecord {
                text: region.text.clone(),
                kind: semantic_kind(&region.text).unwrap_or(region.kind),
                rect: region.rect,
                action: if changed {
                    "color_neutralized"
                } else {
                    "preserved"
                },
            });
        }
    }
    records
}

/// Inventory records use the same captured pixels and policy as the final restoration pass.
pub fn describe(image: &RgbImage, page: &Page, settings: &Settings) -> Vec<SafetyRecord> {
    capture(image, page)
        .into_iter()
        .filter(|s| is_safety(&s.region))
        .map(|snapshot| {
            let region = snapshot.region;
            let neutralized = settings.remove_dynamic_status
                && (region.kind == Kind::Interlock
                    || semantic_kind(&region.text) == Some(Kind::Interlock))
                && settings.safety_seals == SealPolicy::Neutralize
                && confirmed(&region)
                && snapshot
                    .pixels
                    .pixels()
                    .zip(&snapshot.mask)
                    .any(|(p, keep)| {
                        *keep
                            && crate::processing::px_sat(p.0) > 24
                            && !p
                                .0
                                .iter()
                                .zip(snapshot.canvas)
                                .all(|(a, b)| a.abs_diff(b) <= 4)
                    });
            let action = if neutralized {
                "color_neutralized"
            } else if removable(&region, settings) {
                "remove_limit"
            } else {
                "preserved"
            };
            let kind = semantic_kind(&region.text).unwrap_or(region.kind);
            SafetyRecord {
                text: region.text,
                kind,
                rect: region.rect,
                action,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    #[test]
    fn default_policy_restores_seals_and_explicit_policy_only_neutralizes_color() {
        let original = RgbImage::from_fn(100, 80, |x, y| {
            if x == 35 && (20..35).contains(&y) {
                Rgb([250; 3])
            } else if (20..50).contains(&x) && (20..36).contains(&y) {
                Rgb([210, 35, 35])
            } else {
                Rgb([192; 3])
            }
        });
        let mut page = Page::new(0, "demo".into(), Source::Image("demo.png".into()));
        page.regions.push(Region {
            text: "PSD".into(),
            kind: Kind::Status,
            rect: BoxN {
                x: 0.2,
                y: 0.25,
                w: 0.3,
                h: 0.2,
            },
            manual: false,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
        });
        let mut settings = Settings::default();
        let snapshots = capture(&original, &page);
        let mut cleaned = RgbImage::from_pixel(100, 80, Rgb([30; 3]));
        let records = restore(&mut cleaned, &snapshots, &settings);
        assert_eq!(cleaned.get_pixel(25, 25), original.get_pixel(25, 25));
        assert_eq!(records[0].action, "preserved");
        assert_eq!(
            cleaned.get_pixel(18, 22).0,
            [30; 3],
            "Safety padding must not restore the previous canvas color"
        );
        settings.safety_seals = SealPolicy::Neutralize;
        let records = restore(&mut cleaned, &snapshots, &settings);
        assert_eq!(crate::processing::px_sat(cleaned.get_pixel(25, 25).0), 0);
        assert_eq!(cleaned.get_pixel(35, 25).0, [250; 3]);
        assert_eq!(records[0].text, "PSD");
        assert_eq!(records[0].action, "color_neutralized");
        assert_eq!(
            describe(&original, &page, &settings)[0].action,
            records[0].action
        );
    }

    #[test]
    fn exact_identifiers_do_not_promote_prose_or_invent_override_names() {
        for text in ["PSD", "HIPPS", "ESD"] {
            assert_eq!(semantic_kind(text), Some(Kind::Interlock));
        }
        for text in ["L", "LL", "H", "HH"] {
            assert_eq!(semantic_kind(text), Some(Kind::Alarm));
        }
        assert_eq!(semantic_kind("PSD PROCEDURE"), None);
        assert_eq!(semantic_kind("LEVEL"), None);
    }

    #[test]
    fn limits_need_explicit_selection_and_static_preservation_opt_out() {
        let mut region = Region {
            text: "HH".into(),
            kind: Kind::Alarm,
            rect: BoxN::default(),
            manual: false,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.95),
            independently_confirmed: false,
        };
        let mut settings = Settings::default();
        assert!(!removable(&region, &settings));
        settings.preserve_static_labels = false;
        assert!(removable(&region, &settings));
        settings.safety_seals = SealPolicy::Neutralize;
        let mut page = Page::new(0, "limits".into(), Source::Image("unused.png".into()));
        page.regions.push(region.clone());
        let original = RgbImage::from_pixel(8, 8, Rgb([255, 0, 0]));
        let snapshots = capture(&original, &page);
        let mut blank = RgbImage::from_pixel(8, 8, Rgb([192; 3]));
        assert!(restore(&mut blank, &snapshots, &settings).is_empty());
        assert!(blank.pixels().all(|p| p.0 == [192; 3]));
        region.confidence = Some(0.3);
        assert!(!removable(&region, &settings));
        region.text = "PSD".into();
        region.manual = true;
        assert!(!removable(&region, &settings));
    }
}

#[cfg(test)]
mod regression {
    use super::*;
    use image::DynamicImage;
    fn px_region(text: &str, kind: Kind, x: u32, y: u32, w: u32, h: u32) -> Region {
        let mut r = crate::model::Region {
            text: text.into(),
            kind,
            rect: BoxN::default(),
            manual: false,
            remove: kind == Kind::Value,
            numeric_only: kind == Kind::Value,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
        };
        r.rect = BoxN {
            x: x as f32 / 200.,
            y: y as f32 / 100.,
            w: w as f32 / 200.,
            h: h as f32 / 100.,
        };
        r
    }
    fn page(name: &str) -> Page {
        Page::new(
            0,
            name.into(),
            crate::model::Source::Image("synthetic.png".into()),
        )
    }
    fn settings() -> Settings {
        let mut s = Settings::default();
        s.apply_preset_original();
        s.onnx_seg_mode = crate::model::OnnxSegMode::Off;
        s
    }
    #[test]
    fn numeric_cleanup_survives_a_neighboring_limit_snapshot() {
        let mut img = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        for y in 48..62 {
            for x in 92..100 {
                if x == 92 || x == 99 || y == 48 || y == 61 {
                    img.put_pixel(x, y, Rgb([0; 3]));
                }
            }
        }
        for y in 48..62 {
            img.put_pixel(106, y, Rgb([0; 3]));
            img.put_pixel(111, y, Rgb([0; 3]));
        }
        for x in 106..112 {
            img.put_pixel(x, 55, Rgb([0; 3]));
        }
        let mut p = page("safety-neighbor");
        p.regions = vec![
            px_region("0", Kind::Value, 90, 47, 12, 16),
            px_region("H", Kind::Alarm, 105, 48, 8, 14),
        ];
        let mut s = settings();
        s.remove_values = true;
        let mut stages = Vec::new();
        let out = crate::processing::clean_with_trace(
            &DynamicImage::ImageRgb8(img),
            &p,
            &s,
            |stage, img| {
                stages.push((stage.to_owned(), img.get_pixel(99, 55).0));
            },
        );
        assert_eq!(
            stages.iter().find(|(s, _)| s == "numeric-masks").unwrap().1,
            [192; 3]
        );
        assert_eq!(out.get_pixel(99, 55).0, [192; 3]);
    }
    #[test]
    fn protected_limits_follow_dark_background_contrast() {
        let mut img = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        for y in 40..54 {
            for x in [40, 45, 140, 145] {
                img.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        let mut p = page("safety-contrast");
        p.regions = vec![
            px_region("H", Kind::Alarm, 39, 40, 8, 14),
            px_region("TEST", Kind::Label, 139, 40, 8, 14),
        ];
        let mut s = settings();
        s.background = Some([30; 3]);
        s.contrast = true;
        let out = crate::processing::clean(&DynamicImage::ImageRgb8(img), &p, &s);
        assert_eq!(out.get_pixel(40, 45).0, [235; 3]);
        assert_eq!(out.get_pixel(140, 45).0, [235; 3]);
    }
    #[test]
    fn seal_color_policy_does_not_override_limit_removal() {
        let mut img = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        img.put_pixel(106, 55, Rgb([255, 0, 0]));
        let mut p = page("safety-policy");
        let mut r = px_region("H", Kind::Alarm, 105, 48, 8, 14);
        r.remove = true;
        p.regions = vec![r];
        let snapshots = crate::safety::capture(&img, &p);
        let mut s = settings();
        s.remove_dynamic_status = true;
        s.preserve_static_labels = false;
        let blank = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        let mut preserve = blank.clone();
        crate::safety::restore(&mut preserve, &snapshots, &s);
        s.safety_seals = crate::safety::SealPolicy::Neutralize;
        let mut neutral = blank;
        crate::safety::restore(&mut neutral, &snapshots, &s);
        assert_eq!(preserve.get_pixel(106, 55).0, [192; 3]);
        assert_eq!(neutral.get_pixel(106, 55).0, [192; 3]);
    }
}
