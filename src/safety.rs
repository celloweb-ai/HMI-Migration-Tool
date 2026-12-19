//! Semantic safety policy shared by OCR, pixel cleanup and final rendering.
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
    matches!(region.kind, Kind::Interlock | Kind::Alarm)
        || (region.kind != Kind::Unit && semantic_kind(&region.text).is_some())
}

pub fn confirmed(region: &Region) -> bool {
    region.manual || region.independently_confirmed || region.confidence.unwrap_or(0.) >= 0.85
}

pub fn removable(region: &Region, settings: &Settings) -> bool {
    // A seal identifier is never erased, including under explicit color neutralization.
    if region.kind == Kind::Interlock || semantic_kind(&region.text) == Some(Kind::Interlock) {
        return false;
    }
    let requested_limit =
        region.kind == Kind::Alarm && semantic_kind(&region.text) == Some(Kind::Alarm);
    (!settings.preserve_static_labels || requested_limit)
        && (settings.remove_dynamic_status
            || region.review_choice == Some(crate::model::ReviewChoice::Remove))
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
    core: (u32, u32, u32, u32),
    mask: Vec<bool>,
}

fn should_neutralize(snapshot: &Snapshot, settings: &Settings) -> bool {
    let region = &snapshot.region;
    (region.kind == Kind::Interlock || semantic_kind(&region.text) == Some(Kind::Interlock))
        && !(region.manual && !region.remove)
        && ((settings.safety_seals == SealPolicy::Neutralize && confirmed(region))
            || (settings.remove_dynamic_status
                && (confirmed(region) || region.confidence.unwrap_or(0.) >= 0.72)
                && region
                    .text
                    .trim()
                    .trim_matches(['[', ']', '(', ')'])
                    .eq_ignore_ascii_case("PSD")
                && InactiveBadge::from_snapshot(snapshot)
                    .fill
                    .is_some_and(|p| {
                        p[0] > p[1].saturating_add(40) && p[0] > p[2].saturating_add(40)
                    })))
}

/// Render a white-on-color active badge as dark ink on its neutral surrounding
/// surface. Grayscale alone would retain the dark, filled appearance of a trip.
struct InactiveBadge {
    surface: [u8; 3],
    fill: Option<[u8; 3]>,
}

impl InactiveBadge {
    fn from_snapshot(snapshot: &Snapshot) -> Self {
        let (x0, y0, x1, y1) = snapshot.core;
        let dark = crate::processing::luma(snapshot.canvas) < 96;
        let mut colors = Vec::new();
        let mut surroundings = Vec::new();
        for (x, y, p) in snapshot.pixels.enumerate_pixels() {
            let inside = x >= x0 && x < x1 && y >= y0 && y < y1;
            if inside && crate::processing::px_sat(p.0) > 24 {
                colors.push(p.0);
            } else if !inside
                && crate::processing::px_sat(p.0) <= 18
                && if dark {
                    crate::processing::luma(p.0)
                        <= crate::processing::luma(snapshot.canvas).saturating_add(80)
                } else {
                    crate::processing::luma(p.0) >= 140
                }
            {
                surroundings.push(p.0);
            }
        }
        let median = |samples: &mut Vec<[u8; 3]>, fallback| {
            if samples.is_empty() {
                return fallback;
            }
            std::array::from_fn(|c| {
                samples.sort_unstable_by_key(|p| p[c]);
                samples[samples.len() / 2][c]
            })
        };
        let surface = median(&mut surroundings, snapshot.canvas);
        let light_glyphs = snapshot.pixels.enumerate_pixels().any(|(x, y, p)| {
            x >= x0
                && x < x1
                && y >= y0
                && y < y1
                && crate::processing::px_sat(p.0) <= 24
                && crate::processing::luma(p.0)
                    > crate::processing::luma(surface).saturating_add(15).max(180)
        });
        let filled = light_glyphs && colors.len() * 4 >= ((x1 - x0) * (y1 - y0)) as usize;
        Self {
            surface,
            fill: filled.then(|| median(&mut colors, snapshot.canvas)),
        }
    }

