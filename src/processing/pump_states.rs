//! Red, filled state cells beside recognized equipment are active indications.
//! Neutralize their fill and invert white lettering; preserve all raster geometry.
use super::*;

#[cfg(test)]
fn neutralize(img: &mut RgbImage, page: &Page) {
    let cells = CommandCells::capture(img, page);
    neutralize_prepared(img, page, &cells);
}

pub(super) fn neutralize_prepared(img: &mut RgbImage, page: &Page, cells: &CommandCells) {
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
            && ["XY-", "AI-", "AL-", "SDV-", "BDV-", "ESDV-"]
                .iter()
                .any(|prefix| r.text.trim().to_ascii_uppercase().starts_with(prefix))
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
                let valve = ["SDV-", "BDV-", "ESDV-"]
                    .iter()
                    .any(|p| tag.text.starts_with(p));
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

#[derive(Clone, Copy)]
struct ModeBlock {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    pitch_x: u32,
    pitch_y: u32,
    rows: u32,
    cols: u32,
}

impl ModeBlock {
    fn cells(self) -> impl Iterator<Item = (u32, u32)> {
        (0..self.rows).flat_map(move |row| {
            (0..self.cols)
                .map(move |col| (self.x + col * self.pitch_x, self.y + row * self.pitch_y))
        })
    }

    fn contains(self, x: f32, y: f32) -> bool {
        self.cells().any(|(a, b)| {
            x >= a as f32
                && x < (a + self.width) as f32
                && y >= b as f32
                && y < (b + self.height) as f32
        })
    }
}

// gray_cell constructs normalized boxes from integral component bounds.
// Round those recovered coordinates instead of expanding them with OCR's
// floor/ceil conversion and treating a neighboring canvas pixel as a glyph.
fn filled_cell_pixels(rect: BoxN, w: u32, h: u32) -> (u32, u32, u32, u32) {
    let (a, b) = (
        (rect.x * w as f32).round() as u32,
        (rect.y * h as f32).round() as u32,
    );
    let (sw, sh) = (
        (rect.w * w as f32).round() as u32,
        (rect.h * h as f32).round() as u32,
    );
    (a, b, (a + sw).min(w), (b + sh).min(h))
}

/// A white A on a compact gray square, below an HTR tag and HEATER caption,
/// is a heater command. A current unit, a naked letter, or a neighboring
/// numeric readout cannot supply this proof. The source glyph is retained.
fn heater_blocks(img: &RgbImage, page: &Page) -> Vec<(ModeBlock, u64)> {
    let (w, h) = img.dimensions();
    let mut blocks = Vec::new();
    for r in page.regions.iter().filter(|r| {
        !r.manual
            && !r.remove
            && matches!(r.kind, Kind::Unit | Kind::Label | Kind::Status)
            && r.text.trim() == "A"
            && r.confidence.unwrap_or(0.) >= 0.95
    }) {
        let Some(rect) = r.rect.clipped_local(page.crop) else {
            continue;
        };
        let Some(cell) = crate::cv::mode_cell::gray_cell(img, rect) else {
            continue;
        };
        let (a, b, c, d) = filled_cell_pixels(cell, w, h);
        let (sw, sh) = (c - a, d - b);
        if sw < 7 || sw * 10 < sh * 6 || sw * 10 > sh * 13 {
            continue;
        }
        let guarded = page.regions.iter().any(|other| {
            other.uid != r.uid
                && (other.kind == Kind::Protect
                    || other.kind == Kind::Unit
                    || other.manual
                    || crate::safety::is_safety(other))
                && other
                    .rect
                    .clipped_local(page.crop)
                    .is_some_and(|rect| rect.iou(cell) > 0.)
        });
        let reading = page.regions.iter().any(|other| {
            other.uid != r.uid
                && (other.kind == Kind::Value
                    || crate::numeric::parse_numeric_reading(&other.text).is_some())
                && other.rect.clipped_local(page.crop).is_some_and(|value| {
                    let (vx, vy, vc, vd) = value.to_pixel_rect(w, h);
                    vy < d && vd > b && vx < a && a.saturating_sub(vc) <= sh * 3
                })
        });
        if guarded || reading {
            continue;
        }
        let anchored = page.regions.iter().any(|tag| {
            tag.kind == Kind::Tag
                && tag.confidence.unwrap_or(0.) >= 0.95
                && tag
                    .text
                    .split('-')
                    .any(|part| part.eq_ignore_ascii_case("HTR"))
                && tag.rect.clipped_local(page.crop).is_some_and(|tag| {
                    tag.y < rect.y
                        && rect.y - tag.y <= tag.h.max(rect.h) * 4.
                        && (tag.x + tag.w * 0.5 - rect.x - rect.w * 0.5).abs() * w as f32
                            <= sh as f32 * 5.
                        && page.regions.iter().any(|caption| {
                            caption.kind == Kind::Label
                                && caption.confidence.unwrap_or(0.) >= 0.95
                                && caption
                                    .text
                                    .split_whitespace()
                                    .any(|word| word.eq_ignore_ascii_case("HEATER"))
                                && caption
                                    .rect
                                    .clipped_local(page.crop)
                                    .is_some_and(|caption| {
                                        caption.y <= tag.y + tag.h
                                            && (rect.y - caption.y).abs() <= tag.h * 4.
                                            && (caption.x + caption.w * 0.5 - rect.x - rect.w * 0.5)
                                                .abs()
                                                * w as f32
                                                <= sh as f32 * 5.
                                    })
                        })
                })
        });
        let base = luma(img.get_pixel(a + 1, b + 1).0);
        let ink = (b + sh / 6..d - sh / 6)
            .flat_map(|y| (a + sw / 6..c - sw / 6).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let p = img.get_pixel(x, y).0;
                px_sat(p) <= 18 && luma(p) > base.saturating_add(40)
            })
            .count();
        if anchored && ink >= 3 && ink * 2 < (sw * sh) as usize {
            blocks.push((
                ModeBlock {
                    x: a,
                    y: b,
                    width: sw,
                    height: sh,
                    pitch_x: 0,
                    pitch_y: 0,
                    rows: 1,
                    cols: 1,
                },
                r.uid,
            ));
        }
    }
    blocks
}

