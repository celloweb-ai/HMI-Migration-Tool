//! Semantic safety policy shared by OCR, pixel cleanup and final rendering.
use crate::model::{BoxN, Kind, Page, Region, Settings};
use image::{Rgb, RgbImage};
use serde::{Deserialize, Serialize};

pub(crate) mod compressed_plate;
mod mos_corner;
mod red_seal;
mod valve_plate;
pub(crate) use valve_plate::align_ambiguous_seals;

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

/// Source evidence is independent of a later keep/remove decision. Choosing an
/// action marks the region manual; it must not discard unchanged slot evidence.
pub(crate) fn proven_active_alarm(region: &Region) -> bool {
    region.kind == Kind::ActiveAlarm
        && region.independently_confirmed
        && region.rect.valid()
        && matches!(region.text.as_str(), "L" | "LL" | "H" | "HH")
}

pub fn active_alarm(region: &Region) -> bool {
    proven_active_alarm(region)
        && region.remove
        && region.removal_requested
        && !matches!(
            region.review_choice,
            Some(crate::model::ReviewChoice::Keep | crate::model::ReviewChoice::Pending)
        )
}

pub fn is_safety(region: &Region) -> bool {
    if active_alarm(region) {
        return false;
    }
    matches!(region.kind, Kind::Interlock | Kind::Alarm)
        || preserved_badge(region)
        || (region.kind != Kind::Unit && semantic_kind(&region.text).is_some())
}

pub fn confirmed(region: &Region) -> bool {
    region.manual || region.independently_confirmed || region.confidence.unwrap_or(0.) >= 0.85
}

/// Alarm limit annotations remain part of the source background. A liter
/// engineering unit spelled "L" is governed by the unit policy separately.
pub fn preserved_alarm_limit(region: &Region) -> bool {
    !active_alarm(region)
        && region.kind != Kind::Unit
        && semantic_kind(&region.text) == Some(Kind::Alarm)
}

/// Integrated override identifiers are retained even when an old session
/// asked to erase them. Never infer an identifier from an embedded word.
pub(crate) fn override_badge(text: &str) -> bool {
    matches!(
        text.trim().to_ascii_uppercase().as_str(),
        "MOS" | "MSUO" | "ASUO"
    )
}

/// Override and controller identifiers retain dark lettering on a light plate.
pub fn preserved_badge(region: &Region) -> bool {
    !matches!(region.kind, Kind::Unit | Kind::Protect) && {
        let text = region.text.trim().to_ascii_uppercase();
        matches!(text.as_str(), "MOS" | "UCP" | "LCP")
            || (matches!(text.as_str(), "MSUO" | "ASUO")
                && region.review_choice != Some(crate::model::ReviewChoice::Pending))
            || text
                .strip_prefix("UCP-")
                .or_else(|| text.strip_prefix("LCP-"))
                .is_some_and(|tail| {
                    !tail.is_empty()
                        && tail.len() <= 32
                        && tail.chars().all(|c| c.is_ascii_alphanumeric())
                        && tail.chars().any(|c| c.is_ascii_digit())
                })
    }
}

fn uniform_plate(region: &Region) -> bool {
    preserved_badge(region) || semantic_kind(&region.text) == Some(Kind::Interlock)
}

pub fn removable(region: &Region, settings: &Settings) -> bool {
    // A seal identifier is never erased, including under explicit color neutralization.
    if region.kind == Kind::Interlock
        || semantic_kind(&region.text) == Some(Kind::Interlock)
        || preserved_alarm_limit(region)
        || preserved_badge(region)
    {
        return false;
    }
    !settings.preserve_static_labels
        && (settings.remove_dynamic_status
            || region.review_choice == Some(crate::model::ReviewChoice::Remove))
        && region.remove
        && confirmed(region)
}

#[derive(Clone, Debug, Serialize)]
pub struct SafetyRecord {
    pub uid: u64,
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
    shared_mos_frame: Option<(u32, u32, u32, u32)>,
    red_seal: Option<red_seal::RedSeal>,
}

fn should_neutralize(snapshot: &Snapshot, settings: &Settings, badge: &InactiveBadge) -> bool {
    let region = &snapshot.region;
    if preserved_badge(region) {
        return confirmed(region)
            || (snapshot.shared_mos_frame.is_some()
                && override_badge(&region.text)
                && region.confidence.unwrap_or_default() >= 0.72);
    }
    (region.kind == Kind::Interlock || semantic_kind(&region.text) == Some(Kind::Interlock))
        && !(region.manual && !region.remove)
        && ((settings.safety_seals == SealPolicy::Neutralize && confirmed(region))
            || (settings.remove_dynamic_status
                && (confirmed(region) || region.confidence.unwrap_or(0.) >= 0.72)
                && ((uniform_plate(region) && badge.framed)
                    || badge.fill.is_some_and(|p| {
                        crate::processing::px_sat(p) <= 18
                            || (region
                                .text
                                .trim()
                                .trim_matches(['[', ']', '(', ')'])
                                .eq_ignore_ascii_case("PSD")
                                && p[0] > p[1].saturating_add(40)
                                && p[0] > p[2].saturating_add(40))
                    }))))
}

/// Render a white-on-color active badge as dark ink on its neutral surrounding
/// surface. Grayscale alone would retain the dark, filled appearance of a trip.
struct InactiveBadge {
    surface: [u8; 3],
    fill: Option<[u8; 3]>,
    bounds: (u32, u32, u32, u32),
    spans: Vec<Option<(u32, u32)>>,
    framed: bool,
    neutral_badge: bool,
    badge_background: u8,
    badge_ink: u8,
    inactive_cells: Vec<(u32, u32, u32, u32)>,
}

