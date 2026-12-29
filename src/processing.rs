use crate::model::{BoxN, Kind, Page, Settings};

pub(crate) fn source_alert_boxes(image: &RgbImage, regions: &[crate::model::Region]) -> Vec<BoxN> {
    SourceAlerts::capture(image, regions)
        .0
        .into_iter()
        .map(|i| i.bounds)
        .collect()
}

pub(crate) struct SourceAlerts(Vec<valve_alarms::Icon>);
impl SourceAlerts {
    pub(crate) fn capture(image: &RgbImage, regions: &[crate::model::Region]) -> Self {
        Self(valve_alarms::detect_regions(
            image,
            regions,
            BoxN::default(),
        ))
    }
    /// Clean a bounded OCR copy, retaining the original source as QA evidence.
    pub(crate) fn erase_patch(&self, patch: &mut RgbImage, (left, top): (u32, u32)) {
        for icon in &self.0 {
            for &(x, y) in &icon.pixels {
                if x >= left && y >= top && x - left < patch.width() && y - top < patch.height() {
                    patch.put_pixel(x - left, y - top, Rgb(icon.background));
                }
            }
        }
    }
    pub(crate) fn has_marker_in(&self, rect: BoxN) -> bool {
        self.0.iter().any(|icon| rect.contains_center(icon.bounds))
    }

    /// Exclude proved alert strokes from number/unit geometry, without changing
    /// the source used by state recognition, cleanup or reference QA.
    pub(crate) fn numeric_patch(&self, image: &RgbImage, rect: BoxN) -> Option<(RgbImage, BoxN)> {
        if !rect.valid() || !self.0.iter().any(|icon| icon.bounds.iou(rect) > 0.) {
            return None;
        }
        let (w, h) = image.dimensions();
        let (a, b, c, d) = rect.to_pixel_rect(w, h);
        if u64::from(c - a) * u64::from(d - b) > 262_144 {
            return None;
        }
        let mut patch = imageops::crop_imm(image, a, b, c - a, d - b).to_image();
        self.erase_patch(&mut patch, (a, b));
        Some((
            patch,
            BoxN {
                x: a as f32 / w as f32,
                y: b as f32 / h as f32,
                w: (c - a) as f32 / w as f32,
                h: (d - b) as f32 / h as f32,
            },
        ))
    }
}
#[cfg(test)]
mod model_benchmark;
#[cfg(test)]
mod v12_acceptance;
#[cfg(test)]
mod operational_policy_tests {
    use super::*;
    #[test]
    fn operational_compound_split_preserves_unit_and_is_idempotent() {
        let mut page = Page::new(
            0,
            "compound".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Value,
            text: "10 %".into(),
            rect: BoxN {
                x: 0.1,
                y: 0.2,
                w: 0.5,
                h: 0.2,
            },
            number_bbox: Some(BoxN {
                x: 0.1,
                y: 0.2,
                w: 0.2,
                h: 0.2,
            }),
            numeric_only: true,
            remove: true,
            manual: false,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: true,
            review_choice: None,
        });
        let original = DynamicImage::ImageRgb8(RgbImage::from_pixel(240, 160, Rgb([192; 3])));
        let normalized = operational_page(&original, &page);
        assert_eq!(normalized.regions.len(), 2);
        assert_eq!(normalized.regions[0].text, "10");
        assert!(normalized.regions[0].authorized_for_removal());
        let unit = &normalized.regions[1];
        assert_eq!(unit.kind, Kind::Unit);
        assert_eq!(unit.text, "%");
        assert!(!unit.remove && !unit.manual);
        assert_eq!(unit.review_choice, Some(crate::model::ReviewChoice::Keep));
        let repeated = operational_page(&original, &normalized);
        assert_eq!(
            repeated.regions, normalized.regions,
            "Rendering cannot create new unit UIDs"
        );
    }
    #[test]
    fn operational_unit_is_preserved_despite_legacy_globals_and_imported_remove() {
        let mut page = Page::new(
            0,
            "unit".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Unit,
            text: "L/h".into(),
            rect: BoxN::default(),
            number_bbox: None,
            numeric_only: false,
            remove: true,
            manual: true,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: true,
            review_choice: Some(crate::model::ReviewChoice::Remove),
        });
        let settings = Settings {
            remove_units: true,
            ..Settings::default()
        };
        assert_eq!(
            removal_action(&page.regions[0], &page, &settings),
            "preserved"
        );
        assert_eq!(
            crate::review::choices(&page, &settings),
            vec![crate::model::ReviewChoice::Keep]
        );
        assert!(crate::export::validate_for_export(&[page], &settings).is_empty());
    }
}
mod annunciators;
mod appearance;
mod area;
mod filters;
mod fringes;
#[cfg(test)]
mod noise_regression;
mod protection;
pub(crate) use area::apply_area_filter;
mod faceplate;
mod fills;
mod framed_status;
use faceplate::clean_status_badge_box;
pub(crate) use fills::light_surface;
mod geometry;
mod placeholders;
mod positions;
mod profiles;
mod pump_states;
pub(crate) use pump_states::{correct_standby_units, mode_letter_ids, normalize_mode_labels};
mod engineering_legend;
mod field_markers;
mod finishing;
mod inverse_audit;
pub(crate) mod last_good;
mod numeric_geometry;
pub(crate) use numeric_geometry::crossed_nan;
mod occurrences;
mod pump_head;
mod pumps;
#[cfg(test)]
mod regression;
mod repeated_limits;
mod review_cleanup;
mod selector_fields;
mod selectors;
mod sequence_status;
mod signals;
mod source_marks;
mod status_boxes;
mod symbol_catalog;
mod title;
mod title_integrity;
mod twin_limits;
mod unresolved;
mod validation;
mod valve_alarms;
mod valve_fills;
#[cfg(test)]
use filters::{apply_background_snap, apply_dark_boost, apply_grayscale_guard};
#[cfg(test)]
pub(crate) use filters::{apply_post_filters_proxy, fit};
pub use filters::{fit_with_report, PostProcessReport};
pub(crate) use geometry::ImageGeometry;
use image::{
    imageops::{self, FilterType},
    DynamicImage, Rgb, RgbImage,
};

pub fn crop(img: &DynamicImage, b: BoxN) -> DynamicImage {
    let (x, y, w, h) = geometry::crop_pixels((img.width(), img.height()), b);
    img.crop_imm(x, y, w, h)
}
pub fn dominant(img: &RgbImage) -> [u8; 3] {
    let mut bins = vec![0u32; 32768];
    let stride = ((img.width() as u64 * img.height() as u64 / 100000).max(1)) as usize;
    for p in img.pixels().step_by(stride) {
        let i = ((p[0] as usize >> 3) << 10) | ((p[1] as usize >> 3) << 5) | (p[2] as usize >> 3);
        bins[i] += 1;
    }
    let i = bins
        .iter()
        .enumerate()
        .max_by_key(|(_, v)| *v)
        .map(|(i, _)| i)
        .unwrap_or(0);
    let mut sums = [0u64; 3];
    let mut count = 0u64;
    for p in img.pixels().step_by(stride) {
        let index =
            ((p[0] as usize >> 3) << 10) | ((p[1] as usize >> 3) << 5) | (p[2] as usize >> 3);
        if index == i {
            for c in 0..3 {
                sums[c] += p[c] as u64;
            }
            count += 1;
        }
    }
    if count == 0 {
        return [255; 3];
    }
    sums.map(|sum| ((sum + count / 2) / count) as u8)
}
fn longest_run_bridged(flags: &[bool], max_gap: usize, min_len: usize) -> Option<(usize, usize)> {
    let n = flags.len();
    let mut best: Option<(usize, usize)> = None;
    let mut i = 0;
    while i < n {
        if !flags[i] {
            i += 1;
            continue;
        }
        let start = i;
        let mut end = i + 1;
        let mut gap = 0;
        let mut j = i + 1;
        while j < n {
            if flags[j] {
                end = j + 1;
                gap = 0;
            } else {
                gap += 1;
                if gap > max_gap {
                    break;
                }
            }
            j += 1;
        }
        if end - start >= min_len && best.is_none_or(|(bs, be)| end - start > be - bs) {
            best = Some((start, end));
        }
        i = j;
    }
    best
}

fn longest_run_f32(
    vals: &[f32],
    thresh: f32,
    max_gap: usize,
    min_len: usize,
) -> Option<(usize, usize)> {
    let flags: Vec<bool> = vals.iter().map(|&v| v > thresh).collect();
    longest_run_bridged(&flags, max_gap, min_len)
}

fn page_margin_color(rgb: &RgbImage) -> [u8; 3] {
    let (w, h) = rgb.dimensions();
    let wu = w as usize;
    let hu = h as usize;
    let strip_y = (hu / 50).max(2);
    let strip_x = (wu / 50).max(2);
    let step_x = (wu / 200).max(1);
    let step_y = (hu / 200).max(1);
    let mut r = Vec::new();
    let mut g = Vec::new();
    let mut b = Vec::new();
    for y in (0..hu).step_by(step_y) {
        for x in (0..wu).step_by(step_x) {
            if y < strip_y || y >= hu - strip_y || x < strip_x || x >= wu - strip_x {
                let p = rgb.get_pixel(x as u32, y as u32).0;
                r.push(p[0]);
                g.push(p[1]);
                b.push(p[2]);
            }
        }
    }
    if r.is_empty() {
        return [255; 3];
    }
    r.sort_unstable();
    g.sort_unstable();
    b.sort_unstable();
    let mid = r.len() / 2;
    [r[mid], g[mid], b[mid]]
}

fn is_margin_pixel(p: [u8; 3], page_bg: [u8; 3]) -> bool {
    if distance(p, page_bg) < 14 {
        return true;
    }
    let page_is_light = page_bg[0].min(page_bg[1]).min(page_bg[2]) >= 230;
    if page_is_light {
        let min_c = p[0].min(p[1]).min(p[2]);
        let max_c = p[0].max(p[1]).max(p[2]);
        if min_c >= 240 && (max_c - min_c) <= 12 {
            return true;
        }
    }
    false
}

fn row_non_margin_fraction(
    rgb: &RgbImage,
    page_bg: [u8; 3],
    y: usize,
    x0: usize,
    x1: usize,
) -> f32 {
    let span = x1.saturating_sub(x0);
    if span == 0 {
        return 0.;
    }
    let step = (span / 320).max(1);
    let mut non_margin = 0usize;
    let mut total = 0usize;
    for x in (x0..x1).step_by(step) {
        if !is_margin_pixel(rgb.get_pixel(x as u32, y as u32).0, page_bg) {
            non_margin += 1;
        }
        total += 1;
    }
    non_margin as f32 / total.max(1) as f32
}

fn col_non_margin_fraction(
    rgb: &RgbImage,
    page_bg: [u8; 3],
    x: usize,
    y0: usize,
    y1: usize,
) -> f32 {
    let span = y1.saturating_sub(y0);
    if span == 0 {
        return 0.;
    }
    let step = (span / 320).max(1);
    let mut non_margin = 0usize;
    let mut total = 0usize;
    for y in (y0..y1).step_by(step) {
        if !is_margin_pixel(rgb.get_pixel(x as u32, y as u32).0, page_bg) {
            non_margin += 1;
        }
        total += 1;
    }
    non_margin as f32 / total.max(1) as f32
}

fn interior_non_margin_fraction(
    rgb: &RgbImage,
    page_bg: [u8; 3],
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
) -> f32 {
    let w = x1.saturating_sub(x0);
    let h = y1.saturating_sub(y0);
    let ix0 = x0 + w / 5;
    let ix1 = x1.saturating_sub(w / 5);
    let iy0 = y0 + h / 5;
    let iy1 = y1.saturating_sub(h / 5);
    if ix1 <= ix0 || iy1 <= iy0 {
        return 0.;
    }
    let step_x = ((ix1 - ix0) / 48).max(1);
    let step_y = ((iy1 - iy0) / 48).max(1);
    let mut non_margin = 0usize;
    let mut total = 0usize;
    for y in (iy0..iy1).step_by(step_y) {
        for x in (ix0..ix1).step_by(step_x) {
            if !is_margin_pixel(rgb.get_pixel(x as u32, y as u32).0, page_bg) {
                non_margin += 1;
            }
            total += 1;
        }
    }
    non_margin as f32 / total.max(1) as f32
}

fn tighten_edges(
    rgb: &RgbImage,
    page_bg: [u8; 3],
    mut x0: usize,
    mut y0: usize,
    mut x1: usize,
    mut y1: usize,
) -> (usize, usize, usize, usize) {
    let wu = rgb.width() as usize;
    let hu = rgb.height() as usize;
    x0 = x0.min(wu.saturating_sub(1));
    y0 = y0.min(hu.saturating_sub(1));
    x1 = x1.clamp(x0 + 1, wu);
    y1 = y1.clamp(y0 + 1, hu);
    let min_w = (wu / 8).max(8).min(x1 - x0);
    let min_h = (hu / 10).max(8).min(y1 - y0);

    for _ in 0..4 {
        let (ox0, oy0, ox1, oy1) = (x0, y0, x1, y1);
        while y1 - y0 > min_h && row_non_margin_fraction(rgb, page_bg, y0, x0, x1) < 0.55 {
            y0 += 1;
        }
        while y1 - y0 > min_h && row_non_margin_fraction(rgb, page_bg, y1 - 1, x0, x1) < 0.55 {
            y1 -= 1;
        }
        while x1 - x0 > min_w && col_non_margin_fraction(rgb, page_bg, x0, y0, y1) < 0.55 {
            x0 += 1;
        }
        while x1 - x0 > min_w && col_non_margin_fraction(rgb, page_bg, x1 - 1, y0, y1) < 0.55 {
            x1 -= 1;
        }
        if (x0, y0, x1, y1) == (ox0, oy0, ox1, oy1) {
            break;
        }
    }

    if interior_non_margin_fraction(rgb, page_bg, x0, y0, x1, y1) >= 0.45 {
        for _ in 0..4 {
            if y1 - y0 > min_h && row_non_margin_fraction(rgb, page_bg, y0, x0, x1) < 0.78 {
                y0 += 1;
            } else {
                break;
            }
        }
        for _ in 0..4 {
            if y1 - y0 > min_h && row_non_margin_fraction(rgb, page_bg, y1 - 1, x0, x1) < 0.78 {
                y1 -= 1;
            } else {
                break;
            }
        }
        for _ in 0..4 {
            if x1 - x0 > min_w && col_non_margin_fraction(rgb, page_bg, x0, y0, y1) < 0.78 {
                x0 += 1;
            } else {
                break;
            }
        }
        for _ in 0..4 {
            if x1 - x0 > min_w && col_non_margin_fraction(rgb, page_bg, x1 - 1, y0, y1) < 0.78 {
                x1 -= 1;
            } else {
                break;
            }
        }
    }

    (x0, y0, x1, y1)
}

fn to_box_tightened(
    full_rgb: &RgbImage,
    page_bg: [u8; 3],
    (wu, hu): (usize, usize),
    [x0, y0, x1, y1]: [usize; 4],
) -> Option<BoxN> {
    let (fw, fh) = (full_rgb.width() as usize, full_rgb.height() as usize);
    let fx0 = (x0 * fw) / wu;
    let fy0 = (y0 * fh) / hu;
    let fx1 = ((x1 * fw).div_ceil(wu)).min(fw);
    let fy1 = ((y1 * fh).div_ceil(hu)).min(fh);
    let (tx0, ty0, tx1, ty1) = tighten_edges(full_rgb, page_bg, fx0, fy0, fx1, fy1);
    let b = BoxN {
        x: tx0 as f32 / fw as f32,
        y: ty0 as f32 / fh as f32,
        w: (tx1 - tx0) as f32 / fw as f32,
        h: (ty1 - ty0) as f32 / fh as f32,
    };
    let area = b.w * b.h;
    if b.valid() && b.w >= 0.15 && b.h >= 0.12 && (0.08..0.98).contains(&area) {
        Some(b)
    } else {
        None
    }
}

pub fn auto_crop(img: &DynamicImage) -> BoxN {
    let full_rgb = img.to_rgb8();
    let (fw, fh) = full_rgb.dimensions();
    if fw < 20 || fh < 20 {
        return BoxN::default();
    }
    let page_bg = page_margin_color(&full_rgb);
    let small = img.thumbnail(1200, 1200).to_rgb8();
    let (w, h) = small.dimensions();
    if w < 20 || h < 20 {
        return BoxN::default();
    }
    let wu = w as usize;
    let hu = h as usize;
    let mut mask = vec![false; wu * hu];
    for y in 0..hu {
        for x in 0..wu {
            let p = small.get_pixel(x as u32, y as u32).0;
            mask[y * wu + x] = !is_margin_pixel(p, page_bg);
        }
    }

    // Candidate A: Gutter-separated solid/shaded display block (includes SCADA toolbars,
    // stops cleanly at white gutters before headers, footers, title blocks, and vertical watermarks).
    let candidate_a = (|| -> Option<BoxN> {
        let max_h_gap = (wu / 120).clamp(4, 10);
        let min_row_w = (wu * 28 / 100).max(8);
        let active_rows: Vec<bool> = (0..hu)
            .map(|y| {
                longest_run_bridged(&mask[y * wu..(y + 1) * wu], max_h_gap, min_row_w).is_some()
            })
            .collect();
        let (y0_init, y1_init) = longest_run_bridged(&active_rows, 2, (hu / 6).max(8))?;
        let span_h = (y1_init - y0_init) as f32;
        let col_cov: Vec<f32> = (0..wu)
            .map(|cx| (y0_init..y1_init).filter(|&ry| mask[ry * wu + cx]).count() as f32 / span_h)
            .collect();
        let (x0, x1) = longest_run_f32(&col_cov, 0.35, 2, (wu / 4).max(8))?;
        let span_w = (x1 - x0) as f32;
        let row_cov: Vec<f32> = (0..hu)
            .map(|ry| (x0..x1).filter(|&cx| mask[ry * wu + cx]).count() as f32 / span_w)
            .collect();
        let (y0, y1) = longest_run_f32(&row_cov, 0.35, 2, (hu / 6).max(8))?;
        to_box_tightened(&full_rgb, page_bg, (wu, hu), [x0, y0, x1, y1])
    })();

    // Candidate B: Framed rectangular display (handles white-interior displays with dark borders).
    let candidate_b = (|| -> Option<BoxN> {
        let min_frame_w = (wu * 30 / 100).max(8);
        let min_frame_h = (hu / 6).max(8);
        let runs: Vec<Option<(usize, usize)>> = (0..hu)
            .map(|y| longest_run_bridged(&mask[y * wu..(y + 1) * wu], 2, min_frame_w))
            .collect();
        let tol = (wu / 50).max(8);
        let mut tops: Vec<usize> = Vec::new();
        let mut bots: Vec<usize> = Vec::new();
        let mut y = 0;
        while y < hu {
            if let Some(r0) = runs[y] {
                let band_start = y;
                let mut band_end = y;
                while band_end + 1 < hu {
                    if let Some(rn) = runs[band_end + 1] {
                        if r0.0.abs_diff(rn.0) <= tol && r0.1.abs_diff(rn.1) <= tol {
                            band_end += 1;
                            continue;
                        }
                    }
                    break;
                }
                for t in band_start..=(band_start + 1).min(band_end) {
                    tops.push(t);
                }
                for b in band_end.saturating_sub(1)..=band_end {
                    bots.push(b);
                }
                y = band_end + 1;
            } else {
                y += 1;
            }
        }
        let mut best_frame: Option<(usize, usize, usize, usize, usize)> = None;
        for &ty in tops.iter().take(64) {
            let Some((tx0, tx1)) = runs[ty] else {
                continue;
            };
            for &by in bots.iter().rev().take(64) {
                if by <= ty || by - ty + 1 < min_frame_h {
                    continue;
                }
                let Some((bx0, bx1)) = runs[by] else {
                    continue;
                };
                if tx0.abs_diff(bx0) > tol || tx1.abs_diff(bx1) > tol {
                    continue;
                }
                let x0 = tx0.max(bx0);
                let x1 = tx1.min(bx1);
                if x1 <= x0 || x1 - x0 < (wu / 4).max(8) {
                    continue;
                }
                if x0 <= 1 && ty <= 1 && x1 >= wu - 2 && by >= hu - 2 {
                    continue;
                }
                let span = by - ty + 1;
                let req = span.saturating_sub(4).max(span * 90 / 100);
                let has_edge = |cx: usize| {
                    let col_flags: Vec<bool> = (ty..=by).map(|ry| mask[ry * wu + cx]).collect();
                    longest_run_bridged(&col_flags, 4, req).is_some()
                };
                let left_ok = (x0.saturating_sub(2)..=(x0 + 2).min(wu - 1)).any(has_edge);
                let right_ok = (x1.saturating_sub(3)..=(x1 + 1).min(wu - 1)).any(has_edge);
                if left_ok && right_ok {
                    let area = (x1 - x0) * span;
                    if best_frame.is_none_or(|(_, _, _, _, ba)| area > ba) {
                        best_frame = Some((x0, ty, x1, by + 1, area));
                    }
                }
            }
        }
        let (x0, y0, x1, y1, _) = best_frame?;
        to_box_tightened(&full_rgb, page_bg, (wu, hu), [x0, y0, x1, y1])
    })();

    match (candidate_a, candidate_b) {
        (Some(a), Some(b)) => {
            if a.w * a.h >= b.w * b.h {
                a
            } else {
                b
            }
        }
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (None, None) => BoxN::default(),
    }
}

pub fn trim_margin(img: &DynamicImage, base: BoxN) -> BoxN {
    if !base.valid() {
        return BoxN::default();
    }
    let full_rgb = img.to_rgb8();
    let (fw, fh) = (full_rgb.width() as usize, full_rgb.height() as usize);
    if fw < 20 || fh < 20 {
        return base;
    }
    let page_bg = page_margin_color(&full_rgb);
    let x0 = (base.x * fw as f32).floor().clamp(0., (fw - 1) as f32) as usize;
    let y0 = (base.y * fh as f32).floor().clamp(0., (fh - 1) as f32) as usize;
    let x1 = ((base.x + base.w) * fw as f32)
        .ceil()
        .clamp((x0 + 1) as f32, fw as f32) as usize;
    let y1 = ((base.y + base.h) * fh as f32)
        .ceil()
        .clamp((y0 + 1) as f32, fh as f32) as usize;
    let (tx0, ty0, tx1, ty1) = tighten_edges(&full_rgb, page_bg, x0, y0, x1, y1);
    let refined = BoxN {
        x: tx0 as f32 / fw as f32,
        y: ty0 as f32 / fh as f32,
        w: (tx1 - tx0) as f32 / fw as f32,
        h: (ty1 - ty0) as f32 / fh as f32,
    };
    if refined.valid() && refined.w >= base.w * 0.5 && refined.h >= base.h * 0.5 {
        refined
    } else {
        base
    }
}
fn distance(a: [u8; 3], b: [u8; 3]) -> i32 {
    (0..3)
        .map(|i| (a[i] as i32 - b[i] as i32).abs())
        .max()
        .unwrap()
}

fn suspect_duplicate_unit(region: &crate::model::Region, page: &Page) -> bool {
    if region.manual || region.kind != Kind::Unit {
        return false;
    }
    let reg_local = region.rect.local(page.crop);
    let cy = reg_local.y + reg_local.h * 0.5;
    let cx = reg_local.x + reg_local.w * 0.5;
    let tag_height = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Tag && r.confidence.unwrap_or(0.) >= 0.85)
        .filter_map(|r| {
            let rl = r.rect.local(page.crop);
            let dx = rl.x + rl.w * 0.5 - cx;
            let dy = rl.y + rl.h * 0.5 - cy;
            (dx.abs() <= 0.16 && dy.abs() <= 0.14).then_some((dx * dx + dy * dy, rl.h))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if tag_height.is_some_and(|(_, height)| reg_local.h > height * 2.2) {
        return true;
    }
    let value = page
        .regions
        .iter()
        .filter(|v| {
            let vl = v.rect.local(page.crop);
            let gap = reg_local.x - vl.x - vl.w;
            v.numeric_value()
                && gap >= -0.003
                && gap <= vl.h.max(reg_local.h) * 0.9
                && (vl.y + vl.h * 0.5 - cy).abs() <= vl.h.max(reg_local.h) * 0.75
        })
        .min_by(|a, b| {
            let al = a.rect.local(page.crop);
            let bl = b.rect.local(page.crop);
            (reg_local.x - al.x - al.w).total_cmp(&(reg_local.x - bl.x - bl.w))
        });
    value.is_some_and(|v| {
        let vl = v.rect.local(page.crop);
        page.regions.iter().any(|other| {
            let ol = other.rect.local(page.crop);
            other.kind == Kind::Unit
                && other.text == region.text
                && ol.x >= vl.x + vl.w - 0.001
                && ol.x < reg_local.x - 0.001
                && (ol.y + ol.h * 0.5 - cy).abs() <= vl.h.max(ol.h) * 0.75
        })
    })
}

fn region_is_removable(region: &crate::model::Region, page: &Page, settings: &Settings) -> bool {
    if matches!(
        region.review_choice,
        Some(crate::model::ReviewChoice::Keep | crate::model::ReviewChoice::Pending)
    ) {
        return false;
    }
    if crate::safety::is_safety(region) {
        return crate::safety::removable(region, settings);
    }
    (settings.remove_dynamic_status && crate::safety::active_alarm(region))
        || (value_removal_enabled(region, settings) && region.authorized_for_removal())
        || ((if region.manual {
            region.remove
        } else {
            settings.remove_units
        }) && region.kind == Kind::Unit
            && (region.manual || !suspect_duplicate_unit(region, page)))
        || (status_removal_enabled(region, settings)
            && region.kind == Kind::Status
            && region.remove)
}

pub(super) fn value_removal_enabled(region: &crate::model::Region, settings: &Settings) -> bool {
    settings.remove_values || region.review_choice == Some(crate::model::ReviewChoice::Remove)
}

fn status_removal_enabled(region: &crate::model::Region, settings: &Settings) -> bool {
    (settings.remove_dynamic_status
        || region.review_choice == Some(crate::model::ReviewChoice::Remove))
        && (value_removal_enabled(region, settings)
            || !crate::numeric::parse_numeric_reading(&region.text)
                .is_some_and(|p| p.unit_suffix.as_deref() == Some("%")))
}

pub(crate) fn removal_action(
    region: &crate::model::Region,
    page: &Page,
    settings: &Settings,
) -> &'static str {
    let mut operational = region.clone();
    operational.apply_operational_policy();
    let settings = settings.operational();
    if !region_is_removable(&operational, page, &settings) {
        return "preserved";
    }
    if crate::safety::is_safety(region) {
        return "remove_limit";
    }
    match region.kind {
        Kind::Unit => "remove_unit",
        Kind::Status | Kind::ActiveAlarm => "remove_status",
        _ => "remove_value",
    }
}

