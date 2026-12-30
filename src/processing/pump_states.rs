//! Red, filled state cells beside recognized equipment are active indications.
//! Neutralize their fill and invert white lettering; preserve all raster geometry.
use super::*;
use crate::domain_profile::{
    is_trip_valve_prefix, is_trip_valve_tag, trip_annunciator_tag, PumpContext, CBA, HAP,
};
use crate::pump_modes::source_blocks;
#[cfg(test)]
use crate::pump_modes::{ar_blocks, normalize_mode_labels};
mod command_grid;
#[cfg(test)]
mod vertical_commands;

#[cfg(test)]
fn neutralize(img: &mut RgbImage, page: &Page) {
    let cells = CommandCells::capture(img, page);
    neutralize_prepared(img, page, &cells);
}

pub(super) fn neutralize_prepared(img: &mut RgbImage, page: &Page, cells: &CommandCells) {
    // The original gray face is needed to recover inverse valve lettering.
    crate::safety::align_ambiguous_seals(img, page);
    cells.apply(img);
    neutralize_other_cells(img, page);
    neutralize_trip_cells(img, page);
}

/// Trip annunciators live above the pump, below their own XY tag. They can
/// have black glyphs, unlike the white-letter mode cells below pump tags.
fn neutralize_trip_cells(img: &mut RgbImage, page: &Page) {
    let (w, h) = img.dimensions();
    let red = |p: [u8; 3]| {
        p[0] >= 150 && p[0] > p[1].saturating_add(70) && p[0] > p[2].saturating_add(70)
    };
    for tag in page.regions.iter().filter(|r| {
        r.kind == Kind::Tag
            && r.confidence.unwrap_or(0.) >= 0.85
            && trip_annunciator_tag(&r.text.trim().to_ascii_uppercase())
    }) {
        let Some(local) = tag.rect.clipped_local(page.crop) else {
            continue;
        };
        let (tx, _, ex, ey) = local.to_pixel_rect(w, h);
        let glyph = (local.h * h as f32).ceil().max(5.) as u32;
        let (x0, x1, y0, y1) = (
            tx.saturating_sub(glyph * 3),
            (ex + glyph).min(w),
            ey,
            (ey + glyph * 3).min(h),
        );
        let (cw, ch) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut visited = vec![false; cw * ch];
        let mut flood = crate::cv::components::FloodFill::default();
        for y in 0..ch {
            for x in 0..cw {
                if visited[y * cw + x] || !red(img.get_pixel(x0 + x as u32, y0 + y as u32).0) {
                    continue;
                }
                let component = flood.take((cw, ch), (x, y), &mut visited, 1, |xx, yy, dx, dy| {
                    dx.abs() + dy.abs() == 1 && red(img.get_pixel(x0 + xx as u32, y0 + yy as u32).0)
                });
                let (a, b, c, d) = component.bounds;
                let (bw, bh) = ((c - a + 1) as u32, (d - b + 1) as u32);
                if bw.min(bh) < (glyph / 2).max(5)
                    || bw.max(bh) > glyph * 2
                    || bw * 3 < bh * 2
                    || bh * 3 < bw * 2
                    || component.points.len() * 100 < (bw * bh) as usize * 55
                {
                    continue;
                }
                let pad = (bw.min(bh) / 12).clamp(1, 4);
                let (a, b, c, d) = (
                    (x0 + a as u32).saturating_sub(pad),
                    (y0 + b as u32).saturating_sub(pad),
                    (x0 + c as u32 + 1 + pad).min(w),
                    (y0 + d as u32 + 1 + pad).min(h),
                );
                let bounds = BoxN {
                    x: a as f32 / w as f32,
                    y: b as f32 / h as f32,
                    w: (c - a) as f32 / w as f32,
                    h: (d - b) as f32 / h as f32,
                };
                if page.regions.iter().any(|r| {
                    (r.kind == Kind::Protect
                        || (r.manual && !r.remove)
                        || crate::safety::is_safety(r))
                        && r.rect
                            .clipped_local(page.crop)
                            .is_some_and(|r| r.iou(bounds) > 0.)
                }) {
                    continue;
                }
                // A same-row caption proves an annunciator, even if OCR reads
                // TRIP as TRIF. The caption and the black enclosure stay exact.
                let caption = page.regions.iter().any(|r| {
                    matches!(r.kind, Kind::Label | Kind::Status | Kind::Value)
                        && r.confidence.unwrap_or(0.) >= 0.85
                        && r.text.trim().chars().count() >= 3
                        && r.rect.clipped_local(page.crop).is_some_and(|r| {
                            let (lx, ly, _, le) = r.to_pixel_rect(w, h);
                            lx >= c && lx - c <= glyph * 5 && ly < d && le > b
                        })
                });
                let valve = is_trip_valve_tag(&tag.text);
                let dark =
                    |x, y| px_sat(img.get_pixel(x, y).0) <= 18 && luma(img.get_pixel(x, y).0) < 90;
                let closed = valve
                    && [true, false].into_iter().all(|top| {
                        (a..c)
                            .filter(|&x| {
                                (0..pad + 1).any(|k| dark(x, if top { b + k } else { d - 1 - k }))
                            })
                            .count()
                            * 5
                            >= (c - a) as usize * 4
                    })
                    && [true, false].into_iter().all(|left| {
                        (b..d)
                            .filter(|&y| {
                                (0..pad + 1).any(|k| dark(if left { a + k } else { c - 1 - k }, y))
                            })
                            .count()
                            * 5
                            >= (d - b) as usize * 4
                    });
                let inset = pad + 2;
                let glyph_ink = a + inset < c - inset
                    && b + inset < d - inset
                    && (b + inset..d - inset)
                        .flat_map(|y| (a + inset..c - inset).map(move |x| (x, y)))
                        .filter(|&(x, y)| dark(x, y))
                        .take(3)
                        .count()
                        >= 3;
                if !caption && !(closed && glyph_ink) {
                    continue;
                }
                let surface = fills::light_surface(img, (a, b, c, d), dominant(img));
                let red_fill = img
                    .get_pixel(
                        x0 + component.points[0].0 as u32,
                        y0 + component.points[0].1 as u32,
                    )
                    .0;
                for yy in b..d {
                    for xx in a..c {
                        let p = img.get_pixel(xx, yy).0;
                        let saturated =
                            p[0] > p[1].saturating_add(25) && p[0] > p[2].saturating_add(25);
                        if saturated {
                            let white = f32::from(p[1].min(p[2])) / 255.;
                            let dark = (f32::from(p[0]) / f32::from(red_fill[0].max(1))).min(1.);
                            img.put_pixel(
                                xx,
                                yy,
                                Rgb(surface.map(|v| {
                                    (f32::from(v) * dark * (1. - white) + 32. * white).round() as u8
                                })),
                            );
                        } else if px_sat(p) < 20 && luma(p) > 225 {
                            img.put_pixel(xx, yy, Rgb([32; 3]));
                        }
                    }
                }
            }
        }
    }
}

