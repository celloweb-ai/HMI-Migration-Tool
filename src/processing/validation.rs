//! Reference-based cleanup checks run before palette changes and resizing.
use super::*;
use std::collections::HashSet;

const MAX_POINTS: usize = 200_000;
pub(super) const INVERSE_BUDGET: usize = MAX_POINTS / 2;
#[derive(Default)]
pub(super) struct Audit {
    edges: Vec<(u32, u32, [u8; 3])>,
    pub(super) rails: residual_fields::Rails,
    pub(super) verified_badges: Vec<(structural_details::Bounds, u8)>,
    override_frames: Vec<(u32, u32, u32, u32)>,
    readouts: Vec<Readout>,
    frames: Vec<(u64, framed_status::Reference)>,
    pending: usize,
    position_ink: Vec<(u64, Vec<(u32, u32)>)>,
    pending_positions: usize,
    labels: usize,
    limited: bool,
    alarm_icons: Vec<valve_alarms::Icon>,
    explicit: Option<protection::Reference>,
    inverse: inverse_audit::Reference,
    crop: BoxN,
    unresolved: unresolved::Reference,
}
struct Readout {
    uid: Option<u64>,
    status: bool,
    ink: Vec<(u32, u32)>,
    expected: Option<fringes::Glyphs>,
    min_span: usize,
    tone: crate::cv::Tone,
}

/// Audit the source ink omitted by a clipped numeric box independently of
/// OCR agreement. A real bright field, adjacent unit and instrument tag are
/// required; this reference can block export but cannot erase any pixels.
fn omitted_prefix(img: &RgbImage, page: &Page, target: BoxN) -> Vec<(u32, u32)> {
    let (w, h) = img.dimensions();
    let glyph = target.h * h as f32;
    let Some(unit) = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Unit)
        .filter(|r| crate::numeric::is_known_unit(&r.text))
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .find(|u| {
            u.x >= target.x + target.w * 0.8
                && (u.x - target.x - target.w) * w as f32 <= glyph * 2.
                && (u.y + u.h * 0.5 - target.y - target.h * 0.5).abs() <= u.h.max(target.h) * 0.5
        })
    else {
        return Vec::new();
    };
    let Some(field) = crate::ocr::discrete_fields::bright_frame(img, unit) else {
        return Vec::new();
    };
    if !field.contains_center(target)
        || !page.regions.iter().any(|r| {
            r.kind == Kind::Tag
                && r.confidence.unwrap_or(0.) >= 0.9
                && crate::ocr::normalize_tag(&r.text).is_some()
                && r.rect.clipped_local(page.crop).is_some_and(|t| {
                    t.y < field.y
                        && (field.y - t.y) * h as f32 <= glyph * 5.
                        && (t.x + t.w * 0.5 - field.x - field.w * 0.5).abs() <= field.w
                })
        })
    {
        return Vec::new();
    }
    let (l, t, r, bot) = field.to_pixel_rect(w, h);
    let (a, b, _, d) = target.to_pixel_rect(w, h);
    let right = a.saturating_sub((glyph as u32 / 5).max(2));
    if right <= l + 2 || u64::from(r - l) * u64::from(bot - t) > 65_536 {
        return Vec::new();
    }
    let search = BoxN {
        x: (l + 2) as f32 / w as f32,
        y: b.max(t + 2) as f32 / h as f32,
        w: (right - l - 2) as f32 / w as f32,
        h: d.min(bot - 2).saturating_sub(b.max(t + 2)) as f32 / h as f32,
    };
    if !search.valid() {
        return Vec::new();
    }
    let background = dominant(&imageops::crop_imm(img, l, t, r - l, bot - t).to_image());
    let ink = crate::cv::readout::Readout::new(img, search, background, Some(glyph.ceil() as u32));
    let guards: Vec<_> = page
        .regions
        .iter()
        .filter(|r| {
            matches!(r.kind, Kind::Protect | Kind::Unit)
                || crate::safety::is_safety(r)
                || (matches!(r.kind, Kind::Label | Kind::Tag)
                    && crate::numeric::parse_numeric_reading(&r.text).is_none())
                || r.manual && !r.remove
                || r.review_choice == Some(crate::model::ReviewChoice::Keep)
        })
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .collect();
    let points: Vec<_> = ink
        .points()
        .into_iter()
        .filter(|&(x, y)| {
            x > l + 1
                && x < right
                && y > t + 1
                && y + 2 < bot
                && !guards
                    .iter()
                    .any(|g| g.contains((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32))
        })
        .collect();
    if fringes::coherent(points.iter().copied(), (glyph as usize / 4).max(3)) {
        points
    } else {
        Vec::new()
    }
}
#[derive(Default)]
pub(super) struct Report {
    pub missing_captions: Vec<u64>,
    pub broken_frames: Vec<(BoxN, usize)>,
    pub navigation_left: bool,
    pub colors: review_cleanup::Evidence,
    pub marker_findings: Vec<(BoxN, usize)>,
    pub inverse_findings: Vec<(BoxN, usize)>,
    pub mode_findings: Vec<(BoxN, usize)>,
    pub pending_regions: Vec<(u64, bool, bool)>,
    pub pending_status: usize,
    pub residuals: Vec<(u64, bool)>,
    pub checked_edges: usize,
    pub damaged_edges: usize,
    pub remaining_values: usize,
    pub remaining_status: usize,
    pub pending: usize,
    pub labels: usize,
    pub limited: bool,
    pub checked_protected: usize,
    pub damaged_protected: usize,
}