fn region_is_hard_protected(region: &crate::model::Region, settings: &Settings) -> bool {
    if crate::safety::is_safety(region) {
        return !crate::safety::removable(region, settings);
    }
    match region.kind {
        Kind::Alarm | Kind::Interlock => true,
        Kind::ActiveAlarm => {
            !settings.remove_dynamic_status || !crate::safety::active_alarm(region)
        }
        Kind::Protect | Kind::Tag => true,
        Kind::Label => {
            settings.preserve_static_labels
                || region.manual
                || region.confidence.unwrap_or(1.0) >= 0.50
        }
        Kind::Unit => region.manual && !region.remove,
        Kind::Status => !(status_removal_enabled(region, settings) && region.remove),
        Kind::Value => {
            matches!(
                region.review_choice,
                Some(crate::model::ReviewChoice::Keep | crate::model::ReviewChoice::Pending)
            ) || !(value_removal_enabled(region, settings) && region.remove)
                && (region.manual || region.confidence.unwrap_or(1.0) >= 0.75)
        }
    }
}

fn is_valve_tag_text(text: &str) -> bool {
    let up = text.trim().to_ascii_uppercase();
    crate::model::is_valve_tag(&up)
}

fn is_canvas_valve_percent_unit(
    unit_reg: &crate::model::Region,
    page: &Page,
    img: &RgbImage,
) -> bool {
    if unit_reg.kind != Kind::Unit || unit_reg.text.trim() != "%" {
        return false;
    }
    let (w_u32, h_u32) = img.dimensions();
    if w_u32 == 0 || h_u32 == 0 {
        return false;
    }
    let local = unit_reg.rect.local(page.crop);
    if !local.valid() {
        return false;
    }
    let ux0 = local.x;
    let ucx = local.x + local.w * 0.5;
    let ucy = local.y + local.h * 0.5;
    let has_removed_num = page.regions.iter().any(|v| {
        let vl = v.rect.local(page.crop);
        v.kind == Kind::Value
            && v.authorized_for_removal()
            && v.remove
            && (vl.y + vl.h * 0.5 - ucy).abs() <= local.h.max(vl.h) * 0.75
            && ux0 - (vl.x + vl.w) <= vl.h * 0.9
            && ux0 >= vl.x + vl.w * 0.4
            && local.h <= vl.h * 1.65
            // A second '%' farther right can be a valve actuator misread by OCR.
            // Never jump over the real unit immediately adjacent to the number.
            && !page.regions.iter().any(|other| {
                let ol = other.rect.local(page.crop);
                other.kind == Kind::Unit
                    && ol.x > vl.x + vl.w - 0.001
                    && ol.x < ux0 - 0.001
                    && (ol.y + ol.h * 0.5 - ucy).abs() <= vl.h.max(ol.h) * 0.75
            })
    });
    if !has_removed_num {
        return false;
    }
    let closest_valve_dist = page
        .regions
        .iter()
        .filter(|t| t.kind == Kind::Tag && is_valve_tag_text(&t.text))
        .filter_map(|t| {
            let tl = t.rect.local(page.crop);
            let tcx = tl.x + tl.w * 0.5;
            let tcy = tl.y + tl.h * 0.5;
            let dy = ucy - tcy;
            let dx = (tcx - ucx).abs();
            if dy > 0.0 && dy <= 0.085 && dx <= 0.075 {
                Some((dx * dx + dy * dy).sqrt())
            } else {
                None
            }
        })
        .min_by(|a, b| a.total_cmp(b));
    let Some(valve_dist) = closest_valve_dist else {
        return false;
    };
    let non_valve_closer = page.regions.iter().any(|t| {
        if t.kind != Kind::Tag || is_valve_tag_text(&t.text) {
            return false;
        }
        let tl = t.rect.local(page.crop);
        let tcx = tl.x + tl.w * 0.5;
        let tcy = tl.y + tl.h * 0.5;
        let dy = ucy - tcy;
        let dx = (tcx - ucx).abs();
        let d = (dx * dx + dy * dy).sqrt();
        (-0.008..=0.055).contains(&dy) && dx <= 0.075 && d < valve_dist
    });
    if non_valve_closer {
        return false;
    }
    let has_fo_fc = page.regions.iter().any(|l| {
        let ll = l.rect.local(page.crop);
        matches!(l.text.trim().to_ascii_uppercase().as_str(), "FO" | "FC")
            && ((ll.y + ll.h * 0.5) - ucy).abs() <= local.h * 1.4
            && ((ll.x + ll.w * 0.5) - ucx).abs() <= 0.08
    });
    if has_fo_fc {
        return false;
    }
    // Sample strictly inside the horizontal center band (never vertical padding that hits pill borders):
    // Canvas-mounted values share the actual source background, unlike filled faceplates.
    let w = w_u32 as usize;
    let (x0, y0, x1, y1) = local.to_pixel_rect(w_u32, h_u32);
    let (x0, y0, x1, y1) = (x0 as usize, y0 as usize, x1 as usize, y1 as usize);
    let bh = (y1 - y0).max(1);
    let band_y0 = (y0 + bh / 4).min(y1.saturating_sub(1));
    let band_y1 = y1.saturating_sub(bh / 4).max(band_y0 + 1);
    let scale = crate::cv::Scale::for_glyph(bh as f32);
    let canvas = dominant(img);
    let sx0 = x0.saturating_sub(scale.pixels(6.));
    let sx1 = (x1 + scale.pixels(6.)).min(w);
    let mut lums = Vec::new();
    for yy in band_y0..band_y1 {
        for xx in sx0..sx1 {
            let p = img.get_pixel(xx as u32, yy as u32).0;
            let lum = luma(p);
            if px_sat(p) <= 24 && lum.abs_diff(luma(canvas)) <= 36 {
                lums.push(lum);
            }
        }
    }
    if lums.is_empty() {
        return false;
    }
    lums.sort_unstable();
    let med_lum = lums[lums.len() / 2];
    med_lum.abs_diff(luma(canvas)) <= 14
}

/// Apply the complete removal decision before treating a canvas percent token
/// as a valve position. Geometry alone cannot override a preserved Unit.
fn canvas_valve_percent_removal_enabled(
    region: &crate::model::Region,
    page: &Page,
    settings: &Settings,
    image: &RgbImage,
) -> bool {
    settings.remove_values
        && settings.remove_dynamic_status
        && !(region.manual && !region.remove)
        && region.review_choice != Some(crate::model::ReviewChoice::Keep)
        && is_canvas_valve_percent_unit(region, page, image)
}

#[cfg(test)]
pub fn clean(original: &DynamicImage, page: &Page, settings: &Settings) -> RgbImage {
    clean_with_geometry(original, page, settings, None).image
}

/// Optional local evidence for diagnosing the exact stage that changes a source pixel.
pub(crate) fn clean_with_trace(
    original: &DynamicImage,
    page: &Page,
    settings: &Settings,
    mut trace: impl FnMut(&str, &RgbImage),
) -> (RgbImage, Option<crate::neutral_fill::Report>) {
    let cleaned = clean_with_geometry_impl(original, page, settings, Some(&mut trace), true);
    (cleaned.image, cleaned.neutral_fill)
}

type TraceCallback<'a> = Option<&'a mut dyn FnMut(&str, &RgbImage)>;
fn emit_trace(trace: &mut TraceCallback<'_>, stage: &str, image: &RgbImage) {
    #[cfg(test)]
    if std::env::var_os("HMI_TRACE_CLEANUP").is_some() {
        eprintln!("cleanup {stage}");
    }
    if let Some(callback) = trace.as_deref_mut() {
        callback(stage, image);
    }
}

pub(crate) struct Cleaned {
    pub image: RgbImage,
    pub geometry: ImageGeometry,
    pub title_height: u32,
    pub safety_records: Vec<crate::safety::SafetyRecord>,
    cleanup_validation: validation::Report,
    inferred_state_fields: Vec<u64>,
    state_suffixes: std::collections::HashMap<u64, BoxN>,
    station_candidates: Vec<u64>,
    protected_mask: Option<image::GrayImage>,
    neutral_fill: Option<crate::neutral_fill::Report>,
}

pub(crate) struct FinalFrame {
    pub image: RgbImage,
    pub geometry: ImageGeometry,
    pub report: PostProcessReport,
    pub qa: crate::experion_theme::QaGateReport,
    pub safety_records: Vec<crate::safety::SafetyRecord>,
}

pub(crate) fn render_final(
    original: &DynamicImage,
    page: &Page,
    settings: &Settings,
) -> FinalFrame {
    render_for_preview(original, page, settings).0
}

/// Run the same post-render checks for preview, inspection and export.
/// Share the aligned original with the preview instead of resizing it twice.
pub(crate) fn render_for_preview(
    original: &DynamicImage,
    page: &Page,
    settings: &Settings,
) -> (FinalFrame, RgbImage) {
    let page = operational_page(original, page);
    let settings = settings.operational();
    let mut cleaned = clean_with_geometry_impl(original, &page, &settings, None, true);
    let suffixes = std::mem::take(&mut cleaned.state_suffixes);
    let mut rendered = render_cleaned(cleaned, &page, &settings);
    let aligned = rendered
        .geometry
        .comparison(original, settings.background.unwrap_or([192; 3]));
    occurrences::verify(&page, &settings, &aligned, &mut rendered, &suffixes);
    (rendered, aligned)
}

pub(crate) fn render_reference_with_fill(
    original: &DynamicImage,
    page: &Page,
    settings: &Settings,
) -> FinalFrame {
    let mut page = operational_page(original, page);
    let mut settings = settings.operational();
    settings.remove_values = false;
    for region in &mut page.regions {
        if region.kind == Kind::Value {
            region.choose(crate::model::ReviewChoice::Keep);
        }
    }
    let cleaned = clean_with_geometry_impl(original, &page, &settings, None, true);
    render_cleaned(cleaned, &page, &settings)
}

fn render_cleaned(cleaned: Cleaned, page: &Page, settings: &Settings) -> FinalFrame {
    let bg = settings
        .background
        .unwrap_or_else(|| dominant(&cleaned.image));
    let (mut image, mut report) = filters::fit_with_protection(
        &cleaned.image,
        settings.size(),
        bg,
        settings,
        cleaned.protected_mask.as_ref(),
    );
    // QA sees the actual product pixels, after palette conversion and every
    // restoration/resampling pass. Native numeric and contour audits above
    // remain independent and retain their original source evidence.
    for pixel in image.pixels_mut() {
        *pixel = Rgb([luma(pixel.0); 3]);
    }
    report.filters_applied.push("Saída em tons de cinza".into());

    let mut qa = crate::experion_theme::run_qa_gate_for_settings(
        &image,
        page,
        &cleaned.geometry,
        cleaned.geometry.title_end(cleaned.title_height),
        settings,
        report.protected_final_mask.as_ref(),
    );
    validation::apply(&mut qa, &cleaned.cleanup_validation);
    if cleaned.geometry.damaged_title {
        qa.passed = false;
        qa.reasons
            .push("O título perdeu traços ou ficou desalinhado na faixa superior".into());
    }
    qa.inferred_state_fields = cleaned.inferred_state_fields;
    if let Some(fill) = &cleaned.neutral_fill {
        if let Some(error) = &fill.error {
            let reason = format!("Preenchimentos: {error}");
            let (x, y, _, _) = cleaned.geometry.crop;
            let (sw, sh) = cleaned.geometry.source_size;
            for &([left, top, width, height], pixels) in &fill.oversized.areas {
                qa.pixel_findings.push(crate::experion_theme::PixelFinding {
                    reason: reason.clone(),
                    component: None,
                    pixels,
                    rect: BoxN {
                        x: (x + left) as f32 / sw as f32,
                        y: (y + top) as f32 / sh as f32,
                        w: width as f32 / sw as f32,
                        h: height as f32 / sh as f32,
                    },
                });
            }
            qa.reasons.push(reason);
            qa.passed = false;
        }
        if fill.changed_pixels > 0 {
            report
                .filters_applied
                .push("Normalização de preenchimentos".into());
        }
    }
    report.neutral_fill = cleaned.neutral_fill;
    qa.station_candidates = cleaned.station_candidates;
    if let Err(error) =
        crate::experion_theme::validate_control_rules(&settings.interactive_controls.join("\n"))
    {
        qa.reasons
            .push(format!("Regras da estação inválidas: {error}"));
        qa.passed = false;
    }
    qa.protected_pixels_checked += report.protected_pixels_checked;
    qa.restored_protected_pixels = report.restored_protected_pixels;
    qa.damaged_protected_pixels += report.damaged_protected_pixels;
    if report.damaged_protected_pixels > 0 {
        qa.reasons
            .push("pixels protegidos alterados no render final".into());
        qa.passed = false;
    }
    FinalFrame {
        image,
        geometry: cleaned.geometry,
        report,
        qa,
        safety_records: cleaned.safety_records,
    }
}

/// Both manual preview and automatic cleanup use this geometry contract.
pub(crate) fn reading_geometry(
    pixels: Option<&RgbImage>,
    region: &crate::model::Region,
    number: &str,
    unit: &str,
) -> Option<(BoxN, BoxN)> {
    if region.numeric_unit_is_separated() {
        let number = region.effective_numeric_rect();
        let engineering = BoxN {
            x: number.x + number.w,
            y: region.rect.y,
            w: region.rect.x + region.rect.w - number.x - number.w,
            h: region.rect.h,
        };
        return (number.valid() && engineering.valid()).then_some((number, engineering));
    }
    let ink_count = |s: &str| s.chars().filter(|c| !c.is_whitespace()).count();
    split_number_unit_by_ink_projection(pixels?, region.rect, ink_count(number), ink_count(unit))
}

/// Resolve a compound field using existing numeric geometry or source-ink
/// separation. A confirmed valve position keeps its original Status, text
/// and bounds for the inventory. Its percentage has a separate Unit guard.
pub(crate) fn operational_page(original: &DynamicImage, source: &Page) -> Page {
    let mut page = source.clone();
    page.apply_operational_policy();
    pump_head::confirm(original, &mut page);
    let mut rgb = None;
    let mut units = Vec::new();
    let mut existing_units: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Unit)
        .map(|r| (r.text.clone(), r.rect))
        .collect();
    for region in &mut page.regions {
        let Some(parsed) = crate::numeric::parse_numeric_reading(&region.text) else {
            continue;
        };
        let Some(unit) = parsed.unit_suffix else {
            continue;
        };
        let valve_opening = region.kind == Kind::Status
            && !region.manual
            && region.independently_confirmed
            && region.remove
            && unit == "%"
            && (0.0..=100.0).contains(&parsed.canonical_value)
            && source.regions.iter().any(|t| {
                let a = t.rect.local(source.crop);
                let b = region.rect.local(source.crop);
                t.kind == Kind::Tag
                    && t.confidence.unwrap_or_default() >= 0.85
                    && (crate::model::is_valve_tag(&t.text) || t.text.starts_with("PDCV-"))
                    && (a.h * 1.5..=a.h.max(b.h) * 7.).contains(&(b.y - a.y))
                    && (a.x + a.w * 0.5 - b.x - b.w * 0.5).abs() < a.w * 0.5
            });
        let confirmed = (region.kind == Kind::Value
            && (region.numeric_only || region.removal_requested))
            || (region.kind == Kind::Status
                && unit == "%"
                && region.independently_confirmed
                && (region.remove || region.removal_requested));
        if !confirmed
            || (region.manual && region.review_choice == Some(crate::model::ReviewChoice::Keep))
        {
            continue;
        }
        let geometry = reading_geometry(None, region, &parsed.numeric_text, &unit).or_else(|| {
            let image = rgb.get_or_insert_with(|| crate::ingest::opaque(original, [255; 3]));
            if valve_opening {
                return positions::opening_geometry(image, region.rect, &parsed.numeric_text);
            }
            reading_geometry(Some(image), region, &parsed.numeric_text, &unit)
        });
        if let Some((number_box, unit_box)) = geometry {
            let known_unit = existing_units.iter().any(|(text, rect)| {
                text.trim().eq_ignore_ascii_case(unit.trim())
                    && (unit_box.contains_center(*rect) || unit_box.iou(*rect) >= 0.35)
            });
            let mut engineering = if valve_opening {
                if known_unit {
                    region.number_bbox.get_or_insert(number_box);
                    continue;
                }
                region.number_bbox = Some(number_box);
                // Only the render plan adopts the numeric prefix. The OCR
                // occurrence remains available to review and reference QA.
                region
                    .clone()
                    .split_reading(parsed.numeric_text, unit, number_box, unit_box)
            } else {
                let manual = region.manual;
                let engineering =
                    region.split_reading(parsed.numeric_text, unit, number_box, unit_box);
                region.manual = manual;
                region.remove = true;
                region.removal_requested = true;
                region.apply_operational_policy();
                engineering
            };
            engineering.manual = false;
            if !known_unit {
                existing_units.push((engineering.text.clone(), engineering.rect));
                units.push(engineering);
            }
        } else {
            // Preserve the entire unresolved compound; QA/review blocks its
            // requested removal instead of using the whole OCR box as a mask.
            region.remove = false;
            region.removal_requested = true;
            region.review_choice = Some(crate::model::ReviewChoice::Pending);
        }
    }
    page.regions.extend(units);
    if page.regions.iter().any(|r| {
        r.kind == Kind::Label
            && r.text.trim() == "M"
            && r.review_choice == Some(crate::model::ReviewChoice::Pending)
    }) {
        occurrences::retire_mode_shadows(
            rgb.get_or_insert_with(|| crate::ingest::opaque(original, [255; 3])),
            &mut page,
        );
    }
    if page
        .regions
        .iter()
        .any(|r| !r.manual && r.independently_confirmed && r.authorized_for_removal())
    {
        let image = rgb.get_or_insert_with(|| crate::ingest::opaque(original, [255; 3]));
        twin_limits::confirm(image, &mut page);
        numeric_geometry::refine(image, &mut page);
        crate::ocr::retire_value_fragments(image, &mut page.regions);
    }
    if page.regions != source.regions {
        page.touch_review();
    }
    page
}

fn station_bounds_with_title(img: &RgbImage, page: &Page) -> ((u32, u32, u32, u32), u32) {
    let mut trim = crate::experion_theme::station_chrome_bounds(img);
    let canvas_top = trim.1;
    if let Some(navigation) = crate::experion_theme::navigation(img, canvas_top) {
        // A verified Station banner separates tabs above it from the title.
        // The caller still vetoes this entire crop on a protected overlap.
        let bottom = trim.1 + trim.3;
        trim.1 = navigation.top;
        trim.3 = bottom - trim.1;
        return (trim, navigation.bottom - trim.1);
    }
    if trim.1 > 0 {
        let (fw, fh) = (img.width() as f32, img.height() as f32);
        let title = page
            .regions
            .iter()
            .filter_map(|region| {
                let r = region.rect.local(page.crop);
                let center_x = r.x + r.w * 0.5;
                (matches!(region.kind, Kind::Label | Kind::Tag)
                    && region.confidence.unwrap_or(1.) >= 0.5
                    && region.text.chars().filter(|c| c.is_alphabetic()).count() >= 4
                    && r.w >= 0.04
                    && (0.10..=0.90).contains(&center_x)
                    && r.y >= 0.
                    && r.y * fh < trim.1 as f32
                    && r.h * fh >= (fh / 150.).max(3.)
                    && r.w * fw > 0.)
                    .then_some(r)
            })
            .max_by(|a, b| a.h.total_cmp(&b.h))
            .or_else(|| title::fallback_title(img, canvas_top));
        if let Some(title) = title {
            let bottom = trim.1 + trim.3;
            trim.1 = trim
                .1
                .min(((title.y - title.h * 0.25).max(0.) * fh).floor() as u32);
            trim.3 = bottom - trim.1;
        }
    }
    (trim, canvas_top.saturating_sub(trim.1))
}

pub(crate) fn prepare_canvas(
    original: &DynamicImage,
    page: &Page,
    settings: &Settings,
) -> (RgbImage, ImageGeometry, u32) {
    let mut img = crate::ingest::opaque(&crop(original, page.crop), [255; 3]);
    if img.width() == 0 || img.height() == 0 {
        let geometry = ImageGeometry::new(
            (original.width(), original.height()),
            (0, 0, 0, 0),
            0.,
            settings.size(),
        );
        return (img, geometry, 0);
    }
    let base_crop = geometry::crop_pixels((original.width(), original.height()), page.crop);
    let (mut trim, mut title_height) = if settings.trim_system_chrome {
        station_bounds_with_title(&img, page)
    } else {
        ((0, 0, img.width(), img.height()), 0)
    };
    // The user crop is authoritative. Veto automatic trim if it clips even
    // part of an explicit protection, before any source pixels are discarded.
    if page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect || (r.manual && !r.remove))
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .map(|r| r.to_pixel_rect(img.width(), img.height()))
        .any(|(a, b, c, d)| a < trim.0 || b < trim.1 || c > trim.0 + trim.2 || d > trim.1 + trim.3)
    {
        trim = (0, 0, img.width(), img.height());
        title_height = 0;
    }
    let actual_crop = (base_crop.0 + trim.0, base_crop.1 + trim.1, trim.2, trim.3);
    if trim != (0, 0, img.width(), img.height()) {
        img = imageops::crop_imm(&img, trim.0, trim.1, trim.2, trim.3).to_image();
    }
    let mut geometry = ImageGeometry::new(
        (original.width(), original.height()),
        actual_crop,
        if settings.deskew && page.angle.abs() > 0.05 {
            -page.angle
        } else {
            0.
        },
        settings.size(),
    );
    if settings.trim_system_chrome && title_height > 0 {
        let mut adjusted = std::borrow::Cow::Borrowed(page);
        if page.crop != geometry.source_crop() {
            adjusted.to_mut().crop = geometry.source_crop();
        }
        let heading = title::heading_box(&img, &adjusted, title_height);
        let reference = title_integrity::capture(&img, &adjusted, title_height);
        geometry.cleared_navigation =
            crate::experion_theme::clean_title_toolbar(&mut img, &adjusted, title_height, heading);
        if let Some((source, dx)) = title::center_title(&mut img, &adjusted, title_height) {
            geometry.title_relocation = Some((
                source.global(geometry.source_crop()),
                dx as f32 / original.width() as f32,
            ));
        }
        geometry.damaged_title = reference.is_some_and(|proof| proof.damaged(&img));
        let cut = title::leading_blank_rows(&img, &adjusted, title_height, heading);
        if cut > 0 {
            img = imageops::crop_imm(&img, 0, cut, img.width(), img.height() - cut).to_image();
            let relocation = geometry.title_relocation;
            let navigation = geometry.cleared_navigation;
            let damaged_title = geometry.damaged_title;
            geometry = ImageGeometry::new(
                geometry.source_size,
                (
                    geometry.crop.0,
                    geometry.crop.1 + cut,
                    geometry.crop.2,
                    geometry.crop.3 - cut,
                ),
                geometry.rotation,
                geometry.output_size,
            );
            geometry.title_relocation = relocation;
            geometry.cleared_navigation = navigation;
            geometry.damaged_title = damaged_title;
            title_height = title_height.saturating_sub(cut);
        }
    }
    (img, geometry, title_height)
}

#[cfg(test)]
pub(crate) fn clean_with_geometry(
    original: &DynamicImage,
    page: &Page,
    settings: &Settings,
    trace: TraceCallback<'_>,
) -> Cleaned {
    clean_with_geometry_impl(original, page, settings, trace, false)
}