/// Small source-proved cell snapshots keep the same glyph normalization
/// through cleanup and the model. No second full-page raster is retained.
#[derive(Default)]
pub(super) struct CommandCells {
    cells: Vec<(u32, u32, RgbImage)>,
    command_units: std::collections::HashSet<u64>,
}

impl CommandCells {
    pub(super) fn capture(source: &RgbImage, page: &Page) -> Self {
        // At most 3 MiB of retained RGB patches, independent of duplicate
        // tags or OCR region count. A group is always accepted as a whole.
        const MAX_CELLS: usize = 512;
        const MAX_PIXELS: u64 = 1_048_576;
        let blocks = source_blocks(source, page);
        let mut cells = Vec::new();
        let mut command_units = std::collections::HashSet::new();
        let mut seen = std::collections::HashSet::new();
        let mut pixels = 0_u64;
        for (block, heater_uid) in blocks {
            let (sw, sh) = (block.width, block.height);
            let fresh: Vec<_> = block
                .cells()
                .filter(|&(x, y)| !seen.contains(&(x, y, sw, sh)))
                .collect();
            // A second detector can find the same group with a slightly
            // different extent. Never let it overpaint an accepted cell's
            // rim or glyph. Exact duplicates are already filtered above.
            if fresh.iter().any(|&(x, y)| {
                seen.iter()
                    .any(|&(l, t, w, h)| x < l + w && x + sw > l && y < t + h && y + sh > t)
            }) {
                continue;
            }
            let area = u64::from(sw) * u64::from(sh) * fresh.len() as u64;
            if cells.len() + fresh.len() > MAX_CELLS || pixels + area > MAX_PIXELS {
                continue;
            }
            // In a proven triangle all three letters share the O's canvas.
            let plain = block.count == 3 && block.cols == 2;
            let canvas = if plain {
                [192; 3]
            } else {
                symbol_catalog::Command::BACKGROUND
            };
            let Some(frame) = symbol_catalog::Command::fit(sw, sh) else {
                continue;
            };
            let grid = !plain && block.source_grid(source);
            let standby = block.standby_letters(source, page);
            if standby {
                command_units.extend(
                    page.regions
                        .iter()
                        .filter(|r| {
                            block.weak_voltage_shadow(r, page, source.width(), source.height())
                        })
                        .map(|r| r.uid),
                );
            }
            let edge = frame.side;
            let width = if grid {
                frame.stroke.max(edge / 16)
            } else {
                frame.stroke
            };
            let border = Rgb(symbol_catalog::Command::FOREGROUND);
            for (left_source, top_source) in fresh {
                if plain && top_source != block.y {
                    let original =
                        imageops::crop_imm(source, left_source, top_source, sw, sh).to_image();
                    cells.push((left_source, top_source, original));
                    seen.insert((left_source, top_source, sw, sh));
                    continue;
                }
                let mut normalized = RgbImage::from_pixel(sw, sh, Rgb(canvas));
                let base = source.get_pixel(left_source + 1, top_source + 1).0;
                let saturated = px_sat(base) > 28;
                let value = luma(base);
                let mut ink_min = value;
                let mut ink_max = value;
                for yy in top_source + sh / 6..top_source + sh - sh / 6 {
                    for xx in left_source + sw / 6..left_source + sw - sw / 6 {
                        let p = source.get_pixel(xx, yy).0;
                        if px_sat(p) <= 24 {
                            ink_min = ink_min.min(luma(p));
                            ink_max = ink_max.max(luma(p));
                        }
                    }
                }
                for yy in top_source..top_source + sh {
                    for xx in left_source..left_source + sw {
                        let p = source.get_pixel(xx, yy).0;
                        // Raster rounding can make the gray companion one
                        // column narrower than the red U. Keep its margin.
                        if plain
                            && !saturated
                            && p == canvas
                            && (xx == left_source || xx + 1 == left_source + sw)
                        {
                            continue;
                        }
                        let coverage = if saturated {
                            (f32::from(p[1].saturating_sub(base[1]))
                                / f32::from(255 - base[1]).max(1.)
                                + f32::from(p[2].saturating_sub(base[2]))
                                    / f32::from(255 - base[2]).max(1.))
                                * 0.5
                        } else if value < 165 {
                            f32::from(luma(p).saturating_sub(value))
                                / f32::from(ink_max.saturating_sub(value)).max(32.)
                        } else {
                            f32::from(value.saturating_sub(luma(p)))
                                / f32::from(value.saturating_sub(ink_min)).max(24.)
                        }
                        .clamp(0., 1.);
                        normalized.put_pixel(
                            xx - left_source,
                            yy - top_source,
                            Rgb(canvas.map(|v| (f32::from(v) * (1. - coverage)).round() as u8)),
                        );
                    }
                }
                // Keep low glyphs clear of the bottom rim.
                let low_letter = block.count == 1
                    && (frame.top + edge - width - 1..sh)
                        .any(|y| (0..sw).any(|x| normalized.get_pixel(x, y).0 != canvas))
                    && (block.isolated_a(source) || block.isolated_u(source));
                if grid || standby || low_letter {
                    command_grid::center(&mut normalized, &frame, width);
                }
                if !plain {
                    let (left, top) = (frame.left, frame.top);
                    for yy in top..top + edge {
                        for xx in left..left + edge {
                            if xx < left + width
                                || xx >= left + edge - width
                                || yy < top + width
                                || yy >= top + edge - width
                            {
                                normalized.put_pixel(xx, yy, border);
                            }
                        }
                    }
                }
                cells.push((left_source, top_source, normalized));
                seen.insert((left_source, top_source, sw, sh));
            }
            pixels += area;
            if let Some(uid) = heater_uid {
                command_units.insert(uid);
            }
        }
        Self {
            cells,
            command_units,
        }
    }