#[cfg(test)]
#[test]
fn restored_bevel_checks_every_pixel_and_does_not_excuse_a_nearby_line() {
    let audit = || {
        let mut a = Audit::default();
        a.edges.extend([(4, 6, [0; 3]), (12, 6, [94; 3])]);
        a.rails.pixels.extend((3..8).map(|x| (x, 6)));
        a
    };
    let mut img = RgbImage::from_pixel(24, 16, Rgb([150; 3]));
    img.put_pixel(12, 6, Rgb([94; 3]));
    let ok = audit().finish(&img);
    assert_eq!((ok.checked_edges, ok.damaged_edges), (6, 0));
    for x in [3, 4, 7, 12] {
        let mut broken = img.clone();
        broken.put_pixel(x, 6, Rgb([151; 3]));
        assert_eq!(audit().finish(&broken).damaged_edges, 1);
    }
}

#[cfg(test)]
#[test]
fn line_touching_an_inverse_badge_must_start_at_its_original_pixel() {
    let audit = || {
        let mut a = Audit::default();
        a.edges.extend([(7, 6, [128; 3]), (8, 6, [95; 3])]);
        a.verified_badges.push(((2, 2, 8, 12), 192));
        a
    };
    let mut img = RgbImage::from_pixel(24, 16, Rgb([192; 3]));
    img.put_pixel(8, 6, Rgb([95; 3]));
    assert_eq!(audit().finish(&img).damaged_edges, 0);
    img.put_pixel(8, 6, Rgb([192; 3]));
    assert_eq!(audit().finish(&img).damaged_edges, 1);
    img.put_pixel(7, 6, Rgb([95; 3]));
    assert_eq!(audit().finish(&img).damaged_edges, 2);
}

impl Audit {
    /// Reuse the source-proved structures before any status pass can damage
    /// them. The final audit still compares these pixels against the source.
    pub(super) fn static_points(&self) -> Vec<(u32, u32)> {
        let mut points: Vec<_> = self.edges.iter().map(|&(x, y, _)| (x, y)).collect();
        points.sort_unstable();
        points
    }

    /// Recover a one-pixel loss at the tip of an already identified line
    /// after clearing an adjacent alarm icon. Decide all repairs before
    /// writing so that a longer break cannot be filled by propagation.
    pub(super) fn restore_tips(&self, img: &mut RgbImage) {
        let (w, h) = img.dimensions();
        let mut tips = Vec::new();
        for &(x, y, before) in &self.edges {
            let after = img.get_pixel(x, y).0;
            if before == after
                || px_sat(before) > 12
                || luma(before) > 120
                || px_sat(after) > 12
                || luma(after) < 175
            {
                continue;
            }
            let anchored = [(-1, 0), (1, 0), (0, -1), (0, 1)]
                .into_iter()
                .any(|(dx, dy)| {
                    (1..=8).all(|n| {
                        let (Some(i), Some(j)) =
                            (x.checked_add_signed(dx * n), y.checked_add_signed(dy * n))
                        else {
                            return false;
                        };
                        i < w && j < h && img.get_pixel(i, j).0 == before
                    })
                });
            if anchored {
                tips.push((x, y, before));
            }
        }
        for (x, y, ink) in tips {
            img.put_pixel(x, y, Rgb(ink));
        }
    }