fn clean_with_geometry_impl(
    original: &DynamicImage,
    page: &Page,
    settings: &Settings,
    mut trace: TraceCallback<'_>,
    use_model: bool,
) -> Cleaned {
    let (mut img, geometry, title_height) = prepare_canvas(original, page, settings);
    if img.width() == 0 || img.height() == 0 {
        return Cleaned {
            image: img,
            geometry: ImageGeometry::new(
                (original.width(), original.height()),
                (0, 0, 0, 0),
                0.,
                settings.size(),
            ),
            title_height: 0,
            safety_records: vec![],
            cleanup_validation: validation::Report::default(),
            inferred_state_fields: Vec::new(),
            state_suffixes: Default::default(),
            station_candidates: Vec::new(),
            protected_mask: None,
            neutral_fill: None,
        };
    }
    // Sample the immutable source at the actual crop. Neither title repaint
    // nor inversion can become the reference for an explicit preservation.
    let source_pixels = || {
        let (x, y, w, h) = geometry.crop;
        crate::ingest::opaque(&original.crop_imm(x, y, w, h), [255; 3])
    };
    let fill_source = (use_model && settings.remove_dynamic_status).then(source_pixels);

    let cleanup_version = page.source.version().ok();
    let cleanup_requests: Vec<_> = page
        .pixel_cleanups
        .iter()
        .filter(|r| {
            r.source == page.source && r.crop == page.crop && cleanup_version == Some(r.version)
        })
        .cloned()
        .collect();
    let mut adjusted_page = std::borrow::Cow::Borrowed(page);
    if geometry.source_crop() != page.crop {
        adjusted_page.to_mut().crop = geometry.source_crop();
    }
    let explicit = adjusted_page
        .regions
        .iter()
        .any(|r| r.kind == Kind::Protect || r.manual && !r.remove)
        .then(|| {
            protection::Reference::capture(
                &fill_source
                    .as_ref()
                    .map(std::borrow::Cow::Borrowed)
                    .unwrap_or_else(|| std::borrow::Cow::Owned(source_pixels())),
                &adjusted_page,
            )
        })
        .flatten();
    let inverse_reference = if settings.remove_values {
        inverse_audit::Reference::capture(
            fill_source.as_ref().unwrap_or(&img),
            &adjusted_page,
            validation::INVERSE_BUDGET,
        )
    } else {
        Default::default()
    };
    let state_suffixes = if settings.remove_dynamic_status {
        sequence_status::erase(&mut img, &adjusted_page)
    } else {
        Default::default()
    };
    let inverse_fields = settings
        .remove_dynamic_status
        .then(|| crate::ocr::inverse_fields::Plan::capture(&img, adjusted_page.as_ref()));
    if let Some(fields) = &inverse_fields {
        fields.apply(&mut img);
    }
    let selector_fields = settings
        .remove_dynamic_status
        .then(|| selector_fields::Plan::capture(&img, adjusted_page.as_ref()));
    let mut inferred_state_fields = Vec::new();
    if let Some(fields) = &selector_fields {
        fields.assign_render_roles(adjusted_page.to_mut());
        // Selector plans may turn an equipment tag into the current choice
        // in a readout. Audit that occurrence while keeping the source tag.
        for (render, source) in adjusted_page.regions.iter().zip(&page.regions) {
            if render.uid == source.uid
                && render.kind == Kind::Status
                && render.remove
                && (source.kind != Kind::Status || !source.remove)
            {
                inferred_state_fields.push(render.uid);
            }
        }
    }
    let command_cells = settings
        .remove_dynamic_status
        .then(|| pump_states::CommandCells::capture(&img, adjusted_page.as_ref()));
    if let Some(cells) = &command_cells {
        cells.assign_render_roles(adjusted_page.to_mut());
    }
    inferred_state_fields.extend(occurrences::resolve(&img, &mut adjusted_page, settings));
    positions::assign_opening_numbers(&mut adjusted_page, settings);
    let page = adjusted_page.as_ref();

    let static_plans = fill_source
        .as_ref()
        .map(|source| crate::neutral_fill::StaticPlans::capture(source, page));

    let status_squares = settings
        .remove_dynamic_status
        .then(|| status_boxes::Squares::capture(&img, page));
    let safety_snapshots = crate::safety::capture(&img, page);
    let field_markers = settings
        .remove_values
        .then(|| field_markers::Plan::capture(&img, page));
    let marker_budget = field_markers.as_ref().map_or(0, |m| m.point_count());
    emit_trace(&mut trace, "capturing-audit", &img);
    let mut cleanup_audit = validation::Audit::capture_reserved(
        &img,
        page,
        settings,
        title_height,
        marker_budget,
        explicit,
        inverse_reference,
    );
    emit_trace(&mut trace, "captured-audit", &img);
    let navigation_left = settings.trim_system_chrome
        && crate::experion_theme::navigation(&img, title_height).is_some();
    let mut source_static_points = cleanup_audit.static_points();
    let timers = settings
        .remove_dynamic_status
        .then(|| occurrences::timer::Plan::capture(&img, page, settings));
    let source_status_frames: Vec<_> =
        page.regions
            .iter()
            .map(|region| {
                (region.kind == Kind::Status
                    && (region.independently_confirmed
                        || ((framed_status::condition(&region.text)
                            || framed_status::controller_mode(&region.text))
                            && inferred_state_fields.contains(&region.uid)))
                    && region_is_removable(region, page, settings))
                .then(|| {
                    region.rect.clipped_local(page.crop).and_then(|rect| {
                        framed_status::Reference::capture(&img, rect, &region.text)
                    })
                })
                .flatten()
            })
            .collect();
    let (valve_alarms, paired_start) = if settings.remove_dynamic_status {
        valve_alarms::detect_for_cleanup(&img, &page.regions, page.crop)
    } else {
        (Vec::new(), 0)
    };
    cleanup_audit.track_alarm_icons(&valve_alarms);
    if settings.trim_system_chrome {
        crate::experion_theme::clean_popup_chrome(&mut img, page);
    }

    // Inspect complete alarm icons before number/pill cleanup can erase their
    // colored seeds and leave the black outline without a detectable center.
    if settings.remove_dynamic_status {
        for alarm in &valve_alarms[..paired_start] {
            alarm.erase(&mut img);
        }
        crate::experion_theme::remove_warning_triangles(&mut img, page);
    }

    cleanup_audit.refresh_positions(&img, page, settings, title_height);

    let canvas_valve_pct: Vec<bool> = page
        .regions
        .iter()
        .map(|r| canvas_valve_percent_removal_enabled(r, page, settings, &img))
        .collect();

    // Build hard-protected rectangles (Protect, Tag, Label, unselected Value/Status)
    // separately from soft Unit boxes so touching `0%` can erase `0` cleanly up to the `%` boundary.
    let hard_protected_boxes: Vec<BoxN> = page
        .regions
        .iter()
        .filter(|r| {
            if !region_is_hard_protected(r, settings) {
                return false;
            }
            if r.kind == Kind::Label
                && !r.manual
                && r.confidence.unwrap_or(1.) < 0.6
                && r.text.trim().chars().count() <= 2
                && page.regions.iter().any(|other| {
                    other.kind == Kind::Value
                        && region_is_removable(other, page, settings)
                        && other.effective_numeric_rect().contains_center(r.rect)
                })
            {
                return false;
            }
            if r.kind == Kind::Value
                && !r.manual
                && r.review_choice.is_none()
                && settings.remove_values
            {
                let overlapped_by_removable = page.regions.iter().any(|o| {
                    o.kind == Kind::Value
                        && o.authorized_for_removal()
                        && (r.rect.contains_center(o.rect) || r.rect.iou(o.rect) >= 0.05)
                });
                if overlapped_by_removable {
                    return false;
                }
            }
            true
        })
        .map(|r| r.rect.local(page.crop))
        .collect();
    // Single/2-char OCR tokens on pill alarm triangles (`V`, `A`, `D`, `∇`) must not block
    // `remove_in_pill_alarm_icons` from cleaning saturated alarm triangles; neutral `[D]`/`[M]`
    // badges stay untouched because triangle removal requires saturated pixels (`sat >= 32`).
    let pill_hard_protected_boxes: Vec<BoxN> = page
        .regions
        .iter()
        .filter(|r| {
            region_is_hard_protected(r, settings)
                && !(r.kind == Kind::Label && r.text.trim().chars().count() <= 2)
        })
        .map(|r| r.rect.local(page.crop))
        .collect();
    let soft_unit_boxes: Vec<BoxN> = page
        .regions
        .iter()
        .enumerate()
        .filter(|(idx, r)| {
            r.kind == Kind::Unit
                && !region_is_removable(r, page, settings)
                && !canvas_valve_pct[*idx]
        })
        .map(|(_, r)| r.rect.local(page.crop))
        .collect();
    // A unit is text evidence even when its own removal is enabled. Do not let
    // a value + unit baseline masquerade as a process line during either pass.
    let line_text_boxes: Vec<BoxN> = page
        .regions
        .iter()
        .filter(|r| r.kind != Kind::Value)
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .collect();
    let numeric_text_boxes: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Value)
        .filter_map(|r| r.effective_numeric_rect().clipped_local(page.crop))
        .collect();

    // Step 1: Pixel-accurate ink removal and local indicator background infill
    // BEFORE colored border cleanup, monochrome conversion, or global background transfer.
    let border_page = crate::safety::border_page(page, &safety_snapshots, img.dimensions());
    let mut border_reference =
        crate::experion_theme::BorderReference::capture(&img, &border_page, settings);
    valve_alarms::erase_paired(
        &mut img,
        &valve_alarms[paired_start..],
        &mut border_reference,
    );
    framed_status::reserve_text(
        &mut border_reference,
        &source_status_frames,
        page,
        img.dimensions(),
    );
    source_static_points.extend(border_reference.coordinates());
    source_static_points.sort_unstable();
    source_static_points.dedup();
    let position_canvas = dominant(&img);
    let side_glyphs: Vec<_> = page
        .regions
        .iter()
        .map(|r| numeric_geometry::side_glyphs(&img, page, r))
        .collect();
    let pinned_boxes: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect || (r.manual && !r.remove))
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .collect();
    for (idx, region) in page.regions.iter().enumerate() {
        let remove_this = region_is_removable(region, page, settings) || canvas_valve_pct[idx];
        if !remove_this {
            continue;
        }
        // Active alarm types are erased only inside their proved slot at finishing.
        if region.kind == Kind::ActiveAlarm {
            continue;
        }
        let target = if region.kind == Kind::Unit || region.kind == Kind::Status {
            region.rect.clipped_local(page.crop)
        } else {
            region.effective_numeric_rect().clipped_local(page.crop)
        };
        let Some(target) = target else {
            continue;
        };
        if let Some(frame) = &source_status_frames[idx] {
            frame.erase(
                &mut img,
                &hard_protected_boxes,
                &soft_unit_boxes,
                &source_static_points,
            );
            continue;
        }
        if region.kind == Kind::Value
            && region.independently_confirmed
            && region.authorized_for_removal()
            && !region.manual
            && region.confidence.unwrap_or(0.) >= 0.95
            && region.text.contains('.')
            && region.text.chars().filter(char::is_ascii_digit).count() >= 4
        {
            // Compression bleeds the rail colour into the last row
            // of digit pixels. Only this isolated band admits tinted ink.
            if let Some(upper) = fringes::upper_range(&img, target, position_canvas) {
                positions::clear_confirmed_canvas_ink(
                    &mut img,
                    upper,
                    &hard_protected_boxes,
                    &soft_unit_boxes,
                    position_canvas,
                    &source_static_points,
                    60,
                );
                continue;
            }
        }
        let table_number = positions::confirmed_level_number(&img, page, region);
        let canvas_bad = region.kind == Kind::Status
            && region.text.trim().eq_ignore_ascii_case("BAD")
            && region.confidence.unwrap_or(0.) >= 0.9
            && color_dist(
                crate::cv::Tone::for_region(&img, target).canvas(),
                position_canvas,
            ) <= 12.;
        if (region.kind == Kind::Status
            && crate::numeric::parse_numeric_reading(&region.text)
                .is_some_and(|p| p.unit_suffix.as_deref() == Some("%")))
            || positions::confirmed_canvas_number(&img, page, region)
            || table_number
            || canvas_bad
        {
            let chroma = if canvas_bad && region.confidence.unwrap_or(0.) >= 0.99 {
                positions::isolated_bad_chroma(&img, target, position_canvas)
            } else {
                24
            };
            positions::clean_canvas_position(
                &mut img,
                target,
                &hard_protected_boxes,
                &soft_unit_boxes,
                position_canvas,
                &source_static_points,
            );
            if table_number || canvas_bad || positions::confirmed_canvas_number(&img, page, region)
            {
                positions::clear_confirmed_canvas_ink(
                    &mut img,
                    target,
                    &hard_protected_boxes,
                    &soft_unit_boxes,
                    position_canvas,
                    &source_static_points,
                    chroma,
                );
            }
            continue;
        }
        let fringes = ((region.kind == Kind::Value && region.authorized_for_removal())
            || (region.kind == Kind::Status
                && (region.independently_confirmed
                    || (region.confidence.unwrap_or(0.) >= 0.85
                        && crate::numeric::is_dynamic_status_text(&region.text))))
            || crate::review::optional_indicator(region))
        .then(|| {
            let mut captured = if region.kind == Kind::Alarm {
                fringes::capture_alarm(&img, target, &hard_protected_boxes, &soft_unit_boxes)
            } else {
                fringes::capture(&img, target, &hard_protected_boxes, &soft_unit_boxes)
            };
            // Fringe completion must honor the same source-proved contour
            // pixels as the main eraser and the final cleanup audit.
            let unfiltered =
                (region.kind == Kind::Value && region.independently_confirmed && !region.manual)
                    .then(|| captured.clone());
            captured.exclude_structural(|point| source_static_points.binary_search(&point).is_ok());
            (captured, unfiltered)
        });
        if region.kind == Kind::Status {
            if !region.manual
                && region.independently_confirmed
                && region.confidence.unwrap_or_default() >= 0.90
                && matches!(region.text.trim(), "M*" | "A*")
            {
                faceplate::clear_mode_star(
                    &mut img,
                    target,
                    &hard_protected_boxes,
                    &soft_unit_boxes,
                    &source_static_points,
                );
            }
            clean_status_badge_box(
                &mut img,
                target,
                &region.text,
                &hard_protected_boxes,
                &soft_unit_boxes,
                &source_static_points,
            );
        }
        remove_ink_with_layout(
            &mut img,
            target,
            &hard_protected_boxes,
            &soft_unit_boxes,
            InkLayout {
                line_text_boxes: &line_text_boxes,
                pinned_boxes: &pinned_boxes,
                numeric_text_boxes: &numeric_text_boxes,
                source_static_points: &source_static_points,
            },
        );
        for &(x, y) in &side_glyphs[idx] {
            if source_static_points.binary_search(&(x, y)).is_err()
                && !px_protected(
                    x as usize,
                    y as usize,
                    img.width() as usize,
                    img.height() as usize,
                    &hard_protected_boxes,
                    &soft_unit_boxes,
                )
            {
                img.put_pixel(x, y, Rgb(position_canvas));
            }
        }
        if let Some((fringes, unfiltered)) = fringes {
            if region.kind == Kind::Alarm
                || (region.kind == Kind::Value
                    && region.independently_confirmed
                    && region.authorized_for_removal()
                    && !region.manual)
                || (region.kind == Kind::Status
                    && (region.independently_confirmed
                        || (region.confidence.unwrap_or(0.) >= 0.85
                            && crate::numeric::is_dynamic_status_text(&region.text))))
            {
                fringes.erase_confirmed(&mut img);
                if let Some(original) = unfiltered {
                    original.finish_subpixels(&mut img);
                }
            } else {
                fringes.finish(&mut img);
            }
        }
        if value_removal_enabled(region, settings)
            && settings.remove_dynamic_status
            && region.kind == Kind::Value
            && region.authorized_for_removal()
            && !valve_alarms::already_cleared(&valve_alarms, target, img.dimensions())
        {
            remove_in_pill_alarm_icons(
                &mut img,
                target,
                &pill_hard_protected_boxes,
                &soft_unit_boxes,
            );
        }
    }

    if let Some(markers) = &field_markers {
        markers.erase(&mut img);
    }
    if let Some(fields) = &selector_fields {
        fields.erase(&mut img, &source_static_points);
    }
    if let Some(plan) = &timers {
        plan.erase(&mut img, &source_static_points);
    }
    if settings.remove_values && settings.remove_dynamic_status {
        positions::gauge::erase_unread(&mut img, page, position_canvas, &source_static_points);
        if let Some(source) = fill_source.as_ref() {
            repeated_limits::erase(
                source,
                &mut img,
                page,
                position_canvas,
                &source_static_points,
            );
            positions::unread::erase(
                source,
                &mut img,
                page,
                position_canvas,
                &source_static_points,
            );
        }
    }
    emit_trace(&mut trace, "numeric-masks", &img);
    if settings.remove_colored_borders {
        border_reference.apply(&mut img, &border_page);
    }

    emit_trace(&mut trace, "colored-borders", &img);
    if settings.remove_dynamic_status {
        selectors::neutralize(&mut img, page);
        if let Some(cells) = &command_cells {
            pump_states::neutralize_prepared(&mut img, page, cells);
        }
        crate::experion_theme::clean_vessel_level_gauges(&mut img, page);
        pumps::neutralize(&mut img, page, &hard_protected_boxes, position_canvas);
        valve_fills::neutralize(&mut img, page);
    }

    emit_trace(&mut trace, "dynamic-status", &img);

    if settings.remove_values || settings.remove_dynamic_status {
        apply_area_filter(
            &mut img,
            page,
            settings,
            &hard_protected_boxes,
            &soft_unit_boxes,
            &canvas_valve_pct,
        );
    }

    emit_trace(&mut trace, "area-filter", &img);
    let candidates = if settings.clean_experion_controls {
        crate::experion_theme::station_control_candidates(
            &img,
            page,
            &settings.interactive_controls,
        )
    } else {
        Vec::new()
    };
    let station_candidates = candidates
        .iter()
        .map(|(i, _)| page.regions[*i].uid)
        .collect();
    crate::experion_theme::apply_station_candidates(&mut img, page, &candidates);

    let safety_records = crate::safety::restore(&mut img, &safety_snapshots, settings);
    if settings.remove_dynamic_status {
        fills::neutralize(&mut img, page);
    }
    let mut protected_mask = image::GrayImage::new(img.width(), img.height());
    if let Some(cells) = &command_cells {
        cells.apply(&mut img);
        cells.protect(&mut protected_mask);
    }
    if let Some(fields) = &selector_fields {
        fields.protect(&mut protected_mask);
    }
    if let Some(squares) = &status_squares {
        squares.apply(&mut img);
    }
    if let Some(fields) = &inverse_fields {
        fields.protect(&mut protected_mask);
    }
    for frame in source_status_frames.iter().flatten() {
        frame.protect_descenders(&mut protected_mask);
    }
    crate::safety::mark_final_protection(&mut protected_mask, &safety_snapshots, settings);
    for r in page.regions.iter().filter(|r| {
        r.kind == Kind::Protect
            || (r.manual && !r.remove)
            || (r.kind == Kind::Unit && r.review_choice == Some(crate::model::ReviewChoice::Keep))
    }) {
        if let Some(rect) = r.rect.clipped_local(page.crop) {
            let (x0, y0, x1, y1) = rect.to_pixel_rect(img.width(), img.height());
            for y in y0..y1 {
                for x in x0..x1 {
                    protected_mask.put_pixel(x, y, image::Luma([255]));
                }
            }
        }
    }
    // The general label mask below also covers the red background between
    // white letters. Recover the note first, with explicit protections active.
    let mut printed_inks = Vec::new();
    if let Some(source) = fill_source
        .as_ref()
        .filter(|_| settings.remove_dynamic_status && settings.remove_colored_borders)
    {
        finishing::notes::normalize(source, &mut img, &protected_mask, page);
        printed_inks = engineering_legend::printed_inks(source, &protected_mask, page);
    }
    // Preserve identified semantic colors; neutral strokes still adapt to a
    // dark background. Short ambiguous mode labels require a review decision.
    let canvas = dominant(&img);
    for r in page
        .regions
        .iter()
        .filter(|r| {
            matches!(r.kind, Kind::Tag | Kind::Unit)
                || (r.kind == Kind::Label
                    && r.text.chars().filter(|c| c.is_alphabetic()).count() >= 4)
        })
        .filter(|r| !region_is_removable(r, page, settings))
    {
        if let Some(rect) = r.rect.clipped_local(page.crop) {
            let (x0, y0, x1, y1) = rect.to_pixel_rect(img.width(), img.height());
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = img.get_pixel(x, y).0;
                    if px_sat(p) >= 28 && color_dist(p, canvas) > 16. {
                        protected_mask.put_pixel(x, y, image::Luma([255]));
                    }
                }
            }
        }
    }
    cleanup_audit.restore_explicit(&mut img);
    // The process stroke can cross a previously cleaned square. Rebuild
    // it before freezing that square, after the explicit and safety guards.
    // A local review decision is bound to the component produced by
    // the complete pipeline below. Skipping any of these passes would
    // change other components and invalidate the decision itself.
    if let Some(source) = fill_source.as_ref() {
        cleanup_audit.restore_tips(&mut img);
        signals::restore_crossings(source, &mut img, &protected_mask);
        cleanup_audit.restore_explicit(&mut img);
    }
    if let Some(squares) = &status_squares {
        squares.protect(&mut protected_mask);
    }
    if let (Some(plans), Some(source)) = (&static_plans, &fill_source) {
        plans.preserve(source, &mut img, &mut protected_mask);
    }
    // Only the exact semantic mask can veto a component. Filter support
    // is deliberately added after model inference and color verification.
    // Normalize in the source palette, before adapting its surfaces to the
    // requested background. Otherwise a gray source fill could reintroduce
    // source-colored pixels on a customized canvas.
    let neutral_fill = fill_source.as_ref().map(|source| {
        emit_trace(&mut trace, "before-annunciators", &img);
        annunciators::normalize(source, &mut img, &protected_mask);
        emit_trace(&mut trace, "before-neutral-fill-v12", &img);
        let result = crate::neutral_fill::apply(source, &mut img, &protected_mask, page, &geometry);
        emit_trace(&mut trace, "after-neutral-fill-v12", &img);
        inverse_audit::finish_numbers(source, &mut img, &protected_mask, page, settings);
        finishing::apply(source, &mut img, &protected_mask, page, settings);
        source_marks::apply(source, &mut img, &protected_mask, page, settings);
        profiles::clean(source, &mut img, &mut protected_mask, page);
        // The operational cleanup also runs without the optional contrast
        // preset. Classify printed examples before auditing source colours.
        engineering_legend::normalize(source, &mut img, &protected_mask, page);
        engineering_legend::neutralize_inks(source, &mut img, printed_inks);
        if settings.remove_dynamic_status {
            crate::safety::compressed_plate::apply(source, &mut img, &mut protected_mask, page);
        }
        emit_trace(&mut trace, "neutral-fill-v12", &img);
        let mut report = result.unwrap_or_else(|error| crate::neutral_fill::Report {
            oversized: error
                .downcast_ref::<crate::neutral_fill::Oversized>()
                .cloned()
                .unwrap_or_default(),
            error: Some(format!("{error:#}")),
            ..crate::neutral_fill::Report::default()
        });
        if let Some(plans) = &static_plans {
            report.static_plans = plans.proofs.clone();
        }
        report
    });
    // Audit the complete cleanup, including the model, before intentional
    // palette/contrast changes and geometric resampling.
    cleanup_audit.restore_explicit(&mut img);
    let mut colors =
        if use_model && (settings.remove_dynamic_status || settings.experion_monochrome) {
            review_cleanup::audit(
                &mut img,
                page,
                &cleanup_requests,
                &protected_mask,
                &geometry,
            )
        } else {
            Default::default()
        };
    if let Some(source) = fill_source {
        let (lost, limited) = signals::lost_segments(&source, &img, page.crop, 1000);
        colors.lost_segments = lost;
        colors.limited |= limited;
    }
    // Preserve enough source context for the Lanczos support at the final
    // scale; otherwise a new canvas can bleed into protected AA edge pixels.
    let scale = (geometry.fitted.2 as f32 / geometry.rotated_size.0.max(1) as f32)
        .min(geometry.fitted.3 as f32 / geometry.rotated_size.1.max(1) as f32)
        .min(1.);
    let support = (3. / scale.max(0.01)).ceil() as u8 + if geometry.rotation != 0. { 2 } else { 0 };
    if protected_mask.pixels().any(|p| p[0] > 0) {
        protected_mask = imageproc::morphology::dilate(
            &protected_mask,
            imageproc::distance_transform::Norm::LInf,
            support,
        );
    }
    let mut cleanup_validation = cleanup_audit.finish(&img);
    cleanup_validation.navigation_left = navigation_left;
    cleanup_validation.limited |=
        colors.limited || inverse_fields.as_ref().is_some_and(|p| p.limited);
    cleanup_validation.colors = colors;
    if let Some(markers) = &field_markers {
        cleanup_validation.limited |= markers.limited || markers.point_count() > 65_536;
        for (rect, count) in markers.remaining(&img) {
            cleanup_validation.marker_findings.push((rect, count));
        }
    }
    let protected_reference = protected_mask
        .pixels()
        .any(|p| p[0] > 0)
        .then(|| img.clone());
    let native_canvas = dominant(&img);
    let text_surfaces = (settings.background.is_some() || settings.experion_monochrome)
        .then(|| appearance::TextSurfaces::capture(&img, page, settings));
    // Step 2: Experion ISA-101 monochrome palette conversion or optional global background transfer.
    if settings.experion_monochrome {
        crate::experion_theme::apply_experion_monochrome(&mut img, page, settings);
    }
    let old = dominant(&img);
    let eff_bg = if settings.experion_monochrome {
        old
    } else {
        settings.background.unwrap_or(old)
    };
    let transfer = appearance::Transfer::new(native_canvas, eff_bg, settings.contrast);
    if !settings.experion_monochrome && settings.background.is_some() {
        transfer.apply(&mut img);
    }
    if let Some(text_surfaces) = text_surfaces {
        text_surfaces.apply(&mut img, &transfer);
    }

    if let Some(reference) = protected_reference {
        for ((dst, original), mask) in img
            .pixels_mut()
            .zip(reference.pixels())
            .zip(protected_mask.pixels())
        {
            if mask[0] > 0 {
                *dst = *original;
            }
        }
    }
    // Static text may adapt to the background profile, but final filters must
    // not retouch its resulting lettering or AA contours.
    for r in page.regions.iter().filter(|r| {
        matches!(r.kind, Kind::Tag | Kind::Unit | Kind::Label)
            && !region_is_removable(r, page, settings)
    }) {
        if let Some(rect) = r.rect.clipped_local(page.crop) {
            let (x0, y0, x1, y1) = rect.to_pixel_rect(img.width(), img.height());
            for y in y0..y1 {
                for x in x0..x1 {
                    if protected_mask.get_pixel(x, y)[0] == 0 {
                        protected_mask.put_pixel(x, y, image::Luma([1]));
                    }
                }
            }
        }
    }
    placeholders::draw(&mut img, page, settings, &hard_protected_boxes);
    if geometry.rotation != 0. {
        img = rotate(&img, geometry.rotation, eff_bg);
        protected_mask = imageproc::geometric_transformations::rotate_about_center_no_crop(
            &protected_mask,
            geometry.rotation.to_radians(),
            imageproc::geometric_transformations::Interpolation::Bicubic,
            imageproc::geometric_transformations::Border::Constant(image::Luma([0])),
        );
    }
    Cleaned {
        image: img,
        geometry,
        title_height,
        safety_records,
        cleanup_validation,
        inferred_state_fields,
        state_suffixes,
        station_candidates,
        neutral_fill,
        protected_mask: protected_mask
            .pixels()
            .any(|p| p[0] > 0)
            .then_some(protected_mask),
    }
}

fn color_dist(a: [u8; 3], b: [u8; 3]) -> f32 {
    let dr = a[0] as f32 - b[0] as f32;
    let dg = a[1] as f32 - b[1] as f32;
    let db = a[2] as f32 - b[2] as f32;
    (dr * dr + dg * dg + db * db).sqrt()
}

fn color_dist_f(a: [u8; 3], b: [f32; 3]) -> f32 {
    let dr = a[0] as f32 - b[0];
    let dg = a[1] as f32 - b[1];
    let db = a[2] as f32 - b[2];
    (dr * dr + dg * dg + db * db).sqrt()
}

#[derive(Clone, Copy)]
struct BgPlane {
    cx: f32,
    cy: f32,
    mean: [f32; 3],
    gx: [f32; 3],
    gy: [f32; 3],
}

impl BgPlane {
    fn eval(self, x: f32, y: f32) -> [f32; 3] {
        let dx = x - self.cx;
        let dy = y - self.cy;
        [
            (self.mean[0] + self.gx[0] * dx + self.gy[0] * dy).clamp(0., 255.),
            (self.mean[1] + self.gx[1] * dx + self.gy[1] * dy).clamp(0., 255.),
            (self.mean[2] + self.gx[2] * dx + self.gy[2] * dy).clamp(0., 255.),
        ]
    }
    fn eval_u8(self, x: u32, y: u32) -> [u8; 3] {
        let f = self.eval(x as f32, y as f32);
        [f[0].round() as u8, f[1].round() as u8, f[2].round() as u8]
    }
}

fn fit_plane(samples: &[(f32, f32, [u8; 3])], fallback: [u8; 3]) -> BgPlane {
    if samples.len() < 6 {
        return BgPlane {
            cx: 0.,
            cy: 0.,
            mean: fallback.map(|c| c as f32),
            gx: [0.; 3],
            gy: [0.; 3],
        };
    }
    let n = samples.len() as f64;
    let cx = samples.iter().map(|s| s.0 as f64).sum::<f64>() / n;
    let cy = samples.iter().map(|s| s.1 as f64).sum::<f64>() / n;
    let mut sxx = 0.0_f64;
    let mut syy = 0.0_f64;
    let mut sxy = 0.0_f64;
    let mut mean = [0.0_f64; 3];
    for &(x, y, rgb) in samples {
        let dx = x as f64 - cx;
        let dy = y as f64 - cy;
        sxx += dx * dx;
        syy += dy * dy;
        sxy += dx * dy;
        for c in 0..3 {
            mean[c] += rgb[c] as f64;
        }
    }
    for m in &mut mean {
        *m /= n;
    }
    let det = sxx * syy - sxy * sxy;
    let mut gx = [0.0_f32; 3];
    let mut gy = [0.0_f32; 3];
    if det.abs() > 1e-3 {
        for c in 0..3 {
            let mut sxz = 0.0_f64;
            let mut syz = 0.0_f64;
            for &(x, y, rgb) in samples {
                let dx = x as f64 - cx;
                let dy = y as f64 - cy;
                let dz = rgb[c] as f64 - mean[c];
                sxz += dx * dz;
                syz += dy * dz;
            }
            gx[c] = ((sxz * syy - syz * sxy) / det).clamp(-6.0, 6.0) as f32;
            gy[c] = ((sxx * syz - sxy * sxz) / det).clamp(-6.0, 6.0) as f32;
        }
    }
    BgPlane {
        cx: cx as f32,
        cy: cy as f32,
        mean: mean.map(|v| v as f32),
        gx,
        gy,
    }
}