    fn pixel(&self, p: [u8; 3], inside: bool) -> [u8; 3] {
        let colored = crate::processing::px_sat(p) > 24;
        if let Some(fill) = self.fill {
            if colored || (inside && crate::processing::luma(p) >= 180) {
                // The two low channels distinguish white glyph coverage from the
                // colored fill, including the antialiased edge of each letter.
                let mut channels = [0, 1, 2];
                channels.sort_unstable_by_key(|&c| fill[c]);
                let alpha = channels[..2]
                    .iter()
                    .map(|&c| {
                        (f32::from(p[c]) - f32::from(fill[c]))
                            / f32::from(255u8.saturating_sub(fill[c]).max(1))
                    })
                    .sum::<f32>()
                    .mul_add(0.5, 0.)
                    .clamp(0., 1.);
                let ink = if crate::processing::luma(self.surface) < 96 {
                    235.
                } else {
                    32.
                };
                return self
                    .surface
                    .map(|v| (f32::from(v) + (ink - f32::from(v)) * alpha).round() as u8);
            }
        } else if colored {
            // Colored letters without a filled badge remain letters.
            return [if crate::processing::luma(self.surface) < 96 {
                235
            } else {
                crate::processing::luma(p).min(80)
            }; 3];
        }
        p
    }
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
            let core = (x0 - x, y0 - y, x1 - x, y1 - y);
            let mut mask = identifier_mask(&pixels, core, canvas);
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
                core,
                mask,
            })
        })
        .collect()
}

