//! Bounded red warning icons beside valves or in proved discrete fields.
//! Require a recognized source context, solid fill, central mark and closed rim.
use super::last_good;
#[cfg(test)]
use crate::model::Page;
use crate::{
    model::{BoxN, Kind},
    pixel_ops::{color_dist, luma, median_rgb_of, px_sat},
};
use image::{imageops, Rgb, RgbImage};

pub(crate) fn source_alert_boxes(image: &RgbImage, regions: &[crate::model::Region]) -> Vec<BoxN> {
    SourceAlerts::capture(image, regions)
        .0
        .into_iter()
        .map(|i| i.bounds)
        .collect()
}

pub(crate) struct SourceAlerts(Vec<Icon>);
impl SourceAlerts {
    pub(crate) fn capture(image: &RgbImage, regions: &[crate::model::Region]) -> Self {
        Self(detect_regions(image, regions, BoxN::default()))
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

mod clipped_cyan;
mod inset;
pub(crate) use inset::{compressed_inset, erase_compressed_inset};

#[derive(Clone)]
pub(crate) struct Icon {
    pub bounds: BoxN,
    pub pixels: Vec<(u32, u32)>,
    pub background: [u8; 3],
}
impl Icon {
    pub fn erase(&self, img: &mut RgbImage) {
        for &(x, y) in &self.pixels {
            img.put_pixel(x, y, Rgb(self.background));
        }
    }
    pub fn remains(&self, img: &RgbImage) -> bool {
        let remaining = self
            .pixels
            .iter()
            .filter(|&&(x, y)| color_dist(img.get_pixel(x, y).0, self.background) > 16.)
            .count();
        remaining >= 3 && remaining * 100 >= self.pixels.len() * 12
    }
}

#[cfg(test)]
pub(crate) fn detect(img: &RgbImage, page: &Page) -> Vec<Icon> {
    detect_regions(img, &page.regions, page.crop)
}

// An icon proved on the native source was erased before the numeric pass.
// Searching its now blank slot again can select the saturated left wall.
pub(crate) fn already_cleared(icons: &[Icon], number: BoxN, (w, h): (u32, u32)) -> bool {
    let (x, t, _, d) = number.to_pixel_rect(w, h);
    icons.iter().any(|icon| {
        let (l, y, r, b) = icon.bounds.to_pixel_rect(w, h);
        let side = (r - l).max(b - y);
        r <= x
            && x - r <= 3 * side
            && x - r >= side / 2
            && (y + b).abs_diff(t + d) <= side / 2
            && (d - t) * 2 >= side
    })
}

pub(crate) fn detect_regions(
    img: &RgbImage,
    regions: &[crate::model::Region],
    crop: BoxN,
) -> Vec<Icon> {
    detect_for_cleanup(img, regions, crop).0
}

// A short line can lose one lead behind a colored frame or the valve.
// Prove its visible band using neutral source flanks outside the *existing*
// icon bounds plus a nearby uninterrupted same-tone source stroke. This is
// preservation only: it neither widens erasure nor invents an occluded link.
fn visible_short_crossings(
    image: &RgbImage,
    bounds: [u32; 4],
    halo: u32,
    background: [u8; 3],
) -> [Vec<Option<[u8; 3]>>; 2] {
    std::array::from_fn(|axis| {
        let [x0, y0, x1, y1] = bounds;
        let (a, b, c, d, width, height) = if axis == 0 {
            (x0, y0, x1, y1, image.width(), image.height())
        } else {
            (y0, x0, y1, x1, image.height(), image.width())
        };
        let pixel = |x, y| {
            if axis == 0 {
                image.get_pixel(x, y).0
            } else {
                image.get_pixel(y, x).0
            }
        };
        let same = |p, q| color_dist(p, q) <= 8.;
        let reach = halo + 2;
        let empty = || vec![None; (d - b + 1) as usize];
        if a < 2 || c + 2 >= width {
            return empty();
        }
        let candidates: Vec<_> = (b..=d)
            .map(|y| {
                let shade = pixel(a - 1, y);
                if px_sat(shade) > 24
                    || color_dist(shade, background) <= 3.
                    || !(1..=2)
                        .all(|n| same(pixel(a - n, y), shade) && same(pixel(c + n, y), shade))
                {
                    return None;
                }
                // A broad field is not a thin pipe. Both source leads must have
                // contrasting flanks on each side of this bounded stroke band.
                let flanked = |x| {
                    (y.saturating_sub(reach)..y).any(|j| !same(pixel(x, j), shade))
                        && (y + 1..(y + reach + 1).min(height)).any(|j| !same(pixel(x, j), shade))
                };
                (flanked(a - 1) && flanked(c + 1)).then_some(shade)
            })
            .collect();
        let solid: Vec<_> = candidates
            .iter()
            .enumerate()
            .map(|(index, &shade)| {
                shade.filter(|&shade| (a..=c).all(|x| same(pixel(x, b + index as u32), shade)))
            })
            .collect();
        candidates
            .iter()
            .enumerate()
            .map(|(index, &shade)| {
                shade.filter(|&shade| {
                    let pad = (halo + 1) as usize;
                    solid[index.saturating_sub(pad)..(index + pad + 1).min(solid.len())]
                        .iter()
                        .any(|witness| witness.is_some_and(|w| same(w, shade)))
                })
            })
            .collect()
    })
}

/// Paired HH/LL warning slots must retain their original colour connectivity
/// until the frame classifier has inspected the source. The split separates
/// those rectangular slots from ordinary independent alarm icons.
pub(crate) fn detect_for_cleanup(
    img: &RgbImage,
    regions: &[crate::model::Region],
    crop: BoxN,
) -> (Vec<Icon>, usize) {
    let (w, h) = img.dimensions();
    let tone = crate::cv::Tone::new(img);
    let protected: Vec<_> = regions
        .iter()
        .filter(|r| {
            matches!(
                r.kind,
                Kind::Protect | Kind::Tag | Kind::Unit | Kind::Alarm | Kind::Interlock
            ) || (r.manual && !r.remove)
                || r.review_choice == Some(crate::model::ReviewChoice::Keep)
                || (r.kind == Kind::Label
                    && r.text.chars().filter(|c| c.is_alphabetic()).count() >= 3
                    && crate::numeric::discrete_marker_hint(&r.text).is_none())
        })
        .filter_map(|r| r.rect.clipped_local(crop))
        .collect();
    let red = crate::cv::is_red;
    let dark = |x: u32, y: u32| {
        let p = img.get_pixel(x, y).0;
        px_sat(p) <= 24 && tone.luma(p) <= 140
    };
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut flood = crate::cv::components::FloodFill::default();
    for tag in regions.iter().filter(|r| {
        r.kind == Kind::Tag
            && r.confidence.unwrap_or(0.) >= 0.85
            && (crate::model::is_valve_tag(&r.text.to_ascii_uppercase())
                || crate::ocr::is_digital_state_tag(&r.text)
                || crate::ocr::is_measurement_tag(&r.text))
    }) {
        let Some(local) = tag.rect.clipped_local(crop) else {
            continue;
        };
        let (tx, ty, ex, ey) = local.to_pixel_rect(w, h);
        let glyph = (ey - ty).max(5);
        let center = (tx + ex) / 2;
        let mut searches = if crate::model::is_valve_tag(&tag.text.to_ascii_uppercase()) {
            vec![(
                center.saturating_sub(glyph * 4),
                ey.min(h),
                (center + glyph * 4).min(w),
                (ey + glyph * 5).min(h),
            )]
        } else {
            Vec::new()
        };
        if crate::ocr::is_measurement_tag(&tag.text) {
            for reading in regions.iter().filter(|r| {
                r.confidence.unwrap_or(0.) >= 0.85
                    && matches!(r.kind, Kind::Value | Kind::Label)
                    && crate::numeric::parse_numeric_reading(&r.text).is_some()
            }) {
                let Some(rect) = reading.rect.clipped_local(crop) else {
                    continue;
                };
                if rect.y < local.y
                    || rect.y - local.y > rect.h.max(local.h) * 5.
                    || (rect.x + rect.w * 0.5 - local.x - local.w * 0.5).abs() * w as f32
                        > glyph as f32 * 6.
                {
                    continue;
                }
                if !reading.manual
                    && reading.independently_confirmed
                    && reading.confidence.unwrap_or_default() >= 0.95
                    && reading.authorized_for_removal()
                {
                    if let Some(icon) = clipped_cyan::detect(img, rect, regions, crop) {
                        if seen.insert(icon.bounds.to_pixel_rect(w, h)) {
                            found.push(icon);
                        }
                    }
                }
                if let Some(field) = crate::ocr::discrete_fields::bright_frame(img, rect) {
                    searches.push(field.to_pixel_rect(w, h));
                }
            }
        }
        for state in regions.iter().filter(|r| {
            crate::ocr::is_digital_state_tag(&tag.text)
                && matches!(r.kind, Kind::Status | Kind::Label)
                && crate::numeric::discrete_marker_hint(&r.text).is_some()
        }) {
            let Some(rect) = state.rect.clipped_local(crop) else {
                continue;
            };
            if rect.y < local.y
                || (rect.y - local.y) * h as f32 > (glyph as f32) * 4.
                || (rect.x + rect.w * 0.5 - local.x - local.w * 0.5).abs() * w as f32
                    > glyph as f32 * 6.
            {
                continue;
            }
            let hint = crate::numeric::discrete_marker_hint(&state.text).unwrap();
            if let Some(field) = crate::ocr::digital_state_field(
                img,
                if hint.eq_ignore_ascii_case("TRIF") {
                    "TRIP"
                } else {
                    hint
                },
                rect,
                std::iter::once(local),
            ) {
                searches.push(field.to_pixel_rect(w, h));
            }
        }
        searches.sort_unstable();
        searches.dedup();
        for (x0, y0, x1, y1) in searches {
            let (cw, ch) = ((x1 - x0) as usize, (y1 - y0) as usize);
            let mut visited = vec![false; cw * ch];
            for y in 0..ch {
                for x in 0..cw {
                    if visited[y * cw + x] || !red(img.get_pixel(x0 + x as u32, y0 + y as u32).0) {
                        continue;
                    }
                    let cc = flood.take((cw, ch), (x, y), &mut visited, 1, |xx, yy, dx, dy| {
                        dx.abs() + dy.abs() == 1
                            && red(img.get_pixel(x0 + xx as u32, y0 + yy as u32).0)
                    });
                    let (a, b, c, d) = cc.bounds;
                    let (bw, bh) = ((c - a + 1) as u32, (d - b + 1) as u32);
                    if bw.min(bh) < 4
                        || bw.max(bh) > glyph * 2
                        || bw * 4 < bh * 3
                        || bh * 4 < bw * 3
                        || cc.points.len() * 100 < (bw * bh) as usize * 55
                    {
                        continue;
                    }
                    let (left, top, right, bottom) =
                        (x0 + a as u32, y0 + b as u32, x0 + c as u32, y0 + d as u32);
                    if !seen.insert((left, top, right, bottom)) {
                        continue;
                    }
                    let mut mark = Vec::new();
                    for yy in top + bh / 6..bottom - bh / 6 {
                        for xx in left + bw / 6..right - bw / 6 {
                            if dark(xx, yy) {
                                mark.push((xx, yy));
                            }
                        }
                    }
                    let Some(mx0) = mark.iter().map(|p| p.0).min() else {
                        continue;
                    };
                    let mx1 = mark.iter().map(|p| p.0).max().unwrap();
                    let my0 = mark.iter().map(|p| p.1).min().unwrap();
                    let my1 = mark.iter().map(|p| p.1).max().unwrap();
                    if mark.len() < 2
                        || (mx1 - mx0 + 1) * 100 > bw * 38
                        || (my1 - my0 + 1) * 100 < bh * 35
                        || ((mx0 + mx1) / 2).abs_diff((left + right) / 2) * 100 > bw * 20
                    {
                        continue;
                    }
                    let halo = (bw.min(bh) / 6).clamp(1, 8);
                    let reach = |side: usize| {
                        let mut depth = 0;
                        for distance in 1..=halo {
                            let hits = match side {
                                0 => (top + bh / 5..=bottom - bh / 5)
                                    .filter(|&y| left >= distance && dark(left - distance, y))
                                    .count(),
                                1 => (top + bh / 5..=bottom - bh / 5)
                                    .filter(|&y| right + distance < w && dark(right + distance, y))
                                    .count(),
                                2 => (left + bw / 5..=right - bw / 5)
                                    .filter(|&x| top >= distance && dark(x, top - distance))
                                    .count(),
                                _ => (left + bw / 5..=right - bw / 5)
                                    .filter(|&x| {
                                        bottom + distance < h && dark(x, bottom + distance)
                                    })
                                    .count(),
                            };
                            let span = if side < 2 {
                                bh - 2 * (bh / 5)
                            } else {
                                bw - 2 * (bw / 5)
                            };
                            if hits * 100 < (span as usize) * 60 {
                                break;
                            }
                            depth = distance;
                        }
                        depth
                    };
                    let edges = [reach(0), reach(1), reach(2), reach(3)];
                    if edges.contains(&0) {
                        continue;
                    }
                    let (a, b, c, d) = (
                        left.saturating_sub(edges[0] + 1),
                        top.saturating_sub(edges[2] + 1),
                        (right + edges[1] + 1).min(w - 1),
                        (bottom + edges[3] + 1).min(h - 1),
                    );
                    let bounds = BoxN {
                        x: a as f32 / w as f32,
                        y: b as f32 / h as f32,
                        w: (c - a + 1) as f32 / w as f32,
                        h: (d - b + 1) as f32 / h as f32,
                    };
                    if protected.iter().any(|r| r.iou(bounds) > 0.) {
                        continue;
                    }
                    let mut samples = Vec::new();
                    for yy in b.saturating_sub(3)..=(d + 3).min(h - 1) {
                        for xx in a.saturating_sub(3)..=(c + 3).min(w - 1) {
                            if xx >= a && xx <= c && yy >= b && yy <= d {
                                continue;
                            }
                            let p = img.get_pixel(xx, yy).0;
                            if px_sat(p) < 15 && tone.luma(p) >= 160 {
                                samples.push(p);
                            }
                        }
                    }
                    if samples.is_empty() {
                        continue;
                    }
                    let background = median_rgb_of(&samples, tone.canvas());
                    let crossings = visible_short_crossings(img, [a, b, c, d], halo, background);
                    let mut pixels = Vec::new();
                    for yy in b..=d {
                        for xx in a..=c {
                            // Keep an existing pipe that runs through the warning's rim.
                            let rim = img.get_pixel(xx, yy).0;
                            // A warning can sit flush against a gray PV rail.
                            // A uniform run continuing beyond the icon is
                            // part of the frame, including its inner edge.
                            if (141..=178).contains(&tone.luma(rim))
                                && px_sat(rim) <= 10
                                && (xx.saturating_sub(bw)..xx)
                                    .rev()
                                    .take_while(|&x| img.get_pixel(x, yy).0 == rim)
                                    .count()
                                    + (xx..(xx + bw).min(w))
                                        .take_while(|&x| img.get_pixel(x, yy).0 == rim)
                                        .count()
                                    >= (bw + bw / 3) as usize
                            {
                                continue;
                            }
                            let line = dark(xx, yy)
                                && (((xx.saturating_sub(bw * 2)..xx)
                                    .rev()
                                    .take_while(|&x| dark(x, yy))
                                    .count()
                                    + (xx..(xx + bw * 2).min(w))
                                        .take_while(|&x| dark(x, yy))
                                        .count()
                                    >= bw as usize * 2)
                                    || ((yy.saturating_sub(bh * 2)..yy)
                                        .rev()
                                        .take_while(|&y| dark(xx, y))
                                        .count()
                                        + (yy..(yy + bh * 2).min(h))
                                            .take_while(|&y| dark(xx, y))
                                            .count()
                                        >= bh as usize * 2));
                            let pixel = img.get_pixel(xx, yy).0;
                            let short_line = (xx < left || xx > right || yy < top || yy > bottom)
                                && [
                                    crossings[0][(yy - b) as usize],
                                    crossings[1][(xx - a) as usize],
                                ]
                                .into_iter()
                                .any(|witness| witness.is_some_and(|w| color_dist(w, pixel) <= 8.));
                            if !line && !short_line && color_dist(pixel, background) > 3. {
                                pixels.push((xx, yy));
                            }
                        }
                    }
                    if !pixels.is_empty() {
                        found.push(Icon {
                            bounds,
                            pixels,
                            background,
                        });
                    }
                }
            }
        }
    }
    for icon in last_good::detect(img, regions, crop) {
        if !found.iter().any(|i| i.bounds.iou(icon.bounds) > 0.) {
            found.push(icon);
        }
    }
    let split = found.len();
    for icon in inset::paired_limit(img, regions, crop) {
        if !found.iter().any(|i| i.bounds.iou(icon.bounds) > 0.) {
            found.push(icon);
        }
    }
    (found, split)
}

pub(crate) fn erase_paired(
    img: &mut RgbImage,
    icons: &[Icon],
    reference: &mut crate::experion_theme::BorderReference,
) {
    if icons.is_empty() {
        return;
    }
    // The paired detector owns an exact solid rectangular patch, with no
    // rounding through normalized coordinates. Never paste old rim colours
    // back into that patch during the subsequent border pass.
    reference.exclude(|x, y| {
        icons.iter().any(|icon| {
            let Some(&(l, t)) = icon.pixels.first() else {
                return false;
            };
            let &(r, b) = icon.pixels.last().unwrap();
            l <= x && x <= r && t <= y && y <= b
        })
    });
    for icon in icons {
        icon.erase(img);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::{Region, Source};
    pub(crate) fn fixture() -> (RgbImage, Page) {
        let mut img = RgbImage::from_pixel(400, 240, Rgb([192; 3]));
        for x in 0..400 {
            img.put_pixel(x, 120, Rgb([80; 3]));
        }
        for y in 127..151 {
            for x in 160..184 {
                img.put_pixel(
                    x,
                    y,
                    Rgb(if x == 160 || x == 183 || y == 127 || y == 150 {
                        [20; 3]
                    } else {
                        [250, 35, 35]
                    }),
                );
            }
        }
        for y in 132..141 {
            img.put_pixel(172, y, Rgb([20; 3]));
        }
        img.put_pixel(172, 145, Rgb([20; 3]));
        // Neighboring valve and safety plate must be byte-for-byte preserved.
        for y in 110..132 {
            img.put_pixel(196 + (y - 110) / 2, y, Rgb([30; 3]));
        }
        let mut page = Page::new(0, "valve".into(), Source::Image("unused.png".into()));
        page.regions.push(Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Tag,
            text: "BDV-1001".into(),
            rect: BoxN {
                x: 0.4,
                y: 0.35,
                w: 0.2,
                h: 0.07,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        });
        (img, page)
    }
    #[test]
    fn dark_red_source_warnings_use_the_same_palette_proof_as_color_qa() {
        for fill in [[142, 29, 21], [136, 20, 20], [250, 35, 35]] {
            let (mut source, page) = fixture();
            for p in source.pixels_mut() {
                if crate::cv::is_red(p.0) {
                    p.0 = fill;
                }
            }
            let icons = detect(&source, &page);
            assert_eq!(icons.len(), 1, "sourcefill{fill:?}");
            let mut after = source.clone();
            icons[0].erase(&mut after);
            assert!(!icons[0].remains(&after));
            for (x, y, p) in source.enumerate_pixels() {
                if !(160..184).contains(&x) || !(127..151).contains(&y) {
                    assert_eq!(after.get_pixel(x, y), p, "contour{x},{y}");
                }
            }
            for variant in 0..4 {
                let mut image = source.clone();
                let mut guarded = page.clone();
                match variant {
                    0 => {
                        for y in 131..147 {
                            for x in 170..175 {
                                image.put_pixel(x, y, Rgb(fill));
                            }
                        }
                    }
                    1 => {
                        for y in 127..151 {
                            for x in [160, 183] {
                                image.put_pixel(x, y, Rgb(fill));
                            }
                        }
                    }
                    2 => {
                        for p in image.pixels_mut() {
                            if crate::cv::is_red(p.0) {
                                p.0 = [142; 3];
                            }
                        }
                    }
                    _ => {
                        let mut keep = guarded.regions[0].clone();
                        keep.uid = crate::model::new_region_id();
                        keep.kind = Kind::Protect;
                        keep.rect = icons[0].bounds;
                        guarded.regions.push(keep);
                    }
                }
                assert!(
                    detect(&image, &guarded).is_empty(),
                    "negative{variant}/{fill:?}"
                );
            }
        }
    }
    #[test]
    fn panel_warning_is_removed_instead_of_turning_gray_and_field_borders_survive() {
        let (mut source, mut page) = fixture();
        page.regions[0].text = "PS-1001".into();
        // The warning can be far left of the status text within one field.
        for y in 120..160 {
            for x in 140..380 {
                if !(160..184).contains(&x) || !(127..151).contains(&y) {
                    source.put_pixel(
                        x,
                        y,
                        Rgb([if x == 140 || x == 379 || y == 120 || y == 159 {
                            128
                        } else {
                            221
                        }; 3]),
                    );
                }
            }
        }
        let mut state = page.regions[0].clone();
        state.uid = crate::model::new_region_id();
        state.kind = Kind::Label;
        state.text = "ALARM".into();
        state.rect = BoxN {
            x: 250. / 400.,
            y: 130. / 240.,
            w: 90. / 400.,
            h: 20. / 240.,
        };
        page.regions.push(state);
        let mut marker_reading = page.regions[1].clone();
        marker_reading.uid = crate::model::new_region_id();
        marker_reading.text = "0 ALARM".into();
        marker_reading.rect = BoxN {
            x: 155. / 400.,
            y: 125. / 240.,
            w: 195. / 400.,
            h: 31. / 240.,
        };
        page.regions.push(marker_reading);
        let icons = detect(&source, &page);
        assert_eq!(
            icons.len(),
            1,
            "A source-proved panel warning needs no valve anchor"
        );
        let mut patch = imageops::crop_imm(&source, 150, 125, 210, 32).to_image();
        crate::ocr::valve_alarms::SourceAlerts::capture(&source, &page.regions)
            .erase_patch(&mut patch, (150, 125));
        for (x, y, pixel) in patch.enumerate_pixels() {
            let (gx, gy) = (x + 150, y + 125);
            assert_eq!(
                pixel.0,
                if (160..184).contains(&gx) && (127..151).contains(&gy) {
                    [221; 3]
                } else {
                    source.get_pixel(gx, gy).0
                },
                "Recognition copy offset {gx},{gy}"
            );
        }
        let mut gray = source.clone();
        for &(x, y) in &icons[0].pixels {
            gray.put_pixel(x, y, Rgb([80; 3]));
        }
        assert!(
            icons[0].remains(&gray),
            "Grayscale alone cannot resolve an active warning"
        );
        icons[0].erase(&mut gray);
        assert!(!icons[0].remains(&gray));
        assert_eq!(icons[0].background, [221; 3]);
        for (x, y, pixel) in source.enumerate_pixels() {
            if !(160..184).contains(&x) || !(127..151).contains(&y) {
                assert_eq!(gray.get_pixel(x, y), pixel, "Frame/neighbor {x},{y}");
            }
        }
        let mut guard = page.regions[1].clone();
        guard.kind = Kind::Protect;
        guard.rect = icons[0].bounds;
        page.regions.push(guard);
        assert!(detect(&source, &page).is_empty());
        page.regions.pop();
        page.regions[0].text = "PI-1001".into();
        assert!(
            detect(&source, &page).is_empty(),
            "A measurement label is not a discrete-field anchor"
        );
        page.regions.truncate(2);
        page.regions[1].kind = Kind::Value;
        page.regions[1].text = "12.34 barg".into();
        assert_eq!(
            detect(&source, &page).len(),
            1,
            "A real numeric field supplies its own independent alert context"
        );
        page.regions[1].text = "12.34 volts unknown".into();
        assert!(
            detect(&source, &page).is_empty(),
            "Prose cannot authorize an alert through a measurement tag alone"
        );
    }
    #[test]
    fn closed_warning_is_erased_completely_and_preserves_valve_pipe_and_manual_keep() {
        let (mut image, mut page) = fixture();
        let original = image.clone();
        let icons = detect(&image, &page);
        assert_eq!(icons.len(), 1);
        icons[0].erase(&mut image);
        for y in 0..240 {
            for x in 0..400 {
                assert_eq!(
                    image.get_pixel(x, y),
                    if (160..184).contains(&x) && (127..151).contains(&y) {
                        &Rgb([192; 3])
                    } else {
                        original.get_pixel(x, y)
                    }
                );
            }
        }
        assert!(!icons[0].remains(&image));
        let mut keep = page.regions[0].clone();
        keep.kind = Kind::Protect;
        keep.rect = BoxN {
            x: 0.39,
            y: 0.52,
            w: 0.08,
            h: 0.12,
        };
        page.regions.push(keep);
        assert!(detect(&original, &page).is_empty());
        page.regions.pop();
        page.regions[0].text = "PBA-1001".into();
        assert!(detect(&original, &page).is_empty());
    }
    #[test]
    fn unframed_or_unmarked_red_squares_are_preserved() {
        let (mut image, page) = fixture();
        for y in 127..151 {
            for x in 160..184 {
                image.put_pixel(x, y, Rgb([250, 35, 35]));
            }
        }
        assert!(detect(&image, &page).is_empty());
    }

    #[test]
    fn vertical_pipe_touching_warning_rim_survives_the_complete_erasure() {
        let (mut image, page) = fixture();
        for y in 60..220 {
            image.put_pixel(160, y, Rgb([20; 3]));
        }
        let original = image.clone();
        let icons = detect(&image, &page);
        assert_eq!(icons.len(), 1);
        icons[0].erase(&mut image);
        for y in 60..220 {
            assert_eq!(image.get_pixel(160, y), original.get_pixel(160, y));
        }
        assert_eq!(image.get_pixel(172, 135).0, [192; 3]);
    }
    #[test]
    fn a_short_pipe_of_another_tone_is_not_absorbed_into_the_warning_rim() {
        for rim in [0u8, 20, 40] {
            for pipe in [rim, 70u8, 95, 120] {
                let (mut image, page) = fixture();
                for y in 127..151 {
                    for x in 160..184 {
                        if x == 160 || x == 183 || y == 127 || y == 150 {
                            image.put_pixel(x, y, Rgb([rim; 3]));
                        }
                    }
                }
                // The left lead is occluded by a colored frame and the
                // right one ends at a valve. This run cannot meet the old
                // long-line predicate, but its visible source is still pipe.
                for y in 124..127 {
                    for x in 147..154 {
                        image.put_pixel(x, y, Rgb([255, 0, 255]));
                    }
                    for x in 154..190 {
                        image.put_pixel(x, y, Rgb([pipe; 3]));
                    }
                }
                let source = image.clone();
                let icons = detect(&image, &page);
                assert_eq!(icons.len(), 1, "rim{rim},pipe{pipe}");
                icons[0].erase(&mut image);
                for (x, y, original) in source.enumerate_pixels() {
                    let expected = if (160..184).contains(&x) && (127..151).contains(&y) {
                        [192; 3]
                    } else {
                        original.0
                    };
                    assert_eq!(
                        image.get_pixel(x, y).0,
                        expected,
                        "rim{rim},pipe{pipe},at{x},{y}"
                    );
                }
                assert!(!icons[0].remains(&image));
            }
        }
    }

    #[test]
    fn equal_tone_pipes_still_need_geometry_and_a_dark_canvas_does_not_supply_a_light_surface() {
        let (mut image, page) = fixture();
        for y in 124..127 {
            for x in 0..400 {
                image.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        let source = image.clone();
        let icons = detect(&image, &page);
        assert_eq!(icons.len(), 1);
        icons[0].erase(&mut image);
        for y in 124..127 {
            for x in 0..400 {
                assert_eq!(image.get_pixel(x, y), source.get_pixel(x, y));
            }
        }
        assert_eq!(image.get_pixel(172, 135).0, [192; 3]);
        let (mut dark, page) = fixture();
        for pixel in dark.pixels_mut() {
            if pixel.0 == [192; 3] {
                pixel.0 = [60; 3];
            }
        }
        assert!(detect(&dark, &page).is_empty());
    }

    #[test]
    fn a_complete_antialias_rim_is_erased_but_does_not_own_a_crossing_same_shade_pipe() {
        for (aa, crossing, mixed) in [95u8, 163, 185, 205].into_iter().flat_map(|aa| {
            [false, true]
                .into_iter()
                .flat_map(move |crossing| [false, true].map(|mixed| (aa, crossing, mixed)))
        }) {
            let (mut image, page) = fixture();
            for y in 126..152 {
                for x in 159..185 {
                    if x == 159 || x == 184 || y == 126 || y == 151 {
                        image.put_pixel(x, y, Rgb([aa; 3]));
                    }
                }
            }
            if mixed {
                for (x, y) in [
                    (159, 127),
                    (160, 126),
                    (183, 126),
                    (184, 127),
                    (159, 150),
                    (160, 151),
                    (183, 151),
                    (184, 150),
                ] {
                    image.put_pixel(x, y, Rgb([95; 3]));
                }
            }
            if crossing {
                for y in 124..127 {
                    for x in 147..154 {
                        image.put_pixel(x, y, Rgb([255, 0, 255]));
                    }
                    for x in 154..190 {
                        image.put_pixel(x, y, Rgb([aa; 3]));
                    }
                }
            }
            let source = image.clone();
            let icons = detect(&image, &page);
            assert_eq!(icons.len(), 1);
            icons[0].erase(&mut image);
            for (x, y, original) in source.enumerate_pixels() {
                let pipe = crossing && (154..190).contains(&x) && (124..127).contains(&y);
                let rim_and_core = (159..185).contains(&x) && (126..152).contains(&y);
                let expected = if rim_and_core && !pipe {
                    [192; 3]
                } else {
                    original.0
                };
                assert_eq!(
                    image.get_pixel(x, y).0,
                    expected,
                    "aa{aa},crossing{crossing},mixed{mixed},at{x},{y}"
                );
            }
            assert!(!icons[0].remains(&image));
        }
    }
}