/// A source-framed A/R pair is a one-row command group, not a field's
/// automatic/manual letter. Keep its real glyphs and normalize both cells.
fn ar_blocks(img: &RgbImage, page: &Page) -> Vec<ModeBlock> {
    let (w, h) = img.dimensions();
    let mut blocks = Vec::new();
    for r in page
        .regions
        .iter()
        .filter(|r| {
            !r.manual
                && matches!(r.kind, Kind::Label | Kind::Status)
                && r.confidence.unwrap_or(0.) >= 0.85
                && r.text
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .collect::<String>()
                    == "AR"
        })
        .take(64)
    {
        let Some(rect) = r.rect.clipped_local(page.crop) else {
            continue;
        };
        let half = BoxN {
            w: rect.w * 0.5,
            ..rect
        };
        let halves = (
            crate::cv::mode_cell::gray_cell(img, half),
            crate::cv::mode_cell::gray_cell(
                img,
                BoxN {
                    x: half.x + half.w,
                    ..half
                },
            ),
        );
        let pair = if let (Some(first), Some(second)) = halves {
            Some((first, second))
        } else {
            // A joined background can exceed either half's search window.
            // Recover the whole compact rectangle, then prove both glyphs.
            crate::cv::mode_cell::gray_cell(img, rect).and_then(|cell| {
                let (a, b, c, d) = filled_cell_pixels(cell, w, h);
                ((c - a) * 10 >= (d - b) * 12).then_some((cell, cell))
            })
        };
        let Some((first, second)) = pair else {
            continue;
        };
        let (a, b, c, d) = filled_cell_pixels(first, w, h);
        let (mut ra, rb, rc, rd) = filled_cell_pixels(second, w, h);
        let joined = (a, b, c, d) == (ra, rb, rc, rd);
        let (sw, sh) = (if joined { (c - a).div_ceil(2) } else { c - a }, d - b);
        if joined {
            ra = a + (c - a) / 2;
        }
        if sw < 7 || sw * 10 < sh * 6 || sw * 10 > sh * 13 {
            continue;
        }
        if (!joined && (ra < c || ra - c > sh / 3))
            || b.abs_diff(rb) > 2
            || sw.abs_diff(rc - ra) > 3
            || sh.abs_diff(rd - rb) > 3
        {
            continue;
        }
        let frame = BoxN {
            x: a as f32 / w as f32,
            y: b as f32 / h as f32,
            w: (rc - a) as f32 / w as f32,
            h: (rd.max(d) - b) as f32 / h as f32,
        };
        let anchored = page.regions.iter().any(|t| {
            t.kind == Kind::Tag
                && t.confidence.unwrap_or(0.) >= 0.85
                && ["PBE-", "PBA-", "PAT-", "PBT-", "PBP-", "PBC-"]
                    .iter()
                    .any(|prefix| t.text.starts_with(prefix))
                && t.rect.clipped_local(page.crop).is_some_and(|t| {
                    t.y < rect.y
                        && rect.y - t.y <= rect.h.max(t.h) * 7.
                        && (t.x + t.w * 0.5 - rect.x - rect.w * 0.5).abs() * w as f32
                            <= sh as f32 * 5.
                })
        });
        let guarded = page.regions.iter().any(|t| {
            (t.kind == Kind::Protect
                || t.kind == Kind::Unit
                || crate::safety::is_safety(t)
                || (t.manual && !t.remove))
                && t.rect
                    .clipped_local(page.crop)
                    .is_some_and(|t| t.iou(frame) > 0.)
        });
        if !anchored || guarded {
            continue;
        }
        if joined {
            // A single broad glyph crossing the split is not an A/R pair.
            let base = luma(img.get_pixel(a + 1, b + 1).0);
            let margin = (sw / 16).max(1);
            let crossing = (b + sh / 6..d - sh / 6)
                .filter(|&y| {
                    (ra - margin..ra + margin).any(|x| {
                        let p = img.get_pixel(x, y).0;
                        px_sat(p) < 24 && luma(p) > base.saturating_add(40)
                    })
                })
                .count();
            if crossing * 10 > sh as usize {
                continue;
            }
        }
        let glyphs = (0..2).all(|col| {
            let left = a + col * (ra - a);
            let base = luma(img.get_pixel(left + 1, b + 1).0);
            let mut ink = 0;
            for y in b + sh / 6..d - sh / 6 {
                for x in left + sw / 6..left + sw - sw / 6 {
                    let p = img.get_pixel(x, y).0;
                    if px_sat(p) < 24
                        && (if base < 165 {
                            luma(p) > base.saturating_add(40)
                        } else {
                            luma(p).saturating_add(12) < base
                        })
                    {
                        ink += 1;
                    }
                }
            }
            ink >= 3 && ink * 2 < sw * sh
        });
        if glyphs
            && !blocks
                .iter()
                .any(|q: &ModeBlock| q.x.abs_diff(a) < 3 && q.y.abs_diff(b) < 3)
        {
            blocks.push(ModeBlock {
                x: a,
                y: b,
                width: sw,
                height: sh,
                pitch_x: ra - a,
                pitch_y: 0,
                rows: 1,
                cols: 2,
            });
        }
    }
    blocks
}