fn estimate_local_bg_plane(
    img: &RgbImage,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    protected_boxes: &[BoxN],
) -> (BgPlane, f32) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let rx0 = x0.min(w.saturating_sub(1));
    let ry0 = y0.min(h.saturating_sub(1));
    let rx1 = x1.min(w).max(rx0 + 1);
    let ry1 = y1.min(h).max(ry0 + 1);

    // Build 5-bit quantized histogram to find dominant local background color cluster.
    let mut bins = vec![0u32; 32768];
    let mut all_samples = Vec::new();
    for y in ry0..ry1 {
        for x in rx0..rx1 {
            let nx = (x as f32 + 0.5) / w as f32;
            let ny = (y as f32 + 0.5) / h as f32;
            if protected_boxes.iter().any(|b| b.contains(nx, ny)) {
                continue;
            }
            let p = img.get_pixel(x as u32, y as u32).0;
            let key =
                ((p[0] as usize >> 3) << 10) | ((p[1] as usize >> 3) << 5) | (p[2] as usize >> 3);
            bins[key] += 1;
            all_samples.push((x as f32, y as f32, p));
        }
    }
    if all_samples.is_empty() {
        let p = img.get_pixel(rx0 as u32, ry0 as u32).0;
        return (
            BgPlane {
                cx: x0 as f32,
                cy: y0 as f32,
                mean: p.map(|v| v as f32),
                gx: [0.; 3],
                gy: [0.; 3],
            },
            4.0,
        );
    }
    let best_bin = bins
        .iter()
        .enumerate()
        .max_by_key(|(_, &c)| c)
        .map(|(i, _)| i)
        .unwrap_or(0);
    let mut mode_sums = [0u64; 3];
    let mut mode_cnt = 0u64;
    for &(_, _, p) in &all_samples {
        let key = ((p[0] as usize >> 3) << 10) | ((p[1] as usize >> 3) << 5) | (p[2] as usize >> 3);
        if key == best_bin {
            for c in 0..3 {
                mode_sums[c] += p[c] as u64;
            }
            mode_cnt += 1;
        }
    }
    let mode_rgb = if mode_cnt > 0 {
        mode_sums.map(|s| ((s + mode_cnt / 2) / mode_cnt) as u8)
    } else {
        [217, 217, 217]
    };

    // Two-pass robust inlier plane fit to model smooth gradients across the indicator box.
    let pass1_inliers: Vec<_> = all_samples
        .iter()
        .copied()
        .filter(|&(_, _, p)| color_dist(p, mode_rgb) <= 34.0)
        .collect();
    let plane1 = fit_plane(&pass1_inliers, mode_rgb);
    let pass2_inliers: Vec<_> = all_samples
        .iter()
        .copied()
        .filter(|&(x, y, p)| color_dist_f(p, plane1.eval(x, y)) <= 22.0)
        .collect();
    let plane2 = if pass2_inliers.len() >= 12 {
        fit_plane(&pass2_inliers, mode_rgb)
    } else {
        plane1
    };

    let active = if pass2_inliers.len() >= 6 {
        &pass2_inliers
    } else {
        &pass1_inliers
    };
    let noise_sigma = if active.is_empty() {
        4.0
    } else {
        let sq: f32 = active
            .iter()
            .map(|&(x, y, p)| {
                let d = color_dist_f(p, plane2.eval(x, y));
                d * d
            })
            .sum();
        (sq / active.len() as f32).sqrt().clamp(2.0, 12.0)
    };
    (plane2, noise_sigma)
}

fn mark_long_lines(
    img: &RgbImage,
    bg_plane: BgPlane,
    ink_thresh: f32,
    (sx0, sy0, sx1, sy1): (usize, usize, usize, usize),
    (core_w, core_h): (usize, usize),
    excluded_text: &[BoxN],
) -> Vec<bool> {
    let scale = crate::cv::Scale::for_glyph(core_h as f32);
    let edge_probe = scale.pixels(2.);
    let stroke_width = scale.pixels(4.);
    let sw = sx1 - sx0;
    let sh = sy1 - sy0;
    let mut line_protected = vec![false; sw * sh];
    let (w, h) = (img.width() as usize, img.height() as usize);
    let text_boxes: Vec<_> = excluded_text
        .iter()
        .map(|rect| rect.to_pixel_rect(w as u32, h as u32))
        .filter(|&(x0, y0, x1, y1)| {
            let rx = core_w.max(core_h * 3);
            let ry = (core_h * 2).max(scale.pixels(16.));
            x1 as usize >= sx0.saturating_sub(rx)
                && (x0 as usize) < sx1.saturating_add(rx)
                && y1 as usize >= sy0.saturating_sub(ry)
                && (y0 as usize) < sy1.saturating_add(ry)
        })
        .collect();
    let in_text = |x: usize, y: usize| {
        text_boxes.iter().any(|&(x0, y0, x1, y1)| {
            x >= x0 as usize && x < x1 as usize && y >= y0 as usize && y < y1 as usize
        })
    };

    let is_line_stroke = |x: usize, y: usize| -> bool {
        // Adjacent unit/label baselines are text, not evidence of a crossing pipe.
        if in_text(x, y) {
            return false;
        }
        let p = img.get_pixel(x as u32, y as u32).0;
        let d_bg = color_dist_f(p, bg_plane.eval(x as f32, y as f32));
        if d_bg >= ink_thresh * 0.72 {
            return true;
        }
        // Also detect borders along color transitions where bg differs on the other side.
        let left = img
            .get_pixel(x.saturating_sub(edge_probe) as u32, y as u32)
            .0;
        let right = img
            .get_pixel((x + edge_probe).min(w - 1) as u32, y as u32)
            .0;
        let up = img
            .get_pixel(x as u32, y.saturating_sub(edge_probe) as u32)
            .0;
        let down = img
            .get_pixel(x as u32, (y + edge_probe).min(h - 1) as u32)
            .0;
        (color_dist(p, up) >= 24.0 && color_dist(p, down) >= 24.0)
            || (color_dist(p, left) >= 24.0 && color_dist(p, right) >= 24.0)
    };

    // Extended scan margins to see long indicator frames and process pipes continuing past the number.
    let ext_x0 = sx0.saturating_sub(core_w.max(core_h * 3));
    let ext_x1 = (sx1 + core_w.max(core_h * 3)).min(w);
    let min_hline = (core_w + (core_h * 3 / 4).max(scale.pixels(4.)))
        .max(core_h * 2 + scale.pixels(6.))
        .max(scale.pixels(20.));

    for y in sy0..sy1 {
        let mut x = ext_x0;
        while x < ext_x1 {
            if !is_line_stroke(x, y) {
                x += 1;
                continue;
            }
            let r0 = x;
            let mut r1 = x + 1;
            let mut gap = 0usize;
            let mut j = x + 1;
            while j < ext_x1 {
                if is_line_stroke(j, y) {
                    r1 = j + 1;
                    gap = 0;
                } else {
                    gap += 1;
                    if gap > 1 {
                        break;
                    }
                }
                j += 1;
            }
            if r1 - r0 >= min_hline {
                // Verify thin line profile (<= 4 rows thick on median columns inside search box).
                let c0 = r0.max(sx0);
                let c1 = r1.min(sx1);
                let mut thin_cols = 0usize;
                let mut total_cols = 0usize;
                for cx in c0..c1 {
                    total_cols += 1;
                    let p_ref = img.get_pixel(cx as u32, y as u32).0;
                    let mut span = 1usize;
                    for dy in 1..=stroke_width {
                        if y >= dy
                            && is_line_stroke(cx, y - dy)
                            && color_dist(p_ref, img.get_pixel(cx as u32, (y - dy) as u32).0)
                                <= 28.0
                        {
                            span += 1;
                        } else {
                            break;
                        }
                    }
                    for dy in 1..=stroke_width {
                        if y + dy < h
                            && is_line_stroke(cx, y + dy)
                            && color_dist(p_ref, img.get_pixel(cx as u32, (y + dy) as u32).0)
                                <= 28.0
                        {
                            span += 1;
                        } else {
                            break;
                        }
                    }
                    if span <= stroke_width {
                        thin_cols += 1;
                    }
                }
                if total_cols > 0 && thin_cols * 4 >= total_cols * 3 {
                    for cx in c0..c1 {
                        line_protected[(y - sy0) * sw + (cx - sx0)] = true;
                    }
                }
            }
            x = j;
        }
    }

    let ext_y0 = sy0.saturating_sub((core_h * 2).max(scale.pixels(16.)));
    let ext_y1 = (sy1 + (core_h * 2).max(scale.pixels(16.))).min(h);
    let min_vline = ((core_h as f32 * 1.45).round() as usize).max(scale.pixels(18.));
    // A one-row gap between a heading and its value must not join their glyphs into a
    // protected "pipe". Sample actual ink here, not color transitions across that gap.
    let vertical_ink = |x: usize, y: usize| {
        !in_text(x, y)
            && color_dist_f(
                img.get_pixel(x as u32, y as u32).0,
                bg_plane.eval(x as f32, y as f32),
            ) >= ink_thresh * 0.72
    };

    for x in sx0..sx1 {
        let mut y = ext_y0;
        while y < ext_y1 {
            if !vertical_ink(x, y) {
                y += 1;
                continue;
            }
            let r0 = y;
            let mut r1 = y + 1;
            let mut gap = 0usize;
            let mut j = y + 1;
            while j < ext_y1 {
                if vertical_ink(x, j) {
                    r1 = j + 1;
                    gap = 0;
                } else {
                    gap += 1;
                    if gap > 0 {
                        break;
                    }
                }
                j += 1;
            }
            if r1 - r0 >= min_vline {
                let c0 = r0.max(sy0);
                let c1 = r1.min(sy1);
                let mut thin_rows = 0usize;
                let mut total_rows = 0usize;
                for cy in c0..c1 {
                    total_rows += 1;
                    let p_ref = img.get_pixel(x as u32, cy as u32).0;
                    let mut span = 1usize;
                    for dx in 1..=stroke_width {
                        if x >= dx
                            && is_line_stroke(x - dx, cy)
                            && color_dist(p_ref, img.get_pixel((x - dx) as u32, cy as u32).0)
                                <= 28.0
                        {
                            span += 1;
                        } else {
                            break;
                        }
                    }
                    for dx in 1..=stroke_width {
                        if x + dx < w
                            && is_line_stroke(x + dx, cy)
                            && color_dist(p_ref, img.get_pixel((x + dx) as u32, cy as u32).0)
                                <= 28.0
                        {
                            span += 1;
                        } else {
                            break;
                        }
                    }
                    if span <= stroke_width {
                        thin_rows += 1;
                    }
                }
                if total_rows > 0 && thin_rows * 4 >= total_rows * 3 {
                    for cy in c0..c1 {
                        line_protected[(cy - sy0) * sw + (x - sx0)] = true;
                    }
                }
            }
            y = j;
        }
    }

    line_protected
}

#[cfg(test)]
fn remove_ink_with_protection(
    img: &mut RgbImage,
    local_rect: BoxN,
    hard_protected_boxes: &[BoxN],
    soft_unit_boxes: &[BoxN],
    line_text_boxes: &[BoxN],
) {
    remove_ink_with_layout(
        img,
        local_rect,
        hard_protected_boxes,
        soft_unit_boxes,
        InkLayout {
            line_text_boxes,
            pinned_boxes: hard_protected_boxes,
            numeric_text_boxes: &[],
            source_static_points: &[],
        },
    );
}

struct InkLayout<'a> {
    line_text_boxes: &'a [BoxN],
    pinned_boxes: &'a [BoxN],
    numeric_text_boxes: &'a [BoxN],
    source_static_points: &'a [(u32, u32)],
}