/// Surfaces behind safety lettering travel with the identifier so a dark
/// canvas never leaves the original dark lettering against another dark tone.
pub(crate) fn mark_final_protection(
    mask: &mut image::GrayImage,
    snapshots: &[Snapshot],
    settings: &Settings,
) {
    for snapshot in snapshots {
        if removable(&snapshot.region, settings) {
            continue;
        }
        for (x, y, _) in snapshot.pixels.enumerate_pixels() {
            let (x0, y0, x1, y1) = snapshot.core;
            if snapshot.mask[(y * snapshot.pixels.width() + x) as usize]
                || (x >= x0 && x < x1 && y >= y0 && y < y1)
            {
                mask.put_pixel(snapshot.x + x, snapshot.y + y, image::Luma([255]));
            }
        }
    }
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
        let neutralize = should_neutralize(snapshot, settings);
        let badge = neutralize.then(|| InactiveBadge::from_snapshot(snapshot));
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
            if let Some(badge) = &badge {
                let (x0, y0, x1, y1) = snapshot.core;
                let inactive = badge.pixel(p, x >= x0 && x < x1 && y >= y0 && y < y1);
                changed |= inactive != p;
                p = inactive;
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
            let neutralized = should_neutralize(&snapshot, settings)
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
            let region = snapshot.region;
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
    #[test]
    fn exact_alarm_limits_are_removable_without_disabling_label_protection() {
        let mut r = Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Alarm,
            text: "L".into(),
            rect: BoxN::default(),
            manual: false,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        };
        let mut settings = Settings::default();
        assert!(settings.preserve_static_labels);
        for text in ["L", "LL", "H", "HH"] {
            r.text = text.into();
            assert!(removable(&r, &settings));
        }
        r.choose(crate::model::ReviewChoice::Keep);
        assert!(!removable(&r, &settings));
        r.choose(crate::model::ReviewChoice::Remove);
        settings.remove_dynamic_status = false;
        assert!(removable(&r, &settings));
        settings.remove_dynamic_status = true;
        r.kind = Kind::Unit;
        r.text = "L".into();
        assert!(!is_safety(&r));
        assert!(!removable(&r, &settings));
        r.kind = Kind::Interlock;
        for text in ["ESD", "PSD", "HIPPS"] {
            r.text = text.into();
            assert!(!removable(&r, &settings));
        }
    }
    use crate::model::Source;

    #[test]
    fn disabled_status_preserves_and_explicit_neutralization_is_independent_of_status_cleanup() {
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
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        });
        let mut settings = Settings {
            remove_dynamic_status: false,
            ..Settings::default()
        };
        assert_eq!(settings.safety_seals, SealPolicy::Preserve);
        settings.safety_seals = SealPolicy::Preserve;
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
        assert_eq!(cleaned.get_pixel(25, 25).0, [192; 3]);
        assert!(crate::processing::luma(cleaned.get_pixel(35, 25).0) < 45);
        assert_eq!(records[0].text, "PSD");
        assert_eq!(records[0].action, "color_neutralized");
        assert_eq!(
            describe(&original, &page, &settings)[0].action,
            records[0].action
        );
        // The legacy explicit policy works without status cleanup; manual keep wins.
        settings.remove_dynamic_status = false;
        restore(&mut cleaned, &snapshots, &settings);
        assert_eq!(cleaned.get_pixel(25, 25).0, [192; 3]);
        settings.remove_dynamic_status = true;
        page.regions[0].manual = true;
        page.regions[0].remove = false;
        let kept = capture(&original, &page);
        let records = restore(&mut cleaned, &kept, &settings);
        assert_eq!(cleaned.get_pixel(25, 25), original.get_pixel(25, 25));
        assert_eq!(records[0].action, "preserved");
    }

    #[test]
    fn inactive_psd_matches_esd_and_keeps_frame_valve_and_antialiased_letters() {
        for (background, ink, aa) in [(192u8, 32u8, 112u8), (30, 235, 133)] {
            let mut original = RgbImage::from_pixel(200, 100, Rgb([background; 3]));
            for offset in [0, 100] {
                for y in 20..36 {
                    for x in 20..50 {
                        let p = if x == 20 || x == 49 || y == 20 || y == 35 {
                            [65; 3]
                        } else if x == 30 {
                            if offset == 0 {
                                [255; 3]
                            } else {
                                [ink; 3]
                            }
                        } else if x == 31 {
                            if offset == 0 {
                                [232, 145, 145]
                            } else {
                                [aa; 3]
                            }
                        } else if offset == 0 {
                            [210, 35, 35]
                        } else {
                            [background; 3]
                        };
                        original.put_pixel(x + offset, y, Rgb(p));
                    }
                }
                for y in 40..60 {
                    original.put_pixel(35 + offset, y, Rgb([65; 3]));
                }
            }
            let mut page = Page::new(0, "seals".into(), Source::Image("unused.png".into()));
            for (text, x) in [("PSD", 0.10), ("ESD", 0.60)] {
                page.regions.push(Region {
                    text: text.into(),
                    kind: Kind::Interlock,
                    rect: BoxN {
                        x,
                        y: 0.20,
                        w: 0.15,
                        h: 0.16,
                    },
                    manual: false,
                    remove: false,
                    numeric_only: false,
                    number_bbox: None,
                    confidence: Some(0.99),
                    independently_confirmed: false,
                    uid: crate::model::new_region_id(),
                    removal_requested: false,
                    review_choice: None,
                });
            }
            let snapshots = capture(&original, &page);
            let mut cleaned = original.clone();
            restore(
                &mut cleaned,
                &snapshots,
                &Settings {
                    safety_seals: SealPolicy::Neutralize,
                    ..Settings::default()
                },
            );
            for y in 20..36 {
                for x in 20..50 {
                    let a = cleaned.get_pixel(x, y).0;
                    let b = cleaned.get_pixel(x + 100, y).0;
                    assert!(
                        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1),
                        "({x}, {y}): {a:?} != {b:?}"
                    );
                }
            }
            assert_eq!(cleaned.get_pixel(35, 45), original.get_pixel(35, 45));
            assert_eq!(cleaned.get_pixel(135, 45), original.get_pixel(135, 45));
        }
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
    fn limits_follow_status_selection_while_labels_and_seals_stay_protected() {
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
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        };
        let mut settings = Settings::default();
        assert!(settings.preserve_static_labels);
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
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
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
    fn protected_limits_keep_their_original_ink_and_surface_on_dark_backgrounds() {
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
        assert_eq!(out.get_pixel(40, 45).0, [0; 3]);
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