fn ruto_blocks(img: &RgbImage, page: &Page) -> Vec<ModeBlock> {
    let (w, h) = img.dimensions();
    let protected: Vec<_> = page
        .regions
        .iter()
        .filter(|r| {
            r.kind == Kind::Protect
                || (r.manual && !r.remove)
                || r.kind == Kind::Unit
                || r.kind == Kind::Interlock
                || crate::safety::preserved_badge(r)
        })
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .collect();
    let red = |p: [u8; 3]| {
        p[0] >= 150 && p[0] > p[1].saturating_add(70) && p[0] > p[2].saturating_add(70)
    };
    let mut blocks = Vec::new();
    let mut flood = crate::cv::components::FloodFill::default();
    for tag in page.regions.iter().filter(|r| {
        r.kind == Kind::Tag
            && r.confidence.unwrap_or(0.) >= 0.85
            && ["PBA-", "PBE-", "PAT-", "PBT-", "PBP-", "PBC-", "BA-"]
                .iter()
                .any(|p| r.text.starts_with(p))
    }) {
        let Some(local) = tag.rect.clipped_local(page.crop) else {
            continue;
        };
        let (tx, ty, ex, ey) = local.to_pixel_rect(w, h);
        let glyph = (ey - ty).max(5);
        let (x0, x1, y0, y1) = (
            tx.saturating_sub(glyph * 3),
            (ex + glyph * 3).min(w),
            ey,
            (ey + glyph * 6).min(h),
        );
        let (cw, ch) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut visited = vec![false; cw * ch];
        let mut seeds = Vec::new();
        for y in 0..ch {
            for x in 0..cw {
                if visited[y * cw + x] || !red(img.get_pixel(x0 + x as u32, y0 + y as u32).0) {
                    continue;
                }
                let cc = flood.take((cw, ch), (x, y), &mut visited, 1, |xx, yy, dx, dy| {
                    dx.abs() + dy.abs() == 1 && red(img.get_pixel(x0 + xx as u32, y0 + yy as u32).0)
                });
                let (a, b, c, d) = cc.bounds;
                let (sw, sh) = ((c - a + 1) as u32, (d - b + 1) as u32);
                if sw >= 5
                    && sh >= 5
                    && sw.max(sh) <= glyph * 2
                    && sw * 2 >= sh
                    && sh * 2 >= sw
                    && cc.points.len() * 100 >= (sw * sh) as usize * 60
                {
                    seeds.push((x0 + a as u32, y0 + b as u32, sw, sh));
                }
            }
        }
        'grid: for &(sx, sy, sw, sh) in &seeds {
            let pitches =
                std::iter::once((sw, sh)).chain(seeds.iter().filter_map(|&(x, y, ww, hh)| {
                    let (dx, dy) = (x.abs_diff(sx), y.abs_diff(sy));
                    (ww.abs_diff(sw) <= 2
                        && hh.abs_diff(sh) <= 2
                        && (sw.saturating_sub(2)..=sw + glyph / 3).contains(&dx)
                        && (sh.saturating_sub(2)..=sh + glyph / 3).contains(&dy))
                    .then_some((dx, dy))
                }));
            for (pitch_x, pitch_y) in pitches {
                for row in 0..2 {
                    for col in 0..2 {
                        let (Some(a), Some(b)) =
                            (sx.checked_sub(col * pitch_x), sy.checked_sub(row * pitch_y))
                        else {
                            continue;
                        };
                        if a + pitch_x + sw > w || b + pitch_y + sh > h {
                            continue;
                        }
                        let bounds = BoxN {
                            x: a as f32 / w as f32,
                            y: b as f32 / h as f32,
                            w: (pitch_x + sw) as f32 / w as f32,
                            h: (pitch_y + sh) as f32 / h as f32,
                        };
                        if protected.iter().any(|r| r.iou(bounds) > 0.) {
                            continue;
                        }
                        let aligned = seeds
                            .iter()
                            .filter(|&&(x, y, ww, hh)| {
                                ww.abs_diff(sw) <= 2
                                    && hh.abs_diff(sh) <= 2
                                    && [a, a + pitch_x].iter().any(|&xx| x.abs_diff(xx) <= 2)
                                    && [b, b + pitch_y].iter().any(|&yy| y.abs_diff(yy) <= 2)
                            })
                            .count();
                        if aligned < 2 {
                            continue;
                        }
                        let letter_proof = page.regions.iter().any(|r| {
                            matches!(r.kind, Kind::Label | Kind::Status)
                                && matches!(
                                    r.text.trim(),
                                    "R" | "U" | "u" | "T" | "O" | "L" | "RU" | "TO" | "R U" | "T O"
                                )
                                && r.confidence.unwrap_or(0.) >= 0.4
                                && r.rect
                                    .clipped_local(page.crop)
                                    .is_some_and(|r| bounds.contains_center(r))
                        });
                        if !letter_proof {
                            continue;
                        }
                        let mut valid = true;
                        for rr in 0..2 {
                            for cc in 0..2 {
                                let (cx, cy) = (a + cc * pitch_x, b + rr * pitch_y);
                                let base = img.get_pixel(cx + 1, cy + 1).0;
                                let light = red(base) || luma(base) < 165;
                                let mut ink = 0;
                                for yy in cy + sh / 6..cy + sh - sh / 6 {
                                    for xx in cx + sw / 6..cx + sw - sw / 6 {
                                        let p = img.get_pixel(xx, yy).0;
                                        let glyph_pixel = if red(base) {
                                            p[1] > base[1].saturating_add(90)
                                                && p[2] > base[2].saturating_add(90)
                                        } else {
                                            px_sat(p) < 25
                                                && if light {
                                                    luma(p) > 205
                                                } else {
                                                    luma(p).saturating_add(35) < luma(base)
                                                }
                                        };
                                        if glyph_pixel {
                                            ink += 1;
                                        }
                                    }
                                }
                                valid &= ink >= 3 && ink * 100 < (sw * sh) as usize * 50;
                            }
                        }
                        if !valid {
                            continue;
                        }
                        if sw.min(sh) < 7 {
                            continue;
                        }
                        blocks.push(ModeBlock {
                            x: a,
                            y: b,
                            width: sw,
                            height: sh,
                            pitch_x,
                            pitch_y,
                            rows: 2,
                            cols: 2,
                        });
                        break 'grid;
                    }
                }
            }
        }
    }
    blocks.extend(ar_blocks(img, page));
    blocks
}

