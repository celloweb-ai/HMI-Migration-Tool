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
        || preserved_badge(region)
        || (region.kind != Kind::Unit && semantic_kind(&region.text).is_some())
}

pub fn confirmed(region: &Region) -> bool {
    region.manual || region.independently_confirmed || region.confidence.unwrap_or(0.) >= 0.85
}

/// Alarm limit annotations remain part of the source background. A liter
/// engineering unit spelled "L" is governed by the unit policy separately.
pub fn preserved_alarm_limit(region: &Region) -> bool {
    region.kind != Kind::Unit && semantic_kind(&region.text) == Some(Kind::Alarm)
}

/// MOS and controller identifiers retain dark lettering on a light plate.
pub fn preserved_badge(region: &Region) -> bool {
    !matches!(region.kind, Kind::Unit | Kind::Protect) && {
        let text = region.text.trim().to_ascii_uppercase();
        matches!(text.as_str(), "MOS" | "UCP" | "LCP")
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

fn should_neutralize(snapshot: &Snapshot, settings: &Settings, badge: &InactiveBadge) -> bool {
    let region = &snapshot.region;
    if preserved_badge(region) {
        return confirmed(region);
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
    badge_frame_pixels(&snapshot.pixels, &snapshot.mask, snapshot.core, surface)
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
        let frame = fill
            .and_then(|_| gray_frame.or_else(|| badge_frame(snapshot, surface)))
            .or_else(|| {
                neutral_badge
                    .then(|| badge_frame(snapshot, surface))
                    .flatten()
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

    fn pixel_at(&self, p: [u8; 3], x: u32, y: u32) -> [u8; 3] {
        if !self.contains(x, y) {
            return p;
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
    Some(Snapshot {
        region: region.clone(),
        x,
        y,
        pixels,
        canvas,
        core,
        mask,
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
                if expanded_badge.framed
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
    for snapshot in snapshots {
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
            if neutralize && crate::processing::px_sat(p) > 24 && !badge.contains(x, y) {
                continue;
            }
            if neutralize {
                let inactive = badge.pixel_at(p, x, y);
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
            let badge = InactiveBadge::from_snapshot(&snapshot);
            let neutralized = should_neutralize(&snapshot, settings, &badge)
                && snapshot.pixels.enumerate_pixels().any(|(x, y, p)| {
                    (snapshot.mask[(y * snapshot.pixels.width() + x) as usize]
                        || badge.canonical_interior(x, y))
                        && (badge.fill.is_none() || badge.contains(x, y))
                        && badge.pixel_at(p.0, x, y) != p.0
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
    fn mos_keeps_dark_letters_and_a_uniform_light_rectangle_even_after_legacy_remove() {
        for (name, fill, ink) in [
            ("MOS", 128, 255),
            ("MOS", 192, 166),
            ("MOS", 221, 0),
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