fn inactive_control_cells(
    snapshot: &Snapshot,
    bounds: (u32, u32, u32, u32),
) -> Vec<(u32, u32, u32, u32)> {
    let name = snapshot.region.text.trim().to_ascii_uppercase();
    if !["UCP-", "LCP-"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
    {
        return Vec::new();
    }
    let (a, b, c, d) = bounds;
    let (w, h) = snapshot.pixels.dimensions();
    let red = |x: usize, y: usize| {
        let p = snapshot.pixels.get_pixel(x as u32, y as u32).0;
        p[0] > p[1].saturating_add(40) && p[0] > p[2].saturating_add(40)
    };
    let mut seen = vec![false; (w * h) as usize];
    let mut flood = crate::cv::components::FloodFill::default();
    let mut out = Vec::new();
    for y in b..d {
        for x in a..c {
            if seen[(y * w + x) as usize] || !red(x as usize, y as usize) {
                continue;
            }
            let cc = flood.take(
                (w as usize, h as usize),
                (x as usize, y as usize),
                &mut seen,
                1,
                |xx, yy, _, _| {
                    xx >= a as usize
                        && xx < c as usize
                        && yy >= b as usize
                        && yy < d as usize
                        && red(xx, yy)
                },
            );
            let (l, t, r, bot) = cc.bounds;
            let (bw, bh) = (r - l + 1, bot - t + 1);
            if bw < 4
                || bh < 4
                || bw * 2 < bh
                || bh * 2 < bw
                || bw.max(bh) > (d - b) as usize * 2
                || cc.points.len() * 2 < bw * bh
            {
                continue;
            }
            let ink = (t + 1..bot)
                .flat_map(|yy| (l + 1..r).map(move |xx| (xx, yy)))
                .filter(|&(xx, yy)| {
                    crate::processing::luma(snapshot.pixels.get_pixel(xx as u32, yy as u32).0) < 60
                })
                .take(3)
                .count();
            if ink >= 3 {
                out.push((l as u32, t as u32, r as u32 + 1, bot as u32 + 1));
                if out.len() >= 8 {
                    return out;
                }
            }
        }
    }
    out
}

/// Find the smallest closed compartment around this OCR core. The outline may
/// connect to another symbol; matching top/bottom spans, rather than the whole
/// connected component, determine which of those compartments owns the badge.
fn badge_frame(snapshot: &Snapshot, surface: [u8; 3]) -> Option<(u32, u32, u32, u32)> {
    snapshot
        .shared_mos_frame
        .or_else(|| badge_frame_pixels(&snapshot.pixels, &snapshot.mask, snapshot.core, surface))
}

/// A wider alarm above MOS can overprint the entire upper rim. Follow the
/// original neutral base and both walls up to that stroke. The alarm's
/// horizontal extent and OCR padding are never part of the MOS rectangle.
fn shared_mos_frame(
    pixels: &RgbImage,
    core: (u32, u32, u32, u32),
    canvas: [u8; 3],
) -> Option<(u32, u32, u32, u32)> {
    use crate::processing::{luma, px_sat};
    let (w, h) = pixels.dimensions();
    let (x0, y0, x1, y1) = core;
    let glyph = y1 - y0;
    if !(8..=256).contains(&glyph) || x1 <= x0 || x1 - x0 > 5 * glyph {
        return None;
    }
    let tolerance = (glyph / 3).max(3);
    let neutral = |x, y| {
        let p = pixels.get_pixel(x, y).0;
        px_sat(p) <= 18 && luma(p).saturating_add(8) < luma(canvas)
    };
    let center = (x0 + x1) / 2;
    for base in (y1.saturating_sub(tolerance)..(y1 + tolerance + 1).min(h - 1)).rev() {
        if !neutral(center, base) || neutral(center, base + 1) {
            continue;
        }
        let (mut left, mut right) = (center, center + 1);
        while left > 0 && neutral(left - 1, base) {
            left -= 1;
        }
        while right < w && neutral(right, base) {
            right += 1;
        }
        if left == 0
            || right == w
            || left.abs_diff(x0) > tolerance
            || right.abs_diff(x1) > tolerance
        {
            continue;
        }
        let mut seam = base;
        while seam > 0 && neutral(left, seam - 1) && neutral(right - 1, seam - 1) {
            seam -= 1;
        }
        let crosses = |y| {
            let color = pixels.get_pixel(center, y).0;
            let matches = |x| {
                pixels
                    .get_pixel(x, y)
                    .0
                    .iter()
                    .zip(color)
                    .all(|(a, b)| a.abs_diff(b) <= 18)
            };
            px_sat(color) > 40
                && (matches(left - 1) || matches(right))
                && (left..right).all(matches)
        };
        let mut top = seam;
        while top > 0 && crosses(top - 1) {
            top -= 1;
        }
        let height = base + 1 - top;
        let width = right - left;
        if top > 0
            && top < seam
            && seam - top <= (glyph / 6).max(2)
            && top.abs_diff(y0) <= tolerance
            && height * 4 >= glyph * 3
            && width * 2 >= height * 3
            && width <= height * 4
        {
            return Some((left, top, right, base + 1));
        }
    }
    None
}

/// In a resampled gray MOS plate compression can break the connected
/// component at its corners. Look for the four original dark bands around
/// light text. The OCR bounds restrict the search, never supply an edge.
fn gray_mos_bands(s: &Snapshot) -> Option<(u32, u32, u32, u32)> {
    let (x, y, r, b) = s.core;
    let (w, h) = s.pixels.dimensions();
    let size = b.checked_sub(y)?;
    let width = r.checked_sub(x)?;
    if w < 4
        || h < 4
        || !confirmed(&s.region)
        || !override_badge(&s.region.text)
        || !(16..=180).contains(&size)
        || width * 2 < size * 3
        || width
            > size
                * if s.region.text.trim().len() == 4 {
                    4
                } else {
                    3
                }
        || crate::processing::luma(s.canvas) < 180
    {
        return None;
    }
    let dark = |xx, yy| {
        let p = s.pixels.get_pixel(xx, yy).0;
        crate::processing::px_sat(p) <= 20 && (75..=170).contains(&crate::processing::luma(p))
    };
    let pad = size / 4;
    let span = |i: u32| {
        let a = x + width / 6;
        let end = r - width / 6;
        (a..end).filter(|&j| dark(j, i)).count() * 100 >= (end - a) as usize * 80
    };
    let wall = |j: u32| {
        let a = y + size / 4;
        let end = b - size / 4;
        (a..end).filter(|&i| dark(j, i)).count() * 100 >= (end - a) as usize * 80
    };
    let top = (y.saturating_sub(pad).max(1)..(y + pad).min(h - 1))
        .find(|&i| span(i) && span(i + 1) && !span(i - 1))?;
    let bottom = (b.saturating_sub(pad).max(1)..(b + pad).min(h - 1))
        .rev()
        .find(|&i| span(i) && span(i - 1) && !span(i + 1))?;
    let left = (x.saturating_sub(pad).max(1)..(x + pad).min(w - 1))
        .find(|&j| wall(j) && wall(j + 1) && !wall(j - 1))?;
    let right = (r.saturating_sub(pad).max(1)..(r + pad).min(w - 1))
        .rev()
        .find(|&j| wall(j) && wall(j - 1) && !wall(j + 1))?;
    if (bottom + 1 - top) * 4 < size * 3 || (right + 1 - left) * 4 < width * 3 {
        return None;
    }
    // Both sides must meet both horizontal bands within the soft edge.
    for xx in [left, right - 2] {
        if (top..=bottom)
            .filter(|&i| (xx..xx + 3).any(|j| dark(j, i)))
            .count()
            * 100
            < (bottom + 1 - top) as usize * 85
        {
            return None;
        }
    }
    for yy in [top, bottom - 2] {
        if (left..=right)
            .filter(|&j| (yy..yy + 3).any(|i| dark(j, i)))
            .count()
            * 100
            < (right + 1 - left) as usize * 85
        {
            return None;
        }
    }
    let light = (top + 2..bottom - 1)
        .flat_map(|i| (left + 2..right - 1).map(move |j| (j, i)))
        .filter(|&(j, i)| {
            let p = s.pixels.get_pixel(j, i).0;
            crate::processing::px_sat(p) <= 22 && crate::processing::luma(p) >= 211
        })
        .count();
    (light * 25 >= ((right + 1 - left) * (bottom + 1 - top)) as usize).then_some((
        left,
        top,
        right + 1,
        bottom + 1,
    ))
}

fn badge_frame_pixels(
    pixels: &RgbImage,
    mask: &[bool],
    core: (u32, u32, u32, u32),
    surface: [u8; 3],
) -> Option<(u32, u32, u32, u32)> {
    let (w, h) = pixels.dimensions();
    let (x0, y0, x1, y1) = core;
    if x1 <= x0
        || y1 <= y0
        || w < 3
        || h < 3
        || y1 - y0 > 256
        || u64::from(w) * u64::from(h) > 256_000
    {
        return None;
    }
    // The detector may include a few canvas pixels outside a thick plaque
    // rim. Still require matching closed spans; padding supplies no outline.
    let tolerance = ((y1 - y0) / 8).clamp(1, 4);
    let ink = |x: u32, y: u32| {
        mask[(y * w + x) as usize]
            && pixels
                .get_pixel(x, y)
                .0
                .iter()
                .zip(surface)
                .any(|(a, b)| a.abs_diff(b) > 8)
    };
    let span = |y: u32| {
        let center = (x0 + x1) / 2;
        if !ink(center, y) {
            return None;
        }
        let (mut left, mut right) = (center, center + 1);
        while left > 0 && ink(left - 1, y) {
            left -= 1;
        }
        while right < w && ink(right, y) {
            right += 1;
        }
        (left > 0 && right < w && left <= x0 + tolerance && right + tolerance >= x1)
            .then_some((left, right))
    };
    let tops: Vec<_> = (1..(y0 + tolerance + 1).min(h - 1))
        .filter_map(|y| span(y).map(|(a, b)| (y, a, b)))
        .collect();
    let bottoms: Vec<_> = (y1.saturating_sub(tolerance + 1)..h - 1)
        .filter_map(|y| span(y).map(|(a, b)| (y, a, b)))
        .collect();
    let mut frames = std::collections::BTreeSet::new();
    for &(top, left, right) in &tops {
        for &(bottom, a, b) in &bottoms {
            if bottom <= top || left.abs_diff(a) > tolerance || right.abs_diff(b) > tolerance {
                continue;
            }
            let (left, right) = (left.min(a), right.max(b));
            let closed = [left, right - 1].into_iter().all(|x| {
                (top..=bottom)
                    .filter(|&y| (x.saturating_sub(1)..=(x + 1).min(w - 1)).any(|xx| ink(xx, y)))
                    .count()
                    * 100
                    >= (bottom - top + 1) as usize * 80
            });
            if !closed {
                continue;
            }
            let same_span = |y| {
                span(y).is_some_and(|(a, b)| {
                    a.abs_diff(left) <= tolerance && b.abs_diff(right) <= tolerance
                })
            };
            let (mut top, mut bottom) = (top, bottom + 1);
            while top > 1 && same_span(top - 1) {
                top -= 1;
            }
            while bottom + 1 < h && same_span(bottom) {
                bottom += 1;
            }
            frames.insert((left, top, right, bottom));
        }
    }
    let mut frames: Vec<_> = frames.into_iter().collect();
    frames.sort_unstable_by_key(|&(a, b, c, d)| (c - a) * (d - b));
    let first = *frames.first()?;
    let area = |(a, b, c, d)| (c - a) * (d - b);
    if frames
        .get(1)
        .is_some_and(|&second| area(second) == area(first))
    {
        return None;
    }
    Some(first)
}

/// Closed source geometry for a localized OCR retry; this supplies no text
/// identity and never authorizes changing a valve or an unframed label.
pub(crate) fn seal_frame(image: &RgbImage, rect: BoxN, canvas: [u8; 3]) -> Option<BoxN> {
    if !rect.valid() {
        return None;
    }
    let (w, h) = image.dimensions();
    let (a, b, c, d) = rect.to_pixel_rect(w, h);
    let glyph = d - b;
    if !(8..=128).contains(&glyph) {
        return None;
    }
    let pad = glyph * 2;
    let (x, y) = (a.saturating_sub(pad), b.saturating_sub(pad));
    let pixels = image::imageops::crop_imm(image, x, y, (c + pad).min(w) - x, (d + pad).min(h) - y)
        .to_image();
    let core = (a - x, b - y, c - x, d - y);
    let mask = identifier_mask(&pixels, core, canvas);
    let (l, t, r, bot) = badge_frame_pixels(&pixels, &mask, core, canvas)?;
    let (fw, fh) = (r - l, bot - t);
    if fw * 10 < fh * 14 || fw > fh * 6 || fh > glyph * 2 {
        return None;
    }
    Some(BoxN {
        x: (x + l) as f32 / w as f32,
        y: (y + t) as f32 / h as f32,
        w: fw as f32 / w as f32,
        h: fh as f32 / h as f32,
    })
}

impl InactiveBadge {
    /// The Station alarm rim runs outside the inset bevel on three sides.
    /// Only a continuous red cap joined to both uprights belongs to this
    /// controller. Leave the bevel, a nearby signal and any vetoed ink alone.
    fn controller_rim(&self, s: &Snapshot) -> Option<(u32, u32, u32, u32)> {
        let name = s.region.text.trim().to_ascii_uppercase();
        if !self.framed
            || !preserved_badge(&s.region)
            || !(name.starts_with("UCP-") || name.starts_with("LCP-"))
            || s.region.manual
            // Policy assigns Keep to the identifier itself. A user choice
            // sets manual, and only a confirmed automatic tag owns its rim.
            || (s.region.review_choice.is_some()
                && !(s.region.independently_confirmed
                    && s.region.review_choice == Some(crate::model::ReviewChoice::Keep)))
        {
            return None;
        }
        let (a, b, c, d) = self.bounds;
        let (w, h) = s.pixels.dimensions();
        let height = d - b;
        if height < 8 || c - a < 2 * height {
            return None;
        }
        let margin = (height / 4).max(3);
        let red = |x: u32, y: u32| {
            s.mask[(y * w + x) as usize] && crate::cv::is_red(s.pixels.get_pixel(x, y).0)
        };
        let mid = (a + c) / 2;
        let y = (b.saturating_sub(margin)..b).find(|&y| red(mid, y))?;
        let left = (a.saturating_sub(margin)..a).find(|&x| red(x, y))?;
        let right = (c.saturating_sub(margin)..(c + margin).min(w))
            .rev()
            .find(|&x| red(x, y))?;
        if left == 0
            || right + 1 >= w
            || y == 0
            || red(left - 1, y)
            || red(right + 1, y)
            || red(mid, y - 1)
            || !(left..=right).all(|x| red(x, y))
            || !(y..d).all(|row| red(left, row) && red(right, row))
        {
            return None;
        }
        let bottom = (d..(d + margin).min(h)).find(|&j| !red(left, j) && !red(right, j))?;
        // Do not adopt a filled panel or a lead extending outward from it.
        if (b..d).any(|j| red(mid, j)) || (y..bottom).any(|j| red(left - 1, j) || red(right + 1, j))
        {
            return None;
        }
        Some((left, y, right + 1, bottom))
    }

    fn from_snapshot(snapshot: &Snapshot) -> Self {
        let (x0, y0, x1, y1) = snapshot.core;
        let dark = crate::processing::luma(snapshot.canvas) < 96;
        let mut colors = Vec::new();
        let mut gray_fill = Vec::new();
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
        for (x, y, p) in snapshot.pixels.enumerate_pixels() {
            if x >= x0
                && x < x1
                && y >= y0
                && y < y1
                && crate::processing::px_sat(p.0) <= 18
                && crate::processing::luma(p.0) < 180
                && p.0.iter().zip(surface).any(|(a, b)| a.abs_diff(b) >= 16)
            {
                gray_fill.push(p.0);
            }
        }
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
        let gray_majority = gray_fill.len() * 2 >= ((x1 - x0) * (y1 - y0)) as usize;
        let gray_frame = if gray_majority && !light_glyphs {
            badge_frame(snapshot, surface)
        } else {
            None
        };
        let gray_filled = gray_majority && (light_glyphs || gray_frame.is_some());
        let fill = if filled {
            Some(median(&mut colors, snapshot.canvas))
        } else {
            gray_filled.then(|| median(&mut gray_fill, snapshot.canvas))
        };
        let neutral_badge = uniform_plate(&snapshot.region);
        let frame = snapshot.red_seal.map(|seal| seal.bounds).or_else(|| {
            fill.and_then(|_| gray_frame.or_else(|| badge_frame(snapshot, surface)))
                .or_else(|| {
                    (gray_majority && light_glyphs && !filled)
                        .then(|| gray_mos_bands(snapshot))
                        .flatten()
                })
                .or_else(|| {
                    neutral_badge
                        .then(|| badge_frame(snapshot, surface))
                        .flatten()
                })
        });
        let surface = if fill.is_some_and(|p| crate::processing::px_sat(p) <= 18)
            && crate::processing::luma(surface) < 180
        {
            [192; 3]
        } else {
            surface
        };
        let bounds = frame.unwrap_or(snapshot.core);
        let badge_background = if neutral_badge {
            crate::processing::luma(crate::processing::dominant(
                &image::imageops::crop_imm(
                    &snapshot.pixels,
                    bounds.0,
                    bounds.1,
                    bounds.2 - bounds.0,
                    bounds.3 - bounds.1,
                )
                .to_image(),
            ))
        } else {
            crate::processing::luma(surface)
        };
        let inset = ((bounds.3 - bounds.1) / 5).max(2);
        let inactive_cells = inactive_control_cells(snapshot, bounds);
        let badge_ink = if neutral_badge {
            let (low, high) = snapshot
                .pixels
                .enumerate_pixels()
                .filter(|(x, y, p)| {
                    *x >= bounds.0 + inset
                        && *x + inset < bounds.2
                        && *y >= bounds.1 + inset
                        && *y + inset < bounds.3
                        && !inactive_cells
                            .iter()
                            .any(|&(a, b, c, d)| *x >= a && *x < c && *y >= b && *y < d)
                        && crate::processing::px_sat(p.0) <= 18
                })
                .map(|(_, _, p)| crate::processing::luma(p.0))
                .fold((255u8, 0u8), |(low, high), value| {
                    (low.min(value), high.max(value))
                });
            if high.saturating_sub(badge_background) > badge_background.saturating_sub(low) {
                high
            } else {
                low
            }
        } else {
            0
        };
        // On a faint, compressed MOS, the dominant bin can be a dark
        // letter rather than background. The known neutral canvas sets the
        // polarity. Do not turn compression noise into inverted lettering.
        let (badge_background, badge_ink) = if frame.is_some()
            && fill.is_none()
            && neutral_badge
            && override_badge(&snapshot.region.text)
            && (164..=185).contains(&badge_background)
            && badge_background.abs_diff(badge_ink) < 40
            && (188..=200).contains(&crate::processing::luma(surface))
        {
            let background = crate::processing::luma(surface);
            (background, background - 30)
        } else {
            (badge_background, badge_ink)
        };
        // The dark frame and black letters together can outnumber the red
        // face. Only a closed, pure black-on-red interlock has this polarity.
        let dark_on_red = frame.is_some()
            && fill.is_none()
            && !light_glyphs
            && semantic_kind(&snapshot.region.text) == Some(Kind::Interlock)
            && {
                let (a, b, c, d) = bounds;
                let mut paper = 0;
                let mut ink = 0;
                let pure = (b..d).all(|y| {
                    (a..c).all(|x| {
                        let [red, green, blue] = snapshot.pixels.get_pixel(x, y).0;
                        paper += u32::from(red == 255);
                        ink += u32::from(red == 0);
                        green == 0 && blue == 0
                    })
                });
                let area = (d - b) * (c - a);
                pure && paper * 3 >= area && ink * 8 >= area
            };
        // The frame and thick glyphs can be the majority of a small valve plate.
        // Confirm light paper inside the frame, not in the outer OCR padding.
        let paper = crate::processing::luma(surface);
        let controller = matches!(snapshot.region.text.trim(), "UCP" | "LCP");
        let dark_on_gray = frame.is_some()
            && (controller || semantic_kind(&snapshot.region.text) == Some(Kind::Interlock))
            && colors.is_empty()
            && !light_glyphs
            && (180..=224).contains(&paper)
            && fill.is_some_and(|p| p.into_iter().all(|c| c <= if controller { 64 } else { 24 }))
            && {
                let (a, b, c, d) = bounds;
                let mut ink = 0;
                let mut light = 0;
                let mut area = 0;
                let mut clear_row = false;
                for y in b + 1..d.saturating_sub(1) {
                    let mut clear = true;
                    for x in a + inset..c.saturating_sub(inset) {
                        let p = snapshot.pixels.get_pixel(x, y).0;
                        let on_paper = p.into_iter().all(|v| v.abs_diff(paper) <= 6);
                        light += u32::from(on_paper);
                        ink += u32::from(p.into_iter().all(|v| v <= 24));
                        area += 1;
                        clear &= on_paper;
                    }
                    clear_row |= clear;
                }
                clear_row && area > 0 && light * 4 >= area && ink * 8 >= area
            };
        let tones = frame
            .filter(|_| {
                override_badge(&snapshot.region.text) && snapshot.region.text.trim().len() == 4
            })
            .and_then(|rect| suo_tones(&snapshot.pixels, rect));
        let (fill, badge_background, badge_ink) = match tones {
            Some((paper, ink)) => (None, paper, ink),
            None if dark_on_red => (None, crate::processing::luma([255, 0, 0]), 0),
            None if dark_on_gray => (None, paper, 0),
            None => (fill, badge_background, badge_ink),
        };
        let mut spans = vec![None; snapshot.pixels.height() as usize];
        if let Some(fill) = fill {
            for (x, y, p) in snapshot.pixels.enumerate_pixels() {
                if x >= bounds.0
                    && x < bounds.2
                    && y >= bounds.1
                    && y < bounds.3
                    && snapshot.mask[(y * snapshot.pixels.width() + x) as usize]
                    && p.0.iter().zip(fill).all(|(a, b)| a.abs_diff(b) <= 12)
                {
                    let span = spans[y as usize].get_or_insert((x, x + 1));
                    span.0 = span.0.min(x);
                    span.1 = span.1.max(x + 1);
                }
            }
        }
        Self {
            surface: if neutral_badge && frame.is_some() {
                [221; 3]
            } else {
                surface
            },
            fill,
            bounds,
            spans,
            framed: frame.is_some(),
            neutral_badge,
            badge_background,
            badge_ink,
            inactive_cells,
        }
    }

    fn contains(&self, x: u32, y: u32) -> bool {
        x >= self.bounds.0 && x < self.bounds.2 && y >= self.bounds.1 && y < self.bounds.3
    }

    fn interior(&self, x: u32, y: u32) -> bool {
        self.spans[y as usize].is_some_and(|(left, right)| x >= left && x < right)
    }

    fn canonical_interior(&self, x: u32, y: u32) -> bool {
        self.neutral_badge
            && self.framed
            && x > self.bounds.0
            && x + 1 < self.bounds.2
            && y > self.bounds.1
            && y + 1 < self.bounds.3
    }

    fn pixel(&self, p: [u8; 3], inside: bool) -> [u8; 3] {
        let colored = crate::processing::px_sat(p) > 24;
        if let Some(fill) = self.fill {
            let gray = crate::processing::px_sat(fill) <= 18;
            if gray
                && inside
                && !colored
                && crate::processing::luma(p) < crate::processing::luma(fill)
            {
                // Black lettering has coverage against the old gray surface;
                // keep that coverage when its surface becomes light as well.
                return std::array::from_fn(|c| {
                    (f32::from(self.surface[c]) * f32::from(p[c]) / f32::from(fill[c].max(1)))
                        .round()
                        .clamp(0., 255.) as u8
                });
            }
            if colored
                || (inside
                    && if gray {
                        crate::processing::luma(p)
                            >= crate::processing::luma(fill).saturating_sub(8)
                    } else {
                        crate::processing::luma(p) >= 180
                    })
            {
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
                let ink = if gray || self.neutral_badge {
                    0.
                } else if crate::processing::luma(self.surface) < 96 {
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

    fn pixel_at(&self, snapshot: &Snapshot, p: [u8; 3], x: u32, y: u32) -> [u8; 3] {
        if !self.contains(x, y) {
            return p;
        }
        if let Some(seal) = snapshot.red_seal {
            return seal.pixel(&snapshot.pixels, x, y);
        }
        if !self.neutral_badge || !self.framed {
            return self.pixel(p, self.contains(x, y) && self.interior(x, y));
        }
        let (a, b, c, d) = self.bounds;
        let stroke = ((d - b) / 20).clamp(1, 4);
        if x < a + stroke || x + stroke >= c || y < b + stroke || y + stroke >= d {
            return [128; 3];
        }
        if self
            .inactive_cells
            .iter()
            .any(|&(a, b, c, d)| x >= a && x < c && y >= b && y < d)
        {
            if p[0] > p[1].saturating_add(4) && p[0] > p[2].saturating_add(4) {
                return [221; 3];
            }
            if crate::processing::luma(p) > 225 {
                return [32; 3];
            }
        }
        if self
            .fill
            .is_some_and(|p| crate::processing::px_sat(p) > 18 || crate::processing::luma(p) < 180)
        {
            return self.pixel(p, true);
        }
        let value = crate::processing::luma(p);
        let coverage = if self.badge_ink > self.badge_background {
            f32::from(value.saturating_sub(self.badge_background))
                / f32::from(self.badge_ink.saturating_sub(self.badge_background).max(1))
        } else {
            f32::from(self.badge_background.saturating_sub(value))
                / f32::from(self.badge_background.saturating_sub(self.badge_ink).max(1))
        };
        [((1. - coverage.clamp(0., 1.)) * 221.).round() as u8; 3]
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

/// JPEG resampling can spread a thin outline over several light grey
/// rows. Require two side rails and a base with stronger contrast than
/// the upper band. No OCR-only rectangle or adjacent alarm supplies a wall.
fn faint_mos_rim(
    pixels: &RgbImage,
    core: (u32, u32, u32, u32),
    canvas: [u8; 3],
) -> Option<(u32, u32, u32, u32)> {
    let (x, y, r, b) = core;
    let (w, h) = pixels.dimensions();
    let size = b.checked_sub(y)?;
    let width = r.checked_sub(x)?;
    if !(28..=85).contains(&size)
        || width * 2 < size * 3
        || width > size * 3
        || !(188..=200).contains(&crate::processing::luma(canvas))
    {
        return None;
    }
    let lum = |i, j| {
        let p = pixels.get_pixel(i, j).0;
        // Small chroma differences at antialiased text boundaries can
        // survive JPEG compression. Saturated alarm ink still vetoes.
        if crate::processing::px_sat(p) > 32 {
            255
        } else {
            u32::from(crate::processing::luma(p))
        }
    };
    let pad = size / 3;
    let rail =
        |i| (y + size / 4..b - size / 4).map(|j| lum(i, j)).sum::<u32>() / (size - 2 * (size / 4));
    let left = (x.saturating_sub(pad)..(x + pad).min(w)).find(|&i| rail(i) <= 174)?;
    let right = (r.saturating_sub(pad)..(r + pad).min(w))
        .rev()
        .find(|&i| rail(i) <= 174)?;
    if right <= left + size || (right - left) * 4 < width * 3 {
        return None;
    }
    let a = left + size / 6;
    let c = right - size / 6;
    let band = |j| (a..c).map(|i| lum(i, j)).sum::<u32>() / (c - a);
    let base = (b.saturating_sub(pad)..(b + pad).min(h))
        .rev()
        .find(|&j| band(j) <= 173)?;
    let top = (y.saturating_sub(1)..(y + size / 4).min(h - 2)).find(|&j| {
        (j..j + 3).all(|v| {
            (155..=181).contains(&band(v))
                && (a..c).filter(|&i| lum(i, v) <= 187).count() * 10 >= (c - a) as usize * 9
        })
    })?;
    if base <= top || (base - top) * 4 < size * 3 || (base - top) * 4 > size * 5 {
        return None;
    }
    let rail_ok = |i: u32| {
        (top..=base)
            .filter(|&j| (i.saturating_sub(3)..(i + 4).min(w)).any(|u| lum(u, j) <= 179))
            .count()
            * 10
            >= (base - top + 1) as usize * 8
    };
    let rim_ok = |j: u32| {
        (left..=right)
            .filter(|&i| (j.saturating_sub(2)..(j + 4).min(h)).any(|v| lum(i, v) <= 186))
            .count()
            * 10
            >= (right - left + 1) as usize * 9
    };
    if !(rail_ok(left) && rail_ok(right) && rim_ok(base) && rim_ok(top)) {
        return None;
    }
    let mut light = 0;
    let mut ink = 0;
    for j in top + 4..base - 3 {
        for i in a..c {
            let tone = lum(i, j);
            if !(110..=215).contains(&tone) {
                return None;
            }
            light += u32::from(tone >= 186);
            ink += u32::from(tone < 172);
        }
    }
    let area = (base - top - 7) * (c - a);
    (light * 10 >= area && ink * 10 >= area).then_some((
        (left.saturating_sub(5)..left)
            .find(|&i| rail(i) <= 179)
            .unwrap_or(left)
            .saturating_sub(2),
        top,
        (right + 2).min(w),
        base + 1,
    ))
}

/// A confirmed four-letter plate can share a colored top edge with the
/// indicator above it. JPEG ringing also disconnects the two uprights.
/// Locate the four bands independently, bounded by the scale of the OCR box.
fn suo_frame(
    pixels: &RgbImage,
    (x, y, r, b): (u32, u32, u32, u32),
) -> Option<(u32, u32, u32, u32)> {
    use crate::processing::luma;
    let (w, h) = (r - x, b - y);
    if !(24..=160).contains(&h) || w < 2 * h - 4 || w > 4 * h {
        return None;
    }
    let rail = |i| {
        let rows = y + h / 4..b - h / 4;
        let n = rows.len() as u32;
        rows.map(|j| u32::from(luma(pixels.get_pixel(i, j).0)))
            .sum::<u32>()
            / n
    };
    let band = |j| {
        let cols = x + w / 5..r - w / 5;
        let n = cols.len() as u32;
        cols.map(|i| u32::from(luma(pixels.get_pixel(i, j).0)))
            .sum::<u32>()
            / n
    };
    // The first local minimum from the outside avoids letter strokes. A
    // right-hand dashed signal or a lower pipe must stay outside the search.
    let trough = |i| rail(i) < 178 && rail(i) <= rail(i - 1) && rail(i) <= rail(i + 1);
    let top = (y.saturating_sub(h / 8)..=y + h / 6).min_by_key(|&j| band(j))?;
    // Reject a neighbouring digit before choosing either rail. An isolated
    // stem may be darker than the frame, but does not meet its two corners.
    let corner = |i, j: u32| {
        (j.saturating_sub(1)..=(j + 1).min(pixels.height() - 1))
            .any(|v| luma(pixels.get_pixel(i, v).0) < 185)
    };
    let left = (x.saturating_sub(h / 8).max(1)..=x + h * 2 / 5).find(|&i| {
        trough(i)
            && (i.saturating_sub(h / 4)..i).any(|q| rail(q) > 180)
            && (i + 1..=i + h / 6).all(|u| corner(u, top))
    })?;
    let right = (r - h / 3..(r + h / 8).min(pixels.width() - 1))
        .rev()
        .find(|&i| {
            trough(i)
                && (i + 1..(i + 1 + h / 4).min(pixels.width())).any(|q| rail(q) > 180)
                && (i - h / 6..i).all(|u| corner(u, top))
        })?;
    // A process line just below the plate may be darker than its
    // bevel. The base must stop at the two rails.
    let base = (b - h / 5..(b + h / 8).min(pixels.height()))
        .rev()
        .filter(|&j| {
            (left + 1..=left + h / 6).all(|i| corner(i, j))
                && (right - h / 6..right).all(|i| corner(i, j))
                && [
                    left.saturating_sub(h / 5),
                    (right + h / 5).min(pixels.width() - 1),
                ]
                .iter()
                .any(|&i| u32::from(luma(pixels.get_pixel(i, j).0)) >= band(j) + 10)
        })
        .min_by_key(|&j| band(j))?;
    if (right + 1 - left) * 4 < w * 3
        || (base + 1 - top) * 4 < h * 3
        || band(top) > 178
        || band(base) > 178
    {
        return None;
    }
    let dark = |i, j| luma(pixels.get_pixel(i, j).0) < 185;
    for i in [left, right] {
        if (top..=base).filter(|&j| dark(i, j)).count() * 5 < (base + 1 - top) as usize * 4 {
            return None;
        }
    }
    for j in [top, base] {
        if (left..=right).filter(|&i| dark(i, j)).count() * 5 < (right + 1 - left) as usize * 4 {
            return None;
        }
    }
    Some((left, top, right + 1, base + 1))
}

/// Estimate actual foreground and background from the inner pixels, away
/// from the bevel and alarm line. Luminance also retains subpixel glyphs
/// whose antialiased edges are colored in the original screenshot.
fn suo_tones(
    pixels: &RgbImage,
    (left, top, right, base): (u32, u32, u32, u32),
) -> Option<(u8, u8)> {
    let inset = ((base - top) / 6).max(2);
    if right - left <= 2 * inset || base - top <= 2 * inset {
        return None;
    }
    let mut hist = [0usize; 256];
    let mut n = 0;
    for j in top + inset..base - inset {
        for i in left + inset..right - inset {
            hist[crate::processing::luma(pixels.get_pixel(i, j).0) as usize] += 1;
            n += 1;
        }
    }
    let percentile = |percent| {
        let mut sum = 0;
        (0..=255u8)
            .find(|&v| {
                sum += hist[v as usize];
                sum * 100 >= n * percent
            })
            .unwrap_or(255)
    };
    let (low, high) = (percentile(12usize), percentile(88usize));
    if low <= 165 && high >= 205 && percentile(50) < 185 {
        Some((low.saturating_add(8), high))
    } else if (145..=175).contains(&low) && (183..=201).contains(&high) {
        Some((high.saturating_sub(3), low))
    } else {
        None
    }
}

fn capture_region(
    image: &RgbImage,
    page: &Page,
    region: &Region,
    canvas: [u8; 3],
    pad: u32,
) -> Option<Snapshot> {
    let (w, h) = image.dimensions();
    let rect = region.rect.clipped_local(page.crop)?;
    let (x0, y0, x1, y1) = rect.to_pixel_rect(w, h);
    let x = x0.saturating_sub(pad);
    let y = y0.saturating_sub(pad);
    let pixels =
        image::imageops::crop_imm(image, x, y, (x1 + pad).min(w) - x, (y1 + pad).min(h) - y)
            .to_image();
    let core = (x0 - x, y0 - y, x1 - x, y1 - y);
    let mut mask = identifier_mask(&pixels, core, canvas);
    for other in page
        .regions
        .iter()
        .filter(|other| !std::ptr::eq(*other, region))
    {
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
    let shared_mos_frame = if (confirmed(region) || region.confidence.unwrap_or_default() >= 0.72)
        && preserved_badge(region)
        && override_badge(&region.text)
    {
        let identified = confirmed(region);
        (identified && region.text.trim().len() == 4)
            .then(|| suo_frame(&pixels, core))
            .flatten()
            .or_else(|| {
                identified
                    .then(|| shared_mos_frame(&pixels, core, canvas))
                    .flatten()
            })
            .or_else(|| {
                if region.manual || !identified || !region.text.trim().eq_ignore_ascii_case("MOS") {
                    return None;
                }
                let bounds @ (l, t, r, b) = mos_corner::frame(&pixels, core)?;
                (!page.regions.iter().any(|other| {
                    (matches!(other.kind, Kind::Protect | Kind::Unit)
                        || (other.manual && !other.remove))
                        && other.rect.clipped_local(page.crop).is_some_and(|rect| {
                            let (a, d, c, e) = rect.to_pixel_rect(w, h);
                            a < x + r && c > x + l && d < y + b && e > y + t
                        })
                }))
                .then_some(bounds)
            })
            .or_else(|| faint_mos_rim(&pixels, core, canvas))
    } else {
        None
    };
    if let Some((left, top, right, bottom)) = shared_mos_frame {
        // The OCR box above can veto the rim. Reinstate only the proven
        // compartment for the restoration, final protection and inventory.
        mask.fill(false);
        for row in top..bottom {
            let start = (row * pixels.width() + left) as usize;
            mask[start..start + (right - left) as usize].fill(true);
        }
    }
    let red_seal = if !region.manual
        && region.kind == Kind::Interlock
        && region
            .text
            .trim()
            .trim_matches(['[', ']', '(', ')'])
            .eq_ignore_ascii_case("PSD")
        && (confirmed(region) || region.confidence.unwrap_or_default() >= 0.72)
    {
        red_seal::RedSeal::read(&pixels, &mask, core).filter(|seal| {
            let (l, t, r, b) = seal.bounds;
            !page.regions.iter().any(|other| {
                (other.kind == Kind::Protect
                    || (other.manual && !other.remove)
                    || other.review_choice == Some(crate::model::ReviewChoice::Keep))
                    && other.rect.clipped_local(page.crop).is_some_and(|rect| {
                        let (a, d, c, e) = rect.to_pixel_rect(w, h);
                        a < x + r && c > x + l && d < y + b && e > y + t
                    })
            })
        })
    } else {
        None
    };
    Some(Snapshot {
        region: region.clone(),
        x,
        y,
        pixels,
        canvas,
        core,
        mask,
        shared_mos_frame,
        red_seal,
    })
}

pub fn capture(image: &RgbImage, page: &Page) -> Vec<Snapshot> {
    let canvas = crate::processing::dominant(image);
    let command_letters = crate::processing::mode_letter_ids(image, page);
    page.regions
        .iter()
        .filter(|r| is_safety(r) && !command_letters.contains(&r.uid))
        .filter_map(|r| {
            let rect = r.rect.clipped_local(page.crop)?;
            let (_, top, _, bottom) = rect.to_pixel_rect(image.width(), image.height());
            let height = bottom - top;
            let initial = capture_region(image, page, r, canvas, (height / 2).max(2))?;
            let badge = InactiveBadge::from_snapshot(&initial);
            if badge.framed {
                return Some(initial);
            }
            let gray_dense = {
                let (a, b, c, d) = initial.core;
                let gray = (b..d)
                    .flat_map(|y| (a..c).map(move |x| (x, y)))
                    .filter(|&(x, y)| {
                        let p = initial.pixels.get_pixel(x, y).0;
                        crate::processing::px_sat(p) <= 18
                            && (32..180).contains(&crate::processing::luma(p))
                    })
                    .count();
                gray * 2 >= ((c - a) * (d - b)) as usize
            };
            if badge.fill.is_none() && !gray_dense && !uniform_plate(r) {
                return Some(initial);
            }
            // A tight OCR core can clip the enclosing frame beyond the usual
            // half-height padding. A dense gray core permits searching wider,
            // but only a closed source frame authorizes using that snapshot.
            let expanded = capture_region(
                image,
                page,
                r,
                canvas,
                if gray_dense || uniform_plate(r) {
                    height.saturating_mul(2).clamp(2, 128)
                } else {
                    height.max(2)
                },
            )?;
            let expanded_badge = InactiveBadge::from_snapshot(&expanded);
            let consistent_surface = badge
                .surface
                .iter()
                .zip(expanded_badge.surface)
                .all(|(a, b)| a.abs_diff(b) <= 8);
            Some(
                // A shutdown valve can share a large panel with a stack
                // of solenoid plates. Never invert the whole panel as a seal.
                if expanded_badge.framed
                    && (semantic_kind(&r.text) != Some(Kind::Interlock)
                        || expanded_badge.bounds.3 - expanded_badge.bounds.1 <= height * 2)
                    && (uniform_plate(r)
                        || (expanded_badge.fill == badge.fill && consistent_surface)
                        || (gray_dense
                            && expanded_badge
                                .fill
                                .is_some_and(|p| crate::processing::px_sat(p) <= 18)))
                {
                    expanded
                } else {
                    initial
                },
            )
        })
        .collect()
}

/// Give the border classifier the physical bounds of a shared MOS plate.
/// A loose OCR box would protect the alarm stroke beyond the corners.
/// Never shrink an explicit keep, or change the stored OCR coordinates.
pub(crate) fn border_page<'a>(
    page: &'a Page,
    snapshots: &[Snapshot],
    (width, height): (u32, u32),
) -> std::borrow::Cow<'a, Page> {
    let mut adjusted = std::borrow::Cow::Borrowed(page);
    for s in snapshots {
        let Some((left, top, right, bottom)) = s.shared_mos_frame else {
            continue;
        };
        if s.region.manual {
            continue;
        }
        if let Some(r) = adjusted
            .to_mut()
            .regions
            .iter_mut()
            .find(|r| r.uid == s.region.uid)
        {
            r.rect = BoxN {
                x: (s.x + left) as f32 / width as f32,
                y: (s.y + top) as f32 / height as f32,
                w: (right - left) as f32 / width as f32,
                h: (bottom - top) as f32 / height as f32,
            }
            .global(page.crop);
        }
    }
    adjusted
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
        let badge = InactiveBadge::from_snapshot(snapshot);
        let filled = badge.fill.is_some() || (badge.neutral_badge && badge.framed);
        for (x, y, _) in snapshot.pixels.enumerate_pixels() {
            let (x0, y0, x1, y1) = snapshot.core;
            if filled && !badge.contains(x, y) {
                continue;
            }
            if snapshot.mask[(y * snapshot.pixels.width() + x) as usize]
                || if filled {
                    badge.interior(x, y) || badge.canonical_interior(x, y)
                } else {
                    x >= x0 && x < x1 && y >= y0 && y < y1
                }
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
    // A second, tighter OCR reading can clip one rail of the same plate.
    // Finish with the complete source frame so input order cannot break it.
    for snapshot in snapshots
        .iter()
        .filter(|s| s.red_seal.is_none())
        .chain(snapshots.iter().filter(|s| s.red_seal.is_some()))
    {
        let region = &snapshot.region;
        let safety = is_safety(region);
        if !safety {
            continue;
        }
        if removable(region, settings) {
            continue;
        }
        let badge = InactiveBadge::from_snapshot(snapshot);
        let neutralize = should_neutralize(snapshot, settings, &badge);
        let mut changed = false;
        if neutralize {
            if let Some((left, top, right, bottom)) = badge.controller_rim(snapshot) {
                let (a, b, c, d) = badge.bounds;
                let band = (d - b) / 4;
                for y in top..bottom {
                    for x in left..right {
                        if !badge.contains(x, y)
                            && (y < b || x < a || x + band >= c)
                            && snapshot.mask[(y * snapshot.pixels.width() + x) as usize]
                            && crate::cv::is_red(snapshot.pixels.get_pixel(x, y).0)
                        {
                            image.put_pixel(snapshot.x + x, snapshot.y + y, Rgb(snapshot.canvas));
                            changed = true;
                        }
                    }
                }
            }
        }
        for (x, y, pixel) in snapshot.pixels.enumerate_pixels() {
            let (x0, y0, x1, y1) = snapshot.core;
            let mask = snapshot.mask[(y * snapshot.pixels.width() + x) as usize];
            let filled = badge.fill.is_some() || (badge.neutral_badge && badge.framed);
            if filled && !badge.contains(x, y) {
                continue;
            }
            let inside = if filled {
                badge.contains(x, y)
            } else {
                x >= x0 && x < x1 && y >= y0 && y < y1
            };
            let filled_core = inside
                && filled
                && (mask || badge.interior(x, y) || badge.canonical_interior(x, y));
            if !mask && !filled_core {
                continue;
            }
            let mut p = pixel.0;
            if p.iter()
                .zip(snapshot.canvas)
                .all(|(a, b)| a.abs_diff(b) <= 4)
                && !filled_core
            {
                continue;
            }
            // A connected source pipe can reach a different red annunciator
            // within capture padding. Restoration owns only this identifier's
            // compartment, not the neighboring active-color indication.
            if !inside
                && !region.manual
                && preserved_alarm_limit(region)
                && crate::processing::px_sat(p) > 24
                && crate::processing::px_sat(image.get_pixel(snapshot.x + x, snapshot.y + y).0) < 12
            {
                // The source signal can connect HH or LL to the rim of an
                // adjacent instrument. Never reinstate a removed color
                // outside the actual alarm text or its own badge.
                continue;
            }
            if neutralize && crate::processing::px_sat(p) > 24 && !badge.contains(x, y) {
                continue;
            }
            if neutralize {
                let inactive = badge.pixel_at(snapshot, p, x, y);
                changed |= inactive != p;
                p = inactive;
            }
            image.put_pixel(snapshot.x + x, snapshot.y + y, Rgb(p));
        }
        if safety {
            records.push(SafetyRecord {
                uid: region.uid,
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
            let badge = InactiveBadge::from_snapshot(&snapshot);
            let neutralized = should_neutralize(&snapshot, settings, &badge)
                && snapshot.pixels.enumerate_pixels().any(|(x, y, p)| {
                    (snapshot.mask[(y * snapshot.pixels.width() + x) as usize]
                        || badge.canonical_interior(x, y))
                        && (badge.fill.is_none() || badge.contains(x, y))
                        && badge.pixel_at(&snapshot, p.0, x, y) != p.0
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
                uid: region.uid,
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
    fn a_controller_bevel_owns_only_a_joined_alarm_rim() {
        let mut pixels = RgbImage::from_pixel(220, 90, Rgb([192; 3]));
        for x in 12..180 {
            for y in 14..55 {
                pixels.put_pixel(
                    x,
                    y,
                    Rgb(if y < 17 || !(15..177).contains(&x) {
                        [238, 49, 36]
                    } else {
                        [212, 208, 200]
                    }),
                );
            }
        }
        pixels.put_pixel(195, 25, Rgb([238, 49, 36]));
        let region: Region = serde_json::from_value(serde_json::json!({
            "kind":"Tag","text":"UCP-1234B","confidence":0.99,
            "rect":{"x":0.2,"y":0.2,"w":0.5,"h":0.3}
        }))
        .unwrap();
        let mut s = Snapshot {
            region,
            x: 0,
            y: 0,
            pixels,
            canvas: [192; 3],
            core: (50, 21, 165, 49),
            mask: vec![true; 220 * 90],
            shared_mos_frame: None,
            red_seal: None,
        };
        let mut badge = InactiveBadge::from_snapshot(&s);
        badge.bounds = (17, 19, 180, 52);
        badge.framed = true;
        assert_eq!(badge.controller_rim(&s), Some((12, 14, 180, 55)));
        s.region.review_choice = Some(crate::model::ReviewChoice::Keep);
        s.region.independently_confirmed = true;
        assert_eq!(badge.controller_rim(&s), Some((12, 14, 180, 55)));
        s.region.manual = true;
        assert!(badge.controller_rim(&s).is_none());
        s.region.manual = false;
        s.mask[30 * 220 + 12] = false;
        assert!(badge.controller_rim(&s).is_none());
        s.mask[30 * 220 + 12] = true;
        s.pixels.put_pixel(11, 30, Rgb([238, 49, 36]));
        assert!(badge.controller_rim(&s).is_none());
    }

    #[test]
    #[ignore = "requires an explicitly supplied local inspection of source control plates"]
    fn native_control_plate_diagnostic() -> anyhow::Result<()> {
        let folder =
            std::path::PathBuf::from(std::env::var_os("HMI_TEST_BADGE_INSPECTION").unwrap());
        let output = std::path::PathBuf::from(std::env::var_os("HMI_TEST_BADGE_OUTPUT").unwrap());
        std::fs::create_dir(&output)?;
        let q: serde_json::Value =
            serde_json::from_slice(&std::fs::read(folder.join("quality.json"))?)?;
        let s: serde_json::Value =
            serde_json::from_slice(&std::fs::read(folder.join("review-session.pivision"))?)?;
        let mut page: Page = serde_json::from_value(s["pages"][0].clone())?;
        let geometry: crate::processing::ImageGeometry =
            serde_json::from_value(q["geometry"].clone())?;
        anyhow::ensure!(
            geometry.rotation == 0.,
            "Native diagnostic requires unrotated pixels"
        );
        let source_crop: BoxN = serde_json::from_value(q["source_crop"].clone())?;
        let ox = (source_crop.x * geometry.source_size.0 as f32).round() as u32;
        let oy = (source_crop.y * geometry.source_size.1 as f32).round() as u32;
        let image = image::open(folder.join("original-crop.png"))?.to_rgb8();
        let (x, y, w, h) = geometry.crop;
        let source = image::imageops::crop_imm(&image, x - ox, y - oy, w, h).to_image();
        page.crop = geometry.source_crop();
        let snapshots = capture(&source, &page);
        let red = |p: [u8; 3]| p[0] > p[1].saturating_add(40) && p[0] > p[2].saturating_add(40);
        let mut rows = Vec::new();
        let mut current = source.clone();
        let records = restore(&mut current, &snapshots, &Settings::default());
        compressed_plate::apply(
            &source,
            &mut current,
            &mut image::GrayImage::new(w, h),
            &page,
        );
        for snapshot in snapshots.iter().filter(|s| {
            s.region.text.starts_with("UCP-")
                || s.region.text.starts_with("LCP-")
                || s.region.kind == Kind::Interlock
        }) {
            let b = InactiveBadge::from_snapshot(snapshot);
            snapshot
                .pixels
                .save(output.join(format!("{}-source.png", snapshot.region.uid)))?;
            let after = image::imageops::crop_imm(
                &current,
                snapshot.x,
                snapshot.y,
                snapshot.pixels.width(),
                snapshot.pixels.height(),
            )
            .to_image();
            after.save(output.join(format!("{}-after.png", snapshot.region.uid)))?;
            rows.push(serde_json::json!({
                "uid":snapshot.region.uid,"text":snapshot.region.text,"core":snapshot.core,
                "bounds":b.bounds,"framed":b.framed,"fill":b.fill,"surface":b.surface,
                "offset":[snapshot.x,snapshot.y],
                "source_red":snapshot.pixels.pixels().filter(|p| red(p.0)).count(),
                "after_red":after.pixels().filter(|p| red(p.0)).count(),
                "masked_red":snapshot.pixels.enumerate_pixels().filter(|(x,y,p)| {
                    red(p.0) && snapshot.mask[(y*snapshot.pixels.width()+x) as usize]
                }).count(),
            }));
        }
        anyhow::ensure!(!rows.is_empty(), "No control plate in diagnostic input");
        std::fs::write(
            output.join("diagnostic.json"),
            serde_json::to_vec_pretty(&serde_json::json!({"plates":rows,"records":records}))?,
        )?;
        Ok(())
    }

    #[test]
    fn active_alarm_proof_survives_explicit_choices_without_authorizing_static_limits() {
        use crate::model::ReviewChoice;
        for word in ["L", "LL", "H", "HH"] {
            let original: Region = serde_json::from_value(serde_json::json!({
                "text":word,"kind":"ActiveAlarm","rect":{"x":0.2,"y":0.3,"w":0.03,"h":0.05},
                "independently_confirmed":true,"remove":true,"removal_requested":true
            }))
            .unwrap();
            for choice in [
                ReviewChoice::Remove,
                ReviewChoice::Keep,
                ReviewChoice::Pending,
            ] {
                let mut r = original.clone();
                r.choose(choice);
                r.apply_operational_policy();
                assert!(r.manual && proven_active_alarm(&r));
                assert_eq!(active_alarm(&r), choice == ReviewChoice::Remove);
                assert_eq!(preserved_alarm_limit(&r), choice != ReviewChoice::Remove);
                assert_eq!(r.review_choice, Some(choice));
                r.choose(ReviewChoice::Remove);
                r.apply_operational_policy();
                assert!(
                    active_alarm(&r),
                    "Explicit removal retains the unchanged proof: {word}"
                );
            }
            for kind in [Kind::ActiveAlarm, Kind::Alarm, Kind::Unit] {
                let mut unproved = original.clone();
                unproved.kind = kind;
                if kind == Kind::ActiveAlarm {
                    unproved.independently_confirmed = false;
                }
                unproved.choose(ReviewChoice::Remove);
                unproved.apply_operational_policy();
                assert!(!active_alarm(&unproved));
                let mut page = Page::new(
                    0,
                    "static control".into(),
                    crate::model::Source::Image("unused".into()),
                );
                page.regions.push(unproved.clone());
                assert_eq!(
                    crate::processing::removal_action(&unproved, &page, &Settings::default()),
                    "preserved"
                );
            }
            for text in ["LOW", "l", "LLL", "HHH"] {
                let mut other = original.clone();
                other.text = text.into();
                other.choose(ReviewChoice::Remove);
                assert!(!proven_active_alarm(&other));
                assert!(!active_alarm(&other));
            }
        }
    }

    #[test]
    fn mos_keeps_dark_letters_and_a_uniform_light_rectangle_even_after_legacy_remove() {
        for (name, fill, ink) in [
            ("MOS", 128, 255),
            ("MOS", 192, 166),
            ("MOS", 221, 0),
            ("ASUO", 128, 255),
            ("ASUO", 192, 166),
            ("ASUO", 221, 0),
            ("MSUO", 128, 255),
            ("MSUO", 192, 166),
            ("MSUO", 221, 0),
            ("UCP", 128, 255),
            ("UCP", 192, 166),
            ("UCP", 221, 0),
            ("UCP-1002A", 128, 255),
            ("UCP-1002A", 192, 166),
            ("UCP-1002A", 221, 0),
            ("LCP", 128, 255),
            ("LCP-1002A", 192, 166),
            ("LCP-1002A", 221, 0),
        ] {
            let mut original = RgbImage::from_pixel(360, 180, Rgb([192; 3]));
            for y in 65..115 {
                for x in 100..220 {
                    original.put_pixel(
                        x,
                        y,
                        Rgb([if x == 100 || x == 219 || y == 65 || y == 114 {
                            160
                        } else {
                            fill
                        }; 3]),
                    );
                }
            }
            for y in 78..102 {
                for x in [125, 145, 165, 185] {
                    original.put_pixel(x, y, Rgb([ink; 3]));
                }
            }
            original.put_pixel(85, 90, Rgb([40; 3]));
            if name.starts_with("UCP-") || name.starts_with("LCP-") {
                for y in 84..96 {
                    for x in 108..118 {
                        original.put_pixel(x, y, Rgb([255, 0, 0]));
                    }
                }
                for y in 89..93 {
                    original.put_pixel(112, y, Rgb([0; 3]));
                }
            }
            let mut p = Page::new(
                0,
                "MOS policy".into(),
                crate::model::Source::Image("unused".into()),
            );
            p.regions.push(Region {
                uid: crate::model::new_region_id(),
                kind: Kind::Status,
                text: name.into(),
                rect: BoxN {
                    x: 120. / 360.,
                    y: 76. / 180.,
                    w: 75. / 360.,
                    h: 28. / 180.,
                },
                manual: true,
                remove: true,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: true,
                removal_requested: true,
                review_choice: Some(crate::model::ReviewChoice::Remove),
            });
            let mut out = RgbImage::from_pixel(360, 180, Rgb([192; 3]));
            let records = restore(&mut out, &capture(&original, &p), &Settings::default());
            assert_eq!(out.get_pixel(110, 90).0, [221; 3], "fill={fill}");
            assert!(
                crate::processing::luma(out.get_pixel(145, 90).0) < 40,
                "MOS lettering lost on {fill}"
            );
            assert_eq!(out.get_pixel(100, 90).0, [128; 3]);
            if name.starts_with("UCP-") || name.starts_with("LCP-") {
                assert_eq!(
                    out.get_pixel(112, 90).0,
                    [0; 3],
                    "The internal annunciator keeps its black glyph without red fill"
                );
            }
            assert_eq!(
                out.get_pixel(85, 90).0,
                [192; 3],
                "A neighboring source point was restored"
            );
            assert_eq!(records.len(), 1);
            assert!(!removable(&p.regions[0], &Settings::default()));
        }
    }
    #[test]
    fn a_limit_keeps_its_letters_without_reinstating_the_neighboring_alarm_rim() {
        let mut page = Page::new(
            0,
            "alarm".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions.push(Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Alarm,
            text: "HH".into(),
            rect: BoxN {
                x: 0.5,
                y: 0.4,
                w: 0.2,
                h: 0.2,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
            removal_requested: false,
            review_choice: Some(crate::model::ReviewChoice::Keep),
        });
        let mut source = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        for y in 33..66 {
            source.put_pixel(94, y, Rgb([238, 49, 36]));
        }
        for x in 90..130 {
            if x != 94 {
                source.put_pixel(x, 41, Rgb([95; 3]));
            }
        }
        for x in [102, 114, 121, 133] {
            for y in 41..59 {
                source.put_pixel(x, y, Rgb([35; 3]));
            }
        }
        let shots = capture(&source, &page);
        assert_eq!(shots.len(), 1);
        let mut cleaned = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        cleaned.put_pixel(94, 41, Rgb([95; 3]));
        restore(&mut cleaned, &shots, &Settings::default());
        assert_eq!(cleaned.get_pixel(102, 50).0, [35; 3]);
        assert_eq!(cleaned.get_pixel(94, 41).0, [95; 3]);
        assert_eq!(cleaned.get_pixel(94, 48).0, [192; 3]);
    }

    #[test]
    fn exact_alarm_limits_survive_legacy_removal_and_disabled_label_protection() {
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
            assert!(!removable(&r, &settings));
            settings.preserve_static_labels = false;
            assert!(!removable(&r, &settings));
            settings.preserve_static_labels = true;
        }
        r.choose(crate::model::ReviewChoice::Keep);
        assert!(!removable(&r, &settings));
        r.choose(crate::model::ReviewChoice::Remove);
        settings.remove_dynamic_status = false;
        assert!(!removable(&r, &settings));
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
        assert_eq!(cleaned.get_pixel(25, 25).0, [221; 3]);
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
        assert_eq!(cleaned.get_pixel(25, 25).0, [221; 3]);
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
    fn limits_remain_protected_regardless_of_status_selection_or_seal_policy() {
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
        assert!(!removable(&region, &settings));
        settings.safety_seals = SealPolicy::Neutralize;
        let mut page = Page::new(0, "limits".into(), Source::Image("unused.png".into()));
        page.regions.push(region.clone());
        let mut original = RgbImage::from_pixel(8, 8, Rgb([192; 3]));
        for y in 1..7 {
            for x in [1, 3, 5, 7] {
                original.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        for x in 1..8 {
            original.put_pixel(x, 4, Rgb([20; 3]));
        }
        let snapshots = capture(&original, &page);
        let mut blank = RgbImage::from_pixel(8, 8, Rgb([192; 3]));
        assert!(!restore(&mut blank, &snapshots, &settings).is_empty());
        assert_eq!(blank, original);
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
    fn startup_plate_preserves_neighboring_number_and_lower_pipe() {
        for name in ["MSUO", "ASUO"] {
            for (left, top) in [(30, 24), (56, 42)] {
                let mut src = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
                let mut p = page("unseen instrument");
                p.regions
                    .push(px_region(name, Kind::Status, left - 9, top, 115, 40));
                for j in top..top + 40 {
                    src.put_pixel(left - 10, j, Rgb([80; 3]));
                    for i in left..left + 106 {
                        let color = if j == top {
                            [194, 36, 171]
                        } else if i == left || i == left + 105 || j == top + 39 {
                            [100; 3]
                        } else if (top + 9..top + 32).contains(&j) && (i - left) % 24 < 7 {
                            [237; 3]
                        } else {
                            [132; 3]
                        };
                        src.put_pixel(i, j, Rgb(color));
                    }
                }
                for i in 0..200 {
                    src.put_pixel(i, top + 43, Rgb([79; 3]));
                }
                let mut dst = src.clone();
                restore(&mut dst, &capture(&src, &p), &settings());
                assert_eq!(dst.get_pixel(left - 10, top + 18).0, [80; 3]);
                assert_eq!(dst.get_pixel(left + 14, top + 18).0, [221; 3]);
                assert_eq!(dst.get_pixel(left + 26, top + 18).0, [0; 3]);
                assert!((0..200).all(|i| dst.get_pixel(i, top + 43) == src.get_pixel(i, top + 43)));
            }
        }
    }
    #[test]
    fn mos_owns_only_the_intersection_with_a_magenta_corner() {
        let mut p = page("intersecting frames");
        p.regions
            .push(px_region("MOS", Kind::Status, 60, 14, 107, 54));
        let mut src = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        for j in 15..69 {
            for i in 60..167 {
                let tone = if !(64..163).contains(&i) || !(19..65).contains(&j) {
                    95
                } else if (28..57).contains(&j) && (i - 60) % 32 < 10 {
                    255
                } else {
                    128
                };
                src.put_pixel(i, j, Rgb([tone; 3]));
            }
        }
        for j in 65..90 {
            for i in 8..64 {
                if j < 72 || i >= 57 {
                    src.put_pixel(i, j, Rgb([255, 0, 255]));
                }
            }
        }
        let snapshots = capture(&src, &p);
        let s = &snapshots[0];
        let (l, t, r, b) = s.shared_mos_frame.unwrap();
        assert_eq!((l + s.x, t + s.y, r + s.x, b + s.y), (60, 15, 167, 69));
        let mut out = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        restore(&mut out, &snapshots, &settings());
        assert!(out.pixels().all(|p| crate::processing::px_sat(p.0) == 0));
        assert_eq!(out.get_pixel(60, 68).0, [128; 3]);
        assert_eq!(out.get_pixel(59, 68).0, [192; 3]);
        assert_eq!(out.get_pixel(60, 69).0, [192; 3]);
        assert_eq!(out.get_pixel(93, 38).0, [0; 3]);
        assert_eq!(out.get_pixel(83, 38).0, [221; 3]);
        p.regions
            .push(px_region("guard", Kind::Protect, 60, 64, 4, 6));
        assert!(capture(&src, &p)[0].shared_mos_frame.is_none());
        src.put_pixel(60, 55, Rgb([192; 3]));
        assert!(mos_corner::frame(&src, (60, 14, 167, 68)).is_none());
    }

    fn mos_under_alarm(line: [u8; 3]) -> (RgbImage, Page) {
        let mut source = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        for y in 28..70 {
            for x in 60..144 {
                if !(63..141).contains(&x)
                    || y >= 67
                    || ((36..61).contains(&y) && [75, 95, 123].contains(&x))
                {
                    source.put_pixel(x, y, Rgb([150; 3]));
                }
            }
        }
        for y in 25..28 {
            for x in 10..152 {
                source.put_pixel(x, y, Rgb(line));
            }
        }
        let mut p = page("shared border");
        p.regions
            .push(px_region("MOS", Kind::Status, 63, 29, 78, 37));
        // The adjacent reading overlaps the top border in its OCR padding.
        p.regions
            .push(px_region("1.5", Kind::Value, 10, 5, 142, 23));
        (source, p)
    }

    #[test]
    fn gray_mos_requires_all_four_bands_and_preserves_the_space_above() {
        let mut p = page("Soft corners");
        p.regions
            .push(px_region("MOS", Kind::Status, 60, 25, 88, 50));
        let mut image = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        for y in 30..73 {
            for x in 64..144 {
                let corner = !(66..142).contains(&x) && !(32..71).contains(&y);
                let light = (39..64).contains(&y)
                    && ((76..81).contains(&x) || (96..103).contains(&x) || (122..128).contains(&x));
                let tone = if light {
                    229
                } else if corner {
                    184
                } else {
                    136
                };
                image.put_pixel(x, y, Rgb([tone; 3]));
            }
        }
        let snapshots = capture(&image, &p);
        let snap = &snapshots[0];
        let (l, t, r, b) =
            gray_mos_bands(snap).expect("dark bands remain despite the soft corners");
        assert_eq!(
            (l + snap.x, t + snap.y, r + snap.x, b + snap.y),
            (64, 30, 144, 73)
        );
        let mut result = image.clone();
        restore(&mut result, &snapshots, &settings());
        for x in 64..144 {
            assert_eq!(result.get_pixel(x, 30).0, [128; 3]);
            assert_eq!(result.get_pixel(x, 29).0, [192; 3]);
        }
        for x in 55..150 {
            for y in 25..45 {
                image.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        assert!(gray_mos_bands(&capture(&image, &p)[0]).is_none());
    }

    #[test]
    fn mos_shared_alarm_edge_is_complete_and_does_not_restore_the_alarm() {
        for color in [[0, 191, 191], [238, 49, 36]] {
            let (source, p) = mos_under_alarm(color);
            let snapshots = capture(&source, &p);
            let mut protection = image::GrayImage::new(200, 100);
            mark_final_protection(&mut protection, &snapshots, &settings());
            let mut out = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
            restore(&mut out, &snapshots, &settings());
            for x in 60..144 {
                assert_eq!(out.get_pixel(x, 25).0, [128; 3], "top at x={x}");
                assert_eq!(protection.get_pixel(x, 25).0, [255]);
                assert_eq!(out.get_pixel(x, 69).0, [128; 3]);
            }
            for x in [59, 144] {
                assert_eq!(out.get_pixel(x, 25).0, [192; 3]);
                assert_eq!(protection.get_pixel(x, 25).0, [0]);
            }
            assert_eq!(out.get_pixel(75, 44).0, [0; 3]);
            assert_eq!(out.get_pixel(80, 44).0, [221; 3]);
            assert!(out.pixels().all(|p| crate::processing::px_sat(p.0) == 0));
        }
    }

    #[test]
    fn mos_shared_edge_clips_automatic_padding_only_during_border_cleanup() {
        let (source, mut p) = mos_under_alarm([0, 191, 191]);
        p.regions[0] = px_region("MOS", Kind::Status, 54, 23, 95, 48);
        for manual in [false, true] {
            p.regions[0].manual = manual;
            let snapshots = capture(&source, &p);
            let borders = border_page(&p, &snapshots, source.dimensions());
            let owns = |rect: BoxN, x: f32| rect.contains(x / 200., 26.5 / 100.);
            assert!(owns(p.regions[0].rect, 58.5));
            assert!(owns(borders.regions[0].rect, 60.5));
            assert!(owns(borders.regions[0].rect, 143.5));
            assert_eq!(owns(borders.regions[0].rect, 58.5), manual);
            assert_eq!(owns(borders.regions[0].rect, 145.5), manual);
        }
    }

    #[test]
    fn mos_shared_edge_requires_source_evidence_and_a_confirmed_mos() {
        for case in ["open", "no side", "unconfirmed", "different identifier"] {
            let (mut source, mut p) = mos_under_alarm([0, 191, 191]);
            match case {
                "open" => {
                    for y in 25..28 {
                        source.put_pixel(98, y, Rgb([192; 3]));
                    }
                }
                "no side" => {
                    for y in 37..56 {
                        for x in 60..63 {
                            source.put_pixel(x, y, Rgb([192; 3]));
                        }
                    }
                }
                "unconfirmed" => {
                    p.regions[0].independently_confirmed = false;
                    p.regions[0].confidence = Some(0.6);
                }
                _ => p.regions[0].text = "UCP".into(),
            }
            let snapshots = capture(&source, &p);
            assert!(
                !InactiveBadge::from_snapshot(&snapshots[0]).framed,
                "{case}"
            );
        }
    }

    #[test]
    fn compressed_seal_requires_proof_and_respects_protected_pixels() {
        let mut src = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        for y in 30..64 {
            for x in 64..136 {
                let face = if !(67..133).contains(&x) || !(33..61).contains(&y) {
                    [34; 3]
                } else if (36..56).contains(&y) && (x - 67) % 21 < 6 {
                    [242, 144, 140]
                } else {
                    [207, 32, 30]
                };
                src.put_pixel(x, y, Rgb(face));
            }
        }
        let mut p = page("compressed");
        let normalize = |src: &RgbImage, p: &Page| {
            let mut dst = src.clone();
            compressed_plate::apply(src, &mut dst, &mut image::GrayImage::new(200, 100), p);
            dst
        };
        assert_eq!(src, normalize(&src, &p));
        for y in 64..85 {
            src.put_pixel(100, y, Rgb([25; 3]));
        }
        let restored = normalize(&src, &p);
        assert_eq!(restored.get_pixel(70, 40).0, [0; 3]);
        assert_eq!(restored.get_pixel(78, 40).0, [221; 3]);
        assert_eq!(restored.get_pixel(100, 70), src.get_pixel(100, 70));
        p.regions
            .push(px_region("protected", Kind::Protect, 78, 40, 3, 4));
        assert_eq!(src, normalize(&src, &p));
    }

    #[test]
    fn reversed_psd_overprint_keeps_four_rails_letters_and_valve_at_half_scale() {
        for offset in [0, 1] {
            let mut source = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
            let top = 20 + offset;
            for y in top..top + 36 {
                for x in 40..120 {
                    let rail = !(43..117).contains(&x) || !(top + 3..top + 33).contains(&y);
                    let glyph = (y < top + 4
                        && ((50..69).contains(&x)
                            || (73..89).contains(&x)
                            || (93..110).contains(&x)))
                        || (y < top + 26
                            && ((50..54).contains(&x)
                                || (73..77).contains(&x)
                                || (93..97).contains(&x)));
                    let coverage = if glyph {
                        255
                    } else if x == 54 && y < top + 26 {
                        147
                    } else {
                        0
                    };
                    source.put_pixel(
                        x,
                        y,
                        Rgb([if rail { coverage } else { 255 }, coverage, coverage]),
                    );
                }
            }
            for y in top + 36..90 {
                source.put_pixel(80, y, Rgb([0; 3]));
            }
            let mut p = page("overprinted PSD");
            p.regions
                .push(px_region("PSD", Kind::Interlock, 35, top - 5, 85, 41));
            let settings = Settings::default();
            let snapshots = capture(&source, &p);
            assert!(snapshots[0].red_seal.is_some());
            let mut out = source.clone();
            restore(&mut out, &snapshots, &settings);
            for (x, y, before) in source.enumerate_pixels() {
                if !(40..120).contains(&x) || !(top..top + 36).contains(&y) {
                    assert_eq!(out.get_pixel(x, y), before, "Stem or background changed");
                }
            }
            // The white overprint was a real part of the top of each letter.
            assert_eq!(out.get_pixel(57, top + 5).0, [0; 3]);
            assert_eq!(out.get_pixel(54, top + 10).0, [94; 3]);
            assert_eq!(out.get_pixel(65, top + 10).0, [221; 3]);
            let mut duplicate = p.clone();
            duplicate
                .regions
                .push(px_region("PSD", Kind::Interlock, 40, top, 80, 35));
            let mut same = source.clone();
            restore(&mut same, &capture(&source, &duplicate), &settings);
            assert_eq!(same, out);
            let rotated = image::imageops::rotate270(&source);
            let vertical =
                red_seal::RedSeal::read(&rotated, &vec![true; 20000], (top, 80, top + 36, 160))
                    .unwrap();
            for y in 80..160 {
                for x in top..top + 36 {
                    assert_eq!(vertical.pixel(&rotated, x, y), out.get_pixel(199 - y, x).0);
                }
            }
            let resized =
                image::imageops::resize(&out, 100, 50, image::imageops::FilterType::Lanczos3);
            for x in 20..60 {
                for y in [11, 27] {
                    assert!(
                        (y - 1..=y + 1).any(|j| resized.get_pixel(x, j)[0] < 115),
                        "broken horizontal rim at ({x},{y})"
                    );
                }
            }
            for y in 11..28 {
                for x in [21, 58] {
                    assert!(
                        (x - 1..=x + 1).any(|i| resized.get_pixel(i, y)[0] < 115),
                        "broken vertical rim at ({x},{y})"
                    );
                }
            }
            let mut damaged = source.clone();
            damaged.put_pixel(41, top + 16, Rgb([192; 3]));
            assert!(capture(&damaged, &p)[0].red_seal.is_none());
            let mut manual = p.clone();
            manual.regions[0].choose(crate::model::ReviewChoice::Keep);
            let mut output = source.clone();
            restore(&mut output, &capture(&source, &manual), &settings);
            assert_eq!(output, source);
            p.regions
                .push(px_region("protected", Kind::Protect, 53, top + 1, 6, 5));
            let seals = capture(&source, &p);
            assert!(
                seals[0].red_seal.is_none(),
                "Protected lettering cannot be realigned"
            );
        }
    }

    #[test]
    fn a_psd_ocr_box_can_include_a_small_margin_outside_its_real_closed_frame() {
        let mut source = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        for y in 30..46 {
            for x in 40..76 {
                if x == 40
                    || x == 75
                    || y == 30
                    || y == 45
                    || [48, 58, 68].contains(&x) && (32..44).contains(&y)
                {
                    source.put_pixel(x, y, Rgb([0; 3]));
                }
            }
        }
        for x in 35..82 {
            source.put_pixel(x, 55, Rgb([60; 3]));
        }
        let mut p = page("padded seal");
        let mut r = px_region("[PSD]", Kind::Interlock, 38, 28, 40, 20);
        r.confidence = Some(0.88);
        r.independently_confirmed = false;
        p.regions.push(r);
        let mut image = source.clone();
        let records = restore(&mut image, &capture(&source, &p), &Settings::default());
        assert_eq!(image.get_pixel(44, 35).0, [221; 3]);
        assert_eq!(image.get_pixel(48, 35).0, [0; 3]);
        assert_eq!(image.get_pixel(50, 55), source.get_pixel(50, 55));
        assert_eq!(records[0].action, "color_neutralized");
        for y in 29..47 {
            source.put_pixel(75, y, Rgb([192; 3]));
        }
        let mut open = source.clone();
        restore(&mut open, &capture(&source, &p), &Settings::default());
        assert_eq!(open, source, "An open edge cannot supply the missing frame");
    }

    #[test]
    fn a_red_seal_retains_black_letters_when_the_frame_dominates_the_color_histogram() {
        let mut image = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        for j in 30..60 {
            for i in 45..123 {
                let red = if !(34..56).contains(&j)
                    || !(49..119).contains(&i)
                    || (j > 38 && i % 20 < 7)
                {
                    0
                } else if j > 38 && i % 20 == 7 {
                    128
                } else {
                    255
                };
                image.put_pixel(i, j, Rgb([red, 0, 0]));
            }
        }
        for y in 60..81 {
            image.put_pixel(84, y, Rgb([0; 3]));
        }
        let mut p = page("dark on red");
        p.regions
            .push(px_region("ESD", Kind::Interlock, 48, 33, 72, 24));
        let mut output = image.clone();
        restore(&mut output, &capture(&image, &p), &Settings::default());
        assert_eq!(output.get_pixel(70, 45).0, [221; 3]);
        assert_eq!(output.get_pixel(62, 45).0, [0; 3]);
        assert_eq!(output.get_pixel(67, 45).0, [111; 3]);
        assert_eq!(output.get_pixel(84, 60), image.get_pixel(84, 60));
        p.regions[0].choose(crate::model::ReviewChoice::Keep);
        let mut kept = image.clone();
        restore(&mut kept, &capture(&image, &p), &Settings::default());
        assert_eq!(kept, image);
    }

    #[test]
    fn dense_black_valve_plates_on_gray_keep_dark_ink_and_the_valve_stem() {
        let mut source = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        for y in 30..46 {
            for x in 40..76 {
                let frame = !(42..74).contains(&x) || !(32..44).contains(&y);
                let strokes = (32..42).contains(&y)
                    && ((44..50).contains(&x) || (54..60).contains(&x) || (64..70).contains(&x));
                if frame || strokes {
                    source.put_pixel(x, y, Rgb([0; 3]));
                }
            }
        }
        for y in 46..53 {
            source.put_pixel(58, y, Rgb([0; 3]));
        }
        for (label, kind) in [
            ("PSD", Kind::Interlock),
            ("ESD", Kind::Interlock),
            ("UCP", Kind::Status),
            ("LCP", Kind::Status),
        ] {
            let mut page = page("dense valve plate");
            page.regions.push(px_region(label, kind, 40, 30, 36, 16));
            let mut image = source.clone();
            restore(&mut image, &capture(&source, &page), &Settings::default());
            assert_eq!(image.get_pixel(45, 36).0, [0; 3], "{label}");
            assert_eq!(image.get_pixel(52, 36).0, [221; 3], "{label}");
            assert_eq!(image.get_pixel(58, 48), source.get_pixel(58, 48));
        }
    }

    #[test]
    fn a_black_filled_psd_retains_its_source_letters_on_a_light_plate() {
        let mut source = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        for y in 30..46 {
            for x in 40..76 {
                source.put_pixel(
                    x,
                    y,
                    Rgb([if [48, 58, 68].contains(&x) && (32..44).contains(&y) {
                        255
                    } else {
                        0
                    }; 3]),
                );
            }
        }
        for x in 35..82 {
            source.put_pixel(x, 55, Rgb([60; 3]));
        }
        let mut p = page("black seal");
        let mut r = px_region("[PSD]", Kind::Interlock, 40, 30, 36, 16);
        r.confidence = Some(0.88);
        r.independently_confirmed = false;
        p.regions.push(r);
        let mut image = source.clone();
        let records = restore(&mut image, &capture(&source, &p), &Settings::default());
        assert_eq!(image.get_pixel(44, 35).0, [221; 3]);
        assert_eq!(image.get_pixel(48, 35).0, [0; 3]);
        assert_eq!(image.get_pixel(50, 55), source.get_pixel(50, 55));
        assert_eq!(records[0].action, "color_neutralized");
        p.regions[0].choose(crate::model::ReviewChoice::Keep);
        let mut kept = source.clone();
        restore(&mut kept, &capture(&source, &p), &Settings::default());
        assert_eq!(kept, source);
    }

    #[test]
    fn gray_psd_becomes_black_on_light_gray_without_changing_frame_or_valve() {
        let mut original = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        for y in 30..46 {
            for x in 40..76 {
                original.put_pixel(
                    x,
                    y,
                    Rgb(if x == 40 || x == 75 || y == 30 || y == 45 {
                        [60; 3]
                    } else if [48, 58, 68].contains(&x) {
                        [255; 3]
                    } else if [49, 59, 69].contains(&x) {
                        [191; 3]
                    } else {
                        [127; 3]
                    }),
                );
            }
        }
        for x in 35..82 {
            original.put_pixel(x, 55, Rgb([60; 3]));
        }
        let mut page = page("gray-psd");
        page.regions
            .push(px_region("PSD", Kind::Interlock, 40, 30, 36, 16));
        let snapshots = capture(&original, &page);
        let mut cleaned = original.clone();
        let records = restore(&mut cleaned, &snapshots, &Settings::default());
        assert_eq!(cleaned.get_pixel(44, 35).0, [221; 3]);
        assert_eq!(cleaned.get_pixel(48, 35).0, [0; 3]);
        assert_eq!(cleaned.get_pixel(49, 35).0, [111; 3]);
        assert_eq!(cleaned.get_pixel(40, 35).0, [128; 3]);
        assert_eq!(cleaned.get_pixel(50, 55), original.get_pixel(50, 55));
        assert_eq!(records[0].action, "color_neutralized");
        assert_eq!(
            describe(&original, &page, &Settings::default())[0].action,
            records[0].action
        );
        for (x, y, width, height) in [(50, 30, 26, 16), (40, 32, 36, 14)] {
            let mut clipped_page = page.clone();
            clipped_page.regions[0].rect =
                px_region("PSD", Kind::Interlock, x, y, width, height).rect;
            let mut clipped = original.clone();
            let clipped_records = restore(
                &mut clipped,
                &capture(&original, &clipped_page),
                &Settings::default(),
            );
            assert_eq!(
                clipped, cleaned,
                "Clipped OCR must normalize the complete identifier, including its AA, while preserving the frame and valve"
            );
            assert_eq!(clipped.get_pixel(48, 31).0, [0; 3]);
            assert_eq!(clipped.get_pixel(49, 31).0, [111; 3]);
            assert_eq!(clipped_records[0].action, "color_neutralized");
            assert_eq!(
                describe(&original, &clipped_page, &Settings::default())[0].action,
                clipped_records[0].action
            );
            clipped_page.regions[0].choose(crate::model::ReviewChoice::Keep);
            let mut kept_clipped = original.clone();
            restore(
                &mut kept_clipped,
                &capture(&original, &clipped_page),
                &Settings::default(),
            );
            assert_eq!(kept_clipped, original, "Keep also owns the clipped badge");
        }
        let disabled = Settings {
            remove_dynamic_status: false,
            ..settings()
        };
        let mut kept = original.clone();
        restore(&mut kept, &snapshots, &disabled);
        assert_eq!(kept, original);
        page.regions[0].choose(crate::model::ReviewChoice::Keep);
        restore(&mut kept, &capture(&original, &page), &Settings::default());
        assert_eq!(kept, original);
    }

    #[test]
    fn every_gray_seal_lightens_black_and_white_letters_but_preserves_its_bevel() {
        for name in ["ESD", "PSD", "HIPPS"] {
            for (canvas, white) in [(192, false), (192, true), (30, false), (30, true)] {
                let mut original = RgbImage::from_pixel(200, 100, Rgb([canvas; 3]));
                for y in 24..56 {
                    for x in 30..110 {
                        let value = if x == 30 || x == 109 || y == 24 || y == 55 {
                            221
                        } else if [48, 63, 78].contains(&x) && (33..47).contains(&y) {
                            if white {
                                255
                            } else {
                                0
                            }
                        } else if [49, 64, 79].contains(&x) && (33..47).contains(&y) {
                            if white {
                                191
                            } else {
                                64
                            }
                        } else {
                            128
                        };
                        original.put_pixel(x, y, Rgb([value; 3]));
                    }
                }
                for y in 60..90 {
                    original.put_pixel(70, y, Rgb([95; 3]));
                }
                let mut p = page("gray safety cell");
                // The text core cannot see the enclosing light bevel in its
                // ordinary half-height snapshot; expansion needs frame proof.
                p.regions
                    .push(px_region(name, Kind::Interlock, 45, 32, 40, 16));
                let snapshots = capture(&original, &p);
                let badge = InactiveBadge::from_snapshot(&snapshots[0]);
                assert!(badge.framed, "{name}, canvas{canvas}, white{white}");
                let mut cleaned = original.clone();
                let records = restore(&mut cleaned, &snapshots, &Settings::default());
                assert!(crate::processing::luma(cleaned.get_pixel(40, 40).0) >= 180);
                assert_eq!(cleaned.get_pixel(48, 40).0, [0; 3]);
                let edge = crate::processing::luma(cleaned.get_pixel(49, 40).0);
                assert!(
                    (80..=120).contains(&edge),
                    "Antialiased seal letter lost its coverage: {edge}"
                );
                for (x, y, before) in original.enumerate_pixels() {
                    if before.0 == [221; 3] {
                        assert_eq!(cleaned.get_pixel(x, y).0, [128; 3], "The complete source outline remains visible in the uniform plate style");
                    } else if before.0 == [95; 3] || before.0 == [canvas; 3] {
                        assert_eq!(
                            cleaned.get_pixel(x, y),
                            before,
                            "source contour/canvas at {x},{y}"
                        );
                    }
                }
                assert_eq!(records[0].action, "color_neutralized");
                assert_eq!(
                    describe(&original, &p, &Settings::default())[0].action,
                    records[0].action
                );
                p.regions[0].choose(crate::model::ReviewChoice::Keep);
                let mut kept = original.clone();
                let records = restore(&mut kept, &capture(&original, &p), &Settings::default());
                assert_eq!(kept, original);
                assert_eq!(records[0].action, "preserved");
            }
        }
    }

    #[test]
    fn expanded_gray_psd_capture_does_not_restore_a_connected_valve_or_canvas_corner() {
        let mut original = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        for y in 30..46 {
            for x in 40..76 {
                let color = if x == 40 || x == 75 || y == 30 || y == 45 {
                    60
                } else if [48, 58, 68].contains(&x) {
                    255
                } else if [49, 59, 69].contains(&x) {
                    191
                } else {
                    127
                };
                original.put_pixel(x, y, Rgb([color; 3]));
            }
        }
        original.put_pixel(40, 30, Rgb([192; 3]));
        for y in 46..62 {
            original.put_pixel(57, y, Rgb([60; 3]));
        }
        for y in 55..62 {
            for x in 50..65 {
                original.put_pixel(
                    x,
                    y,
                    Rgb([if x == 50 || x == 64 || y == 55 || y == 61 {
                        60
                    } else {
                        127
                    }; 3]),
                );
            }
        }
        let mut page = page("clipped-psd-connected-valve");
        page.regions
            .push(px_region("PSD", Kind::Interlock, 50, 30, 26, 16));
        let snapshots = capture(&original, &page);
        assert_eq!(snapshots.len(), 1);
        assert!(snapshots[0].x <= 40, "The full badge needs wider capture");
        assert!(snapshots[0].y + snapshots[0].pixels.height() > 55);
        let mut cleaned = RgbImage::from_pixel(200, 100, Rgb([30; 3]));
        restore(&mut cleaned, &snapshots, &Settings::default());
        assert_eq!(cleaned.get_pixel(40, 35).0, [128; 3]);
        assert_eq!(cleaned.get_pixel(44, 35).0, [221; 3]);
        assert_eq!(cleaned.get_pixel(48, 35).0, [0; 3]);
        assert_eq!(cleaned.get_pixel(49, 35).0, [111; 3]);
        assert_eq!(cleaned.get_pixel(40, 30).0, [30; 3]);
        for y in 46..62 {
            for x in 50..65 {
                assert_eq!(
                    cleaned.get_pixel(x, y).0,
                    [30; 3],
                    "Expanded safety padding must not restore the neighboring valve at {x},{y}"
                );
            }
        }
        let mut protection = image::GrayImage::new(200, 100);
        mark_final_protection(&mut protection, &snapshots, &Settings::default());
        assert_eq!(protection.get_pixel(40, 30)[0], 0);
        assert_eq!(protection.get_pixel(49, 35)[0], 255);
        for y in 46..62 {
            for x in 50..65 {
                assert_eq!(protection.get_pixel(x, y)[0], 0);
            }
        }
    }

    #[test]
    fn unfilled_safety_identifier_keeps_its_original_capture_padding() {
        let mut original = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        for y in 32..44 {
            for x in [52, 60, 68] {
                original.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        let mut page = page("unfilled-psd");
        page.regions
            .push(px_region("PSD", Kind::Interlock, 50, 30, 26, 16));
        let snapshots = capture(&original, &page);
        assert_eq!(snapshots.len(), 1);
        assert!(InactiveBadge::from_snapshot(&snapshots[0]).fill.is_none());
        assert_eq!((snapshots[0].x, snapshots[0].y), (42, 22));
        assert_eq!(snapshots[0].pixels.dimensions(), (42, 32));
    }

    #[test]
    fn expanded_gray_psd_capture_does_not_claim_a_laterally_connected_compartment() {
        let mut original = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        for y in 30..46 {
            for x in 40..76 {
                original.put_pixel(
                    x,
                    y,
                    Rgb([if x == 40 || x == 75 || y == 30 || y == 45 {
                        60
                    } else if [48, 58, 68].contains(&x) {
                        255
                    } else if [49, 59, 69].contains(&x) {
                        191
                    } else {
                        127
                    }; 3]),
                );
            }
        }
        for y in 32..44 {
            for x in 79..91 {
                original.put_pixel(
                    x,
                    y,
                    Rgb([if x == 79 || x == 90 || y == 32 || y == 43 {
                        60
                    } else {
                        127
                    }; 3]),
                );
            }
        }
        for x in 75..80 {
            original.put_pixel(x, 38, Rgb([60; 3]));
        }
        let mut page = page("clipped-psd-lateral-compartment");
        page.regions
            .push(px_region("PSD", Kind::Interlock, 50, 30, 26, 16));
        let snapshots = capture(&original, &page);
        let snapshot = &snapshots[0];
        let badge = InactiveBadge::from_snapshot(snapshot);
        assert!(badge.framed);
        assert_eq!(
            (
                snapshot.x + badge.bounds.0,
                snapshot.y + badge.bounds.1,
                snapshot.x + badge.bounds.2,
                snapshot.y + badge.bounds.3,
            ),
            (40, 30, 76, 46),
            "A shared outline must not merge the two filled compartments"
        );
        let mut cleaned = original.clone();
        restore(&mut cleaned, &snapshots, &Settings::default());
        assert_eq!(cleaned.get_pixel(48, 35).0, [0; 3]);
        assert_eq!(cleaned.get_pixel(49, 35).0, [111; 3]);
        for y in 32..44 {
            for x in 79..91 {
                assert_eq!(cleaned.get_pixel(x, y), original.get_pixel(x, y));
            }
        }
        assert_eq!(cleaned.get_pixel(75, 38).0, [128; 3]);
        for x in 76..80 {
            assert_eq!(cleaned.get_pixel(x, 38), original.get_pixel(x, 38));
        }
        let mut protection = image::GrayImage::new(200, 100);
        mark_final_protection(&mut protection, &snapshots, &Settings::default());
        assert_eq!(protection.get_pixel(49, 35)[0], 255);
        for y in 32..44 {
            for x in 79..91 {
                assert_eq!(protection.get_pixel(x, y)[0], 0);
            }
        }
        assert_eq!(protection.get_pixel(77, 38)[0], 0);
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
        let (out, _) = crate::processing::clean_with_trace(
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
    fn seal_color_policy_never_erases_a_source_alarm_annotation() {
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
        assert_eq!(preserve.get_pixel(106, 55), img.get_pixel(106, 55));
        assert_eq!(neutral.get_pixel(106, 55), img.get_pixel(106, 55));
    }
}

#[cfg(test)]
mod faint_tests {
    use super::*;
    #[test]
    fn a_soft_mos_outline_needs_both_sides_top_base_and_letters() {
        let mut img = RgbImage::from_pixel(150, 100, Rgb([192; 3]));
        let rect = (30, 30, 110, 70);
        let check = |image: &RgbImage| faint_mos_rim(image, rect, [192; 3]);
        for y in 30..70 {
            for x in 30..110 {
                let value = if !(30 + 3..110 - 3).contains(&x) || y >= 67 {
                    164
                } else if y < 34 {
                    178
                } else if (40..60).contains(&y) && x % 10 < 4 {
                    160
                } else {
                    192
                };
                img.put_pixel(x, y, Rgb([value; 3]));
            }
        }
        assert!(check(&img).is_some());
        for x in 33..107 {
            for y in 30..34 {
                img.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        assert!(check(&img).is_none());
    }
}