pub(crate) fn normalize_mode_labels(regions: &mut [crate::model::Region], img: &RgbImage) {
    let mut page = Page::new(
        0,
        "mode context".into(),
        crate::model::Source::Image("unused.png".into()),
    );
    page.regions = regions.to_vec();
    let (w, h) = img.dimensions();
    for block in ruto_blocks(img, &page) {
        for r in regions.iter_mut().filter(|r| {
            !r.manual
                && matches!(
                    r.kind,
                    Kind::Label | Kind::Value | Kind::Status | Kind::Alarm
                )
        }) {
            let text = r.text.trim();
            if text.len() > 3 || !text.chars().all(|c| "ARUTOLI01 ".contains(c)) {
                continue;
            }
            let (x, y) = (
                (r.rect.x + r.rect.w * 0.5) * w as f32,
                (r.rect.y + r.rect.h * 0.5) * h as f32,
            );
            if !block.contains(x, y) {
                continue;
            }
            r.kind = Kind::Label;
            // The cell position proves a mode, not its spelling. Keep the
            // recognized text; rendering uses its real source glyph below.
            r.remove = false;
            r.numeric_only = false;
            r.number_bbox = None;
        }
    }
}

/// A letter inside a source-proved four-cell command grid is still a glyph to
/// preserve, but it is not an alarm annotation whose old filled plate should
/// be restored over the normalized command cells.
pub(crate) fn mode_letter_ids(img: &RgbImage, page: &Page) -> std::collections::HashSet<u64> {
    let blocks = ruto_blocks(img, page);
    page.regions
        .iter()
        .filter(|r| {
            !r.manual
                && matches!(
                    r.kind,
                    Kind::Label | Kind::Status | Kind::Value | Kind::Alarm
                )
                && r.text.trim().len() <= 3
                && r.text
                    .trim()
                    .to_ascii_uppercase()
                    .chars()
                    .all(|c| "ARUTOLI01 ".contains(c))
        })
        .filter_map(|r| {
            let rect = r.rect.clipped_local(page.crop)?;
            let x = (rect.x + rect.w * 0.5) * img.width() as f32;
            let y = (rect.y + rect.h * 0.5) * img.height() as f32;
            blocks.iter().any(|b| b.contains(x, y)).then_some(r.uid)
        })
        .collect()
}