fn remove_ink_with_layout(
    img: &mut RgbImage,
    local_rect: BoxN,
    hard_protected_boxes: &[BoxN],
    soft_unit_boxes: &[BoxN],
    layout: InkLayout<'_>,
) {
    let InkLayout {
        line_text_boxes,
        pinned_boxes,
        numeric_text_boxes,
        source_static_points,
    } = layout;
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w == 0 || h == 0 || !local_rect.valid() {
        return;
    }

    let cx0 = (local_rect.x * w as f32).floor().clamp(0., (w - 1) as f32) as usize;
    let cy0 = (local_rect.y * h as f32).floor().clamp(0., (h - 1) as f32) as usize;
    let cx1 = ((local_rect.x + local_rect.w) * w as f32)
        .ceil()
        .clamp((cx0 + 1) as f32, w as f32) as usize;
    let cy1 = ((local_rect.y + local_rect.h) * h as f32)
        .ceil()
        .clamp((cy0 + 1) as f32, h as f32) as usize;

    let core_w = (cx1 - cx0).max(1);
    let core_h = (cy1 - cy0).max(1);
    let scale = crate::cv::Scale::for_glyph(core_h as f32);

    // Height-proportional padding recovers clipped boundary digits without crossing into adjacent units/tags.
    let pad_x = ((core_h as f32) * 0.35)
        .round()
        .clamp(scale.pixels(3.) as f32, scale.pixels(16.) as f32) as usize;
    let pad_y = ((core_h as f32) * 0.22)
        .round()
        .clamp(scale.pixels(2.) as f32, scale.pixels(10.) as f32) as usize;

    let sx0 = cx0.saturating_sub(pad_x);
    let sy0 = cy0.saturating_sub(pad_y);
    let sx1 = (cx1 + pad_x).min(w);
    let sy1 = (cy1 + pad_y).min(h);

    if sx1 <= sx0 || sy1 <= sy0 {
        return;
    }

    let sw = sx1 - sx0;
    let sh = sy1 - sy0;

    // Estimate initial background strictly inside the vertical middle band of the glyph core
    // so outer SCADA canvas above/below oversized OCR boxes never outweighs pill interiors.
    let init_x0 = cx0.saturating_sub(scale.pixels(2.)).max(sx0);
    let init_x1 = (cx1 + scale.pixels(2.)).min(sx1);
    let init_y0 = if core_h >= scale.pixels(12.) {
        (cy0 + core_h / 4).min(cy1.saturating_sub(1))
    } else {
        cy0
    };
    let init_y1 = if core_h >= scale.pixels(12.) {
        cy1.saturating_sub(core_h / 4).max(init_y0 + 1)
    } else {
        cy1
    };
    let all_init_prot: Vec<BoxN> = hard_protected_boxes
        .iter()
        .chain(soft_unit_boxes.iter())
        .copied()
        .collect();
    let (init_bg_plane, init_noise_sigma) = if (init_x1 - init_x0) * (init_y1 - init_y0) >= 16 {
        estimate_local_bg_plane(img, init_x0, init_y0, init_x1, init_y1, &all_init_prot)
    } else {
        estimate_local_bg_plane(img, sx0, sy0, sx1, sy1, &all_init_prot)
    };
    let init_ink_thresh = (init_noise_sigma * 3.5).clamp(22.0, 48.0);

    let line_exclusions: Vec<_> = all_init_prot
        .iter()
        .copied()
        .chain(
            line_text_boxes
                .iter()
                .copied()
                .filter(|r| r.iou(local_rect) < 0.5),
        )
        .collect();
    let mut line_protected = mark_long_lines(
        img,
        init_bg_plane,
        init_ink_thresh,
        (sx0, sy0, sx1, sy1),
        (core_w, core_h),
        &line_exclusions,
    );
    let signal_exclusions: Vec<_> = line_exclusions
        .iter()
        .copied()
        .chain(numeric_text_boxes.iter().copied().filter(|r| {
            r.iou(local_rect) < 0.05
                && !r.contains_center(local_rect)
                && !local_rect.contains_center(*r)
        }))
        .collect();
    for (x, y) in signals::dashed_vertical(img, local_rect, &signal_exclusions) {
        let (x, y) = (x as usize, y as usize);
        if x >= sx0 && x < sx1 && y >= sy0 && y < sy1 {
            line_protected[(y - sy0) * sw + x - sx0] = true;
        }
    }

    // Seal the indicator interior chamber at detected horizontal/vertical frame lines so outer canvas pixels
    // cannot contaminate either background fitting or Laplace reconstruction.
    let lcx0 = (cx0 - sx0).min(sw.saturating_sub(1));
    let lcy0 = (cy0 - sy0).min(sh.saturating_sub(1));
    let lcx1 = (cx1 - sx0).min(sw).max(lcx0 + 1);
    let lcy1 = (cy1 - sy0).min(sh).max(lcy0 + 1);
    let mid_lx = (lcx0 + lcx1) / 2;
    let mid_ly = (lcy0 + lcy1) / 2;

    let h_wall_req = ((sw * 55) / 100).max(scale.pixels(14.));
    let mut ch_y0 = 0usize;
    for ly in (0..mid_ly).rev() {
        let wall_px = (0..sw).filter(|&lx| line_protected[ly * sw + lx]).count();
        if wall_px >= h_wall_req {
            ch_y0 = (ly + 1).min(mid_ly);
            break;
        }
    }
    let mut ch_y1 = sh;
    for ly in (mid_ly + 1)..sh {
        let wall_px = (0..sw).filter(|&lx| line_protected[ly * sw + lx]).count();
        if wall_px >= h_wall_req {
            ch_y1 = ly.max(mid_ly + 1);
            break;
        }
    }

    // Inside a horizontally sealed SCADA indicator pill, external dashed signal lines touching
    // the top/bottom pill border must not protect interior digit strokes (`0` in `0.0`).
    if ch_y0 > 0 && ch_y1 < sh && ch_y1 > ch_y0 + scale.pixels(4.) {
        let ch_h = ch_y1 - ch_y0;
        let orig_lp = line_protected.clone();
        for lx in lcx0..lcx1 {
            let v_count = (ch_y0..ch_y1).filter(|&ly| orig_lp[ly * sw + lx]).count();
            if v_count > 0 && v_count * 100 < ch_h * 85 {
                for ly in ch_y0..ch_y1 {
                    if orig_lp[ly * sw + lx] {
                        let has_horiz_nbr = (lx > 0 && orig_lp[ly * sw + (lx - 1)])
                            || (lx + 1 < sw && orig_lp[ly * sw + (lx + 1)]);
                        if !has_horiz_nbr {
                            line_protected[ly * sw + lx] = false;
                        }
                    }
                }
            }
        }
    }

    let v_span_y0 = lcy0.max(ch_y0).min(mid_ly);
    let v_span_y1 = lcy1.min(ch_y1).max(v_span_y0 + 1);
    let v_wall_req = ((v_span_y1 - v_span_y0) / 2).max(3);
    let mut ch_x0 = 0usize;
    for lx in (0..mid_lx).rev() {
        let wall_px = (v_span_y0..v_span_y1)
            .filter(|&ly| line_protected[ly * sw + lx])
            .count();
        if wall_px >= v_wall_req {
            ch_x0 = (lx + 1).min(mid_lx);
            break;
        }
    }
    let mut ch_x1 = sw;
    for lx in (mid_lx + 1)..sw {
        let wall_px = (v_span_y0..v_span_y1)
            .filter(|&ly| line_protected[ly * sw + lx])
            .count();
        if wall_px >= v_wall_req {
            ch_x1 = lx.max(mid_lx + 1);
            break;
        }
    }

    if ch_y0 > 0 && ch_y1 < sh && ch_x1 > ch_x0 + scale.pixels(4.) {
        let ch_w = ch_x1 - ch_x0;
        let orig_lp_h = line_protected.clone();
        for ly in lcy0..lcy1 {
            let h_count = (ch_x0..ch_x1).filter(|&lx| orig_lp_h[ly * sw + lx]).count();
            if h_count > 0 && h_count * 100 < ch_w * 60 {
                for lx in lcx0..lcx1 {
                    if orig_lp_h[ly * sw + lx] {
                        let has_vert_nbr = (ly > 0 && orig_lp_h[(ly - 1) * sw + lx])
                            || (ly + 1 < sh && orig_lp_h[(ly + 1) * sw + lx]);
                        if !has_vert_nbr {
                            line_protected[ly * sw + lx] = false;
                        }
                    }
                }
            }
        }
    }

    // Mark pixels outside the sealed indicator chamber in `line_protected` (NOT `protected_mask`)
    // so outer borders/canvas are untouchable without causing adjacent digits to be skipped.
    for ly in 0..sh {
        for lx in 0..sw {
            if lx < ch_x0 || lx >= ch_x1 || ly < ch_y0 || ly >= ch_y1 {
                line_protected[ly * sw + lx] = true;
            }
        }
    }

    // Source-proved structures also protect the padding. Chamber heuristics
    // cannot revoke evidence captured before any cleanup pass.
    let first_static = source_static_points.partition_point(|&(x, _)| x < sx0 as u32);
    for &(x, y) in source_static_points[first_static..]
        .iter()
        .take_while(|&&(x, _)| x < sx1 as u32)
    {
        let (x, y) = (x as usize, y as usize);
        if x >= sx0 && x < sx1 && y >= sy0 && y < sy1 {
            line_protected[(y - sy0) * sw + x - sx0] = true;
        }
    }

    // Only apply protected_boxes that live inside the same sealed chamber, and trim adjacent-row
    // boxes whose vertical OCR padding grazes the edge of our indicator text line.
    let filter_chamber = |boxes: &[BoxN]| -> Vec<BoxN> {
        boxes
            .iter()
            .copied()
            .filter_map(|mut pb| {
                let pb_y0 = pb.y * h as f32;
                let pb_y1 = (pb.y + pb.h) * h as f32;
                let pb_cx = (pb.x + pb.w * 0.5) * w as f32;
                let pb_cy = (pb_y0 + pb_y1) * 0.5;
                let across_wall = (ch_y0 > 0 && pb_cy < (sy0 + ch_y0) as f32)
                    || (ch_y1 < sh && pb_cy >= (sy0 + ch_y1) as f32)
                    || (ch_x0 > 0 && pb_cx < (sx0 + ch_x0) as f32)
                    || (ch_x1 < sw && pb_cx >= (sx0 + ch_x1) as f32);
                if across_wall {
                    return None;
                }
                let pb_h = (pb_y1 - pb_y0).max(1.0);
                let overlap_y = (pb_y1.min(cy1 as f32) - pb_y0.max(cy0 as f32)).max(0.0);
                let min_h = (core_h as f32).min(pb_h);
                if pb_cy >= cy1 as f32 && overlap_y < min_h * 0.45 {
                    let ny0 = cy1 as f32 / h as f32;
                    let ny1 = pb.y + pb.h;
                    if ny1 <= ny0 {
                        return None;
                    }
                    pb.y = ny0;
                    pb.h = ny1 - ny0;
                } else if pb_cy < cy0 as f32 && overlap_y < min_h * 0.45 {
                    let ny1 = cy0 as f32 / h as f32;
                    if ny1 <= pb.y {
                        return None;
                    }
                    pb.h = ny1 - pb.y;
                }
                Some(pb)
            })
            .collect()
    };
    let mut chamber_hard = filter_chamber(hard_protected_boxes);
    chamber_hard.extend_from_slice(pinned_boxes);
    // Unit glyphs remain protected even when their OCR rectangle crosses the
    // reading's top/bottom. Only heuristic hard OCR layout may be trimmed.
    let chamber_soft = soft_unit_boxes.to_vec();
    let chamber_all: Vec<BoxN> = chamber_hard
        .iter()
        .chain(chamber_soft.iter())
        .copied()
        .collect();

    let mut hard_mask = vec![false; sw * sh];
    let mut soft_mask = vec![false; sw * sh];
    for ly in 0..sh {
        let py = (sy0 + ly) as f32 + 0.5;
        let ny = py / h as f32;
        for lx in 0..sw {
            let px = (sx0 + lx) as f32 + 0.5;
            let nx = px / w as f32;
            if chamber_hard.iter().any(|b| b.contains(nx, ny)) {
                hard_mask[ly * sw + lx] = true;
            }
            if chamber_soft.iter().any(|b| b.contains(nx, ny)) {
                soft_mask[ly * sw + lx] = true;
            }
        }
    }

    // Fit final local background strictly inside the indicator chamber (clipped vertically to core unless no borders exist).
    let fit_x0 = (sx0 + ch_x0).max(cx0.saturating_sub(3));
    let fit_x1 = (sx0 + ch_x1).min(cx1 + 3);
    let fit_y0 = cy0.max(sy0 + ch_y0);
    let fit_y1 = cy1.min(sy0 + ch_y1);
    let (bg_plane, noise_sigma) =
        if fit_x1 > fit_x0 && fit_y1 > fit_y0 && (fit_x1 - fit_x0) * (fit_y1 - fit_y0) >= 16 {
            estimate_local_bg_plane(img, fit_x0, fit_y0, fit_x1, fit_y1, &chamber_all)
        } else {
            (init_bg_plane, init_noise_sigma)
        };
    let ink_thresh = (noise_sigma * 3.5).clamp(22.0, 48.0);
    let aa_thresh = (ink_thresh * 0.40).clamp(9.0, 20.0);

    let mut delta_grid = vec![0.0_f32; sw * sh];
    let mut cand = vec![false; sw * sh];
    for ly in 0..sh {
        for lx in 0..sw {
            let idx = ly * sw + lx;
            let p = img.get_pixel((sx0 + lx) as u32, (sy0 + ly) as u32).0;
            let d = color_dist_f(p, bg_plane.eval((sx0 + lx) as f32, (sy0 + ly) as f32));
            delta_grid[idx] = d;
        }
    }

    // Seed from character ink, not from the lower-contrast transition between a bright
    // readout and the surrounding gray canvas. Otherwise an oversized OCR box becomes
    // an opaque rectangular patch. AA is recovered locally from these seeds below.
    let mut peak = ink_thresh;
    for gy in cy0..cy1 {
        for gx in cx0..cx1 {
            let i = (gy - sy0) * sw + gx - sx0;
            if !hard_mask[i] && !soft_mask[i] && !line_protected[i] {
                peak = peak.max(delta_grid[i]);
            }
        }
    }
    let seed_thresh = (peak * 0.45).max(ink_thresh);
    for i in 0..cand.len() {
        cand[i] =
            delta_grid[i] >= seed_thresh && !line_protected[i] && !hard_mask[i] && !soft_mask[i];
    }

    // Extract 8-connected components of high-contrast candidate ink pixels.
    #[derive(Clone)]
    struct Comp {
        min_x: usize,
        min_y: usize,
        max_x: usize,
        max_y: usize,
        pixels: Vec<(usize, usize)>,
        core_count: usize,
        intersects_core: bool,
        touches_hard: bool,
        touches_soft: bool,
    }

    let mut labels = vec![u32::MAX; sw * sh];
    let mut comps = Vec::<Comp>::new();
    let mut queue = std::collections::VecDeque::new();

    for sy in 0..sh {
        for sx in 0..sw {
            let start = sy * sw + sx;
            if !cand[start] || labels[start] != u32::MAX {
                continue;
            }
            let comp_id = comps.len() as u32;
            labels[start] = comp_id;
            queue.push_back((sx, sy));

            let mut pixels = Vec::new();
            let mut min_x = sx;
            let mut max_x = sx;
            let mut min_y = sy;
            let mut max_y = sy;
            let mut core_count = 0usize;
            let mut intersects_core = false;
            let mut touches_hard = false;
            let mut touches_soft = false;

            while let Some((px, py)) = queue.pop_front() {
                pixels.push((px, py));
                min_x = min_x.min(px);
                max_x = max_x.max(px);
                min_y = min_y.min(py);
                max_y = max_y.max(py);
                let gx = sx0 + px;
                let gy = sy0 + py;
                if gx >= cx0 && gx < cx1 && gy >= cy0 && gy < cy1 {
                    intersects_core = true;
                    core_count += 1;
                }
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = px as i32 + dx;
                        let ny = py as i32 + dy;
                        if nx >= 0 && ny >= 0 && (nx as usize) < sw && (ny as usize) < sh {
                            let nidx = ny as usize * sw + nx as usize;
                            if delta_grid[nidx] >= ink_thresh {
                                if hard_mask[nidx] {
                                    touches_hard = true;
                                }
                                if soft_mask[nidx] {
                                    touches_soft = true;
                                }
                            }
                            if cand[nidx] && labels[nidx] == u32::MAX {
                                labels[nidx] = comp_id;
                                queue.push_back((nx as usize, ny as usize));
                            }
                        }
                    }
                }
            }

            comps.push(Comp {
                min_x,
                min_y,
                max_x,
                max_y,
                pixels,
                core_count,
                intersects_core,
                touches_hard,
                touches_soft,
            });
        }
    }

    if comps.is_empty() {
        return;
    }

    let max_comp_h = ((core_h as f32) * 1.65)
        .ceil()
        .max(scale.pixels(12.) as f32) as usize;
    let max_comp_w = ((core_w as f32) * 1.6 + (core_h as f32) * 2.5)
        .ceil()
        .max(scale.pixels(24.) as f32) as usize;

    let comp_protected = |c: &Comp| -> bool {
        if c.touches_hard {
            return true;
        }
        if c.touches_soft {
            // Allow digits touching an adjacent preserved unit boundary across AA bridge
            // ONLY when the component is predominantly inside our numeric core (never crossing into the unit).
            let mostly_in_core = c.core_count * 100 >= c.pixels.len() * 75 && c.max_x <= lcx1 + 1;
            return !mostly_in_core;
        }
        false
    };

    let mut selected = vec![false; comps.len()];

    for (idx, c) in comps.iter().enumerate() {
        let cw = c.max_x - c.min_x + 1;
        let ch = c.max_y - c.min_y + 1;
        if c.intersects_core && !comp_protected(c) && ch <= max_comp_h && cw <= max_comp_w {
            selected[idx] = true;
        }
    }

    if !selected.iter().any(|&selected| selected) {
        return;
    }

    // The selected component may extend past a clipped OCR edge, but a whole
    // separate occurrence outside the core is not authorized by mere proximity.

    let mut remove_mask = vec![false; sw * sh];
    for (idx, c) in comps.iter().enumerate() {
        if selected[idx] {
            for &(px, py) in &c.pixels {
                remove_mask[py * sw + px] = true;
            }
        }
    }

    // A reading can contain separate strokes with different opacity. Keep the
    // strong seed used to reject the outer canvas, then recover weaker, bounded
    // components wholly inside the numeric core. Never grow across a protection
    // or a structural line, or absorb a component extending outside that core.
    let weak_ink = |x: usize, y: usize| {
        let i = y * sw + x;
        !remove_mask[i]
            && !hard_mask[i]
            && !soft_mask[i]
            && !line_protected[i]
            && delta_grid[i] >= ink_thresh
    };
    let mut weak_seen = vec![false; sw * sh];
    let mut weak_fill = crate::cv::components::FloodFill::default();
    let mut recovered = Vec::new();
    for y in 0..sh {
        for x in 0..sw {
            if weak_seen[y * sw + x] || !weak_ink(x, y) {
                continue;
            }
            let component = weak_fill.take((sw, sh), (x, y), &mut weak_seen, 1, |xx, yy, _, _| {
                weak_ink(xx, yy)
            });
            let (a, b, c, d) = component.bounds;
            if component.points.len() < 2
                || a < lcx0
                || c >= lcx1
                || b < lcy0
                || d >= lcy1
                || c - a + 1 > core_h * 3 / 2
                || d - b + 1 > max_comp_h
            {
                continue;
            }
            let touches_protection = component.points.iter().any(|&(xx, yy)| {
                (-1i32..=1).any(|dy| {
                    (-1i32..=1).any(|dx| {
                        let (nx, ny) = (xx as i32 + dx, yy as i32 + dy);
                        if nx < 0 || ny < 0 || nx >= sw as i32 || ny >= sh as i32 {
                            return false;
                        }
                        let i = ny as usize * sw + nx as usize;
                        delta_grid[i] >= ink_thresh
                            && (hard_mask[i] || soft_mask[i] || line_protected[i])
                    })
                })
            });
            if !touches_protection {
                recovered.extend(component.points);
            }
        }
    }
    for (x, y) in recovered {
        remove_mask[y * sw + x] = true;
    }

    // Expand removal mask over antialiasing fringe pixels immediately bordering removed character ink.
    let aa_radius = if core_h >= 22 { 3i32 } else { 2i32 };
    let base_mask = remove_mask.clone();
    for ly in 0..sh {
        for lx in 0..sw {
            if !base_mask[ly * sw + lx] {
                continue;
            }
            for dy in -aa_radius..=aa_radius {
                for dx in -aa_radius..=aa_radius {
                    let nx = lx as i32 + dx;
                    let ny = ly as i32 + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < sw && (ny as usize) < sh {
                        let nidx = ny as usize * sw + nx as usize;
                        if !hard_mask[nidx]
                            && !soft_mask[nidx]
                            && !line_protected[nidx]
                            && delta_grid[nidx] >= aa_thresh
                        {
                            remove_mask[nidx] = true;
                        }
                    }
                }
            }
        }
    }

    // A padded OCR box can cross the boundary of a dark instrument plate.
    // Flood only flat exterior runs from the perimeter. Interior white digits
    // have the same contrast, but a dark rim separates them from this canvas.
    if luma(bg_plane.eval_u8(((cx0 + cx1) / 2) as u32, ((cy0 + cy1) / 2) as u32)) < 96 {
        let pixel = |i: usize| {
            img.get_pixel((sx0 + i % sw) as u32, (sy0 + i / sw) as u32)
                .0
        };
        let mut seen = vec![false; sw * sh];
        let mut stack = Vec::new();
        let perimeter = (0..sw)
            .flat_map(|x| [x, (sh - 1) * sw + x])
            .chain((0..sh).flat_map(|y| [y * sw, (y + 1) * sw - 1]));
        for seed in perimeter {
            if seen[seed] {
                continue;
            }
            let color = pixel(seed);
            if luma(color) < 128 || px_sat(color) > 24 {
                continue;
            }
            let (x, y) = (seed % sw, seed / sw);
            let run = (core_h / 2).clamp(4, 16);
            let step = if (y == 0 || y + 1 == sh) && x + run <= sw {
                1
            } else if (x == 0 || x + 1 == sw) && y + run <= sh {
                sw
            } else {
                continue;
            };
            let flat = |i| pixel(i).iter().zip(color).all(|(&a, b)| a.abs_diff(b) <= 7);
            if !(1..run).all(|k| flat(seed + k * step)) {
                continue;
            }
            stack.push(seed);
            seen[seed] = true;
            while let Some(i) = stack.pop() {
                remove_mask[i] = false;
                let (x, y) = (i % sw, i / sw);
                for j in [
                    i - usize::from(x > 0),
                    i + usize::from(x + 1 < sw),
                    i - sw * usize::from(y > 0),
                    i + sw * usize::from(y + 1 < sh),
                ] {
                    if !seen[j] && flat(j) {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
    }
    if !remove_mask.iter().any(|&v| v) {
        return;
    }

    // Reconstruct background ONLY inside `remove_mask` using local harmonic interpolation + plane prior.
    let mut recon = vec![[0.0_f32; 3]; sw * sh];
    let mut safe_sample = vec![true; sw * sh];
    for ly in 0..sh {
        for lx in 0..sw {
            let idx = ly * sw + lx;
            let gx = sx0 + lx;
            let gy = sy0 + ly;
            if remove_mask[idx] {
                recon[idx] = bg_plane.eval(gx as f32, gy as f32);
                safe_sample[idx] = true;
            } else {
                let p = img.get_pixel(gx as u32, gy as u32).0;
                recon[idx] = p.map(|c| c as f32);
                // Prevent protected borders/pipes/adjacent characters from bleeding into restored pixels.
                safe_sample[idx] = !line_protected[idx]
                    && !hard_mask[idx]
                    && !soft_mask[idx]
                    && delta_grid[idx] < ink_thresh * 0.8;
            }
        }
    }

    for _ in 0..16 {
        for ly in 0..sh {
            for lx in 0..sw {
                let idx = ly * sw + lx;
                if !remove_mask[idx] {
                    continue;
                }
                let plane_val = bg_plane.eval((sx0 + lx) as f32, (sy0 + ly) as f32);
                let mut sum = [0.0_f32; 3];
                let mut cnt = 0.0_f32;
                for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = lx as i32 + dx;
                    let ny = ly as i32 + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < sw && (ny as usize) < sh {
                        let nidx = ny as usize * sw + nx as usize;
                        let sample = if safe_sample[nidx] {
                            recon[nidx]
                        } else {
                            plane_val
                        };
                        for c in 0..3 {
                            sum[c] += sample[c];
                        }
                        cnt += 1.0;
                    }
                }
                if cnt > 0.0 {
                    for c in 0..3 {
                        let lap = sum[c] / cnt;
                        recon[idx][c] = (0.85 * lap + 0.15 * plane_val[c]).clamp(0.0, 255.0);
                    }
                }
            }
        }
    }

    for ly in 0..sh {
        for lx in 0..sw {
            let idx = ly * sw + lx;
            if remove_mask[idx] {
                let gx = (sx0 + lx) as u32;
                let gy = (sy0 + ly) as u32;
                let p = recon[idx].map(|v| v.round().clamp(0.0, 255.0) as u8);
                img.put_pixel(gx, gy, Rgb(p));
            }
        }
    }
}

/// Remove colored alarm triangle icons (`[v]` cyan, `[!]` yellow/red/amber) sitting inside bright
/// indicator value pills immediately to the left of a removed numeric reading, preserving outer
/// colored pill borders and neutral gray badges (`[D]`, `[M]`).
fn remove_in_pill_alarm_icons(
    img: &mut RgbImage,
    local_rect: BoxN,
    hard_protected_boxes: &[BoxN],
    soft_unit_boxes: &[BoxN],
) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 16 || h < 16 || !local_rect.valid() {
        return;
    }
    let cx0 = (local_rect.x * w as f32).floor().clamp(0., (w - 1) as f32) as usize;
    let cy0 = (local_rect.y * h as f32).floor().clamp(0., (h - 1) as f32) as usize;
    let cx1 = ((local_rect.x + local_rect.w) * w as f32)
        .ceil()
        .clamp((cx0 + 1) as f32, w as f32) as usize;
    let cy1 = ((local_rect.y + local_rect.h) * h as f32)
        .ceil()
        .clamp((cy0 + 1) as f32, h as f32) as usize;
    let core_h = (cy1 - cy0).max(4);
    let scale = crate::cv::Scale::for_glyph(core_h as f32);
    let tone = crate::cv::Tone::new(img);

    let pad_y = ((core_h as f32) * 0.70)
        .round()
        .clamp(scale.pixels(8.) as f32, scale.pixels(28.) as f32) as usize;
    let search_left = (core_h * 7).clamp(scale.pixels(40.), scale.pixels(240.));
    let sx0 = cx0.saturating_sub(search_left);
    let sy0 = cy0.saturating_sub(pad_y);
    let sy1 = (cy1 + pad_y).min(h);
    if cx0 <= sx0 + 6 || sy1 <= sy0 + 6 {
        return;
    }

    let all_prot: Vec<BoxN> = hard_protected_boxes
        .iter()
        .chain(soft_unit_boxes.iter())
        .copied()
        .collect();
    // Sample interior background strictly from the vertical center band of the already-cleaned
    // numeric slot so outer SCADA canvas / colored top borders never darken `mean_lum`.
    let band_y0 = (cy0 + core_h / 4).min(cy1.saturating_sub(1));
    let band_y1 = (cy1.saturating_sub(core_h / 4)).max(band_y0 + 1);
    let (bg_plane, noise_sigma) =
        estimate_local_bg_plane(img, cx0, band_y0, cx1.min(w), band_y1.min(h), &all_prot);
    let mean_lum = tone.luma(bg_plane.mean.map(|v| v.round().clamp(0., 255.) as u8));
    if mean_lum < tone.surface_min(200) {
        return;
    }
    let thresh = (noise_sigma * 3.5).clamp(24.0, 48.0);
    let mid_gy = (band_y0 + band_y1) / 2;
    let span_x0 = cx0;
    let span_x1 = cx1.min(w).max(span_x0 + 1);
    let req_h = (((span_x1 - span_x0) * 60) / 100).max(3);
    let is_border_row = |gy: usize| -> bool {
        let cnt = (span_x0..span_x1)
            .filter(|&gx| {
                let p = img.get_pixel(gx as u32, gy as u32).0;
                let s = p.iter().copied().max().unwrap_or(0) - p.iter().copied().min().unwrap_or(0);
                color_dist_f(p, bg_plane.eval(gx as f32, gy as f32)) >= thresh * 0.72
                    || s >= 35
                    || tone.luma(p) <= 170
            })
            .count();
        cnt >= req_h
    };

    // Must be bounded top and bottom by horizontal pill walls within pad_y.
    let mut top_wall = None;
    for gy in (sy0..mid_gy).rev() {
        if is_border_row(gy) {
            top_wall = Some(gy);
            break;
        }
    }
    let mut bot_wall = None;
    for gy in (mid_gy + 1)..sy1 {
        if is_border_row(gy) {
            bot_wall = Some(gy);
            break;
        }
    }
    let (Some(tw), Some(bw_wall)) = (top_wall, bot_wall) else {
        return;
    };
    let inner_y0 = tw + 2;
    let inner_y1 = bw_wall.saturating_sub(1);
    if inner_y1 <= inner_y0 + 5 {
        return;
    }

    // Find left pill border wall spanning `[tw..=bw_wall]` height; abort rather than spilling
    // onto outer canvas if no closed left wall is found.
    let full_span = bw_wall - tw + 1;
    let inner_h = inner_y1 - inner_y0;
    let min_wall_px = full_span.saturating_sub(2);
    let mut left_wall: Option<usize> = None;
    let mut canvas_streak = 0usize;
    for gx in (sx0..cx0).rev() {
        let mut full_px = 0usize;
        let mut sat_px = 0usize;
        for gy in tw..=bw_wall {
            let p = img.get_pixel(gx as u32, gy as u32).0;
            let s = p.iter().copied().max().unwrap_or(0) - p.iter().copied().min().unwrap_or(0);
            if (inner_y0..inner_y1).contains(&gy) && s >= 35 {
                sat_px += 1;
            }
            if color_dist_f(p, bg_plane.eval(gx as f32, gy as f32)) >= thresh * 0.72
                || s >= 35
                || tone.luma(p) <= 170
            {
                full_px += 1;
            }
        }
        let out_gx = gx.saturating_sub(3);
        let mut outside_non_bg = 0usize;
        let mut outer_canvas_px = 0usize;
        for gy in inner_y0..inner_y1 {
            let p = img.get_pixel(out_gx as u32, gy as u32).0;
            if color_dist_f(p, bg_plane.eval(out_gx as f32, gy as f32)) >= 12.0 {
                outside_non_bg += 1;
            }
            let s = p.iter().copied().max().unwrap_or(0) - p.iter().copied().min().unwrap_or(0);
            let l = tone.luma(p);
            if s < 22 && color_dist(p, tone.canvas()) <= 12. && (l.abs_diff(mean_lum) >= 14) {
                outer_canvas_px += 1;
            }
        }
        if full_px >= min_wall_px && sat_px <= 1 && (gx <= sx0 + 2 || outside_non_bg * 2 > inner_h)
        {
            left_wall = Some(gx + 1);
            break;
        }
        if outer_canvas_px * 10 >= inner_h * 8 {
            canvas_streak += 1;
            if canvas_streak >= 4 {
                return;
            }
        } else {
            canvas_streak = 0;
        }
    }
    let Some(left_wall) = left_wall else {
        return;
    };
    let ix0 = left_wall + 1;
    let ix1 = cx0.saturating_sub(1);
    if ix1 <= ix0 + 4 {
        return;
    }

    if valve_alarms::erase_compressed_inset(img, [ix0, inner_y0, ix1, inner_y1], &all_prot) {
        return;
    }
    let iw = ix1 - ix0;
    let ih = inner_y1 - inner_y0;
    let mut mask = vec![false; iw * ih];
    let mut sat_flag = vec![false; iw * ih];
    let mut deltas = vec![0.0_f32; iw * ih];
    for ly in 0..ih {
        let gy = inner_y0 + ly;
        for lx in 0..iw {
            let gx = ix0 + lx;
            let nx = (gx as f32 + 0.5) / w as f32;
            let ny = (gy as f32 + 0.5) / h as f32;
            if all_prot.iter().any(|b| b.contains(nx, ny)) {
                continue;
            }
            let p = img.get_pixel(gx as u32, gy as u32).0;
            let d = color_dist_f(p, bg_plane.eval(gx as f32, gy as f32));
            let s = p.iter().copied().max().unwrap_or(0) - p.iter().copied().min().unwrap_or(0);
            deltas[ly * iw + lx] = d;
            mask[ly * iw + lx] = d >= thresh * 0.85;
            sat_flag[ly * iw + lx] = s >= 32;
        }
    }

    struct CompInfo {
        bx0: usize,
        by0: usize,
        bx1: usize,
        by1: usize,
        pts: Vec<(usize, usize)>,
        sat_cnt: usize,
    }
    let mut comps = Vec::<CompInfo>::new();
    let mut vis = vec![false; iw * ih];
    let mut rm = vec![false; iw * ih];
    let mut q = std::collections::VecDeque::new();
    for ly in 0..ih {
        for lx in 0..iw {
            let idx = ly * iw + lx;
            if !mask[idx] || vis[idx] {
                continue;
            }
            vis[idx] = true;
            q.push_back((lx, ly));
            let mut pts = Vec::new();
            let (mut bx0, mut bx1, mut by0, mut by1) = (lx, lx, ly, ly);
            let mut sat_cnt = 0usize;
            while let Some((px, py)) = q.pop_front() {
                let p_idx = py * iw + px;
                pts.push((px, py));
                if sat_flag[p_idx] {
                    sat_cnt += 1;
                }
                bx0 = bx0.min(px);
                bx1 = bx1.max(px);
                by0 = by0.min(py);
                by1 = by1.max(py);
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = px as i32 + dx;
                        let ny = py as i32 + dy;
                        if nx >= 0 && ny >= 0 && (nx as usize) < iw && (ny as usize) < ih {
                            let nidx = ny as usize * iw + nx as usize;
                            if mask[nidx] && !vis[nidx] {
                                vis[nidx] = true;
                                q.push_back((nx as usize, ny as usize));
                            }
                        }
                    }
                }
            }
            comps.push(CompInfo {
                bx0,
                by0,
                bx1,
                by1,
                pts,
                sat_cnt,
            });
        }
    }

    let mut chosen_boxes = Vec::new();
    for c in &comps {
        let cw = c.bx1 - c.bx0 + 1;
        let ch = c.by1 - c.by0 + 1;
        if (5..=(ih * 2 + 2)).contains(&cw)
            && (5..=ih).contains(&ch)
            && c.sat_cnt >= 3
            && c.sat_cnt * 100 >= c.pts.len() * 12
        {
            chosen_boxes.push((c.bx0, c.by0, c.bx1, c.by1));
            for &(px, py) in &c.pts {
                rm[py * iw + px] = true;
            }
        }
    }
    // Absorb detached dark outline fragments immediately surrounding a selected alarm triangle.
    for c in &comps {
        let near_chosen = chosen_boxes.iter().any(|&(ax0, ay0, ax1, ay1)| {
            c.bx0 <= ax1 + 5 && c.bx1 + 5 >= ax0 && c.by0 <= ay1 + 5 && c.by1 + 5 >= ay0
        });
        if near_chosen && (c.by1 - c.by0 + 1) <= ih && (c.bx1 - c.bx0 + 1) <= ih * 2 {
            for &(px, py) in &c.pts {
                rm[py * iw + px] = true;
            }
        }
    }

    if !rm.iter().any(|&v| v) {
        return;
    }
    let aa_t = (thresh * 0.38).clamp(8.0, 20.0);
    let base_rm = rm.clone();
    for ly in 0..ih {
        for lx in 0..iw {
            if !base_rm[ly * iw + lx] {
                continue;
            }
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let nx = lx as i32 + dx;
                    let ny = ly as i32 + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < iw && (ny as usize) < ih {
                        let nidx = ny as usize * iw + nx as usize;
                        if deltas[nidx] >= aa_t {
                            rm[nidx] = true;
                        }
                    }
                }
            }
        }
    }
    let mut background_samples = Vec::new();
    for gy in inner_y0..inner_y1 {
        for gx in ix0..cx1.min(w) {
            let p = img.get_pixel(gx as u32, gy as u32).0;
            if px_sat(p) <= 8 && (200..=245).contains(&tone.luma(p)) {
                background_samples.push(p);
            }
        }
    }
    let median = median_rgb_of(&background_samples, [221; 3]);
    let flat_background = background_samples.len() >= 16
        && background_samples
            .iter()
            .filter(|p| color_dist(**p, median) <= 6.)
            .count()
            * 100
            >= background_samples.len() * 80;
    for ly in 0..ih {
        let gy = (inner_y0 + ly) as u32;
        for lx in 0..iw {
            if rm[ly * iw + lx] {
                let gx = (ix0 + lx) as u32;
                let bg_rgb = if flat_background {
                    median
                } else {
                    bg_plane.eval_u8(gx, gy)
                };
                img.put_pixel(gx, gy, Rgb(bg_rgb));
            }
        }
    }
}

fn px_protected(
    gx: usize,
    gy: usize,
    w: usize,
    h: usize,
    hard_protected: &[BoxN],
    soft_units: &[BoxN],
) -> bool {
    let nx = (gx as f32 + 0.5) / w as f32;
    let ny = (gy as f32 + 0.5) / h as f32;
    if hard_protected.iter().any(|b| b.contains(nx, ny)) {
        return true;
    }
    let dx = 1.0 / w as f32;
    let dy = 1.0 / h as f32;
    soft_units
        .iter()
        .any(|b| nx >= b.x - dx && nx <= b.x + b.w + dx && ny >= b.y - dy && ny <= b.y + b.h + dy)
}

pub(crate) fn px_sat(p: [u8; 3]) -> u8 {
    p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2])
}

pub(crate) fn median_rgb_of(samples: &[[u8; 3]], fallback: [u8; 3]) -> [u8; 3] {
    if samples.is_empty() {
        return fallback;
    }
    let mut c0: Vec<u8> = samples.iter().map(|p| p[0]).collect();
    let mut c1: Vec<u8> = samples.iter().map(|p| p[1]).collect();
    let mut c2: Vec<u8> = samples.iter().map(|p| p[2]).collect();
    c0.sort_unstable();
    c1.sort_unstable();
    c2.sort_unstable();
    [c0[c0.len() / 2], c1[c1.len() / 2], c2[c2.len() / 2]]
}