    pub fn restore_explicit(&self, image: &mut RgbImage) {
        if let Some(reference) = &self.explicit {
            reference.restore(image);
        }
    }
    pub(super) fn track_alarm_icons(&mut self, icons: &[valve_alarms::Icon]) {
        self.alarm_icons = icons.to_vec();
    }
    #[cfg(test)]
    pub fn capture(img: &RgbImage, page: &Page, s: &Settings, title_height: u32) -> Self {
        Self::capture_reserved(
            img,
            page,
            s,
            title_height,
            0,
            protection::Reference::capture(img, page),
            if s.remove_values {
                inverse_audit::Reference::capture(img, page, INVERSE_BUDGET)
            } else {
                Default::default()
            },
        )
    }
    pub fn capture_reserved(
        img: &RgbImage,
        page: &Page,
        s: &Settings,
        title_height: u32,
        reserved: usize,
        explicit: Option<protection::Reference>,
        inverse: inverse_audit::Reference,
    ) -> Self {
        let (w, h) = img.dimensions();
        // Dense native J25 rasters can carry hundreds of independent fields.
        // Bound memory by area with an absolute ceiling. Every stored point
        // is still checked and actual exhaustion remains a blocking finding.
        let capacity = (w as usize * h as usize / 32).clamp(MAX_POINTS, 800_000);
        let max_points = capacity
            .saturating_sub(reserved)
            .saturating_sub(inverse.points);
        let mut audit = Self {
            explicit,
            limited: inverse.limited || reserved.saturating_add(inverse.points) > capacity,
            inverse,
            crop: page.crop,
            unresolved: unresolved::Reference::capture(img, page, s, max_points / 4),
            ..Self::default()
        };
        let mut seen = HashSet::new();
        let mut points: usize = audit.unresolved.points;
        audit.limited |= audit.unresolved.limited;
        // Use the same soft Unit guard as numeric cleanup, including its one
        // source-pixel AA margin. A hard-only reference can join a removed
        // number to the preserved fringe of its adjacent engineering unit.
        let soft_units: Vec<_> = page
            .regions
            .iter()
            .filter(|unit| {
                unit.kind == Kind::Unit
                    && !region_is_removable(unit, page, s)
                    && !canvas_valve_percent_removal_enabled(unit, page, s, img)
            })
            .filter_map(|unit| unit.rect.clipped_local(page.crop))
            .collect();
        for (index, r) in page.regions.iter().enumerate() {
            let Some(local) = r.rect.clipped_local(page.crop) else {
                continue;
            };
            if local.y * h as f32 <= title_height as f32 || (r.manual && !r.remove) {
                continue;
            }
            if value_removal_enabled(r, s)
                && r.remove
                && !r.manual
                && r.kind == Kind::Label
                && crate::numeric::parse_numeric_reading(&r.text).is_some()
            {
                audit.labels += 1;
            }
            let near_unit = || {
                page.regions.iter().any(|unit| {
                    let other = unit.rect.local(page.crop);
                    unit.kind == Kind::Unit
                        && (other.y + other.h * 0.5 - local.y - local.h * 0.5).abs()
                            <= local.h.max(other.h) * 0.8
                        && other.x >= local.x
                        && other.x - local.x - local.w <= local.h * 1.2
                })
            };
            if value_removal_enabled(r, s)
                && r.remove
                && !r.manual
                && r.kind == Kind::Value
                && !r.authorized_for_removal()
                && (near_unit()
                    || crate::numeric::parse_numeric_reading(&r.text)
                        .is_some_and(|p| p.has_unit_suffix))
            {
                audit.pending += 1;
            }
            let numeric =
                r.kind == Kind::Value && r.authorized_for_removal() && value_removal_enabled(r, s);
            let status =
                matches!(r.kind, Kind::Status | Kind::Alarm) && region_is_removable(r, page, s);
            // Neutralizing an override can still touch an adjacent signal.
            // Audit that geometry independently of residual status ink.
            let badge = crate::safety::override_badge(&r.text)
                && crate::safety::preserved_badge(r)
                && crate::safety::confirmed(r);
            if !numeric && !status && !badge {
                continue;
            }
            let target = if numeric {
                r.effective_numeric_rect()
            } else {
                r.rect
            };
            let Some(target) = target.clipped_local(page.crop) else {
                continue;
            };
            let (x0, y0, x1, y1) = target.to_pixel_rect(w, h);
            let tone = crate::cv::Tone::for_region(img, target);
            if status
                && crate::numeric::parse_numeric_reading(&r.text)
                    .is_some_and(|p| p.unit_suffix.as_deref() == Some("%"))
            {
                continue;
            }
            let glyph = (y1 - y0).max(4);
            let search = (glyph * 6).min(w);
            let left = x0.saturating_sub(search);
            let right = (x1 + search).min(w);
            let top = y0.saturating_sub(glyph / 2);
            let bottom = (y1 + glyph / 2).min(h);
            let gap = (glyph / 5).max(2);
            let table_number = numeric && positions::confirmed_level_number(img, page, r);
            if numeric && !r.manual && !table_number {
                let prefix = omitted_prefix(img, page, target);
                if points + prefix.len() > max_points {
                    audit.limited = true;
                } else if !prefix.is_empty() {
                    points += prefix.len();
                    audit.readouts.push(Readout {
                        uid: Some(r.uid),
                        status: false,
                        ink: prefix,
                        expected: None,
                        min_span: (glyph as usize / 8).max(3),
                        tone,
                    });
                }
            }
            // Long, thin neutral runs beside a readout are static frames/pipes.
            // Filled mode squares and individual letter strokes cannot qualify.
            for y in top..bottom {
                let mut x = left;
                while x < right {
                    let dark = |xx: u32| {
                        let p = img.get_pixel(xx, y).0;
                        tone.luma(p) <= 175 && px_sat(p) <= 18
                    };
                    if !dark(x) {
                        x += 1;
                        continue;
                    }
                    let start = x;
                    while x < right && dark(x) {
                        x += 1;
                    }
                    if x - start < glyph * 6 {
                        continue;
                    }
                    let upper = y.saturating_sub(gap);
                    let lower = (y + gap).min(h - 1);
                    let quiet = (start..x)
                        .filter(|&xx| {
                            tone.luma(img.get_pixel(xx, upper).0) >= 180
                                && tone.luma(img.get_pixel(xx, lower).0) >= 180
                        })
                        .count();
                    if quiet * 100 < ((x - start) as usize) * 75 {
                        continue;
                    }
                    let mut rows = vec![y];
                    if table_number {
                        // A thick table rule may have one quiet flank row,
                        // while nearby caption glyphs reject the others.
                        // Grow only the same nearly solid, narrow rule band.
                        for direction in [-1_i64, 1] {
                            for offset in 1..=(glyph / 6).max(1) {
                                let yy = i64::from(y) + direction * i64::from(offset);
                                if yy < 0 || yy >= i64::from(h) {
                                    break;
                                }
                                let yy = yy as u32;
                                let solid = (start..x)
                                    .filter(|&xx| {
                                        let p = img.get_pixel(xx, yy).0;
                                        tone.luma(p) <= 175 && px_sat(p) <= 18
                                    })
                                    .count();
                                if solid * 10 < (x - start) as usize * 9 {
                                    break;
                                }
                                rows.push(yy);
                            }
                        }
                    }
                    for yy in rows {
                        for xx in start..x {
                            if seen.len() >= max_points {
                                audit.limited = true;
                                break;
                            }
                            if seen.insert((xx, yy)) {
                                audit.edges.push((xx, yy, img.get_pixel(xx, yy).0));
                            }
                        }
                    }
                }
            }
            let protect: Vec<_> = page
                .regions
                .iter()
                .enumerate()
                .filter(|(i, other)| {
                    *i != index
                        && (matches!(
                            other.kind,
                            Kind::Tag | Kind::Label | Kind::Unit | Kind::Protect
                        ) || crate::safety::is_safety(other)
                            || (other.manual && !other.remove))
                })
                .filter_map(|(_, other)| other.rect.clipped_local(page.crop))
                .collect();
            let other_values: Vec<_> = page
                .regions
                .iter()
                .filter(|r| r.kind == Kind::Value)
                .filter_map(|r| r.effective_numeric_rect().clipped_local(page.crop))
                .filter(|r| {
                    r.iou(target) < 0.05
                        && !r.contains_center(target)
                        && !target.contains_center(*r)
                })
                .collect();
            let line_exclusions: Vec<_> = protect
                .iter()
                .copied()
                .chain(
                    page.regions
                        .iter()
                        .filter(|r| r.kind != Kind::Value)
                        .filter_map(|r| r.rect.clipped_local(page.crop))
                        .filter(|r| r.iou(target) < 0.5),
                )
                .chain(other_values.iter().copied())
                .collect();
            // A boxed status also paints a bounded halo. Prove structures in
            // that same footprint even without a neighboring timer/readout.
            let signal_target = if status || badge {
                faceplate::boxed_footprint(img, target, &r.text).unwrap_or(target)
            } else {
                target
            };
            let mut source_signals = signals::dashed_vertical(img, signal_target, &line_exclusions);
            source_signals.extend(signals::dashed_horizontal(
                img,
                signal_target,
                &line_exclusions,
            ));
            if numeric {
                source_signals.extend(numeric_geometry::canvas_contours(img, page, r));
                let hard_exclusions: Vec<_> = page
                    .regions
                    .iter()
                    .enumerate()
                    .filter(|(i, other)| {
                        *i != index
                            && (matches!(other.kind, Kind::Unit | Kind::Protect)
                                || crate::safety::is_safety(other)
                                || (other.manual && !other.remove)
                                || other.review_choice == Some(crate::model::ReviewChoice::Keep))
                    })
                    .filter_map(|(_, other)| other.rect.clipped_local(page.crop))
                    .chain(other_values.iter().copied())
                    .collect();
                let automatic_tags: Vec<_> = page
                    .regions
                    .iter()
                    .filter(|other| {
                        other.kind == Kind::Tag
                            && !other.manual
                            && other.review_choice.is_none()
                            && other.confidence.is_some_and(|v| v >= 0.85)
                            && crate::ocr::normalize_tag(&other.text).is_some()
                            && !crate::safety::is_safety(other)
                    })
                    .filter_map(|other| other.rect.clipped_local(page.crop))
                    .collect();
                source_signals.extend(signals::readout_gap_dashes(
                    img,
                    target,
                    &hard_exclusions,
                    &line_exclusions,
                    &automatic_tags,
                ));
            }
            for (x, y) in source_signals {
                if seen.len() >= max_points {
                    audit.limited = true;
                    break;
                }
                if seen.insert((x, y)) {
                    audit.edges.push((x, y, img.get_pixel(x, y).0));
                }
            }
            if badge {
                // Derive the complete frame from the immutable source, not the
                // normalized image. Only its perimeter has a permitted new tone.
                if let Some((frame, _)) = crate::ocr::canvas_override_frame(img, target, &r.text) {
                    audit.override_frames.push(frame.to_pixel_rect(w, h));
                }
                continue;
            }
            if status {
                if let Some(mut frame) = framed_status::Reference::capture(img, target, &r.text) {
                    frame.exclude(|x, y| {
                        px_protected(
                            x as usize,
                            y as usize,
                            w as usize,
                            h as usize,
                            &protect,
                            &soft_units,
                        )
                    });
                    audit.edges.retain(|&(x, y, _)| !frame.is_descender((x, y)));
                    seen.retain(|&point| !frame.is_descender(point));
                    let cost = frame.storage_points();
                    if points.saturating_add(cost) > max_points {
                        audit.limited = true;
                    } else {
                        points += cost;
                        audit.frames.push((r.uid, frame));
                    }
                    continue;
                }
            }
            // The whole plate is checked against source ink even without an
            // OCR hit. Its blank dark surface and light rim are not glyphs.
            if numeric && audit.inverse.covers((x0, y0, x1, y1)) {
                continue;
            }
            let step = (((x1 - x0) as usize * (y1 - y0) as usize) / 4096).max(1);
            let mut ink = Vec::new();
            let ink_threshold = tone.luma(tone.canvas()).saturating_sub(6).min(145);
            for (offset, (x, y)) in (y0..y1)
                .flat_map(|y| (x0..x1).map(move |x| (x, y)))
                .enumerate()
            {
                if offset % step != 0 {
                    continue;
                }
                if points >= max_points {
                    audit.limited = true;
                    break;
                }
                let p = img.get_pixel(x, y).0;
                if tone.luma(p) <= ink_threshold
                    && px_sat(p) <= 32
                    && !seen.contains(&(x, y))
                    && !px_protected(
                        x as usize,
                        y as usize,
                        w as usize,
                        h as usize,
                        &protect,
                        &soft_units,
                    )
                {
                    ink.push((x, y));
                    points += 1;
                }
            }
            let mut reference = if r.kind == Kind::Alarm {
                fringes::capture_alarm(img, target, &protect, &soft_units)
            } else {
                fringes::capture(img, target, &protect, &soft_units)
            };
            reference.exclude_structural(|point| seen.contains(&point));
            // Count both stored references, including their overlap, so the
            // memory budget remains a hard bound rather than assuming a subset.
            let extra = reference.point_count();
            let expected = if points.saturating_add(extra) > max_points {
                audit.limited = true;
                None
            } else {
                points += extra;
                Some(reference)
            };
            if !ink.is_empty() || expected.as_ref().is_some_and(|r| r.point_count() > 0) {
                audit.readouts.push(Readout {
                    uid: Some(r.uid),
                    status,
                    ink,
                    expected,
                    min_span: (glyph as usize / 8).max(3),
                    tone,
                });
            }
        }
        // Independently sample long thin source rules across the process
        // canvas, including screens with no removable numeric regions. Do
        // not claim static-edge coverage merely because no damage was counted.
        // At most 48 points per segment and 32768 extra points, within the
        // existing edge-reference budget; no new full-page mask is retained.
        let exclusions: Vec<_> = page
            .regions
            .iter()
            .filter(|r| region_is_removable(r, page, s))
            .filter_map(|r| r.rect.clipped_local(page.crop))
            .map(|r| {
                let pad = r.h * 2.;
                BoxN {
                    x: (r.x - pad).max(0.),
                    y: (r.y - pad).max(0.),
                    w: (r.w + pad * 2.).min(1. - (r.x - pad).max(0.)),
                    h: (r.h + pad * 2.).min(1. - (r.y - pad).max(0.)),
                }
            })
            .collect();
        let start = title_height.max(h * 14 / 100).min(h);
        let dark = |x: u32, y: u32| {
            let p = img.get_pixel(x, y).0;
            px_sat(p) <= 18 && luma(p) <= 175
        };
        let mut added = 0;
        for vertical in [false, true] {
            let (outer, inner, minimum) = if vertical {
                (w, h, (h / 20).max(80))
            } else {
                (h, w, (w / 20).max(128))
            };
            for row in 0..outer {
                if !vertical && row < start {
                    continue;
                }
                let mut column = if vertical { start } else { 0 };
                while column < inner {
                    let (x, y) = if vertical {
                        (row, column)
                    } else {
                        (column, row)
                    };
                    if !dark(x, y) {
                        column += 1;
                        continue;
                    }
                    let first = column;
                    while column < inner && {
                        let (x, y) = if vertical {
                            (row, column)
                        } else {
                            (column, row)
                        };
                        dark(x, y)
                    } {
                        column += 1;
                    }
                    if column - first < minimum {
                        continue;
                    }
                    let quiet = (first..column)
                        .step_by(4)
                        .filter(|&k| {
                            [-3_i64, 3].into_iter().all(|delta| {
                                let flank = i64::from(row) + delta;
                                if flank < 0 || flank >= i64::from(outer) {
                                    return false;
                                }
                                let p = if vertical {
                                    img.get_pixel(flank as u32, k).0
                                } else {
                                    img.get_pixel(k, flank as u32).0
                                };
                                luma(p) >= 180
                            })
                        })
                        .count();
                    if quiet * 100 < ((column - first).div_ceil(4)) as usize * 80 {
                        continue;
                    }
                    for k in (first..column).step_by(((column - first) / 48).max(1) as usize) {
                        if added >= 32768 || seen.len() >= max_points {
                            break;
                        }
                        let (x, y) = if vertical { (row, k) } else { (k, row) };
                        if exclusions.iter().any(|r| {
                            r.contains((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32)
                        }) {
                            continue;
                        }
                        if seen.insert((x, y)) {
                            audit.edges.push((x, y, img.get_pixel(x, y).0));
                            added += 1;
                        }
                    }
                }
            }
        }
        for (_, frame) in &mut audit.frames {
            frame.exclude(|x, y| seen.contains(&(x, y)));
        }
        // A proven equipment fill may lie beside a reading and be sampled as
        // a gray rule. Check its intended light tone, rather than requiring
        // its old active shade. Black contours and unproved lines retain their
        // exact source references.
        if s.remove_dynamic_status
            && audit
                .edges
                .iter()
                .any(|&(_, _, p)| px_sat(p) <= 18 && (75..180).contains(&luma(p)))
        {
            let mut neutral = img.clone();
            let hard: Vec<_> = page
                .regions
                .iter()
                .filter(|r| region_is_hard_protected(r, s))
                .filter_map(|r| r.rect.clipped_local(page.crop))
                .collect();
            pumps::neutralize(&mut neutral, page, &hard, dominant(img));
            fills::neutralize(&mut neutral, page);
            for (x, y, reference) in &mut audit.edges {
                let expected = neutral.get_pixel(*x, *y).0;
                if px_sat(*reference) <= 18
                    && (75..180).contains(&luma(*reference))
                    && px_sat(expected) <= 18
                    && luma(expected) >= 180
                {
                    *reference = expected;
                }
            }
        }
        audit.refresh_positions(img, page, s, title_height);
        audit
    }

    /// Alarm cleanup can disconnect a zero from the rim below it. Rebase only
    /// these text components immediately before numeric cleanup; keep the edge
    /// reference and ordinary field readings captured from the original image.
    pub fn refresh_positions(
        &mut self,
        img: &RgbImage,
        page: &Page,
        s: &Settings,
        title_height: u32,
    ) {
        self.position_ink.clear();
        self.pending_positions = 0;
        let (w, h) = img.dimensions();
        let canvas = dominant(img);
        let kept: Vec<_> = page
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Protect || (r.manual && !r.remove))
            .filter_map(|r| r.rect.clipped_local(page.crop))
            .collect();
        for r in &page.regions {
            if r.kind != Kind::Status
                || !region_is_removable(r, page, s)
                || !crate::numeric::parse_numeric_reading(&r.text)
                    .is_some_and(|p| p.unit_suffix.as_deref() == Some("%"))
            {
                continue;
            }
            let Some(target) = r.rect.clipped_local(page.crop) else {
                continue;
            };
            if target.y * h as f32 <= title_height as f32 {
                continue;
            }
            let mut ink = crate::cv::readout::Readout::new(img, target, canvas, None).points();
            let detected = ink.len();
            ink.retain(|&(x, y)| {
                !kept
                    .iter()
                    .any(|b| b.contains((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32))
            });
            if detected == 0 {
                self.pending_positions += 1;
            } else if !ink.is_empty() {
                self.position_ink.push((r.uid, ink));
            }
        }
    }

    pub fn finish(self, img: &RgbImage) -> Report {
        let tone = crate::cv::Tone::new(img);
        let mut result = Report {
            inverse_findings: self.inverse.remaining(img, self.crop),
            mode_findings: self.unresolved.unread_cells_remaining(img),
            checked_protected: self.explicit.as_ref().map_or(0, |r| r.checked()),
            damaged_protected: self.explicit.as_ref().map_or(0, |r| r.damaged(img)),
            checked_edges: self.edges.len(),
            pending: self.pending + self.pending_positions,
            labels: self.labels,
            limited: self.limited,
            ..Report::default()
        };
        let (checked, changed) = self.unresolved.audit_fixed_limits(img);
        result.checked_protected += checked;
        result.damaged_protected += changed;
        for (uid, status, label) in self.unresolved.remaining(img) {
            if status {
                result.pending_status += 1;
            } else if label {
                result.labels += 1;
            } else {
                result.pending += 1;
            }
            result.pending_regions.push((uid, status, label));
        }
        result.remaining_status += self
            .alarm_icons
            .iter()
            .filter(|icon| icon.remains(img))
            .count();
        // At a proven underscore the original ink conceals the bottom
        // bevel. Check its entire width and both shoulders, with no
        // tolerance, including positions between the regular samples.
        let edge_changed = |&&(x, y, before): &&(u32, u32, [u8; 3])| {
            let after = img.get_pixel(x, y).0;
            if self.rails.pixels.contains(&(x, y)) {
                return after != [150; 3];
            }
            // Only a proved, uniform backing can be recolored. Keep the
            // original samples of every connected line, right up to the box.
            if before == [128; 3]
                && self.verified_badges.iter().any(|&((l, t, r, b), base)| {
                    after == [base; 3] && x >= l && x < r && y >= t && y < b
                })
            {
                return false;
            }
            before.iter().zip(after).any(|(a, b)| a.abs_diff(b) > 16)
                && !(after == [128; 3]
                    && self.override_frames.iter().any(|&(l, t, r, b)| {
                        x >= l
                            && x < r
                            && y >= t
                            && y < b
                            && (x == l || x + 1 == r || y == t || y + 1 == b)
                    }))
        };
        result.damaged_edges = self.edges.iter().filter(edge_changed).count();
        result.limited |= self.rails.limited;
        if !self.rails.pixels.is_empty() {
            let mut extra = self.rails.pixels.clone();
            for &(x, y, _) in &self.edges {
                extra.remove(&(x, y));
            }
            result.checked_edges += extra.len();
            result.damaged_edges += extra
                .iter()
                .filter(|&&(x, y)| img.get_pixel(x, y).0 != [150; 3])
                .count();
        }
        #[cfg(test)]
        if std::env::var_os("HMI_DEBUG_CLEANUP").is_some() {
            let changed: Vec<_> = self.edges.iter().filter(edge_changed).take(60).collect();
            eprintln!("CHANGED EDGES {changed:?}");
        }
        for Readout {
            uid,
            status,
            ink,
            expected,
            min_span,
            tone,
        } in self
            .readouts
            .into_iter()
            .chain(self.position_ink.into_iter().map(|(uid, ink)| Readout {
                uid: Some(uid),
                status: true,
                ink,
                expected: None,
                min_span: 3,
                tone,
            }))
        {
            let ink_threshold = tone.luma(tone.canvas()).saturating_sub(6).min(155);
            let remaining = ink
                .iter()
                .filter(|&&(x, y)| tone.luma(img.get_pixel(x, y).0) <= ink_threshold)
                .count();
            let coherent = fringes::coherent(
                ink.iter()
                    .copied()
                    .filter(|&(x, y)| tone.luma(img.get_pixel(x, y).0) <= ink_threshold),
                min_span,
            );
            if expected.as_ref().is_some_and(|r| r.remaining(img))
                || coherent
                || (remaining >= 3 && remaining * 100 >= ink.len() * 12)
            {
                #[cfg(test)]
                if std::env::var_os("HMI_DEBUG_CLEANUP").is_some() {
                    eprintln!(
                        "RESIDUAL status={status} count={remaining}/{} bounds={:?}",
                        ink.len(),
                        (
                            ink.iter().map(|p| p.0).min(),
                            ink.iter().map(|p| p.1).min(),
                            ink.iter().map(|p| p.0).max(),
                            ink.iter().map(|p| p.1).max()
                        )
                    );
                }
                if status {
                    result.remaining_status += 1;
                } else {
                    result.remaining_values += 1;
                }
                if let Some(uid) = uid {
                    result.residuals.push((uid, status));
                }
            }
        }
        for (uid, frame) in self.frames {
            if frame.remaining(img) {
                result.remaining_status += 1;
                result.residuals.push((uid, true));
            }
        }
        result
    }
}

pub(super) fn apply(report: &mut crate::experion_theme::QaGateReport, cleanup: &Report) {
    if cleanup.navigation_left {
        report.experion_chrome_detected = true;
        report
            .reasons
            .push("barra de navegação ainda visível antes da conversão para cinza".into());
    }
    cleanup.colors.report(report);
    for &(rect, pixels) in &cleanup.broken_frames {
        report
            .pixel_findings
            .push(crate::experion_theme::PixelFinding {
                component: None,
                reason: "pixels de contorno estático alterados".into(),
                rect,
                pixels,
            });
    }
    if !cleanup.missing_captions.is_empty() {
        let reason = "letras de alarme ou legendas fixas danificadas";
        report
            .reasons
            .push(format!("{reason}: {}", cleanup.missing_captions.len()));
        for &uid in &cleanup.missing_captions {
            report.findings.push(crate::experion_theme::QualityFinding {
                reason: reason.into(),
                region_uid: Some(uid),
            });
        }
    }
    for &(uid, status, label) in &cleanup.pending_regions {
        report.findings.push(crate::experion_theme::QualityFinding {
            reason: if status {
                "status sem confirmação"
            } else if label {
                "rótulos com leitura numérica por revisar"
            } else {
                "leituras numéricas sem confirmação"
            }
            .into(),
            region_uid: Some(uid),
        });
    }
    if !cleanup.inverse_findings.is_empty() {
        let reason = "tinta residual em campo invertido";
        report
            .reasons
            .push(format!("{reason}: {}", cleanup.inverse_findings.len()));
        for &(rect, pixels) in &cleanup.inverse_findings {
            report
                .pixel_findings
                .push(crate::experion_theme::PixelFinding {
                    component: None,
                    reason: reason.into(),
                    rect,
                    pixels,
                });
        }
    }
    if !cleanup.mode_findings.is_empty() {
        let reason = "modo de operação sem confirmação";
        report
            .reasons
            .push(format!("{reason}: {}", cleanup.mode_findings.len()));
        for &(rect, pixels) in &cleanup.mode_findings {
            report
                .pixel_findings
                .push(crate::experion_theme::PixelFinding {
                    component: None,
                    reason: reason.into(),
                    rect,
                    pixels,
                });
        }
    }
    if !cleanup.marker_findings.is_empty() {
        let reason = "marcador de leitura inválida residual";
        report
            .reasons
            .push(format!("{reason}: {}", cleanup.marker_findings.len()));
        for &(rect, pixels) in &cleanup.marker_findings {
            report
                .pixel_findings
                .push(crate::experion_theme::PixelFinding {
                    component: None,
                    reason: reason.into(),
                    rect,
                    pixels,
                });
        }
    }
    for &(uid, status) in &cleanup.residuals {
        let label = if status {
            "status com tinta residual"
        } else {
            "leituras numéricas com tinta residual"
        };
        report.findings.push(crate::experion_theme::QualityFinding {
            reason: label.into(),
            region_uid: Some(uid),
        });
    }
    report.protected_pixels_checked += cleanup.checked_protected;
    report.damaged_protected_pixels += cleanup.damaged_protected;
    report.static_edge_pixels_checked = cleanup.checked_edges;
    report.damaged_static_edge_pixels = cleanup.damaged_edges;
    report.remaining_numeric_regions = cleanup.remaining_values + cleanup.inverse_findings.len();
    report.remaining_dynamic_regions =
        cleanup.remaining_status + cleanup.pending_status + cleanup.mode_findings.len();
    report.unreviewed_numeric_regions = cleanup.pending;
    report.numeric_labels_for_review = cleanup.labels;
    report.cleanup_audit_limited = cleanup.limited;
    for (count, label) in [
        (
            cleanup.damaged_protected,
            "pixels explicitamente protegidos alterados",
        ),
        (
            cleanup.damaged_edges,
            "pixels de contorno estático alterados",
        ),
        (
            cleanup.remaining_values,
            "leituras numéricas com tinta residual",
        ),
        (cleanup.remaining_status, "status com tinta residual"),
        (cleanup.pending, "leituras numéricas sem confirmação"),
        (cleanup.pending_status, "status sem confirmação"),
        (cleanup.labels, "rótulos com leitura numérica por revisar"),
    ] {
        if count > 0 {
            report.reasons.push(format!("{label}: {count}"));
        }
    }
    if cleanup.limited {
        report
            .reasons
            .push("auditoria de limpeza atingiu o limite de amostragem".into());
    }
    report.passed = report.reasons.is_empty();
}

#[cfg(test)]
mod tests {
    #[test]
    fn closed_warning_must_still_block_before_erasure() {
        let (image, page) = crate::ocr::valve_alarms::tests::fixture();
        let icons = crate::ocr::valve_alarms::detect(&image, &page);
        assert_eq!(icons.len(), 1);
        let mut audit = Audit::capture(&image, &page, &Settings::default(), 0);
        audit.track_alarm_icons(&icons);
        assert_eq!(audit.finish(&image).remaining_status, 1);
    }