/// Small source-proved cell snapshots keep the same glyph normalization
/// through cleanup and the model. No second full-page raster is retained.
#[derive(Default)]
pub(super) struct CommandCells {
    cells: Vec<(u32, u32, RgbImage)>,
    heater_units: std::collections::HashSet<u64>,
}

impl CommandCells {
    pub(super) fn capture(source: &RgbImage, page: &Page) -> Self {
        // At most 3 MiB of retained RGB patches, independent of duplicate
        // tags or OCR region count. A group is always accepted as a whole.
        const MAX_CELLS: usize = 512;
        const MAX_PIXELS: u64 = 1_048_576;
        let mut blocks: Vec<_> = ruto_blocks(source, page)
            .into_iter()
            .map(|block| (block, None))
            .collect();
        let heaters = heater_blocks(source, page);
        blocks.extend(heaters.into_iter().map(|(block, uid)| (block, Some(uid))));
        let canvas = dominant(source);
        let mut cells = Vec::new();
        let mut heater_units = std::collections::HashSet::new();
        let mut seen = std::collections::HashSet::new();
        let mut pixels = 0_u64;
        for (block, heater_uid) in blocks {
            let ModeBlock {
                x: a,
                y: b,
                width: sw,
                height: sh,
                pitch_x,
                pitch_y,
                rows,
                cols,
            } = block;
            let fresh: Vec<_> = block
                .cells()
                .filter(|&(x, y)| !seen.contains(&(x, y, sw, sh)))
                .collect();
            let area = u64::from(sw) * u64::from(sh) * fresh.len() as u64;
            if cells.len() + fresh.len() > MAX_CELLS || pixels + area > MAX_PIXELS {
                continue;
            }
            let canvas = fills::light_surface(
                source,
                (
                    a,
                    b,
                    a + (cols - 1) * pitch_x + sw,
                    b + (rows - 1) * pitch_y + sh,
                ),
                canvas,
            );
            let inset = (sw / 14).max(1);
            let edge = sw.min(sh).saturating_sub(inset * 2);
            if edge < 5 {
                continue;
            }
            let width = (edge / 18).max(1);
            let gray = Rgb([160; 3]);
            for (left_source, top_source) in fresh {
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
                            Rgb(canvas.map(|v| {
                                (f32::from(v) + (160. - f32::from(v)) * coverage).round() as u8
                            })),
                        );
                    }
                }
                let (left, top) = (sw / 2 - edge / 2, sh / 2 - edge / 2);
                for yy in top..top + edge {
                    for xx in left..left + edge {
                        if xx < left + width
                            || xx >= left + edge - width
                            || yy < top + width
                            || yy >= top + edge - width
                        {
                            normalized.put_pixel(xx, yy, gray);
                        }
                    }
                }
                cells.push((left_source, top_source, normalized));
                seen.insert((left_source, top_source, sw, sh));
            }
            pixels += area;
            if let Some(uid) = heater_uid {
                heater_units.insert(uid);
            }
        }
        Self {
            cells,
            heater_units,
        }
    }

    pub(super) fn assign_render_roles(&self, page: &mut Page) {
        for region in &mut page.regions {
            if !region.manual && self.heater_units.contains(&region.uid) {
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
        let valve_seal = ["SDV", "BDV", "ESDV"].contains(&prefix.as_str());
        if !valve_seal
            && !["PBA", "PBE", "PAT", "PBT", "PBP", "PBC", "HAP", "CBA", "BA"]
                .contains(&prefix.as_str())
        {
            continue;
        }
        let Some(r) = tag.rect.clipped_local(page.crop) else {
            continue;
        };
        let glyph = (r.h * h as f32).ceil().max(5.) as u32;
        let (tx, ty, ex, ey) = r.to_pixel_rect(w, h);
        let x0 = tx.saturating_sub(glyph * 3);
        let x1 = (ex + glyph * 3).min(w);
        let y0 = if prefix == "CBA" {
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
                        if !red(p) && !(px_sat(p) < 25 && luma(p) > 180) {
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
                if matches!(prefix.as_str(), "HAP" | "CBA") {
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
                assert_eq!(output.get_pixel(left + 6, 180).0, [192; 3]);
                assert_eq!(
                    output.get_pixel(left + 6, 188).0,
                    [160; 3],
                    "The old background probe is on the new hollow square's bottom rim"
                );
                assert_eq!(output.get_pixel(left + 2, 165).0, [160; 3]);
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
        assert_eq!(normalized.get_pixel(406, 180).0, [192; 3]);
        assert_eq!(
            normalized.get_pixel(406, 188).0,
            [160; 3],
            "The old probe is on the square's bottom rim"
        );
        assert_eq!(normalized.get_pixel(402, 165).0, [160; 3]);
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
    fn ruto_has_four_hollow_gray_squares_and_ocr_zero_or_limit_alias_is_a_mode_letter() {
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
                assert_eq!(image.get_pixel(x + 1, y + 4).0, [160; 3]);
                assert_eq!(image.get_pixel(x + 3, y + 6).0, [192; 3]);
                let count = (y..y + 30)
                    .flat_map(|yy| (x..x + 24).map(move |xx| (xx, yy)))
                    .filter(|&(x, y)| image.get_pixel(x, y).0 != [192; 3])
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
                [192; 3],
                "Safety restoration cannot restore a command-cell fill"
            );
            assert_eq!(
                cleaned.get_pixel(267 + gap_x, 116 + gap_y).0,
                [160; 3],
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