/// Split `"28 DegC"` or `"-0.00 Bar"` into separate number and unit boxes ONLY when
/// image ink-column projection geometrically proves a clean background valley between them.
pub fn split_number_unit_by_ink_projection(
    img: &RgbImage,
    rect: BoxN,
    num_chars: usize,
    unit_chars: usize,
) -> Option<(BoxN, BoxN)> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 8 || h < 8 || !rect.valid() || num_chars == 0 || unit_chars == 0 {
        return None;
    }
    let x0 = (rect.x * w as f32).floor().clamp(0., (w - 1) as f32) as usize;
    let y0 = (rect.y * h as f32).floor().clamp(0., (h - 1) as f32) as usize;
    let x1 = ((rect.x + rect.w) * w as f32)
        .ceil()
        .clamp((x0 + 1) as f32, w as f32) as usize;
    let y1 = ((rect.y + rect.h) * h as f32)
        .ceil()
        .clamp((y0 + 1) as f32, h as f32) as usize;
    let bw = x1 - x0;
    let bh = y1 - y0;
    if bw < 6 || bh < 4 {
        return None;
    }

    // Identify background from flat interior columns (avoiding outer canvas and top/bottom frame borders)
    // and falling back to center-band per-channel median when no flat gap columns exist.
    let y_chk0 = if bh >= 24 { (bh / 5).clamp(2, 8) } else { 1 }.min(bh.saturating_sub(1));
    let y_chk1 = bh.saturating_sub(y_chk0).max(y_chk0 + 1);
    let cy_lo = bh / 4;
    let cy_hi = ((bh * 3) / 4).max(cy_lo + 1).min(bh);
    let mut flat_ch = [Vec::new(), Vec::new(), Vec::new()];
    let mut center_ch = [Vec::new(), Vec::new(), Vec::new()];
    let collect_flat = bh < 24;
    for dx in 0..bw {
        let mut min_c = [255u8; 3];
        let mut max_c = [0u8; 3];
        for dy in y_chk0..y_chk1 {
            let p = img.get_pixel((x0 + dx) as u32, (y0 + dy) as u32).0;
            for c in 0..3 {
                min_c[c] = min_c[c].min(p[c]);
                max_c[c] = max_c[c].max(p[c]);
                if dy >= cy_lo && dy < cy_hi {
                    center_ch[c].push(p[c]);
                }
            }
        }
        if collect_flat {
            let max_range = (0..3).map(|c| max_c[c] - min_c[c]).max().unwrap_or(0);
            if max_range <= 18 {
                for dy in cy_lo..cy_hi {
                    let p = img.get_pixel((x0 + dx) as u32, (y0 + dy) as u32).0;
                    for c in 0..3 {
                        flat_ch[c].push(p[c]);
                    }
                }
            }
        }
    }
    let min_flat = ((cy_hi - cy_lo) * 2).max(4);
    let use_flat = collect_flat && flat_ch[0].len() >= min_flat;
    let mut center_bg = [220.0_f32; 3];
    for c in 0..3 {
        let samples = if use_flat {
            &mut flat_ch[c]
        } else {
            &mut center_ch[c]
        };
        if !samples.is_empty() {
            samples.sort_unstable();
            center_bg[c] = samples[samples.len() / 2] as f32;
        }
    }

    // A tightly cropped percentage can contain more ink than background.
    // Its median then falls on an antialiased glyph instead of the canvas.
    // Prefer the surrounding surface only when that color is also present
    // inside the reading; an opposite-polarity faceplate must keep its fill.
    let tone = crate::cv::Tone::for_region(img, rect);
    let surface = tone.canvas();
    let center_luma = luma(center_bg.map(|v| v.round() as u8));
    let surface_luma = luma(surface);
    let ink_biased = if surface_luma >= 96 {
        center_luma.saturating_add(16) < surface_luma
    } else {
        center_luma > surface_luma.saturating_add(16)
    };
    if ink_biased {
        let mut support = 0;
        for dy in cy_lo..cy_hi {
            for dx in 0..bw {
                let p = img.get_pixel((x0 + dx) as u32, (y0 + dy) as u32).0;
                support += usize::from(color_dist(p, surface) <= 12.);
            }
        }
        if support >= 8 && support * 100 >= (cy_hi - cy_lo) * bw * 12 {
            center_bg = surface.map(f32::from);
        }
    }

    let mut deltas = vec![0.0_f32; bw * bh];
    let mut max_center_delta = 0.0_f32;
    for dy in 0..bh {
        let gy = y0 + dy;
        for dx in 0..bw {
            let gx = x0 + dx;
            let p = img.get_pixel(gx as u32, gy as u32).0;
            let d = color_dist_f(p, center_bg);
            deltas[dy * bw + dx] = d;
            if dy >= cy_lo && dy < cy_hi {
                max_center_delta = max_center_delta.max(d);
            }
        }
    }
    let core_thresh = (max_center_delta * 0.35).clamp(24.0, 64.0);

    // Try standard ink threshold first, then stricter threshold to break 1-px AA glyph bridges.
    let find_split_for_thresh = |ink_t: f32| -> Option<(usize, usize, usize, usize, bool)> {
        let mut raw_border = vec![false; bh];
        let mut border_row = vec![false; bh];
        for dy in 0..bh {
            let mut best_run = 0usize;
            let mut cur_run = 0usize;
            let mut gap = 0usize;
            let mut active_cols = 0usize;
            for dx in 0..bw {
                if deltas[dy * bw + dx] >= ink_t * 0.68 {
                    active_cols += 1;
                    cur_run += 1 + gap;
                    gap = 0;
                    best_run = best_run.max(cur_run);
                } else if cur_run > 0 && gap == 0 {
                    gap = 1;
                } else {
                    cur_run = 0;
                    gap = 0;
                }
            }
            if (dy < 2 || dy >= bh.saturating_sub(2)) && active_cols * 100 >= bw * 82 {
                border_row[dy] = true;
            }
            if best_run * 100 >= bw * 75 {
                raw_border[dy] = true;
            }
        }
        let mut dy = 0usize;
        while dy < bh {
            if !raw_border[dy] {
                dy += 1;
                continue;
            }
            let start = dy;
            while dy < bh && raw_border[dy] {
                dy += 1;
            }
            if (dy - start <= 5)
                || (start <= bh / 4 && dy <= (bh * 2) / 5)
                || (dy >= bh.saturating_sub(bh / 4) && start >= (bh * 3) / 5)
            {
                for r in &mut border_row[start..dy] {
                    *r = true;
                }
            }
        }

        let non_border_h = border_row.iter().filter(|&&b| !b).count().max(1);
        let mut first_ink_row: Option<usize> = None;
        let mut last_ink_row: Option<usize> = None;
        let mut col_ink = vec![0usize; bw];
        for (dx, slot) in col_ink.iter_mut().enumerate() {
            for dy in 0..bh {
                if !border_row[dy] && deltas[dy * bw + dx] >= ink_t {
                    *slot += 1;
                    first_ink_row = Some(first_ink_row.map_or(dy, |v| v.min(dy)));
                    last_ink_row = Some(last_ink_row.map_or(dy, |v| v.max(dy)));
                }
            }
        }
        // Subtract uniform residual horizontal border baseline when >= 15% of columns sit at min_ink.
        let min_ink = col_ink.iter().copied().min().unwrap_or(0);
        if min_ink > 0 && min_ink <= (bh / 4).max(4) {
            let floor_cols = col_ink.iter().filter(|&&c| c <= min_ink + 1).count();
            if floor_cols * 100 >= bw * 15 {
                for slot in &mut col_ink {
                    *slot = slot.saturating_sub(min_ink);
                }
            }
        }
        let ink_h = match (first_ink_row, last_ink_row) {
            (Some(r0), Some(r1)) if r1 >= r0 => r1 - r0 + 1,
            _ => bh,
        };

        let mut clusters: Vec<(usize, usize)> = Vec::new();
        let mut in_run = false;
        let mut run_start = 0usize;
        for (dx, &cnt) in col_ink.iter().enumerate() {
            if cnt > 0 && !in_run {
                in_run = true;
                run_start = dx;
            } else if cnt == 0 && in_run {
                in_run = false;
                clusters.push((run_start, dx));
            }
        }
        if in_run {
            clusters.push((run_start, bw));
        }

        // Drop clipped left/right pill walls (`<= 5px` wide spanning `>= 85%` of non-border height).
        let is_edge_wall = |c: (usize, usize)| -> bool {
            let cw = c.1 - c.0;
            let peak = col_ink[c.0..c.1].iter().copied().max().unwrap_or(0);
            cw <= 5 && peak * 100 >= non_border_h * 85
        };
        if clusters.len() >= 2
            && clusters
                .first()
                .is_some_and(|c| c.0 == 0 && is_edge_wall(*c))
        {
            clusters.remove(0);
        }
        if clusters.len() >= 2
            && clusters
                .last()
                .is_some_and(|c| c.1 == bw && is_edge_wall(*c))
        {
            clusters.pop();
        }

        // Truncate leading detached icon/badge (`[v]`, `[D]`) and trailing detached mode badges (`[M]`, `[L]`).
        let cluster_has_sat = |c: (usize, usize)| -> bool {
            for (dy, &is_b) in border_row.iter().enumerate().take(cy_hi).skip(cy_lo) {
                if is_b {
                    continue;
                }
                let gy = y0 + dy;
                for dx in c.0..c.1 {
                    let p = img.get_pixel((x0 + dx) as u32, gy as u32).0;
                    let s =
                        p.iter().copied().max().unwrap_or(0) - p.iter().copied().min().unwrap_or(0);
                    if s >= 35 {
                        return true;
                    }
                }
            }
            false
        };
        let cluster_min_lum = |c: (usize, usize)| -> u8 {
            let mut min_l = 255u8;
            for (dy, &is_b) in border_row.iter().enumerate().take(cy_hi).skip(cy_lo) {
                if is_b {
                    continue;
                }
                let gy = y0 + dy;
                for dx in c.0..c.1 {
                    let p = img.get_pixel((x0 + dx) as u32, gy as u32).0;
                    min_l = min_l.min(luma(p));
                }
            }
            min_l
        };

        let chasm_min = ((ink_h as f32) * 0.65).ceil().clamp(14.0, 22.0) as usize;
        while clusters.len() >= 3 {
            let mut all_gw: Vec<usize> = clusters
                .windows(2)
                .map(|p| p[1].0.saturating_sub(p[0].1))
                .collect();
            all_gw.sort_unstable();
            let p25 = all_gw[all_gw.len() / 4].max(1);
            let lead_gw = clusters[1].0.saturating_sub(clusters[0].1);
            let drop_sat_sliver =
                clusters[0].0 <= 2 && lead_gw >= 12 && cluster_has_sat(clusters[0]);
            let excess_prefix = clusters.len() > num_chars + unit_chars
                && lead_gw >= (chasm_min * 2 / 3).max(10)
                && lead_gw >= p25 * 4;
            if drop_sat_sliver || excess_prefix {
                clusters.remove(0);
            } else {
                break;
            }
        }
        if clusters.len() >= 3 {
            let mut all_gw: Vec<usize> = clusters
                .windows(2)
                .map(|p| p[1].0.saturating_sub(p[0].1))
                .collect();
            all_gw.sort_unstable();
            let p25 = all_gw[all_gw.len() / 4].max(1);
            for k in 1..clusters.len() - 1 {
                let gw = clusters[k + 1].0.saturating_sub(clusters[k].1);
                let is_big_chasm = gw >= chasm_min && gw >= p25 * 4;
                let is_excess_badge = clusters.len() > num_chars + unit_chars
                    && k >= (num_chars + unit_chars).saturating_sub(2)
                    && gw >= 9
                    && gw >= p25 * 4;
                let prev_min_lum = clusters[..=k]
                    .iter()
                    .map(|&c| cluster_min_lum(c))
                    .min()
                    .unwrap_or(255);
                let tail_min_lum = clusters[k + 1..]
                    .iter()
                    .map(|&c| cluster_min_lum(c))
                    .min()
                    .unwrap_or(255);
                let is_faint_badge = gw >= 12 && tail_min_lum >= 95 && prev_min_lum <= 65;
                // A wide number/unit space is part of the reading, even when
                // there is also a trailing mode badge. Only prune a tail once
                // the recognized numeric and unit glyphs have been retained.
                let reading_retained = k + 1 >= num_chars + unit_chars;
                if reading_retained
                    && ((is_big_chasm && clusters.len() > num_chars + unit_chars)
                        || is_excess_badge
                        || is_faint_badge)
                {
                    clusters.truncate(k + 1);
                    break;
                }
            }
        }
        if clusters.is_empty() {
            return None;
        }

        let first_col = clusters.first()?.0;
        let last_col = clusters.last()?.1;
        let ink_span = last_col.saturating_sub(first_col).max(1) as f32;
        let approx_frac = num_chars as f32 / (num_chars + unit_chars) as f32;

        let mut best_gap_opt: Option<(usize, usize, usize)> = None;
        if clusters.len() >= 2 {
            let mut gaps: Vec<(usize, usize, usize)> = Vec::new();
            for pair in clusters.windows(2) {
                let g0 = pair[0].1;
                let g1 = pair[1].0;
                if g1 > g0 {
                    gaps.push((g0, g1, g1 - g0));
                }
            }
            if !gaps.is_empty() {
                let mut widths: Vec<usize> = gaps.iter().map(|g| g.2).collect();
                widths.sort_unstable();
                let median_gap = widths[(widths.len() - 1) / 2];
                let max_gap = widths.last().copied().unwrap_or(0);
                let mut bal_widths: Vec<usize> = gaps
                    .iter()
                    .filter(|&&(g0, g1, _)| {
                        let mid = (g0 + g1) as f32 * 0.5;
                        let frac = (mid - first_col as f32) / ink_span;
                        g0 > first_col
                            && g1 < last_col
                            && (0.06..=0.92).contains(&frac)
                            && (frac - approx_frac).abs() <= 0.30
                    })
                    .map(|g| g.2)
                    .collect();
                bal_widths.sort_unstable();
                let bal_med = if bal_widths.is_empty() {
                    median_gap
                } else {
                    bal_widths[(bal_widths.len() - 1) / 2]
                };
                let bal_max = bal_widths.last().copied().unwrap_or(max_gap);

                // Exact projected glyph counts identify the numeric/unit
                // boundary more strongly than a wide inter-digit space.
                let exact_gap = (clusters.len() == num_chars + unit_chars
                    && num_chars <= gaps.len())
                .then(|| gaps[num_chars - 1]);
                best_gap_opt = exact_gap.or_else(|| {
                    gaps.iter()
                        .filter(|&&(g0, g1, gw)| {
                            let mid = (g0 + g1) as f32 * 0.5;
                            let frac = (mid - first_col as f32) / ink_span;
                            let left_ok = g0 > first_col;
                            let right_ok = g1 < last_col;
                            let balanced =
                                (0.06..=0.92).contains(&frac) && (frac - approx_frac).abs() <= 0.30;
                            let wide_space = gw
                                >= (bal_med + 2).max(((bal_med as f32) * 1.45).ceil() as usize)
                                || clusters.len() == 2
                                || (gw == bal_max
                                    && gw >= 2
                                    && gw > bal_med
                                    && (frac - approx_frac).abs() <= 0.28)
                                || (gw >= bal_med.max(3) && (frac - approx_frac).abs() <= 0.12);
                            left_ok && right_ok && balanced && wide_space
                        })
                        .max_by(|a, b| {
                            let fa = (((a.0 + a.1) as f32 * 0.5) - first_col as f32) / ink_span;
                            let fb = (((b.0 + b.1) as f32 * 0.5) - first_col as f32) / ink_span;
                            a.2.cmp(&b.2).then_with(|| {
                                (fb - approx_frac)
                                    .abs()
                                    .total_cmp(&(fa - approx_frac).abs())
                            })
                        })
                        .copied()
                });
            }
        }

        // Generalized saddle-column valley fallback for touching glyphs (any unit length >= 1).
        if best_gap_opt.is_none() && bw >= 10 {
            let span_u = last_col.saturating_sub(first_col);
            let est = first_col + ((span_u as f32) * approx_frac).round() as usize;
            let rad = (span_u / 4).max(3);
            let s0 = est.saturating_sub(rad).max(first_col + 2);
            let s1 = (est + rad + 1).min(last_col.saturating_sub(2));
            if s1 > s0 {
                if let Some((min_dx, min_cnt)) =
                    (s0..s1)
                        .map(|dx| (dx, col_ink[dx]))
                        .min_by(|&(dx1, c1), &(dx2, c2)| {
                            c1.cmp(&c2)
                                .then_with(|| dx1.abs_diff(est).cmp(&dx2.abs_diff(est)))
                        })
                {
                    let left_max = col_ink[first_col..min_dx]
                        .iter()
                        .copied()
                        .max()
                        .unwrap_or(0);
                    let right_max = col_ink[(min_dx + 1)..last_col]
                        .iter()
                        .copied()
                        .max()
                        .unwrap_or(0);
                    let max_saddle = if unit_chars == 1 {
                        (ink_h / 3).max(3)
                    } else {
                        (ink_h / 4).max(2)
                    };
                    if min_cnt <= max_saddle && min_cnt * 2 < left_max.min(right_max) {
                        best_gap_opt = Some((min_dx, min_dx + 1, 1));
                    }
                }
            }
        }

        best_gap_opt.map(|best_gap| {
            (
                first_col,
                best_gap.0,
                best_gap.1,
                last_col,
                clusters.len() == num_chars + unit_chars,
            )
        })
    };

    let strict_thresh = (core_thresh * 1.38).clamp(55.0, 96.0);
    let primary = find_split_for_thresh(core_thresh);
    let resolved = if primary.is_some_and(|result| result.4) {
        primary
    } else {
        let strict = (strict_thresh > core_thresh + 1.0)
            .then(|| find_split_for_thresh(strict_thresh))
            .flatten();
        if strict.is_some_and(|result| result.4) {
            strict
        } else {
            // A faint bridge within an engineering unit can hide one glyph.
            // Do not let a wide decimal-digit gap move the final digit into
            // the unit. A stronger pass may win only with exact glyph counts.
            let stronger_thresh = (core_thresh * 1.65).clamp(72., 120.);
            let stronger = (stronger_thresh > strict_thresh + 1.)
                .then(|| find_split_for_thresh(stronger_thresh))
                .flatten();
            if stronger.is_some_and(|result| result.4) {
                stronger
            } else {
                primary.or(strict)
            }
        }
    };
    let (first_col, gap_left, gap_right, last_col, _) = resolved?;

    let (box_y, box_h) = (rect.y, rect.h);
    let num_x0 = (x0 + first_col) as f32 / w as f32;
    let num_x1 = (x0 + gap_left) as f32 / w as f32;
    let unit_x0 = (x0 + gap_right) as f32 / w as f32;
    let unit_x1 = (x0 + last_col) as f32 / w as f32;

    let num_box = BoxN {
        x: num_x0,
        y: box_y,
        w: (num_x1 - num_x0).max(0.0005),
        h: box_h,
    };
    let unit_box = BoxN {
        x: unit_x0,
        y: box_y,
        w: (unit_x1 - unit_x0).max(0.0005),
        h: box_h,
    };
    if num_box.valid() && unit_box.valid() && num_box.x + num_box.w <= unit_box.x {
        Some((num_box, unit_box))
    } else {
        None
    }
}

/// Splits a merged detection like `"10.00MSUO"` where the numeric prefix has dark ink and the
/// SCADA mode badge (`MSUO`/`MOS`) is rendered in faint gray inside a light pill box.
pub fn find_dark_prefix_before_faint_suffix(img: &RgbImage, rect: BoxN) -> Option<(BoxN, BoxN)> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 10 || h < 10 || !rect.valid() {
        return None;
    }
    let x0 = (rect.x * w as f32).floor().clamp(0., (w - 1) as f32) as usize;
    let y0 = (rect.y * h as f32).floor().clamp(0., (h - 1) as f32) as usize;
    let x1 = ((rect.x + rect.w) * w as f32)
        .ceil()
        .clamp((x0 + 1) as f32, w as f32) as usize;
    let y1 = ((rect.y + rect.h) * h as f32)
        .ceil()
        .clamp((y0 + 1) as f32, h as f32) as usize;
    let bw = x1 - x0;
    let bh = y1 - y0;
    if bw < 14 || bh < 5 {
        return None;
    }
    let cy_lo = (bh / 5).min(bh.saturating_sub(1));
    let cy_hi = (bh - bh / 5).max(cy_lo + 1).min(bh);
    let mut first_dark: Option<usize> = None;
    let mut last_dark: Option<usize> = None;
    let mut left_min_lum = 255u8;
    for dx in 0..bw {
        let gx = x0 + dx;
        let mut dark_in_col = false;
        for dy in cy_lo..cy_hi {
            let gy = y0 + dy;
            let l = luma(img.get_pixel(gx as u32, gy as u32).0);
            if l <= 88 {
                dark_in_col = true;
                left_min_lum = left_min_lum.min(l);
            }
        }
        if dark_in_col {
            if first_dark.is_none() {
                first_dark = Some(dx);
            }
            last_dark = Some(dx);
        }
    }
    let (d0, d1) = (first_dark?, last_dark?);
    if left_min_lum > 75 || d1.saturating_sub(d0) + 1 < (bw / 6).max(5) || d1 + 6 >= bw {
        return None;
    }
    let right_start = d1 + 2;
    let mut right_min_lum = 255u8;
    let mut right_faint_cols = 0usize;
    for dx in right_start..bw {
        let gx = x0 + dx;
        let mut col_faint = false;
        for dy in cy_lo..cy_hi {
            let gy = y0 + dy;
            let l = luma(img.get_pixel(gx as u32, gy as u32).0);
            right_min_lum = right_min_lum.min(l);
            if l <= 176 {
                col_faint = true;
            }
        }
        if col_faint {
            right_faint_cols += 1;
        }
    }
    if right_min_lum < 100
        || right_min_lum < left_min_lum.saturating_add(30)
        || right_faint_cols < 4
    {
        return None;
    }
    let num_x0 = (x0 + d0) as f32 / w as f32;
    let num_x1 = (x0 + d1 + 1) as f32 / w as f32;
    let badge_x0 = (x0 + right_start) as f32 / w as f32;
    let badge_x1 = x1 as f32 / w as f32;
    let num_box = BoxN {
        x: num_x0,
        y: rect.y,
        w: (num_x1 - num_x0).max(0.0005),
        h: rect.h,
    };
    let badge_box = BoxN {
        x: badge_x0,
        y: rect.y,
        w: (badge_x1 - badge_x0).max(0.0005),
        h: rect.h,
    };
    if num_box.valid() && badge_box.valid() && num_box.x + num_box.w <= badge_box.x {
        Some((num_box, badge_box))
    } else {
        None
    }
}
pub(crate) fn denoise_edges_with_strength(img: &RgbImage, strength: u8) -> RgbImage {
    if strength == 0 || img.width() == 0 || img.height() == 0 {
        return img.clone();
    }
    use imageproc::filter::bilateral::{bilateral_filter, GaussianEuclideanColorDistance};
    let factor = strength.min(100) as f32 / 100.0;
    let sigma_spatial = 0.8 + factor * 0.8;
    let sigma_color = 6.0 + factor * 14.0;
    bilateral_filter(
        img,
        1,
        sigma_spatial,
        GaussianEuclideanColorDistance::new(sigma_color),
    )
}

pub fn rotate(img: &RgbImage, degrees: f32, bg: [u8; 3]) -> RgbImage {
    use imageproc::geometric_transformations::{
        rotate_about_center_no_crop, Border, Interpolation,
    };
    if degrees.abs() < 0.001 || img.width() == 0 || img.height() == 0 {
        return img.clone();
    }
    rotate_about_center_no_crop(
        img,
        degrees.to_radians(),
        Interpolation::Bicubic,
        Border::Constant(Rgb(bg)),
    )
}