    use super::*;
    use crate::model::{Region, Source};
    #[test]
    fn a_missing_terminal_pixel_is_restored_without_extending_the_signal() {
        let mut img = RgbImage::from_pixel(40, 16, Rgb([192; 3]));
        for x in 8..=18 {
            img.put_pixel(x, 5, Rgb([95; 3]));
        }
        let audit = Audit {
            edges: vec![(19, 5, [95; 3]), (20, 5, [95; 3]), (25, 5, [95; 3])],
            ..Default::default()
        };
        audit.restore_tips(&mut img);
        assert_eq!(img.get_pixel(19, 5).0, [95; 3]);
        assert_eq!(img.get_pixel(20, 5).0, [192; 3]);
        assert_eq!(audit.finish(&img).damaged_edges, 2);
    }
    #[test]
    fn t29_real_sampling_exhaustion_blocks_globally_with_no_invented_region() {
        let mut image = RgbImage::from_pixel(320, 80, image::Rgb([192; 3]));
        // The neutral surrounding surface must prove a light polarity;
        // an entirely black canvas represents a dark background, not ink.
        for y in 8..72 {
            for x in 32..288 {
                image.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
        let mut page = Page::new(
            0,
            "Sampling fixture".into(),
            Source::Image("unused.bmp".into()),
        );
        let rect = BoxN {
            x: 0.1,
            y: 0.1,
            w: 0.8,
            h: 0.8,
        };
        page.regions = (0..64)
            .map(|_| Region {
                uid: crate::model::new_region_id(),
                kind: Kind::Value,
                text: "12".into(),
                rect,
                manual: false,
                remove: true,
                numeric_only: true,
                number_bbox: Some(rect),
                confidence: Some(0.99),
                independently_confirmed: true,
                removal_requested: true,
                review_choice: None,
            })
            .collect();
        let audit = Audit::capture(&image, &page, &Settings::default().operational(), 0);
        assert!(
            audit.limited,
            "Fixture must actually exhaust the sampling budget"
        );
        let cleanup = audit.finish(&image);
        let mut qa = crate::experion_theme::run_qa_gate(&image, image.dimensions(), 0);
        apply(&mut qa, &cleanup);
        assert!(!qa.passed && qa.cleanup_audit_limited);
        let issues = crate::worker::quality_issues(&page, &qa);
        assert!(issues
            .iter()
            .any(|i| i.message.contains("amostragem") && i.region.is_none()));
    }
    #[test]
    #[ignore = "Requires an explicitly supplied local review fixture"]
    fn local_cleanup_audit() {
        let directory = std::path::PathBuf::from(std::env::var("HMI_TEST_REVIEW_DIR").unwrap());
        let session: crate::session::Session = serde_json::from_slice(
            &std::fs::read(directory.join("review-session.pivision")).unwrap(),
        )
        .unwrap();
        let mut page = session.pages[0].clone();
        let original = image::open(directory.join("original-crop.png"))
            .unwrap()
            .to_rgb8();
        let final_image = image::open(directory.join("stage-area-filter.png"))
            .unwrap()
            .to_rgb8();
        let trim = original.height() - final_image.height();
        let fraction = trim as f32 / original.height() as f32;
        page.crop.y += page.crop.h * fraction;
        page.crop.h *= 1. - fraction;
        let mut source = imageops::crop_imm(
            &original,
            0,
            trim,
            final_image.width(),
            final_image.height(),
        )
        .to_image();
        let mut audit = Audit::capture(&source, &page, &session.settings, 0);
        crate::experion_theme::remove_warning_triangles(&mut source, &page);
        audit.refresh_positions(&source, &page, &session.settings, 0);
        let report = audit.finish(&final_image);
        eprintln!(
            "Local audit: pending={}, remaining_numeric={}, remaining_status={}, damaged_edges={}",
            report.pending, report.remaining_values, report.remaining_status, report.damaged_edges
        );
        let expected: usize = std::env::var("HMI_TEST_EXPECT_PENDING")
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(report.pending, expected);
        assert_eq!(report.remaining_values, 0);
        assert_eq!(report.remaining_status, 0);
        assert_eq!(report.damaged_edges, 0);
    }
    #[test]
    fn cleanup_audit_reports_remaining_ink_and_erased_static_frames() {
        let mut img = RgbImage::from_pixel(300, 120, Rgb([192; 3]));
        for x in 20..280 {
            img.put_pixel(x, 30, Rgb([153; 3]));
        }
        for y in 38..50 {
            for x in 80..89 {
                img.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        let mut page = Page::new(0, "audit".into(), Source::Image("neutral.png".into()));
        page.regions.push(Region {
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "8".into(),
            kind: Kind::Value,
            rect: BoxN {
                x: 80. / 300.,
                y: 36. / 120.,
                w: 12. / 300.,
                h: 16. / 120.,
            },
        });
        let audit = Audit::capture(&img, &page, &Settings::default(), 0);
        img.put_pixel(85, 30, Rgb([221; 3]));
        let result = audit.finish(&img);
        assert!(result.checked_edges > 0);
        assert_eq!(result.damaged_edges, 1);
        assert_eq!(result.remaining_values, 1);
    }
}
