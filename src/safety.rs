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
}

pub fn capture(image: &RgbImage, page: &Page, settings: &Settings) -> Vec<Snapshot> {
    let (w, h) = image.dimensions();
    let canvas = crate::processing::dominant(image);
    page.regions
        .iter()
        .filter(|r| {
            is_safety(r)
                || (settings.preserve_static_labels && matches!(r.kind, Kind::Label | Kind::Tag))
        })
        .filter_map(|r| {
            let rect = r.rect.clipped_local(page.crop)?;
            let (x0, y0, x1, y1) = rect.to_pixel_rect(w, h);
            // Keep the badge frame and AA fringe with the detected identifier.
            let pad = if is_safety(r) {
                ((y1 - y0) / 2).max(2)
            } else {
                1
            };
            let x = x0.saturating_sub(pad);
            let y = y0.saturating_sub(pad);
            Some(Snapshot {
                region: r.clone(),
                x,
                y,
                pixels: image::imageops::crop_imm(
                    image,
                    x,
                    y,
                    (x1 + pad).min(w) - x,
                    (y1 + pad).min(h) - y,
                )
                .to_image(),
                canvas,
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
        let neutralize = safety
            && confirmed(region)
            && settings.remove_dynamic_status
            && settings.safety_seals == SealPolicy::Neutralize;
        if safety && !interlock && removable(region, settings) && !neutralize {
            continue;
        }
        let mut changed = false;
        for (x, y, pixel) in snapshot.pixels.enumerate_pixels() {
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

pub fn restore_static(image: &mut RgbImage, snapshots: &[Snapshot]) {
    for snapshot in snapshots.iter().filter(|s| !is_safety(&s.region)) {
        image::imageops::replace(
            image,
            &snapshot.pixels,
            snapshot.x.into(),
            snapshot.y.into(),
        );
    }
}

/// Inventory records use the same captured pixels and policy as the final restoration pass.
pub fn describe(image: &RgbImage, page: &Page, settings: &Settings) -> Vec<SafetyRecord> {
    capture(image, page, settings)
        .into_iter()
        .filter(|s| is_safety(&s.region))
        .map(|snapshot| {
            let region = snapshot.region;
            let neutralized = settings.remove_dynamic_status
                && settings.safety_seals == SealPolicy::Neutralize
                && confirmed(&region)
                && snapshot.pixels.pixels().any(|p| {
                    crate::processing::px_sat(p.0) > 24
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
            engines_agreed: false,
        });
        let mut settings = Settings::default();
        let snapshots = capture(&original, &page, &settings);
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
            engines_agreed: false,
        };
        let mut settings = Settings::default();
        assert!(!removable(&region, &settings));
        settings.preserve_static_labels = false;
        assert!(removable(&region, &settings));
        region.confidence = Some(0.3);
        assert!(!removable(&region, &settings));
        region.text = "PSD".into();
        region.manual = true;
        assert!(!removable(&region, &settings));
    }
}