pub(crate) fn luma(pixel: [u8; 3]) -> u8 {
    ((54 * pixel[0] as u32 + 183 * pixel[1] as u32 + 19 * pixel[2] as u32 + 128) >> 8) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inverted_plate_does_not_spill_into_surrounding_gray_canvas() {
        let mut source = RgbImage::from_pixel(150, 70, Rgb([192; 3]));
        for y in 25..45 {
            for x in 40..110 {
                source.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        for y in 28..42 {
            for x in 50..58 {
                if !(52..56).contains(&x) || !(30..40).contains(&y) {
                    source.put_pixel(x, y, Rgb([225; 3]));
                }
            }
        }
        let target = BoxN {
            x: 36. / 150.,
            y: 24. / 70.,
            w: 32. / 150.,
            h: 22. / 70.,
        };
        remove_ink_with_protection(&mut source, target, &[], &[], &[]);
        for (x, y, p) in source.enumerate_pixels() {
            if !(40..110).contains(&x) || !(25..45).contains(&y) {
                assert_eq!(p.0, [192; 3], "outside at ({x},{y})");
            }
        }
        assert!(source.get_pixel(51, 32)[0] < 90);
    }

    #[test]
    fn numeric_cleanup_retains_units_and_background_across_silver_isa_and_dark_sources() {
        for (background, ink) in [
            ([192; 3], [20; 3]),
            ([217; 3], [20; 3]),
            ([30; 3], [220; 3]),
        ] {
            let mut source = RgbImage::from_pixel(320, 180, Rgb(background));
            for (offset, rows) in [(0, [7u8, 1, 7, 4, 7]), (10, [7u8, 5, 7, 5, 7])] {
                for (y, row) in rows.into_iter().enumerate() {
                    for x in 0..3 {
                        if row & (1 << x) != 0 {
                            for yy in 0..2 {
                                for xx in 0..2 {
                                    source.put_pixel(
                                        64 + offset + x * 2 + xx,
                                        60 + y as u32 * 2 + yy,
                                        Rgb(ink),
                                    );
                                }
                            }
                        }
                    }
                }
            }
            for y in 60..70 {
                source.put_pixel(104, y, Rgb(ink));
            }
            let rect = BoxN {
                x: 63. / 320.,
                y: 59. / 180.,
                w: 18. / 320.,
                h: 12. / 180.,
            };
            let mut page = Page::new(0, "Theme".into(), Source::Image("theme.png".into()));
            page.regions = vec![
                Region {
                    manual: true,
                    remove: true,
                    numeric_only: true,
                    number_bbox: Some(rect),
                    confidence: Some(1.),
                    independently_confirmed: true,
                    uid: crate::model::new_region_id(),
                    removal_requested: false,
                    review_choice: None,
                    text: "28".into(),
                    kind: Kind::Value,
                    rect,
                },
                Region {
                    manual: false,
                    remove: false,
                    numeric_only: false,
                    number_bbox: None,
                    confidence: Some(1.),
                    independently_confirmed: false,
                    uid: crate::model::new_region_id(),
                    removal_requested: false,
                    review_choice: None,
                    text: "°C".into(),
                    kind: Kind::Unit,
                    rect: BoxN {
                        x: 100. / 320.,
                        y: 58. / 180.,
                        w: 10. / 320.,
                        h: 14. / 180.,
                    },
                },
            ];
            let settings = Settings {
                trim_system_chrome: false,
                remove_dynamic_status: false,
                remove_colored_borders: false,
                clean_experion_controls: false,
                deskew: false,
                ..heuristic_settings()
            };
            let output = clean(&DynamicImage::ImageRgb8(source), &page, &settings);
            assert_eq!(output.get_pixel(65, 61).0, background);
            assert_eq!(output.get_pixel(104, 65).0, ink);
            assert_eq!(output.get_pixel(150, 90).0, background);
        }
    }
    fn heuristic_settings() -> Settings {
        Settings {
            ..Settings::default()
        }
    }

    #[test]
    fn canvas_percent_cleanup_does_not_jump_past_the_real_unit_into_a_valve() {
        let img = RgbImage::from_pixel(800, 600, Rgb([192; 3]));
        let mut page = Page::new(0, "valve".into(), Source::Image("fixture".into()));
        for (kind, text, x, y, w, h) in [
            (Kind::Tag, "TV-2200-09", 0.17785, 0.45718, 0.03125, 0.01194),
            (Kind::Value, "40", 0.16129, 0.47707, 0.00625, 0.01370),
            (Kind::Unit, "%", 0.16785, 0.47707, 0.00750, 0.01370),
            (Kind::Unit, "%", 0.18223, 0.47221, 0.00875, 0.02387),
        ] {
            page.regions.push(Region {
                manual: false,
                remove: kind == Kind::Value,
                numeric_only: kind == Kind::Value,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: true,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                kind,
                text: text.into(),
                rect: BoxN { x, y, w, h },
            });
        }
        assert!(is_canvas_valve_percent_unit(&page.regions[2], &page, &img));
        assert!(!is_canvas_valve_percent_unit(&page.regions[3], &page, &img));
        let settings = Settings {
            remove_units: true,
            ..heuristic_settings()
        };
        assert!(region_is_removable(&page.regions[2], &page, &settings));
        assert!(!region_is_removable(&page.regions[3], &page, &settings));
        let mut oversized = page.regions[3].clone();
        oversized.rect.x = 0.20;
        oversized.rect.h = 0.04;
        assert!(suspect_duplicate_unit(&oversized, &page));
    }
    #[test]
    fn oversized_numeric_box_does_not_paint_over_indicator_or_canvas() {
        let mut img = RgbImage::from_pixel(400, 160, Rgb([192, 192, 192]));
        for y in 70..96 {
            for x in 100..240 {
                img.put_pixel(x, y, Rgb([220, 220, 220]));
            }
        }
        for x in 100..240 {
            img.put_pixel(x, 70, Rgb([127, 127, 127]));
            img.put_pixel(x, 95, Rgb([127, 127, 127]));
        }
        for y in 75..90 {
            for x in 145..157 {
                if !(148..154).contains(&x) || !(78..87).contains(&y) {
                    img.put_pixel(x, y, Rgb([24, 24, 24]));
                }
            }
        }
        let rect = BoxN {
            x: 140. / 400.,
            y: 60. / 160.,
            w: 30. / 400.,
            h: 45. / 160.,
        };
        remove_ink_with_protection(&mut img, rect, &[], &[], &[]);
        assert_eq!(
            img.get_pixel(150, 64).0,
            [192, 192, 192],
            "Outer canvas became a bright patch"
        );
        assert_eq!(
            img.get_pixel(150, 70).0,
            [127, 127, 127],
            "Indicator frame was erased"
        );
        assert_eq!(
            img.get_pixel(146, 82).0,
            [220, 220, 220],
            "Numeric ink was not removed"
        );
    }
    #[test]
    fn aligned_heading_and_number_do_not_leave_false_vertical_pipe_strokes() {
        let mut img = RgbImage::from_pixel(400, 160, Rgb([217, 217, 217]));
        // Heading stem, then a one-pixel blank row, then a numeric zero on the same columns.
        for y in 40..69 {
            for x in 110..113 {
                img.put_pixel(x, y, Rgb([24, 24, 24]));
            }
        }
        for y in 70..90 {
            for x in 110..123 {
                if !(113..120).contains(&x) || !(73..87).contains(&y) {
                    img.put_pixel(x, y, Rgb([24, 24, 24]));
                }
            }
        }
        let number = BoxN {
            x: 0.25,
            y: 70. / 160.,
            w: 0.15,
            h: 20. / 160.,
        };
        let heading = BoxN {
            x: 0.25,
            y: 40. / 160.,
            w: 0.15,
            h: 29. / 160.,
        };
        remove_ink_with_protection(&mut img, number, &[heading], &[], &[]);
        for y in 70..90 {
            for x in 110..123 {
                assert_eq!(
                    img.get_pixel(x, y).0,
                    [217, 217, 217],
                    "Digit residue at {x},{y}"
                );
            }
        }
        assert_eq!(img.get_pixel(111, 50).0, [24, 24, 24]);
    }
    use crate::model::{Region, Source};
    #[test]
    fn background_transfer_preserves_faint_gray_lines() {
        let mut image = RgbImage::from_pixel(50, 50, Rgb([217; 3]));
        for x in 5..45 {
            image.put_pixel(x, 25, Rgb([195; 3]));
        }
        let page = Page::new(0, "line".into(), Source::Image("fixture".into()));
        let settings = Settings {
            sharpness: false,
            ..heuristic_settings()
        };
        let output = clean(&DynamicImage::ImageRgb8(image.clone()), &page, &settings);
        assert_eq!(output.get_pixel(20, 25).0, [195; 3]);
        assert_eq!(output.get_pixel(20, 20).0, [217; 3]);
        let dark = clean(
            &DynamicImage::ImageRgb8(image),
            &page,
            &Settings {
                background: Some([30; 3]),
                ..settings
            },
        );
        assert!(dark.get_pixel(20, 25)[0] > 40);
        assert_eq!(dark.get_pixel(20, 20).0, [30; 3]);
    }
    #[test]
    fn bilateral_preserves_single_pixel_pipes_and_reduces_flat_noise() {
        let mut image = RgbImage::from_fn(41, 41, |x, y| {
            Rgb([if (x + y) % 2 == 0 { 210 } else { 220 }; 3])
        });
        for y in 2..39 {
            image.put_pixel(20, y, Rgb([30; 3]));
        }
        let output = denoise_edges_with_strength(&image, 40);
        for y in 3..38 {
            assert!(
                output.get_pixel(20, y)[0] < 35,
                "one-pixel pipe must survive"
            );
        }
        let source_deviation: i32 = (5..15)
            .map(|x| (image.get_pixel(x, 10)[0] as i32 - 215).abs())
            .sum();
        let output_deviation: i32 = (5..15)
            .map(|x| (output.get_pixel(x, 10)[0] as i32 - 215).abs())
            .sum();
        assert!(output_deviation < source_deviation);
    }
    #[test]
    fn adaptive_detail_leaves_flat_colors_unchanged_and_caps_halos() {
        let settings = Settings {
            sharpness: true,
            detail: 100,
            unsharp_radius: 0.9,
            ..Settings::default()
        };
        let mut flat = RgbImage::from_pixel(32, 32, Rgb([70, 120, 180]));
        let reference = flat.clone();
        filters::apply_unsharp_mask(&mut flat, &settings, false);
        assert_eq!(flat, reference);
        let mut edge = RgbImage::from_fn(32, 32, |x, _| Rgb([if x < 16 { 80 } else { 180 }; 3]));
        let before = edge.clone();
        filters::apply_unsharp_mask(&mut edge, &settings, false);
        assert_eq!(
            edge, before,
            "Strong clean edges remain exact; soft-edge improvement is tested separately"
        );
        for (a, b) in edge.pixels().zip(before.pixels()) {
            for c in 0..3 {
                assert!((a[c] as i16 - b[c] as i16).abs() <= 18);
            }
        }
    }
    #[test]
    fn units_preserved_by_default_and_removed_when_remove_units_enabled() {
        let mut input = RgbImage::from_pixel(100, 100, Rgb([255, 255, 255]));
        for (x, y) in [(20, 20), (60, 60), (85, 85)] {
            input.put_pixel(x, y, Rgb([200, 0, 0]));
        }
        let original = DynamicImage::ImageRgb8(input);
        let mut p = Page::new(0, "p".into(), Source::Image("x".into()));
        p.regions = vec![
            Region {
                manual: false,
                remove: true,
                numeric_only: true,
                number_bbox: None,
                confidence: Some(0.95),
                independently_confirmed: true,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "14".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 0.1,
                    y: 0.1,
                    w: 0.2,
                    h: 0.2,
                },
            },
            Region {
                manual: false,
                remove: true,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.95),
                independently_confirmed: true,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "bar".into(),
                kind: Kind::Unit,
                rect: BoxN {
                    x: 0.5,
                    y: 0.5,
                    w: 0.2,
                    h: 0.2,
                },
            },
        ];
        let mut s = Settings {
            background: Some([30, 30, 30]),
            ..heuristic_settings()
        };
        let a = clean(&original, &p, &s);
        // Default keeps engineering units intact while removing numeric values.
        assert_eq!(a.get_pixel(20, 20).0, [30, 30, 30]);
        assert_eq!(a.get_pixel(60, 60).0, [200, 0, 0]);
        assert_eq!(a.get_pixel(85, 85).0, [200, 0, 0]);

        // Enabling `remove_units` cleans Unit glyph ink too, without touching unrelated elements.
        s.remove_units = true;
        let b = clean(&original, &p, &s);
        assert_eq!(b.get_pixel(20, 20).0, [30, 30, 30]);
        assert_eq!(b.get_pixel(60, 60).0, [30, 30, 30]);
        assert_eq!(b.get_pixel(85, 85).0, [200, 0, 0]);

        // Disabling `remove_values` preserves numeric values even when checked in page regions.
        s.remove_values = false;
        s.remove_units = false;
        let c = clean(&original, &p, &s);
        assert_eq!(c.get_pixel(20, 20).0, [200, 0, 0]);
        assert_eq!(c.get_pixel(60, 60).0, [200, 0, 0]);

        p.regions.push(Region {
            manual: false,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: None,
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "protegido".into(),
            kind: Kind::Protect,
            rect: BoxN {
                x: 0.15,
                y: 0.15,
                w: 0.1,
                h: 0.1,
            },
        });
        s.remove_values = true;
        let protected = clean(&original, &p, &s);
        assert_eq!(protected.get_pixel(20, 20).0, [200, 0, 0]);
    }

    #[test]
    fn split_number_unit_handles_residual_horizontal_border_and_right_wall() {
        let mut img = RgbImage::from_pixel(140, 34, Rgb([221, 221, 221]));
        // Residual 2px horizontal line spanning full width near top inside crop (y=4..=5)
        for x in 0..140 {
            img.put_pixel(x, 4, Rgb([153, 153, 153]));
            img.put_pixel(x, 5, Rgb([153, 153, 153]));
        }
        // Clipped right vertical pill wall (x=136..138, y=4..29)
        for y in 4..29 {
            for x in 136..139 {
                img.put_pixel(x, y, Rgb([153, 153, 153]));
            }
        }
        // Dark glyphs: "0.33" around x=20..52, gap x=52..57, "Barg" around x=57..96
        for (gx0, gx1) in [(20, 27), (30, 32), (34, 41), (44, 52)] {
            for y in 11..23 {
                for x in gx0..gx1 {
                    img.put_pixel(x, y, Rgb([25, 25, 25]));
                }
            }
        }
        for (gx0, gx1) in [(57, 65), (67, 75), (77, 83), (85, 95)] {
            for y in 11..23 {
                for x in gx0..gx1 {
                    img.put_pixel(x, y, Rgb([25, 25, 25]));
                }
            }
        }
        let rect = BoxN {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        };
        let split = split_number_unit_by_ink_projection(&img, rect, 4, 4)
            .expect("must split cleanly despite residual border and right pill wall");
        let (nb, ub) = split;
        assert!(nb.x * 140.0 >= 18.0 && (nb.x + nb.w) * 140.0 <= 54.0);
        assert!(ub.x * 140.0 >= 55.0 && (ub.x + ub.w) * 140.0 <= 98.0);
    }

    #[test]
    fn remove_in_pill_alarm_icons_aborts_without_spilling_when_left_wall_missing() {
        let mut img = RgbImage::from_pixel(220, 50, Rgb([192, 192, 192]));
        // Draw bright pill on right half ONLY without closed left wall (open at x=90 into canvas #C0C0C0)
        for y in 14..=36 {
            for x in 90..200 {
                if y == 14 || y == 36 || x == 199 {
                    img.put_pixel(x, y, Rgb([153, 153, 153]));
                } else {
                    img.put_pixel(x, y, Rgb([221, 221, 221]));
                }
            }
        }
        let target = BoxN {
            x: 130.0 / 220.0,
            y: 18.0 / 50.0,
            w: 40.0 / 220.0,
            h: 14.0 / 50.0,
        };
        remove_in_pill_alarm_icons(&mut img, target, &[], &[]);
        // Outer gray canvas to the left must NEVER be painted #DDDDDD!
        assert_eq!(img.get_pixel(50, 25).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(85, 25).0, [192, 192, 192]);
    }
    #[test]
    fn letterbox_preserves_aspect() {
        let input = RgbImage::from_pixel(100, 100, Rgb([200, 0, 0]));
        let out = fit(
            &input,
            (160, 90),
            [30, 30, 30],
            &Settings {
                sharpness: false,
                ..heuristic_settings()
            },
        );
        assert_eq!(out.get_pixel(0, 45).0, [30, 30, 30]);
        assert_eq!(out.get_pixel(80, 45).0, [200, 0, 0]);
    }
    #[test]
    fn manual_keep_with_low_ocr_confidence_wins_over_an_overlapping_removal() {
        let mut source = RgbImage::from_pixel(300, 80, Rgb([217; 3]));
        for y in 30..45 {
            for x in (110..120).chain(138..148) {
                source.put_pixel(x, y, Rgb([25; 3]));
            }
        }
        let mut page = Page::new(0, "overlap".into(), Source::Image("fixture".into()));
        let removal = Region {
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "28".into(),
            kind: Kind::Value,
            rect: BoxN {
                x: 108. / 300.,
                y: 28. / 80.,
                w: 42. / 300.,
                h: 19. / 80.,
            },
        };
        let mut keep = removal.clone();
        keep.rect.w = 14. / 300.;
        keep.text = "2".into();
        keep.manual = true;
        keep.remove = false;
        keep.confidence = Some(0.4);
        keep.independently_confirmed = false;
        page.regions = vec![removal, keep];
        let settings = Settings {
            background: None,
            deskew: false,
            denoise: false,
            sharpness: false,
            trim_system_chrome: false,
            ..heuristic_settings()
        };
        let source = DynamicImage::ImageRgb8(source);
        for (manual, choice) in [
            (true, None),
            (false, Some(crate::model::ReviewChoice::Keep)),
            (false, Some(crate::model::ReviewChoice::Pending)),
        ] {
            page.regions[1].manual = manual;
            page.regions[1].review_choice = choice;
            let output = clean(&source, &page, &settings);
            assert_eq!(output.get_pixel(114, 36).0, [25; 3]);
            assert_eq!(output.get_pixel(142, 36).0, [217; 3]);
        }
    }
    #[test]
    fn only_checked_values_are_removed_with_crop_and_overlapping_masks() {
        let mut source = RgbImage::from_pixel(100, 100, Rgb([255, 255, 255]));
        source.put_pixel(25, 40, Rgb([200, 0, 0]));
        source.put_pixel(55, 40, Rgb([200, 0, 0]));
        let original = DynamicImage::ImageRgb8(source);
        let mut page = Page::new(0, "source".into(), Source::Image("source.jpg".into()));
        page.crop = BoxN {
            x: 0.1,
            y: 0.2,
            w: 0.8,
            h: 0.6,
        };
        page.regions = vec![
            Region {
                manual: true,
                remove: true,
                numeric_only: true,
                number_bbox: None,
                confidence: None,
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "14.85".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 0.2,
                    y: 0.35,
                    w: 0.1,
                    h: 0.1,
                },
            },
            Region {
                manual: true,
                remove: false,
                numeric_only: true,
                number_bbox: None,
                confidence: None,
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "68.2".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 0.5,
                    y: 0.35,
                    w: 0.1,
                    h: 0.1,
                },
            },
            Region {
                manual: false,
                remove: true,
                numeric_only: false,
                number_bbox: None,
                confidence: None,
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "overlap".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 0.48,
                    y: 0.33,
                    w: 0.15,
                    h: 0.15,
                },
            },
        ];
        let settings = Settings {
            background: None,
            deskew: false,
            denoise: false,
            sharpness: false,
            ..Default::default()
        };
        let result = clean(&original, &page, &settings);
        assert_eq!(result.dimensions(), (80, 60));
        assert_eq!(result.get_pixel(15, 20).0, [255, 255, 255]);
        assert_eq!(result.get_pixel(45, 20).0, [200, 0, 0]);
        assert_eq!(original.to_rgb8().get_pixel(25, 40).0, [200, 0, 0]);
        page.regions[0].remove = false;
        assert_eq!(
            clean(&original, &page, &settings).get_pixel(15, 20).0,
            [200, 0, 0]
        );
        page.regions[1].remove = true;
        assert_eq!(
            clean(&original, &page, &settings).get_pixel(45, 20).0,
            [255, 255, 255]
        );
    }
    #[test]
    fn detects_large_display_without_footer() {
        let mut img = RgbImage::from_pixel(1000, 1000, Rgb([255, 255, 255]));
        for y in 200..700 {
            for x in 100..900 {
                img.put_pixel(x, y, Rgb([30, 30, 30]));
            }
        }
        let b = auto_crop(&DynamicImage::ImageRgb8(img));
        assert!((b.x - 0.1).abs() < 0.01);
        assert!((b.y - 0.2).abs() < 0.01);
        assert!((b.h - 0.5).abs() < 0.01);
    }

    #[test]
    fn detects_isa101_light_gray_display_ignoring_header_and_footer() {
        let mut img = RgbImage::from_pixel(1000, 1000, Rgb([255, 255, 255]));
        // Simulated sparse header/footer text lines
        for x in (80..500).step_by(6) {
            for y in 40..55 {
                img.put_pixel(x, y, Rgb([40, 40, 40]));
            }
            for y in 930..945 {
                img.put_pixel(x, y, Rgb([40, 40, 40]));
            }
        }
        // ISA-101 light gray (#E0E0E0) display block
        for y in 180..760 {
            for x in 120..920 {
                img.put_pixel(x, y, Rgb([224, 224, 224]));
            }
        }
        let b = auto_crop(&DynamicImage::ImageRgb8(img));
        assert!((b.x - 0.12).abs() < 0.01, "b={b:?}");
        assert!((b.y - 0.18).abs() < 0.01, "b={b:?}");
        assert!((b.w - 0.80).abs() < 0.01, "b={b:?}");
        assert!((b.h - 0.58).abs() < 0.01, "b={b:?}");
    }

    #[test]
    fn detects_framed_white_display_on_white_page() {
        let mut img = RgbImage::from_pixel(1000, 1000, Rgb([255, 255, 255]));
        for y in 150..750 {
            for x in 100..900 {
                if !(152..748).contains(&y) || !(102..898).contains(&x) {
                    img.put_pixel(x, y, Rgb([35, 45, 50]));
                }
            }
        }
        let b = auto_crop(&DynamicImage::ImageRgb8(img));
        assert!((b.x - 0.10).abs() < 0.01, "b={b:?}");
        assert!((b.y - 0.15).abs() < 0.01, "b={b:?}");
        assert!((b.w - 0.80).abs() < 0.01, "b={b:?}");
        assert!((b.h - 0.60).abs() < 0.01, "b={b:?}");
    }

    #[test]
    fn stray_margin_line_does_not_stretch_display_crop() {
        let mut img = RgbImage::from_pixel(1000, 1000, Rgb([255, 255, 255]));
        // Stray 2px vertical margin line at x=20..22
        for y in 50..950 {
            img.put_pixel(20, y, Rgb([30, 30, 30]));
            img.put_pixel(21, y, Rgb([30, 30, 30]));
        }
        // Actual display block at x=150..900, y=200..750
        for y in 200..750 {
            for x in 150..900 {
                img.put_pixel(x, y, Rgb([210, 210, 210]));
            }
        }
        let b = auto_crop(&DynamicImage::ImageRgb8(img));
        assert!((b.x - 0.15).abs() < 0.01, "b={b:?}");
        assert!((b.w - 0.75).abs() < 0.01, "b={b:?}");
    }

    #[test]
    fn detects_scada_with_toolbar_and_excludes_vertical_watermark_and_title_block() {
        let mut img = RgbImage::from_pixel(1200, 900, Rgb([255, 255, 255]));
        // Header logos + red divider line at top
        for x in 100..1000 {
            for y in 40..90 {
                if x % 30 < 12 {
                    img.put_pixel(x, y, Rgb([20, 40, 80]));
                }
            }
            img.put_pixel(x, 96, Rgb([200, 30, 30]));
        }
        // SCADA toolbar (y = 220..260) with small white icon/tab gaps, and body (y = 260..760)
        // Exact bounds: x in 120..960, y in 220..760
        for y in 220..260 {
            for x in 120..960 {
                let is_gap = (x / 18) % 5 == 0 && y > 226 && y < 252;
                let color = if is_gap {
                    [255, 255, 255]
                } else {
                    [198, 206, 212]
                };
                img.put_pixel(x, y, Rgb(color));
            }
        }
        for y in 260..760 {
            for x in 120..960 {
                img.put_pixel(x, y, Rgb([206, 206, 206]));
            }
        }
        // Right-margin vertical red watermark across white gutter (x = 985..1005)
        for y in 240..740 {
            for x in 985..1005 {
                if (y / 8) % 2 == 0 {
                    img.put_pixel(x, y, Rgb([210, 40, 40]));
                }
            }
        }
        // Bottom title block table (y = 810..870)
        for x in 120..960 {
            img.put_pixel(x, 810, Rgb([30, 30, 30]));
            img.put_pixel(x, 870, Rgb([30, 30, 30]));
        }
        for y in 810..=870 {
            img.put_pixel(120, y, Rgb([30, 30, 30]));
            img.put_pixel(959, y, Rgb([30, 30, 30]));
        }
        let b = auto_crop(&DynamicImage::ImageRgb8(img));
        assert!((b.x - 120.0 / 1200.0).abs() < 0.005, "x={}", b.x);
        assert!((b.y - 220.0 / 900.0).abs() < 0.005, "y={}", b.y);
        assert!(
            (b.x + b.w - 960.0 / 1200.0).abs() < 0.005,
            "right={}",
            b.x + b.w
        );
        assert!(
            (b.y + b.h - 760.0 / 900.0).abs() < 0.005,
            "bottom={}",
            b.y + b.h
        );
    }

    #[test]
    fn trim_margin_strips_one_sided_white_and_offwhite_borders() {
        let mut img = RgbImage::from_pixel(1000, 800, Rgb([255, 255, 255]));
        // Real display content occupies x=120..880, y=150..680
        for y in 150..680 {
            for x in 120..880 {
                img.put_pixel(x, y, Rgb([214, 214, 214]));
            }
        }
        // Off-white anti-aliased fringe just outside right and bottom
        for y in 150..684 {
            for x in 880..884 {
                img.put_pixel(x, y, Rgb([246, 246, 246]));
            }
        }
        // Base box starts tightly on top/left, with extra white padding on right/bottom
        let base = BoxN {
            x: 0.12,
            y: 0.1875,
            w: 0.84,
            h: 0.72,
        };
        let trimmed = trim_margin(&DynamicImage::ImageRgb8(img), base);
        assert!((trimmed.x - 0.12).abs() < 0.005, "trimmed={trimmed:?}");
        assert!((trimmed.y - 0.1875).abs() < 0.005, "trimmed={trimmed:?}");
        assert!(
            (trimmed.x + trimmed.w - 0.88).abs() < 0.005,
            "trimmed={trimmed:?}"
        );
        assert!(
            (trimmed.y + trimmed.h - 0.85).abs() < 0.005,
            "trimmed={trimmed:?}"
        );
    }

    #[test]
    fn pixel_mask_preserves_gradient_indicator_background_and_touching_borders() {
        // Outer white canvas, shaded gradient indicator box (x=40..240, y=40..100) with dark 1px border.
        let mut img = RgbImage::from_pixel(300, 160, Rgb([235, 235, 235]));
        let grad = |x: u32, y: u32| -> [u8; 3] {
            let r = (165 + (x - 40) / 8).min(255) as u8;
            let g = (180 + (y - 40) / 2).min(255) as u8;
            let b = (195 + (x - 40) / 10).min(255) as u8;
            [r, g, b]
        };
        for y in 40..100 {
            for x in 40..240 {
                img.put_pixel(x, y, Rgb(grad(x, y)));
            }
        }
        // Dark 1px indicator border around box.
        for x in 40..240 {
            img.put_pixel(x, 40, Rgb([20, 25, 30]));
            img.put_pixel(x, 99, Rgb([20, 25, 30]));
        }
        for y in 40..100 {
            img.put_pixel(40, y, Rgb([20, 25, 30]));
            img.put_pixel(239, y, Rgb([20, 25, 30]));
        }
        // Draw numeric stroke starting at y=41 (touching dark border y=40 without erasing it),
        // core OCR clips last column at x=121..125, plus adjacent unit glyph `Bar` at x=142..165.
        for y in 41..64 {
            for x in 80..=125 {
                if x < 92 || (x > 116 && y >= 50) {
                    img.put_pixel(x, y, Rgb([15, 65, 160]));
                }
            }
        }
        for y in 48..64 {
            for x in 142..165 {
                img.put_pixel(x, y, Rgb([30, 30, 30]));
            }
        }
        let mut page = Page::new(0, "grad".into(), Source::Image("grad.png".into()));
        page.regions = vec![
            Region {
                manual: false,
                remove: true,
                numeric_only: true,
                number_bbox: None,
                confidence: Some(0.95),
                independently_confirmed: true,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "-0.00".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 80.0 / 300.0,
                    y: 48.0 / 160.0,
                    w: 41.0 / 300.0, // clips right edge of second component at x=121..125
                    h: 16.0 / 160.0,
                },
            },
            Region {
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.95),
                independently_confirmed: true,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "Bar".into(),
                kind: Kind::Unit,
                rect: BoxN {
                    x: 142.0 / 300.0,
                    y: 48.0 / 160.0,
                    w: 24.0 / 300.0,
                    h: 16.0 / 160.0,
                },
            },
        ];
        let source = DynamicImage::ImageRgb8(img);
        let out = clean(&source, &page, &heuristic_settings());
        // Core and clipped right digit pixels removed and reconstructed close to local gradient.
        for &(px, py) in &[(85, 55), (123, 55)] {
            let got = out.get_pixel(px, py).0;
            let expected = grad(px, py);
            for c in 0..3 {
                assert!(
                    (got[c] as i32 - expected[c] as i32).abs() <= 12,
                    "({px},{py}) got={got:?} expected={expected:?}"
                );
            }
        }
        // Top border line touching the digit survived intact.
        for x in 42..238 {
            assert_eq!(
                out.get_pixel(x, 40).0,
                [20, 25, 30],
                "border damaged at x={x}"
            );
        }
        // Adjacent unit `Bar` survived untouched.
        assert_eq!(out.get_pixel(150, 55).0, [30, 30, 30]);
        // Indicator gradient outside ink mask survived untouched (not replaced by global canvas color).
        assert_eq!(out.get_pixel(200, 80).0, grad(200, 80));
        let doubled = source.resize_exact(600, 320, image::imageops::FilterType::Nearest);
        let out = clean(&doubled, &page, &heuristic_settings());
        for &(x, y) in &[(85, 55), (123, 55)] {
            let got = out.get_pixel(x * 2, y * 2).0;
            for (actual, expected) in got.into_iter().zip(grad(x, y)) {
                assert!(actual.abs_diff(expected) <= 12, "scaled digit at {x},{y}");
            }
        }
        assert_eq!(out.get_pixel(150 * 2, 55 * 2).0, [30; 3]);
        assert_eq!(out.get_pixel(200 * 2, 80 * 2).0, grad(200, 80));
        for x in 42 * 2..238 * 2 {
            assert_eq!(out.get_pixel(x, 40 * 2).0, [20, 25, 30]);
        }
    }

    #[test]
    fn pixel_mask_cleans_antialiasing_and_ignores_unconfirmed_legacy_masks() {
        let mut img = RgbImage::from_pixel(160, 100, Rgb([217, 217, 217]));
        // Confirmed digit stroke + 1px antialiasing fringe
        for y in 30..45 {
            img.put_pixel(40, y, Rgb([20, 20, 20]));
            img.put_pixel(41, y, Rgb([140, 140, 140]));
        }
        // Legacy unconfirmed mask area with `numeric_only: false`
        img.put_pixel(110, 35, Rgb([200, 0, 0]));
        let mut page = Page::new(0, "aa".into(), Source::Image("aa.png".into()));
        page.regions = vec![
            Region {
                manual: false,
                remove: true,
                numeric_only: true,
                number_bbox: None,
                confidence: Some(0.95),
                independently_confirmed: true,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "1".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 38.0 / 160.0,
                    y: 29.0 / 100.0,
                    w: 6.0 / 160.0,
                    h: 17.0 / 100.0,
                },
            },
            Region {
                manual: true,
                remove: true,
                numeric_only: false,
                number_bbox: None,
                confidence: None,
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "legacy".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 100.0 / 160.0,
                    y: 25.0 / 100.0,
                    w: 20.0 / 160.0,
                    h: 20.0 / 100.0,
                },
            },
        ];
        let out = clean(&DynamicImage::ImageRgb8(img), &page, &heuristic_settings());
        assert_eq!(out.get_pixel(40, 37).0, [217, 217, 217]);
        assert!(
            out.get_pixel(41, 37).0[0] >= 210,
            "AA fringe not cleaned: {:?}",
            out.get_pixel(41, 37).0
        );
        // Unconfirmed legacy mask must NEVER erase pixels.
        assert_eq!(out.get_pixel(110, 35).0, [200, 0, 0]);
    }

    #[test]
    fn ink_projection_splits_separated_number_and_unit_but_rejects_touching_ink() {
        let mut img = RgbImage::from_pixel(200, 60, Rgb([217, 217, 217]));
        // Draw `28` at x=20..42 and `DegC` at x=54..100 (wide clear valley 42..54)
        for y in 20..36 {
            for x in 20..28 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
            for x in 32..42 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
            for x in 54..66 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
            for x in 69..78 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
            for x in 81..90 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
            for x in 93..102 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        let rect = BoxN {
            x: 18.0 / 200.0,
            y: 18.0 / 60.0,
            w: 88.0 / 200.0,
            h: 20.0 / 60.0,
        };
        let (nb, ub) = split_number_unit_by_ink_projection(&img, rect, 2, 4).unwrap();
        assert!(nb.x + nb.w <= 46.0 / 200.0, "nb={nb:?}");
        assert!(ub.x >= 50.0 / 200.0, "ub={ub:?}");

        // Solid unsplit touching ink -> must refuse proportional guesswork and return None
        let mut solid = RgbImage::from_pixel(200, 60, Rgb([217, 217, 217]));
        for y in 20..36 {
            for x in 20..102 {
                solid.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        assert!(split_number_unit_by_ink_projection(&solid, rect, 2, 4).is_none());

        // Single-digit number + wide unit ("5 m3/hr" / "0 MMSCF" -> ~10% frac, 2px gap vs 1px intra-unit gaps)
        let mut narrow_num = RgbImage::from_pixel(160, 40, Rgb([217, 217, 217]));
        for y in 12..24 {
            // Digit `0` at x=12..18
            for x in 12..18 {
                narrow_num.put_pixel(x, y, Rgb([20, 20, 20]));
            }
            // 2px space (18..20), then `MMSCF` with 1px letter gaps
            for &(gx0, gx1) in &[(20, 27), (28, 35), (36, 42), (43, 49), (50, 56)] {
                for x in gx0..gx1 {
                    narrow_num.put_pixel(x, y, Rgb([20, 20, 20]));
                }
            }
        }
        let nrect = BoxN {
            x: 11.0 / 160.0,
            y: 10.0 / 40.0,
            w: 47.0 / 160.0,
            h: 16.0 / 40.0,
        };
        let (nb1, ub1) = split_number_unit_by_ink_projection(&narrow_num, nrect, 1, 5).unwrap();
        assert!(nb1.x + nb1.w <= 19.0 / 160.0, "nb1={nb1:?}");
        assert!(ub1.x >= 19.5 / 160.0, "ub1={ub1:?}");
    }

    #[test]
    fn a_wide_digit_gap_and_antialias_bridge_do_not_move_a_zero_into_the_percent_unit() {
        for bridge in [false, true] {
            let mut image = RgbImage::from_pixel(180, 100, Rgb([192; 3]));
            for (a, b) in [(10, 18), (28, 38), (43, 53), (56, 71)] {
                for y in 25..45 {
                    for x in a..b {
                        image.put_pixel(x, y, Rgb([20; 3]));
                    }
                }
            }
            if bridge {
                for x in 38..43 {
                    image.put_pixel(x, 35, Rgb([150; 3]));
                }
            }
            let rect = BoxN {
                x: 9. / 180.,
                y: 23. / 100.,
                w: 64. / 180.,
                h: 24. / 100.,
            };
            let (number, unit) = split_number_unit_by_ink_projection(&image, rect, 3, 1).unwrap();
            assert!(
                number.x + number.w >= 52.5 / 180.,
                "All three digits: {number:?}"
            );
            assert!(
                number.x + number.w < 56. / 180.,
                "Preserve percent: {number:?}"
            );
            assert!(
                unit.x >= 55.5 / 180.,
                "Unit cannot contain the last zero: {unit:?}"
            );
        }
    }

    #[test]
    fn a_dense_zero_percent_uses_source_canvas_instead_of_gray_glyph_antialiasing() {
        let mut image = RgbImage::from_pixel(180, 100, Rgb([192; 3]));
        // A tight, independently recognized field has a gray median despite
        // the actual background being light gray. Thin strokes remain dark.
        for y in 25..53 {
            for x in 40..91 {
                image.put_pixel(x, y, Rgb([126; 3]));
            }
            for x in 40..45 {
                image.put_pixel(x, y, Rgb([20; 3]));
            }
            for x in 57..62 {
                image.put_pixel(x, y, Rgb([20; 3]));
            }
            for x in 64..68 {
                image.put_pixel(x, y, Rgb([192; 3]));
            }
            for x in 68..73 {
                image.put_pixel(x, y, Rgb([20; 3]));
            }
            for x in 86..91 {
                image.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        let rect = BoxN {
            x: 39. / 180.,
            y: 23. / 100.,
            w: 54. / 180.,
            h: 32. / 100.,
        };
        let (number, unit) = split_number_unit_by_ink_projection(&image, rect, 1, 1).unwrap();
        assert!(number.x + number.w <= 65. / 180., "{number:?}");
        assert!(unit.x >= 67.5 / 180., "{unit:?}");
    }

    #[test]
    fn adjacent_zero_gap_unit_box_does_not_block_digit_removal() {
        let mut img = RgbImage::from_pixel(120, 60, Rgb([221, 221, 221]));
        // Draw realistic glyph strokes for `5` at x=30..44, y=20..36 and `%` at x=50..62
        for x in 31..43 {
            for dy in [20u32, 21, 27, 28, 34, 35] {
                img.put_pixel(x, dy, Rgb([20, 20, 20]));
            }
        }
        for y in 20..28 {
            img.put_pixel(31, y, Rgb([20, 20, 20]));
            img.put_pixel(32, y, Rgb([20, 20, 20]));
        }
        for y in 27..36 {
            img.put_pixel(41, y, Rgb([20, 20, 20]));
            img.put_pixel(42, y, Rgb([20, 20, 20]));
        }
        for y in 20..36 {
            for x in 51..54 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        let mut page = Page::new(0, "adj".into(), Source::Image("adj.png".into()));
        page.regions = vec![
            Region {
                manual: false,
                remove: true,
                numeric_only: true,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: true,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "5".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 28.0 / 120.0,
                    y: 18.0 / 60.0,
                    w: 19.0 / 120.0, // ends at x=47.0
                    h: 20.0 / 60.0,
                },
            },
            Region {
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "%".into(),
                kind: Kind::Unit,
                rect: BoxN {
                    x: 47.0 / 120.0, // starts immediately at 47.0 (zero gap)
                    y: 18.0 / 60.0,
                    w: 17.0 / 120.0,
                    h: 20.0 / 60.0,
                },
            },
        ];
        let out = clean(&DynamicImage::ImageRgb8(img), &page, &heuristic_settings());
        assert_eq!(out.get_pixel(36, 20).0, [221, 221, 221]);
        assert_eq!(out.get_pixel(41, 31).0, [221, 221, 221]);
        assert_eq!(out.get_pixel(52, 28).0, [20, 20, 20]);
    }

    #[test]
    fn ink_projection_splits_indicator_pill_with_border_and_trailing_badge() {
        // Dark outer SCADA canvas [192,192,192], yellow borders at top/bottom,
        // light pill [221,221,221] inside containing "0.28" + "Barg" + 35px chasm + "[M]".
        let mut img = RgbImage::from_pixel(260, 50, Rgb([192, 192, 192]));
        for y in 8..42 {
            for x in 10..250 {
                img.put_pixel(x, y, Rgb([221, 221, 221]));
            }
        }
        for x in 10..250 {
            img.put_pixel(x, 8, Rgb([200, 170, 0]));
            img.put_pixel(x, 41, Rgb([200, 170, 0]));
        }
        for y in 16..34 {
            // "0.28" at x=30..72
            for &(x0, x1) in &[(30, 38), (41, 44), (47, 57), (60, 72)] {
                for x in x0..x1 {
                    img.put_pixel(x, y, Rgb([20, 20, 20]));
                }
            }
            // 6px space (72..78), then "Barg" at x=78..126
            for &(x0, x1) in &[(78, 89), (92, 102), (105, 113), (116, 126)] {
                for x in x0..x1 {
                    img.put_pixel(x, y, Rgb([20, 20, 20]));
                }
            }
            // 36px chasm (126..162), then "[M]" badge at x=162..190
            for x in 162..190 {
                img.put_pixel(x, y, Rgb([150, 150, 150]));
            }
        }
        let rect = BoxN {
            x: 8.0 / 260.0,
            y: 6.0 / 50.0,
            w: 200.0 / 260.0,
            h: 38.0 / 50.0,
        };
        let (nb, ub) = split_number_unit_by_ink_projection(&img, rect, 4, 4).unwrap();
        assert!(nb.x + nb.w <= 75.0 / 260.0, "nb={nb:?}");
        assert!(
            ub.x >= 76.0 / 260.0 && ub.x + ub.w <= 130.0 / 260.0,
            "ub={ub:?}"
        );
    }

    #[test]
    fn removes_pill_alarm_triangle_and_status_off_preserving_borders_and_lightening_gray_fill() {
        let mut img = RgbImage::from_pixel(300, 140, Rgb([192, 192, 192]));
        // White pill at y=16..42, x=20..220 with cyan border and cyan `[v]` triangle at x=26..38
        for y in 16..42 {
            for x in 20..220 {
                img.put_pixel(x, y, Rgb([236, 236, 236]));
            }
        }
        for x in 20..220 {
            img.put_pixel(x, 16, Rgb([0, 165, 185]));
            img.put_pixel(x, 41, Rgb([0, 165, 185]));
        }
        for y in 16..42 {
            img.put_pixel(20, y, Rgb([0, 165, 185]));
            img.put_pixel(219, y, Rgb([0, 165, 185]));
        }
        for y in 23..35 {
            for x in 26..37 {
                img.put_pixel(x, y, Rgb([0, 175, 195]));
            }
        }
        // `1.24` strokes at x=90..130
        for y in 22..36 {
            for x in 95..100 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        // Gray badge fill inside a white pill: it becomes light while the pill border remains.
        for y in 58..82 {
            for x in 20..220 {
                img.put_pixel(x, y, Rgb([236, 236, 236]));
            }
        }
        for x in 20..220 {
            img.put_pixel(x, 58, Rgb([130, 130, 130]));
            img.put_pixel(x, 81, Rgb([130, 130, 130]));
        }
        for y in 64..76 {
            for x in 26..37 {
                img.put_pixel(x, y, Rgb([95, 95, 95]));
            }
            for x in 95..100 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        // Dark gray status cell `[ OFF ]` at y=96..126, x=20..120
        for y in 96..126 {
            for x in 20..120 {
                img.put_pixel(x, y, Rgb([125, 125, 125]));
            }
        }
        for x in 20..120 {
            img.put_pixel(x, 96, Rgb([30, 30, 30]));
            img.put_pixel(x, 125, Rgb([30, 30, 30]));
        }
        // Draw realistic thin strokes for `O F F` inside dark gray status cell
        for y in 104..118 {
            img.put_pixel(56, y, Rgb([20, 20, 20]));
            img.put_pixel(62, y, Rgb([20, 20, 20]));
            img.put_pixel(68, y, Rgb([20, 20, 20]));
            img.put_pixel(78, y, Rgb([20, 20, 20]));
        }
        for x in 56..63 {
            img.put_pixel(x, 104, Rgb([20, 20, 20]));
            img.put_pixel(x, 117, Rgb([20, 20, 20]));
        }
        for x in 68..74 {
            img.put_pixel(x, 104, Rgb([20, 20, 20]));
            img.put_pixel(x, 110, Rgb([20, 20, 20]));
        }
        for x in 78..84 {
            img.put_pixel(x, 104, Rgb([20, 20, 20]));
            img.put_pixel(x, 110, Rgb([20, 20, 20]));
        }

        let mut page = Page::new(0, "status".into(), Source::Image("s.png".into()));
        page.regions = vec![
            Region {
                manual: false,
                remove: true,
                numeric_only: true,
                number_bbox: None,
                confidence: Some(0.95),
                independently_confirmed: true,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "1.24".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 88.0 / 300.0,
                    y: 20.0 / 140.0,
                    w: 45.0 / 300.0,
                    h: 18.0 / 140.0,
                },
            },
            Region {
                manual: false,
                remove: true,
                numeric_only: true,
                number_bbox: None,
                confidence: Some(0.95),
                independently_confirmed: true,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "0.0".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 88.0 / 300.0,
                    y: 62.0 / 140.0,
                    w: 45.0 / 300.0,
                    h: 16.0 / 140.0,
                },
            },
            Region {
                manual: false,
                remove: true,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.95),
                independently_confirmed: true,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "OFF".into(),
                kind: Kind::Status,
                rect: BoxN {
                    x: 50.0 / 300.0,
                    y: 102.0 / 140.0,
                    w: 40.0 / 300.0,
                    h: 18.0 / 140.0,
                },
            },
        ];

        // With `remove_colored_borders: false`, cyan pill border is preserved intact.
        let out_keep_borders = clean(
            &DynamicImage::ImageRgb8(img.clone()),
            &page,
            &Settings {
                remove_colored_borders: false,
                ..heuristic_settings()
            },
        );
        assert!(
            out_keep_borders.get_pixel(31, 28).0[0] > 215,
            "cyan alarm triangle must be erased"
        );
        assert_eq!(out_keep_borders.get_pixel(100, 16).0, [0, 165, 185]);

        // With default settings (`remove_colored_borders: true`), cyan border is ALSO removed
        // back to neutral canvas while neutral borders remain intact.
        let out = clean(&DynamicImage::ImageRgb8(img), &page, &heuristic_settings());
        assert!(
            out.get_pixel(31, 28).0[0] > 215,
            "cyan alarm triangle must be erased"
        );
        assert_eq!(out.get_pixel(100, 16).0, [192, 192, 192]);
        assert_eq!(
            out.get_pixel(31, 70).0,
            [192; 3],
            "Proven dark badge fill becomes light"
        );
        assert_eq!(
            out.get_pixel(100, 58).0,
            [130; 3],
            "Neutral pill border remains intact"
        );
        // Dark gray OFF status erased, cell border intact
        assert!(out.get_pixel(56, 111).0[0] > 100, "OFF text must be erased");
        assert!(out.get_pixel(68, 111).0[0] > 100, "OFF F1 must be erased");
        assert!(out.get_pixel(78, 111).0[0] > 100, "OFF F2 must be erased");
        assert_eq!(out.get_pixel(70, 96).0, [30, 30, 30]);
    }

    #[test]
    fn split_number_unit_truncates_leading_saturated_sliver_and_trailing_faint_badge() {
        let mut img = RgbImage::from_pixel(300, 120, Rgb([221, 221, 221]));
        let draw_block = |im: &mut RgbImage, x0: u32, x1: u32, y0: u32, y1: u32, c: [u8; 3]| {
            for y in y0..y1 {
                for x in x0..x1 {
                    im.put_pixel(x, y, Rgb(c));
                }
            }
        };

        // Case (a): leading cyan triangle sliver (x=20..24) + 26px gap + "1.17 Barg" (x=50..103)
        draw_block(&mut img, 20, 115, 21, 23, [0, 165, 185]);
        draw_block(&mut img, 20, 115, 47, 49, [0, 165, 185]);
        draw_block(&mut img, 20, 24, 28, 42, [0, 165, 185]);
        for &(x0, x1) in &[(50, 54), (56, 58), (60, 64), (66, 71)] {
            draw_block(&mut img, x0, x1, 27, 41, [15, 15, 15]);
        }
        for &(x0, x1) in &[(76, 82), (84, 89), (91, 96), (98, 103)] {
            draw_block(&mut img, x0, x1, 27, 41, [15, 15, 15]);
        }
        let rect_a = BoxN {
            x: 20.0 / 300.0,
            y: 20.0 / 120.0,
            w: 100.0 / 300.0,
            h: 30.0 / 120.0,
        };
        let (num_a, unit_a) = split_number_unit_by_ink_projection(&img, rect_a, 4, 4)
            .expect("must trim leading cyan sliver and split '1.17' vs 'Barg'");
        assert!(
            num_a.x >= 49.0 / 300.0 && num_a.x + num_a.w <= 75.5 / 300.0,
            "num_a={num_a:?} should cover '1.17' without sliver or 'Barg'"
        );
        assert!(
            unit_a.x >= 75.0 / 300.0 && unit_a.x <= 77.0 / 300.0,
            "unit_a={unit_a:?} should start cleanly at 'Barg'"
        );

        // Case (b): "28 DegC" (x=25..80) + 28px gap + faint gray [M] badge (x=108..124)
        for &(x0, x1) in &[(25, 31), (33, 39)] {
            draw_block(&mut img, x0, x1, 68, 84, [15, 15, 15]);
        }
        for &(x0, x1) in &[(44, 52), (54, 61), (63, 70), (72, 80)] {
            draw_block(&mut img, x0, x1, 68, 84, [15, 15, 15]);
        }
        draw_block(&mut img, 108, 124, 68, 84, [125, 125, 125]);
        let rect_b = BoxN {
            x: 20.0 / 300.0,
            y: 60.0 / 120.0,
            w: 115.0 / 300.0,
            h: 34.0 / 120.0,
        };
        let (num_b, unit_b) = split_number_unit_by_ink_projection(&img, rect_b, 2, 4)
            .expect("must truncate trailing faint [M] badge and split '28' vs 'DegC'");
        assert!(
            num_b.x + num_b.w <= 43.5 / 300.0,
            "num_b={num_b:?} must not intrude on 'D' of DegC"
        );
        assert!(
            unit_b.x >= 43.0 / 300.0 && unit_b.x + unit_b.w <= 82.0 / 300.0,
            "unit_b={unit_b:?} must cover 'DegC' without trailing [M]"
        );
    }

    #[test]
    fn area_cleanup_preserves_unconfirmed_limit_and_static_geometry() {
        let mut img = RgbImage::from_pixel(320, 140, Rgb([192, 192, 192]));
        // Draw faceplate frame x=40..=210, y=40..=72 with bright interior #DDDDDD
        for y in 40..=72 {
            for x in 40..=210 {
                let is_border = x == 40 || x == 210 || y == 40 || y == 72;
                img.put_pixel(
                    x,
                    y,
                    Rgb(if is_border {
                        [130, 130, 130]
                    } else {
                        [221, 221, 221]
                    }),
                );
            }
        }
        // Protected "DAY" at x=46..72, y=48..62
        for y in 48..62 {
            for x in 46..72 {
                img.put_pixel(x, y, Rgb([45, 45, 45]));
            }
        }
        // Stray ".." dark fragments left of unit at x=96..102, y=58..61
        // Canvas exposed beside an irregular/oversized OCR readout must not be painted
        // with the brighter faceplate background during residual cleanup.
        for y in 46..65 {
            for x in 78..91 {
                img.put_pixel(x, y, Rgb([192, 192, 192]));
            }
        }
        // A thin frame fragment reaching the search window edge is protected geometry.
        for x in 41..90 {
            img.put_pixel(x, 44, Rgb([130, 130, 130]));
        }
        for y in 58..61 {
            for x in [96, 97, 100, 101] {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        // Engineering unit "MMSCFD" at x=122..182, y=48..63
        for y in 48..63 {
            for x in 122..182 {
                img.put_pixel(x, y, Rgb([18, 18, 18]));
            }
        }
        // Embedded dark-gray [M] square inside faceplate right end at x=190..=204, y=46..=66
        for y in 46..=66 {
            for x in 190..=204 {
                let is_letter = (194..=200).contains(&x) && (50..=62).contains(&y);
                img.put_pixel(
                    x,
                    y,
                    Rgb(if is_letter {
                        [245, 245, 245]
                    } else {
                        [115, 115, 115]
                    }),
                );
            }
        }
        // OCR-missed right-edge "L" flag outside faceplate at x=218..=226, y=50..=65
        for y in 50..=65 {
            img.put_pixel(219, y, Rgb([20, 20, 20]));
            img.put_pixel(220, y, Rgb([20, 20, 20]));
        }
        for x in 219..=226 {
            img.put_pixel(x, 64, Rgb([20, 20, 20]));
            img.put_pixel(x, 65, Rgb([20, 20, 20]));
        }
        // Isolated micro-artifact (2x3 = 6 px) below faceplate on #C0C0C0 at x=110..112, y=84..87
        for y in 84..87 {
            for x in 110..112 {
                img.put_pixel(x, y, Rgb([25, 25, 25]));
            }
        }
        // Dashed signal line above faceplate at y=24 (5px dashes separated by 4px gaps) -> preserved!
        for base_x in [60u32, 69, 78, 87] {
            for x in base_x..(base_x + 5) {
                img.put_pixel(x, 24, Rgb([45, 45, 45]));
            }
        }

        let mut page = Page::new(0, "fp".into(), Source::Image("fp.png".into()));
        page.regions = vec![
            Region {
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "DAY".into(),
                kind: Kind::Label,
                rect: BoxN {
                    x: 45.0 / 320.0,
                    y: 47.0 / 140.0,
                    w: 28.0 / 320.0,
                    h: 16.0 / 140.0,
                },
            },
            Region {
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "MMSCFD".into(),
                kind: Kind::Unit,
                rect: BoxN {
                    x: 122.0 / 320.0,
                    y: 48.0 / 140.0,
                    w: 60.0 / 320.0,
                    h: 15.0 / 140.0,
                },
            },
        ];
        let hard_prot = vec![page.regions[0].rect];
        let soft_units = vec![page.regions[1].rect];
        let settings = Settings {
            sharpness: false,
            deskew: false,
            ..heuristic_settings()
        };
        // Semantic protection covering one end must not split a connected frame
        // into a short fragment that the residual cleaner then mistakes for ink.
        let mut connected_frame = img.clone();
        for x in 41..111 {
            connected_frame.put_pixel(x, 52, Rgb([130; 3]));
        }
        let mut no_model = connected_frame.clone();
        apply_area_filter(
            &mut no_model,
            &page,
            &settings,
            &hard_prot,
            &soft_units,
            &[false, false],
        );
        apply_area_filter(
            &mut connected_frame,
            &page,
            &settings,
            &hard_prot,
            &soft_units,
            &[false, false],
        );
        assert_eq!(no_model.get_pixel(105, 52).0, [130; 3]);
        assert_eq!(connected_frame.get_pixel(105, 52).0, [130; 3]);
        apply_area_filter(
            &mut img,
            &page,
            &settings,
            &hard_prot,
            &soft_units,
            &[false, false],
        );
    }

    #[test]
    fn background_snap_clamps_near_target_preserving_faint_lines() {
        let mut img = RgbImage::from_pixel(24, 24, Rgb([190, 195, 191]));
        for x in 2..22 {
            img.put_pixel(x, 12, Rgb([180, 180, 180]));
        }
        apply_background_snap(&mut img, [192, 192, 192]);
        assert_eq!(img.get_pixel(5, 5).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(10, 12).0, [180, 180, 180]);
    }

    #[test]
    fn area_filter_removes_orphan_specks_under_12px_preserving_dashes() {
        let mut img = RgbImage::from_pixel(1600, 900, Rgb([192, 192, 192]));
        // Orphan 2x3 speck inside a removed Value region at x=50..52, y=35..38
        for y in 35..38 {
            for x in 50..52 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        // Horizontal dashed line inside region at y=55 (5px dashes every 9px)
        for bx in [35u32, 44, 53, 62] {
            for x in bx..(bx + 5) {
                img.put_pixel(x, 55, Rgb([25, 25, 25]));
            }
        }
        let mut page = Page::new(0, "area".into(), Source::Image("a.png".into()));
        page.regions.push(Region {
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: None,
            confidence: Some(0.95),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "12.5".into(),
            kind: Kind::Value,
            rect: BoxN {
                x: 30.0 / 1600.0,
                y: 25.0 / 900.0,
                w: 50.0 / 1600.0,
                h: 40.0 / 900.0,
            },
        });
        for factor in [1, 2] {
            let mut scaled = imageops::resize(
                &img,
                1600 * factor,
                900 * factor,
                imageops::FilterType::Nearest,
            );
            apply_area_filter(
                &mut scaled,
                &page,
                &heuristic_settings(),
                &[],
                &[],
                &[false],
            );
            assert_eq!(scaled.get_pixel(51 * factor, 36 * factor).0, [192; 3]);
            assert_eq!(scaled.get_pixel(46 * factor, 55 * factor).0, [25; 3]);
        }
    }

    #[test]
    fn dark_boost_only_darkens_below_luma_110_preserving_canvas_and_faceplates() {
        let mut img = RgbImage::from_pixel(20, 20, Rgb([192, 192, 192]));
        img.put_pixel(5, 5, Rgb([221, 221, 221]));
        img.put_pixel(10, 10, Rgb([50, 50, 50]));
        apply_dark_boost(&mut img, 80, [192; 3]);
        assert_eq!(img.get_pixel(2, 2).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(5, 5).0, [221, 221, 221]);
        assert!(img.get_pixel(10, 10).0[0] < 45);
    }

    #[test]
    fn grayscale_guard_neutralizes_low_saturation_fringe_preserving_strong_colors() {
        let mut img = RgbImage::from_pixel(20, 20, Rgb([192, 192, 192]));
        img.put_pixel(5, 5, Rgb([180, 150, 150])); // sat = 30 -> neutralized
        img.put_pixel(10, 10, Rgb([220, 40, 40])); // sat = 180 -> kept
        apply_grayscale_guard(&mut img, [192; 3]);
        let g = img.get_pixel(5, 5).0;
        assert_eq!(g[0], g[1]);
        assert_eq!(g[1], g[2]);
        assert_eq!(img.get_pixel(10, 10).0, [220, 40, 40]);
    }

    #[test]
    fn post_processing_pipeline_unsharp_preserves_1px_lines_without_halos() {
        let img = RgbImage::from_fn(60, 60, |x, _| Rgb([if x == 30 { 35 } else { 192 }; 3]));
        let settings = Settings {
            dark_boost: 30,
            sharpness: true,
            detail: 45,
            unsharp_radius: 1.1,
            ..heuristic_settings()
        };
        let (out, rep) = fit_with_report(&img, (120, 120), [192, 192, 192], &settings);
        assert!(rep.upscaled);
        assert!(!rep.filters_applied.is_empty());
        // Vertical line at center stays dark and crisp, distant background snapped to #C0C0C0
        assert!(out.get_pixel(60, 60).0[0] < 60);
        assert_eq!(out.get_pixel(10, 10).0, [192, 192, 192]);
    }

    #[test]
    fn zero_dimension_crop_and_fit_never_panic() {
        let empty = DynamicImage::ImageRgb8(RgbImage::new(0, 0));
        let cropped = crop(&empty, BoxN::default());
        assert_eq!(cropped.width(), 0);
        let (out, _rep) = fit_with_report(
            &RgbImage::new(0, 0),
            (0, 0),
            [192, 192, 192],
            &heuristic_settings(),
        );
        assert_eq!(out.dimensions(), (1, 1));
    }

    #[test]
    fn post_filters_guard_nan_radius_and_preserve_tinted_background() {
        let settings = Settings {
            experion_monochrome: true,
            sharpness: true,
            detail: 50,
            unsharp_radius: f32::NAN,
            ..heuristic_settings()
        };
        let mut tinted = RgbImage::from_pixel(32, 32, Rgb([40, 80, 140]));
        apply_post_filters_proxy(&mut tinted, [40, 80, 140], &settings, false);
        assert_eq!(tinted.get_pixel(16, 16).0, [40, 80, 140]);

        let mut neutral = RgbImage::from_pixel(32, 32, Rgb([192, 192, 192]));
        neutral.put_pixel(10, 10, Rgb([180, 150, 150]));
        apply_post_filters_proxy(&mut neutral, [192, 192, 192], &settings, false);
        let p = neutral.get_pixel(10, 10).0;
        assert_eq!(p[0], p[1]);
        assert_eq!(p[1], p[2]);
    }
}