    pub(super) fn assign_render_roles(&self, page: &mut Page) {
        for region in &mut page.regions {
            if !region.manual && self.command_units.contains(&region.uid) {
                region.kind = Kind::Label;
                region.remove = false;
                region.numeric_only = false;
                region.number_bbox = None;
            }
        }
    }

    pub(super) fn apply(&self, img: &mut RgbImage) {
        for (x, y, cell) in &self.cells {
            imageops::replace(img, cell, i64::from(*x), i64::from(*y));
        }
    }

    pub(super) fn protect(&self, mask: &mut image::GrayImage) {
        for (x, y, cell) in &self.cells {
            for yy in *y..*y + cell.height() {
                for xx in *x..*x + cell.width() {
                    mask.put_pixel(xx, yy, image::Luma([255]));
                }
            }
        }
    }
}

fn neutralize_other_cells(img: &mut RgbImage, page: &Page) {
    let (w, h) = img.dimensions();
    let protected: Vec<_> = page
        .regions
        .iter()
        .filter(|r| {
            r.kind == Kind::Protect
                || r.kind == Kind::Unit
                || crate::safety::is_safety(r)
                || (r.manual && !r.remove)
        })
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .collect();
    for tag in page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Tag && r.confidence.unwrap_or(0.) >= 0.85)
    {
        let prefix = tag
            .text
            .split('-')
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        let valve_seal = is_trip_valve_prefix(&prefix);
        if !valve_seal && !PumpContext::OtherCells.accepts_prefix(&prefix) {
            continue;
        }
        let Some(r) = tag.rect.clipped_local(page.crop) else {
            continue;
        };
        let glyph = (r.h * h as f32).ceil().max(5.) as u32;
        let (tx, ty, ex, ey) = r.to_pixel_rect(w, h);
        let x0 = tx.saturating_sub(glyph * 3);
        let x1 = (ex + glyph * 3).min(w);
        let y0 = if prefix == CBA {
            ty.saturating_sub(glyph * 5)
        } else {
            ey.min(h)
        };
        let y1 = (ty + glyph * 7).min(h);
        let (cw, ch) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut visited = vec![false; cw * ch];
        let mut flood = crate::cv::components::FloodFill::default();
        let red = |p: [u8; 3]| {
            p[0] >= 150 && p[0] > p[1].saturating_add(70) && p[0] > p[2].saturating_add(70)
        };
        for y in 0..ch {
            for x in 0..cw {
                if visited[y * cw + x] || !red(img.get_pixel(x0 + x as u32, y0 + y as u32).0) {
                    continue;
                }
                let cc = flood.take((cw, ch), (x, y), &mut visited, 1, |xx, yy, dx, dy| {
                    dx.abs() + dy.abs() == 1 && red(img.get_pixel(x0 + xx as u32, y0 + yy as u32).0)
                });
                let (a, b, c, d) = cc.bounds;
                let (bw, bh) = (c - a + 1, d - b + 1);
                if bw < 4
                    || bh < 4
                    || bw > glyph as usize * 2
                    || bh > glyph as usize * if valve_seal { 4 } else { 2 }
                    || (!valve_seal && (bw * 2 < bh || bh * 2 < bw))
                    || cc.points.len() * 3 < bw * bh
                    || (valve_seal && (bh * 2 < bw * 3 || bh > bw * 4))
                {
                    continue;
                }
                let bounds = BoxN {
                    x: (x0 + a as u32) as f32 / w as f32,
                    y: (y0 + b as u32) as f32 / h as f32,
                    w: bw as f32 / w as f32,
                    h: bh as f32 / h as f32,
                };
                if protected.iter().any(|r| r.iou(bounds) > 0.) {
                    continue;
                }
                let white = (b..=d)
                    .flat_map(|yy| (a..=c).map(move |xx| (xx, yy)))
                    .filter(|&(xx, yy)| {
                        let p = img.get_pixel(x0 + xx as u32, y0 + yy as u32).0;
                        px_sat(p) < 20 && luma(p) > 225
                    })
                    .count();
                if white < 2 || white * 40 < bw * bh {
                    continue;
                }
                let mut samples = Vec::new();
                for yy in b.saturating_sub(2)..=(d + 2).min(ch - 1) {
                    for xx in a.saturating_sub(2)..=(c + 2).min(cw - 1) {
                        if xx >= a && xx <= c && yy >= b && yy <= d {
                            continue;
                        }
                        let p = img.get_pixel(x0 + xx as u32, y0 + yy as u32).0;
                        if px_sat(p) < 15 && luma(p) >= 160 {
                            samples.push(p);
                        }
                    }
                }
                if samples.is_empty() {
                    continue;
                }
                let surface = median_rgb_of(&samples, [192; 3]);
                let surface = if valve_seal {
                    [221; 3]
                } else if luma(surface) >= 180 {
                    surface
                } else {
                    [192; 3]
                };
                // The low red-fill channels encode the coverage of the white glyph.
                let fill = img
                    .get_pixel(x0 + cc.points[0].0 as u32, y0 + cc.points[0].1 as u32)
                    .0;
                for yy in b..=d {
                    for xx in a..=c {
                        let p = img.get_pixel(x0 + xx as u32, y0 + yy as u32).0;
                        // Pink antialiasing is still white lettering over pure red.
                        let coverage = fill == [255, 0, 0] && p[0] == 255 && p[1] == p[2];
                        if !coverage && !red(p) && !(px_sat(p) < 25 && luma(p) > 180) {
                            continue;
                        }
                        let alpha = ((p[1].saturating_sub(fill[1]) as f32
                            / (255 - fill[1]).max(1) as f32
                            + p[2].saturating_sub(fill[2]) as f32 / (255 - fill[2]).max(1) as f32)
                            * 0.5)
                            .clamp(0., 1.);
                        img.put_pixel(
                            x0 + xx as u32,
                            y0 + yy as u32,
                            Rgb(surface.map(|v| {
                                (v as f32 + (if valve_seal { 0. } else { 32. } - v as f32) * alpha)
                                    .round() as u8
                            })),
                        );
                    }
                }
                if matches!(prefix.as_str(), HAP | CBA) {
                    let stroke = (bh / 18).max(1);
                    for yy in b..=d {
                        for xx in a..=c {
                            if xx < a + stroke
                                || xx + stroke > c
                                || yy < b + stroke
                                || yy + stroke > d
                            {
                                img.put_pixel(x0 + xx as u32, y0 + yy as u32, Rgb([128; 3]));
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vertical_source_command_pair_keeps_the_complete_u_after_the_model() {
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let mut source = RgbImage::from_pixel(700, 350, Rgb([192; 3]));
        for (y, fill, text) in [(160, [128; 3], "L"), (200, [255, 0, 0], "U")] {
            for yy in y..y + 34 {
                for x in 200..230 {
                    source.put_pixel(x, yy, Rgb(fill));
                }
            }
            imageproc::drawing::draw_text_mut(
                &mut source,
                Rgb([255; 3]),
                204,
                y as i32 + 4,
                28.,
                &font,
                text,
            );
        }
        for x in 160..500 {
            source.put_pixel(x, 150, Rgb([50; 3]));
        }
        for x in 140..500 {
            source.put_pixel(x, 159, Rgb([128; 3]));
        }
        let rect = |x: f32, y: f32, w: f32, h: f32| BoxN {
            x: x / 700.,
            y: y / 350.,
            w: w / 700.,
            h: h / 350.,
        };
        let mut page = Page::new(
            0,
            "vertical command pair".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions = vec![crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Tag,
            text: "PBE-1001A".into(),
            rect: rect(235., 110., 110., 20.),
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
            removal_requested: false,
            review_choice: None,
        }];
        let mut letter = page.regions[0].clone();
        letter.uid = crate::model::new_region_id();
        letter.kind = Kind::Alarm;
        letter.text = "L".into();
        letter.rect = rect(204., 164., 20., 27.);
        page.regions.push(letter);
        // OCR normalizes the proved command L before applying the automatic
        // keep policy. That automatic label is not an operator protection.
        let mut raw = page.regions.clone();
        normalize_mode_labels(&mut raw, &source);
        page.regions = raw;
        assert_eq!(page.regions[1].kind, Kind::Label);
        page.apply_operational_policy();
        let cells = CommandCells::capture(&source, &page);
        assert_eq!(cells.cells.len(), 2);
        let mut normalized = source.clone();
        cells.apply(&mut normalized);
        for x in 140..500 {
            assert_eq!(
                normalized.get_pixel(x, 159),
                source.get_pixel(x, 159),
                "The connected process line must remain exact"
            );
        }
        for (x, y) in (205..229).flat_map(|y| (204..225).map(move |x| (x, y))) {
            if source.get_pixel(x, y).0 == [255; 3] {
                assert_eq!(normalized.get_pixel(x, y).0, [0; 3], "U at {x},{y}");
            }
        }
        let frame = super::super::render_final(
            &DynamicImage::ImageRgb8(source.clone()),
            &page,
            &Settings {
                trim_system_chrome: false,
                deskew: false,
                ..Default::default()
            },
        );
        for (y, cell) in [(160, &cells.cells[0].2), (200, &cells.cells[1].2)] {
            for yy in 0..cell.height() {
                for xx in 0..cell.width() {
                    if (0..=40).contains(&cell.get_pixel(xx, yy)[0]) {
                        let (a, b) = frame.geometry.map_point((
                            (200 + xx) as f32 / 700. + 0.5 / 700.,
                            (y + yy) as f32 / 350. + 0.5 / 350.,
                        ));
                        assert!(
                            frame.image.get_pixel(
                                (a * frame.image.width() as f32) as u32,
                                (b * frame.image.height() as f32) as u32
                            )[0] < 100
                        );
                    }
                }
            }
        }
        // Commands can also sit to the right of the pump and extend beyond
        // its tag. No recognized L is available to rescue that geometry.
        let mut right_source = source.clone();
        let patch = imageops::crop_imm(&source, 200, 160, 30, 74).to_image();
        for y in 160..234 {
            for x in 200..230 {
                right_source.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        imageops::replace(&mut right_source, &patch, 350, 160);
        let mut right_page = page.clone();
        right_page.regions.retain(|r| r.kind == Kind::Tag);
        let right_cells = CommandCells::capture(&right_source, &right_page);
        assert_eq!(right_cells.cells.len(), 2, "Keep the full right-side pair");
        let mut right_normalized = right_source.clone();
        right_cells.apply(&mut right_normalized);
        for y in 160..234 {
            for x in 350..380 {
                if right_source.get_pixel(x, y).0 == [255; 3] {
                    assert_eq!(right_normalized.get_pixel(x, y).0, [0; 3]);
                }
            }
        }
        for x in 140..500 {
            assert_eq!(right_normalized.get_pixel(x, 159), source.get_pixel(x, 159));
        }
        let mut guard = page.regions[0].clone();
        let mut manual = page.clone();
        manual.regions[1].choose(crate::model::ReviewChoice::Keep);
        assert!(CommandCells::capture(&source, &manual).cells.is_empty());
        guard.kind = Kind::Protect;
        guard.rect = rect(195., 155., 40., 85.);
        page.regions.push(guard);
        assert!(CommandCells::capture(&source, &page).cells.is_empty());
        page.regions
            .retain(|r| r.kind != Kind::Protect && r.kind != Kind::Tag);
        assert!(CommandCells::capture(&source, &page).cells.is_empty());
    }
    #[test]
    fn blower_red_command_keeps_its_full_glyph_and_static_companions() {
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let mut source = RgbImage::from_pixel(700, 350, Rgb([192; 3]));
        for (y, fill, text) in [(160, [128; 3], "L"), (200, [255, 0, 0], "U")] {
            for yy in y..y + 34 {
                for x in 200..230 {
                    source.put_pixel(x, yy, Rgb(fill));
                }
            }
            imageproc::drawing::draw_text_mut(
                &mut source,
                Rgb([255; 3]),
                204,
                y as i32 + 4,
                28.,
                &font,
                text,
            );
        }
        for x in 140..500 {
            source.put_pixel(x, 159, Rgb([128; 3]));
        }
        let mut page = Page::new(
            0,
            "blower commands".into(),
            crate::model::Source::Image("unused".into()),
        );
        let tag = crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Tag,
            text: "CBE-4213A".into(),
            rect: BoxN {
                x: 235. / 700.,
                y: 110. / 350.,
                w: 110. / 700.,
                h: 20. / 350.,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
            removal_requested: false,
            review_choice: None,
        };
        page.regions.push(tag.clone());
        let cells = CommandCells::capture(&source, &page);
        assert_eq!(cells.cells.len(), 1);
        let mut normalized = source.clone();
        cells.apply(&mut normalized);
        for y in 150..195 {
            for x in 140..500 {
                assert_eq!(normalized.get_pixel(x, y), source.get_pixel(x, y));
            }
        }
        for y in 200..234 {
            for x in 200..230 {
                if source.get_pixel(x, y).0 == [255; 3] {
                    assert_eq!(normalized.get_pixel(x, y).0, [0; 3], "U at {x},{y}");
                }
            }
        }
        assert_eq!(normalized.get_pixel(215, 210).0, [221; 3]);
        assert_eq!(normalized.get_pixel(202, 207).0, [0; 3]);
        let mut inactive = source.clone();
        for y in 200..234 {
            for x in 200..230 {
                inactive.put_pixel(x, y, Rgb([128; 3]));
            }
        }
        imageproc::drawing::draw_text_mut(&mut inactive, Rgb([255; 3]), 204, 204, 28., &font, "A");
        assert!(CommandCells::capture(&inactive, &page).cells.is_empty());
        let mut guard = tag;
        guard.uid = crate::model::new_region_id();
        guard.kind = Kind::Unit;
        guard.text = "A".into();
        guard.rect = BoxN {
            x: 200. / 700.,
            y: 200. / 350.,
            w: 30. / 700.,
            h: 34. / 350.,
        };
        page.regions.push(guard.clone());
        assert!(CommandCells::capture(&source, &page).cells.is_empty());
        page.regions[1].kind = Kind::Protect;
        assert!(CommandCells::capture(&source, &page).cells.is_empty());
        page.regions[1].kind = Kind::Label;
        page.regions[1].choose(crate::model::ReviewChoice::Keep);
        assert!(CommandCells::capture(&source, &page).cells.is_empty());
    }
    #[test]
    fn framed_ar_pair_keeps_both_real_letters_on_matching_hollow_cells() {
        for gap in [0, 4] {
            let mut source = RgbImage::from_pixel(700, 350, Rgb([192; 3]));
            let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
                "../../runtime/models/NotoSans-Regular.ttf"
            ))
            .unwrap();
            for (col, text, fill, ink) in [(0, "A", 128, 255), (1, "R", 128, 221)] {
                let left = 400 + col * (40 + gap);
                for y in 150..195 {
                    for x in left..left + 40 {
                        let edge = x == left || x == left + 39 || y == 150 || y == 194;
                        source.put_pixel(x, y, Rgb([if edge { 128 } else { fill }; 3]));
                    }
                }
                imageproc::drawing::draw_text_mut(
                    &mut source,
                    Rgb([ink; 3]),
                    left as i32 + 8,
                    153,
                    36.,
                    &font,
                    text,
                );
            }
            let region = |kind, text: &str, x: f32, y: f32, w: f32, h: f32| crate::model::Region {
                uid: crate::model::new_region_id(),
                kind,
                text: text.into(),
                rect: BoxN {
                    x: x / 700.,
                    y: y / 350.,
                    w: w / 700.,
                    h: h / 350.,
                },
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: true,
                removal_requested: false,
                review_choice: None,
            };
            let mut page = Page::new(
                0,
                "pump modes".into(),
                crate::model::Source::Image("unused".into()),
            );
            page.regions = vec![
                region(Kind::Tag, "PBE-1001A", 365., 90., 140., 28.),
                region(Kind::Label, "A R", 408., 154., (61 + gap) as f32, 35.),
            ];
            assert_eq!(ar_blocks(&source, &page).len(), 1);
            let mut output = source.clone();
            neutralize(&mut output, &page);
            for left in [400, 440 + gap] {
                assert_eq!(
                    source.get_pixel(left + 6, 180).0,
                    [128; 3],
                    "The light-surface probe starts on real source fill, outside the glyph"
                );
                assert_eq!(output.get_pixel(left + 6, 180).0, [221; 3]);
                assert_eq!(
                    output.get_pixel(left + 6, 188).0,
                    [0; 3],
                    "The old background probe is on the new hollow square's bottom rim"
                );
                assert_eq!(output.get_pixel(left + 2, 165).0, [0; 3]);
                let dark = (157..187)
                    .flat_map(|y| (left + 8..left + 33).map(move |x| (x, y)))
                    .filter(|&(x, y)| output.get_pixel(x, y)[0] <= 165)
                    .count();
                assert!(dark > 40, "The actual {left} glyph must remain visible");
                for y in 157..187 {
                    for x in left + 8..left + 33 {
                        if source.get_pixel(x, y)[0] > 210 {
                            assert!(
                                output.get_pixel(x, y)[0] <= 175,
                                "Retain the real source glyph"
                            );
                        }
                    }
                }
            }
            assert_eq!(output.get_pixel(50, 50), source.get_pixel(50, 50));
            let mut missing_letter = source.clone();
            for y in 150..195 {
                for x in 440 + gap..480 + gap {
                    missing_letter.put_pixel(x, y, Rgb([128; 3]));
                }
            }
            assert!(
                ar_blocks(&missing_letter, &page).is_empty(),
                "Both real source letters are required"
            );
            let original = DynamicImage::ImageRgb8(source.clone());
            let settings = Settings {
                trim_system_chrome: false,
                deskew: false,
                ..Settings::default()
            };
            let operational_page = crate::processing::operational_page(&original, &page);
            let native = crate::processing::clean_with_geometry_impl(
                &original,
                &operational_page,
                &settings.operational(),
                None,
                true,
            );
            assert_eq!(native.geometry.crop, (0, 0, 700, 350));
            assert!(native
                .neutral_fill
                .as_ref()
                .is_some_and(|r| r.error.is_none()));
            assert_eq!(native.cleanup_validation.damaged_edges, 0);
            assert_eq!(native.cleanup_validation.damaged_protected, 0);
            for left in [400, 440 + gap] {
                for y in 150..195 {
                    for x in left..left + 40 {
                        assert_eq!(
                            native.image.get_pixel(x, y),
                            output.get_pixel(x, y),
                            "Model/cleanup changed the source-proved glyph, rim or surface: gap={gap}, ({x},{y})"
                        );
                        assert_eq!(
                            native.protected_mask.as_ref().unwrap().get_pixel(x, y)[0],
                            255
                        );
                    }
                }
            }
            let frame = crate::processing::render_final(&original, &page, &settings);
            assert!(frame
                .report
                .neutral_fill
                .as_ref()
                .is_some_and(|r| r.error.is_none()));
            assert!(frame.qa.passed, "{:?}", frame.qa.reasons);
            let (fx, fy, fw, fh) = frame.geometry.fitted;
            for left in [400, 440 + gap] {
                let (x, y) = (fx + (left + 6) * fw / 700, fy + 180 * fh / 350);
                assert!(
                    frame.image.get_pixel(x, y)[0] >= 180,
                    "The model must keep the light cell"
                );
                // Sample the two-pixel stroke's center, not its geometric
                // outer boundary where Lanczos mixes the rim with canvas.
                let (x, y) = (fx + (left + 3) * fw / 700, fy + 165 * fh / 350);
                assert!(
                    frame.image.get_pixel(x, y)[0] <= 175,
                    "The hollow square must remain visible: gap={gap}, left={left}, ({x},{y})={:?}, geometry={:?}",
                    frame.image.get_pixel(x, y).0,
                    frame.geometry
                );
            }
            page.regions.push(region(
                Kind::Protect,
                "manual protection",
                400.,
                150.,
                80.,
                45.,
            ));
            let mut protected = source.clone();
            neutralize(&mut protected, &page);
            assert_eq!(protected, source);
            assert!(CommandCells::capture(&source, &page).cells.is_empty());
            page.regions.last_mut().unwrap().kind = Kind::Unit;
            assert!(CommandCells::capture(&source, &page).cells.is_empty());
            page.regions.truncate(1);
            assert!(ar_blocks(&source, &page).is_empty());
        }
    }

    #[test]
    fn heater_command_keeps_source_a_and_o_without_reclassifying_current_units_or_manual_keeps() {
        let mut source = RgbImage::from_pixel(700, 350, Rgb([192; 3]));
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        for y in 150..195 {
            for x in 400..440 {
                source.put_pixel(x, y, Rgb([128; 3]));
            }
        }
        imageproc::drawing::draw_text_mut(&mut source, Rgb([255; 3]), 408, 153, 36., &font, "A");
        imageproc::drawing::draw_text_mut(&mut source, Rgb([20; 3]), 408, 204, 28., &font, "O");
        let region = |kind, text: &str, x: f32, y: f32, w: f32, h: f32| crate::model::Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: x / 700.,
                y: y / 350.,
                w: w / 700.,
                h: h / 350.,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
            removal_requested: false,
            review_choice: None,
        };
        let mut page = Page::new(
            0,
            "heater command".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions = vec![
            region(Kind::Label, "LUBE OIL HEATER", 270., 50., 200., 28.),
            region(Kind::Tag, "5P-HTR-1543C", 365., 90., 140., 28.),
            region(Kind::Unit, "A", 408., 154., 25., 35.),
            region(Kind::Value, "0", 409., 208., 22., 28.),
        ];
        page.regions[2].review_choice = Some(crate::model::ReviewChoice::Keep);
        page.regions[3].confidence = Some(0.49);
        page.regions[3].numeric_only = true;
        page.regions[3].number_bbox = Some(page.regions[3].rect);
        let original_regions = page.regions.clone();
        let cells = CommandCells::capture(&source, &page);
        assert_eq!(cells.cells.len(), 1);
        let mut rendered_page = page.clone();
        cells.assign_render_roles(&mut rendered_page);
        assert_eq!(rendered_page.regions[2].kind, Kind::Label);
        assert_eq!(page.regions[2].kind, Kind::Unit);
        let mut normalized = source.clone();
        cells.apply(&mut normalized);
        assert_eq!(
            source.get_pixel(406, 180).0,
            [128; 3],
            "The surface probe starts outside the actual source A glyph"
        );
        assert_eq!(normalized.get_pixel(406, 180).0, [221; 3]);
        assert_eq!(
            normalized.get_pixel(406, 188).0,
            [0; 3],
            "The old probe is on the square's bottom rim"
        );
        assert_eq!(normalized.get_pixel(402, 165).0, [0; 3]);
        let ink = (157..187)
            .flat_map(|y| (408..433).map(move |x| (x, y)))
            .filter(|&(x, y)| source.get_pixel(x, y)[0] > 210)
            .count();
        let retained = (157..187)
            .flat_map(|y| (408..433).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                source.get_pixel(x, y)[0] > 210 && normalized.get_pixel(x, y)[0] <= 175
            })
            .count();
        assert!(ink > 40);
        assert_eq!(
            ink, retained,
            "Use the actual A glyph without drawing a replacement"
        );
        for y in 200..240 {
            for x in 400..440 {
                assert_eq!(
                    normalized.get_pixel(x, y),
                    source.get_pixel(x, y),
                    "Never redraw or erase the weak O/zero below A"
                );
            }
        }
        let frame = crate::processing::render_final(
            &DynamicImage::ImageRgb8(source.clone()),
            &page,
            &Settings {
                trim_system_chrome: false,
                deskew: false,
                ..Settings::default()
            },
        );
        assert!(frame
            .report
            .neutral_fill
            .as_ref()
            .is_some_and(|r| r.error.is_none()));
        assert!(frame.qa.passed, "{:?}", frame.qa.reasons);
        let (fx, fy, fw, fh) = frame.geometry.fitted;
        assert!(
            frame
                .image
                .get_pixel(fx + 406 * fw / 700, fy + 180 * fh / 350)[0]
                >= 180
        );
        assert!(
            frame
                .image
                .get_pixel(fx + 402 * fw / 700, fy + 165 * fh / 350)[0]
                <= 175
        );
        assert_eq!(
            page.regions, original_regions,
            "Rendering must leave the OCR inventory unchanged"
        );

        let mut current = page.clone();
        current
            .regions
            .push(region(Kind::Value, "0.00", 320., 154., 70., 35.));
        let mut kept = source.clone();
        CommandCells::capture(&source, &current).apply(&mut kept);
        assert_eq!(
            kept, source,
            "A valid current reading must keep its unit pixels"
        );
        let mut manual = page.clone();
        manual.regions[2].choose(crate::model::ReviewChoice::Keep);
        let mut kept = source.clone();
        CommandCells::capture(&source, &manual).apply(&mut kept);
        assert_eq!(kept, source, "An explicit unit Keep is authoritative");
        let mut protected = page.clone();
        protected
            .regions
            .push(region(Kind::Protect, "keep", 400., 150., 40., 45.));
        assert!(CommandCells::capture(&source, &protected).cells.is_empty());
        let mut no_caption = page.clone();
        no_caption.regions[0].text = "CURRENT".into();
        assert!(CommandCells::capture(&source, &no_caption).cells.is_empty());
        let mut no_tag = page.clone();
        no_tag.regions[1].text = "II-1543C".into();
        assert!(CommandCells::capture(&source, &no_tag).cells.is_empty());
        let mut loose = source.clone();
        for y in 150..195 {
            for x in 400..440 {
                if loose.get_pixel(x, y)[0] == 128 {
                    loose.put_pixel(x, y, Rgb([192; 3]));
                }
            }
        }
        assert!(CommandCells::capture(&loose, &page).cells.is_empty());
        for tag in ["PBE-1001A", "CBE-1001A"] {
            for recognized in [true, false] {
                let mut pump = page.clone();
                pump.regions[0].text = "PUMP".into();
                pump.regions[1].text = tag.into();
                pump.regions[1].rect.x = 290. / 700.;
                if !recognized {
                    pump.regions.remove(2);
                }
                let commands = CommandCells::capture(&source, &pump);
                assert_eq!(commands.cells.len(), 1, "{tag} recognized={recognized}");
                let mut image = source.clone();
                commands.apply(&mut image);
                assert_eq!(image.get_pixel(406, 180).0, [221; 3]);
                assert_eq!(image.get_pixel(402, 165).0, [0; 3]);
                let mut current = pump.clone();
                current
                    .regions
                    .push(region(Kind::Unit, "A", 408., 154., 25., 35.));
                current
                    .regions
                    .push(region(Kind::Value, "0.00", 320., 154., 70., 35.));
                assert!(CommandCells::capture(&source, &current).cells.is_empty());
                let mut state = pump.clone();
                state
                    .regions
                    .push(region(Kind::Status, "M", 400., 150., 40., 45.));
                assert!(
                    CommandCells::capture(&source, &state).cells.is_empty(),
                    "A recognized status cannot become a preserved command"
                );
                pump.regions
                    .push(region(Kind::Protect, "keep", 400., 150., 40., 45.));
                assert!(CommandCells::capture(&source, &pump).cells.is_empty());
            }
        }
    }

    #[test]
    fn trip_annunciator_with_black_glyph_keeps_its_frame_caption_and_protection() {
        let mut original = RgbImage::from_pixel(440, 240, Rgb([192; 3]));
        for y in 100..126 {
            for x in 120..146 {
                original.put_pixel(
                    x,
                    y,
                    Rgb(if x == 120 || x == 145 || y == 100 || y == 125 {
                        [0; 3]
                    } else {
                        [255, 0, 0]
                    }),
                );
            }
        }
        for y in 107..118 {
            original.put_pixel(132, y, Rgb([0; 3]));
        }
        let make = |kind, text: &str, rect| crate::model::Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect,
            remove: false,
            manual: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        };
        let mut page = Page::new(
            0,
            "trip".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions.push(make(
            Kind::Tag,
            "XY-1001-99",
            BoxN {
                x: 150. / 440.,
                y: 65. / 240.,
                w: 120. / 440.,
                h: 22. / 240.,
            },
        ));
        page.regions.push(make(
            Kind::Label,
            "TRIF",
            BoxN {
                x: 210. / 440.,
                y: 101. / 240.,
                w: 60. / 440.,
                h: 22. / 240.,
            },
        ));
        let mut cleaned = original.clone();
        neutralize(&mut cleaned, &page);
        assert!(!cleaned.pixels().any(|p| crate::cv::is_red(p.0)));
        assert!(cleaned.get_pixel(125, 105)[0] >= 180);
        assert_eq!(cleaned.get_pixel(132, 110), original.get_pixel(132, 110));
        for (x, y, p) in original.enumerate_pixels() {
            if !(121..145).contains(&x) || !(101..125).contains(&y) {
                assert_eq!(cleaned.get_pixel(x, y), p);
            }
        }
        let mut unanchored = page.clone();
        unanchored.regions[0].text = "NOTE-1001".into();
        let mut kept = original.clone();
        neutralize(&mut kept, &unanchored);
        assert_eq!(kept, original);
        let mut valve = page.clone();
        valve.regions.truncate(1);
        valve.regions[0].text = "SDV-1001-01".into();
        let mut inactive = original.clone();
        neutralize(&mut inactive, &valve);
        assert!(!inactive.pixels().any(|p| crate::cv::is_red(p.0)));
        assert_eq!(inactive.get_pixel(132, 110), original.get_pixel(132, 110));
        let mut no_frame = original.clone();
        for x in 120..146 {
            no_frame.put_pixel(x, 100, Rgb([192; 3]));
        }
        let unchanged = no_frame.clone();
        neutralize(&mut no_frame, &valve);
        assert_eq!(
            no_frame, unchanged,
            "A valve tag alone cannot authorize a loose red component"
        );
        page.regions.push(make(
            Kind::Protect,
            "keep",
            BoxN {
                x: 118. / 440.,
                y: 98. / 240.,
                w: 30. / 440.,
                h: 30. / 240.,
            },
        ));
        let mut kept = original.clone();
        neutralize(&mut kept, &page);
        assert_eq!(kept, original);
    }
    #[test]
    fn ruto_has_four_black_framed_light_squares_and_preserves_source_letters() {
        use ab_glyph::FontRef;
        use imageproc::drawing::draw_text_mut;
        for (gap_x, gap_y, letter_confidence) in [(0, 0, 0.99), (2, 4, 0.47)] {
            let mut image = RgbImage::from_pixel(480, 240, Rgb([192; 3]));
            let font = FontRef::try_from_slice(include_bytes!(
                "../../runtime/models/NotoSans-Regular.ttf"
            ))
            .unwrap();
            for (i, text) in ["R", "U", "T", "O"].iter().enumerate() {
                let (x, y) = (
                    242 + (i as u32 % 2) * (24 + gap_x),
                    82 + (i as u32 / 2) * (30 + gap_y),
                );
                let fill = match i {
                    0 => [128; 3],
                    1 | 2 => [255, 0, 0],
                    _ => [192; 3],
                };
                for yy in y..y + 30 {
                    for xx in x..x + 24 {
                        image.put_pixel(xx, yy, Rgb(fill));
                    }
                }
                draw_text_mut(
                    &mut image,
                    Rgb(if i == 3 { [20; 3] } else { [255; 3] }),
                    x as i32 + 3,
                    y as i32 + 2,
                    24.,
                    &font,
                    text,
                );
            }
            let original = image.clone();
            let region = |kind, text: &str, rect| crate::model::Region {
                uid: crate::model::new_region_id(),
                kind,
                text: text.into(),
                rect,
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: true,
                removal_requested: false,
                review_choice: None,
            };
            let mut page = Page::new(
                0,
                "modes".into(),
                crate::model::Source::Image("unused.png".into()),
            );
            page.regions.push(region(
                Kind::Tag,
                "PBA-1001",
                BoxN {
                    x: 300. / 480.,
                    y: 45. / 240.,
                    w: 80. / 480.,
                    h: 20. / 240.,
                },
            ));
            page.regions.push(region(
                Kind::Label,
                "U",
                BoxN {
                    x: (269 + gap_x) as f32 / 480.,
                    y: 86. / 240.,
                    w: 15. / 480.,
                    h: 20. / 240.,
                },
            ));
            page.regions.push(region(
                Kind::Alarm,
                "L",
                BoxN {
                    x: (269 + gap_x) as f32 / 480.,
                    y: (116 + gap_y) as f32 / 240.,
                    w: 15. / 480.,
                    h: 20. / 240.,
                },
            ));
            page.regions[1].confidence = Some(letter_confidence);
            normalize_mode_labels(&mut page.regions, &image);
            assert_eq!(page.regions[2].kind, Kind::Label);
            assert_eq!(
                page.regions[2].text, "L",
                "A proven cell role must not invent an OCR correction"
            );
            neutralize(&mut image, &page);
            for i in 0..4 {
                let (x, y) = (242 + (i % 2) * (24 + gap_x), 82 + (i / 2) * (30 + gap_y));
                assert_eq!(image.get_pixel(x + 1, y + 4).0, [0; 3]);
                assert_eq!(image.get_pixel(x + 3, y + 6).0, [221; 3]);
                let count = (y..y + 30)
                    .flat_map(|yy| (x..x + 24).map(move |xx| (xx, yy)))
                    .filter(|&(x, y)| image.get_pixel(x, y).0 != [221; 3])
                    .count();
                assert!(
                    count > 30 && count < 24 * 30 / 2,
                    "hollow square, not a filled cell: {count}"
                );
            }
            assert!(!image.pixels().any(|p| crate::cv::is_red(p.0)));
            let cleaned = super::super::clean(
                &DynamicImage::ImageRgb8(original.clone()),
                &page,
                &Settings {
                    trim_system_chrome: false,
                    deskew: false,
                    ..Settings::default()
                },
            );
            assert_eq!(
                cleaned.get_pixel(269 + gap_x, 88).0,
                [221; 3],
                "Safety restoration cannot restore a command-cell fill"
            );
            assert_eq!(
                cleaned.get_pixel(267 + gap_x, 116 + gap_y).0,
                [0; 3],
                "The source-proved command-cell rim remains visible"
            );
            for y in 0..240 {
                for x in 0..480 {
                    if !(242..290 + gap_x).contains(&x) || !(82..142 + gap_y).contains(&y) {
                        assert_eq!(image.get_pixel(x, y), original.get_pixel(x, y));
                    }
                }
            }
            let mut keep = page.regions[1].clone();
            keep.kind = Kind::Protect;
            keep.rect = BoxN {
                x: 240. / 480.,
                y: 80. / 240.,
                w: 52. / 480.,
                h: 64. / 240.,
            };
            page.regions.push(keep);
            let mut protected = original.clone();
            neutralize(&mut protected, &page);
            assert_eq!(protected, original);
        }
    }
    #[test]
    fn pump_states_lose_their_red_fill_but_keep_letters_and_manual_protection() {
        let mut img = RgbImage::from_pixel(400, 240, Rgb([192; 3]));
        for (a, b) in [(160, 110), (145, 125)] {
            for y in b..b + 14 {
                for x in a..a + 14 {
                    img.put_pixel(x, y, Rgb([255, 0, 0]));
                }
            }
            for y in b + 3..b + 10 {
                img.put_pixel(a + 5, y, Rgb([255; 3]));
            }
        }
        let mut page = Page::new(
            0,
            "pump".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions.push(crate::model::Region {
            text: "PBA-1001A".into(),
            kind: Kind::Tag,
            rect: BoxN {
                x: 0.45,
                y: 0.35,
                w: 0.15,
                h: 0.06,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        });
        let original = img.clone();
        neutralize(&mut img, &page);
        assert_eq!(img.get_pixel(160, 110).0, [192; 3]);
        assert_eq!(img.get_pixel(165, 115).0, [32; 3]);
        assert!(!img.pixels().any(|p| crate::cv::is_red(p.0)));
        let mut keep = page.regions[0].clone();
        keep.kind = Kind::Protect;
        keep.rect = BoxN {
            x: 0.35,
            y: 0.44,
            w: 0.1,
            h: 0.15,
        };
        page.regions.push(keep);
        let mut kept = original.clone();
        neutralize(&mut kept, &page);
        assert_eq!(kept, original);
        page.regions.pop();
        page.regions[0].text = "HAP-1002".into();
        let mut heater = original.clone();
        neutralize(&mut heater, &page);
        assert_eq!(heater.get_pixel(160, 110).0, [128; 3]);
        assert_eq!(heater.get_pixel(165, 115).0, [32; 3]);
        assert!(!heater.pixels().any(|p| crate::cv::is_red(p.0)));
        page.regions[0].text = "VES-1002".into();
        let mut unrelated = original.clone();
        neutralize(&mut unrelated, &page);
        assert_eq!(unrelated, original);
    }
}
