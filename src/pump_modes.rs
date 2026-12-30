//! Pump command evidence shared by OCR, seal protection and rendering.
//! Only read source pixels here. Rendering remains in processing.
use crate::domain_profile::{fan_tag, is_blower_tag, is_cm_tag, PumpContext};
use crate::model::{BoxN, Kind, Page};
use crate::pixel_ops::{luma, px_sat};
use image::RgbImage;

mod command_grid;
mod vertical_commands;

#[derive(Clone, Copy)]
pub(crate) struct ModeBlock {
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pitch_x: u32,
    pub(crate) pitch_y: u32,
    pub(crate) count: u32,
    pub(crate) cols: u32,
    pub(crate) mirror_x: bool,
}

impl ModeBlock {
    fn column_x(self, col: u32) -> u32 {
        if self.mirror_x {
            self.x - col * self.pitch_x
        } else {
            self.x + col * self.pitch_x
        }
    }

    pub(crate) fn cells(self) -> impl Iterator<Item = (u32, u32)> {
        (0..self.count).map(move |i| {
            (
                self.column_x(i % self.cols),
                self.y + (i / self.cols) * self.pitch_y,
            )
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

fn reading_before_command(img: &RgbImage, page: &Page, block: ModeBlock) -> bool {
    page.regions.iter().any(|other| {
        (other.kind == Kind::Value || crate::numeric::parse_numeric_reading(&other.text).is_some())
            && other.rect.clipped_local(page.crop).is_some_and(|value| {
                let (vx, vy, vc, vd) = value.to_pixel_rect(img.width(), img.height());
                vy < block.y + block.height
                    && vd > block.y
                    && vx < block.x
                    && block.x.saturating_sub(vc) <= block.height * 3
            })
    })
}

/// A white A on a compact gray square needs a heater caption and HTR tag or
/// a nearby pump, blower or fan tag. A current unit, a naked letter, or a neighboring
/// numeric readout cannot supply this proof. The source glyph is retained.
fn single_a_blocks(img: &RgbImage, page: &Page) -> Vec<(ModeBlock, u64)> {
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
                    || other.kind == Kind::Status
                    || other.manual
                    || crate::model::seals::is_safety(other))
                && other
                    .rect
                    .clipped_local(page.crop)
                    .is_some_and(|rect| rect.iou(cell) > 0.)
        });
        let block = ModeBlock {
            x: a,
            y: b,
            width: sw,
            height: sh,
            pitch_x: 0,
            pitch_y: 0,
            count: 1,
            cols: 1,
            mirror_x: false,
        };
        if guarded || reading_before_command(img, page, block) {
            continue;
        }
        // A plate paired vertically with L/U is handled as a complete group.
        // In particular, existing blower companion plates keep their pixels.
        if page.regions.iter().any(|other| {
            other.uid != r.uid
                && matches!(other.text.trim(), "L" | "U" | "R" | "O")
                && other.rect.clipped_local(page.crop).is_some_and(|q| {
                    (q.x + q.w * 0.5 - rect.x - rect.w * 0.5).abs() * w as f32 <= sw as f32
                        && (q.y + q.h * 0.5 - rect.y - rect.h * 0.5).abs() * h as f32
                            <= sh as f32 * 2.5
                })
        }) {
            continue;
        }
        let anchored = page.regions.iter().any(|tag| {
            let pump = PumpContext::IsolatedMode.matches(&tag.text)
                || ((fan_tag(&tag.text) || is_cm_tag(&tag.text)) && block.isolated_a(img));
            let heater = tag
                .text
                .split('-')
                .any(|part| part.eq_ignore_ascii_case("HTR"));
            tag.kind == Kind::Tag
                && tag.confidence.unwrap_or(0.) >= 0.95
                && (pump || heater)
                && tag.rect.clipped_local(page.crop).is_some_and(|tag| {
                    tag.y < rect.y
                        && rect.y - tag.y <= tag.h.max(rect.h) * 4.
                        && (tag.x + tag.w * 0.5 - rect.x - rect.w * 0.5).abs() * w as f32
                            <= sh as f32 * 5.
                        && (pump
                            || page.regions.iter().any(|caption| {
                                caption.kind == Kind::Label
                                    && caption.confidence.unwrap_or(0.) >= 0.95
                                    && caption
                                        .text
                                        .split_whitespace()
                                        .any(|word| word.eq_ignore_ascii_case("HEATER"))
                                    && caption.rect.clipped_local(page.crop).is_some_and(
                                        |caption| {
                                            caption.y <= tag.y + tag.h
                                                && (rect.y - caption.y).abs() <= tag.h * 4.
                                                && (caption.x + caption.w * 0.5
                                                    - rect.x
                                                    - rect.w * 0.5)
                                                    .abs()
                                                    * w as f32
                                                    <= sh as f32 * 5.
                                        },
                                    )
                            }))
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
            // OCR can capture only the lower A of a duty pump. Recover
            // an unclaimed L above it only after proving both original
            // letters and their aligned duty/standby field.
            let pair = block
                .isolated_a(img)
                .then(|| {
                    let upper = connected_gray_partner(img, a, b, sw, sh)?;
                    if page.regions.iter().any(|other| {
                        other.uid != r.uid
                            && other
                                .rect
                                .clipped_local(page.crop)
                                .is_some_and(|q| q.iou(upper) > 0.)
                    }) {
                        return None;
                    }
                    let (_, top, _, _) = filled_cell_pixels(upper, w, h);
                    let pair = ModeBlock {
                        y: top,
                        pitch_y: b - top,
                        count: 2,
                        ..block
                    };
                    pair.standby_letters(img, page).then_some(pair)
                })
                .flatten();
            let group = pair.or_else(|| block.adjacent_ar_over_o(img, page));
            blocks.push((group.unwrap_or(block), r.uid));
        }
    }
    blocks
}

/// Preserve the raster of an isolated filled command even when OCR misses
/// its letter. A closed square, real white strokes and an equipment tag are
/// required; this supplies no text and never reclassifies a measurement unit.
fn isolated_mode_blocks(img: &RgbImage, page: &Page) -> Vec<(ModeBlock, Option<u64>)> {
    let (w, h) = img.dimensions();
    let mut result = Vec::new();
    for (tag, left) in page
        .regions
        .iter()
        .filter(|r| {
            r.kind == Kind::Tag
                && r.confidence.unwrap_or(0.) >= 0.95
                && (fan_tag(&r.text) || PumpContext::IsolatedMode.matches(&r.text))
        })
        .flat_map(|tag| {
            std::iter::once((tag, false)).chain(is_blower_tag(&tag.text).then_some((tag, true)))
        })
    {
        let fan = fan_tag(&tag.text);
        let Some(tag) = tag.rect.clipped_local(page.crop) else {
            continue;
        };
        let (a, b, c, d) = tag.to_pixel_rect(w, h);
        let glyph = (d - b).clamp(5, 128);
        let (l, r) = if left {
            (a.saturating_sub(glyph * 2), (a + c) / 2)
        } else {
            ((a + c) / 2, (c + glyph * 2).min(w))
        };
        let (t, bot) = (d, (d + glyph * 6).min(h));
        let (sw, sh) = ((r - l) as usize, (bot - t) as usize);
        if sw == 0 || sh == 0 {
            continue;
        }
        let surface = |x: usize, y: usize| {
            let p = img.get_pixel(l + x as u32, t + y as u32).0;
            px_sat(p) <= 18 && (75..=145).contains(&luma(p)) || (fan && p == [255, 0, 0])
        };
        let mut seen = vec![false; sw * sh];
        let mut flood = crate::cv::components::FloodFill::default();
        let mut cells = Vec::new();
        for y in 0..sh {
            for x in 0..sw {
                if seen[y * sw + x] || !surface(x, y) {
                    continue;
                }
                let cc = flood.take((sw, sh), (x, y), &mut seen, 1, |xx, yy, _, _| {
                    surface(xx, yy)
                });
                let (a, b, c, d) = cc.bounds;
                let (cw, ch) = ((c - a + 1) as u32, (d - b + 1) as u32);
                if a == 0
                    || b == 0
                    || c + 1 == sw
                    || d + 1 == sh
                    || cw.min(ch) < 7
                    || cw.max(ch) > glyph * 2
                    || cw * 10 < ch * 6
                    || cw * 10 > ch * 13
                    || cc.points.len() * 100 < (cw * ch) as usize * 60
                {
                    continue;
                }
                cells.push((l + a as u32, t + b as u32, cw, ch));
            }
        }
        for &(a, b, cw, ch) in &cells {
            if cells.iter().any(|&(x, y, ww, hh)| {
                (x, y) != (a, b) && x.abs_diff(a) < cw.max(ww) * 2 && y.abs_diff(b) < ch.max(hh) * 2
            }) {
                continue;
            }
            let rect = BoxN {
                x: a as f32 / w as f32,
                y: b as f32 / h as f32,
                w: cw as f32 / w as f32,
                h: ch as f32 / h as f32,
            };
            let block = ModeBlock {
                x: a,
                y: b,
                width: cw,
                height: ch,
                pitch_x: 0,
                pitch_y: 0,
                count: 1,
                cols: 1,
                mirror_x: false,
            };
            let mut shadow = None;
            if fan || left {
                let active = fan && block.isolated_u(img);
                if !(active || block.isolated_a(img)) || reading_before_command(img, page, block) {
                    continue;
                }
                shadow = page
                    .regions
                    .iter()
                    .find(|r| block.command_ocr(r, page, img, active, left))
                    .map(|r| r.uid);
            }
            if page.regions.iter().any(|r| {
                Some(r.uid) != shadow
                    && matches!(r.text.trim(), "L" | "U" | "R" | "O")
                    && r.rect.clipped_local(page.crop).is_some_and(|q| {
                        (q.x + q.w * 0.5 - rect.x - rect.w * 0.5).abs() * w as f32 <= cw as f32
                            && (q.y + q.h * 0.5 - rect.y - rect.h * 0.5).abs() * h as f32
                                <= ch as f32 * 2.5
                    })
            }) {
                continue;
            }
            if page.regions.iter().any(|r| {
                Some(r.uid) != shadow
                    && (r.manual
                        || r.kind == Kind::Protect
                        || r.kind == Kind::Unit
                        || crate::model::seals::is_safety(r)
                        || matches!(r.kind, Kind::Tag | Kind::Value | Kind::Label | Kind::Status))
                    && r.rect
                        .clipped_local(page.crop)
                        .is_some_and(|r| r.iou(rect) > 0.)
            }) {
                continue;
            }
            let closed = [true, false].into_iter().all(|top| {
                (a..a + cw)
                    .filter(|&x| {
                        surface(
                            (x - l) as usize,
                            (if top { b } else { b + ch - 1 } - t) as usize,
                        )
                    })
                    .count()
                    * 10
                    >= cw as usize * 9
            }) && [true, false].into_iter().all(|left| {
                (b..b + ch)
                    .filter(|&y| {
                        surface(
                            (if left { a } else { a + cw - 1 } - l) as usize,
                            (y - t) as usize,
                        )
                    })
                    .count()
                    * 10
                    >= ch as usize * 9
            });
            let ink = (b + ch / 6..b + ch - ch / 6)
                .flat_map(|y| (a + cw / 6..a + cw - cw / 6).map(move |x| (x, y)))
                .filter(|&(x, y)| {
                    let p = img.get_pixel(x, y).0;
                    px_sat(p) <= 18 && luma(p) >= 205
                })
                .count();
            if closed && ink >= 5 && ink * 2 < (cw * ch) as usize {
                result.push((block, shadow));
            }
        }
    }
    result
}

/// A source-framed A/R pair is a one-row command group, not a field's
/// automatic/manual letter. Keep its real glyphs and normalize both cells.
pub(crate) fn ar_blocks(img: &RgbImage, page: &Page) -> Vec<ModeBlock> {
    let (w, h) = img.dimensions();
    let mut blocks = Vec::new();
    for r in page
        .regions
        .iter()
        .filter(|r| {
            !r.manual
                && matches!(r.kind, Kind::Label | Kind::Status)
                && r.confidence.unwrap_or(0.) >= 0.75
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
        if sw < 7 || sw * 10 < sh * 6 || sw * 10 > sh * 13 || ra + sw > w {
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
                && PumpContext::ModePair.matches(&t.text)
                && t.rect.clipped_local(page.crop).is_some_and(|t| {
                    t.y < rect.y
                        && rect.y - t.y <= rect.h.max(t.h) * 7.
                        && (t.x + t.w * 0.5 - rect.x - rect.w * 0.5).abs() * w as f32
                            <= sh as f32 * 5.
                })
        });
        let guarded = page.regions.iter().any(|t| {
            (matches!(t.kind, Kind::Protect | Kind::Unit | Kind::Alarm)
                || crate::model::seals::is_safety(t)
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
            let pair = ModeBlock {
                x: a,
                y: b,
                width: sw,
                height: sh,
                pitch_x: ra - a,
                pitch_y: 0,
                count: 2,
                cols: 2,
                mirror_x: false,
            };
            if let Some(trio) = pair.ar_over_o(img) {
                let lower = BoxN {
                    x: a as f32 / w as f32,
                    y: (b + trio.pitch_y) as f32 / h as f32,
                    w: sw as f32 / w as f32,
                    h: sh as f32 / h as f32,
                };
                if !page.regions.iter().any(|t| {
                    (matches!(t.kind, Kind::Protect | Kind::Unit | Kind::Alarm)
                        || crate::model::seals::is_safety(t)
                        || (t.manual && !t.remove))
                        && t.rect
                            .clipped_local(page.crop)
                            .is_some_and(|q| q.iou(lower) > 0.)
                }) {
                    blocks.push(trio);
                }
            } else if r.confidence.unwrap_or_default() >= 0.85 {
                blocks.push(pair);
            }
        }
    }
    blocks
}

/// Recover a gray companion whose top touches a process line without treating
/// that entire line as the command's filled rectangle.
fn connected_gray_partner(img: &RgbImage, x: u32, y: u32, width: u32, height: u32) -> Option<BoxN> {
    let (w, h) = img.dimensions();
    if x == 0 || x + width >= w || u64::from(width) * u64::from(height) > 65_536 {
        return None;
    }
    let gray = |x, y| {
        let p = img.get_pixel(x, y).0;
        px_sat(p) <= 18 && (75..=145).contains(&luma(p))
    };
    for gap in 0..=height / 2 {
        let Some(top) = y.checked_sub(height + gap) else {
            continue;
        };
        if top == 0 {
            continue;
        }
        let bottom = top + height;
        let sides = [x, x + width - 1]
            .into_iter()
            .all(|xx| (top..bottom).filter(|&yy| gray(xx, yy)).count() * 10 >= height as usize * 9);
        let ends = [top, bottom - 1]
            .into_iter()
            .all(|yy| (x..x + width).filter(|&xx| gray(xx, yy)).count() * 10 >= width as usize * 9);
        let outside = [x - 1, x + width]
            .into_iter()
            .all(|xx| (top..bottom).filter(|&yy| !gray(xx, yy)).count() * 5 >= height as usize * 4)
            && (x..x + width).filter(|&xx| !gray(xx, bottom)).count() * 5 >= width as usize * 4;
        let filled = (top..bottom)
            .flat_map(|yy| (x..x + width).map(move |xx| (xx, yy)))
            .filter(|&(xx, yy)| gray(xx, yy))
            .count()
            * 100
            >= width as usize * height as usize * 55;
        if sides && ends && outside && filled {
            return Some(BoxN {
                x: x as f32 / w as f32,
                y: top as f32 / h as f32,
                w: width as f32 / w as f32,
                h: height as f32 / h as f32,
            });
        }
    }
    None
}

pub(crate) fn vertical_pair_blocks(img: &RgbImage, page: &Page) -> Vec<ModeBlock> {
    let (w, h) = img.dimensions();
    let mut blocks = Vec::new();
    let mut flood = crate::cv::components::FloodFill::default();
    for tag in page
        .regions
        .iter()
        .filter(|r| {
            r.kind == Kind::Tag
                && r.confidence.unwrap_or(0.) >= 0.9
                && PumpContext::VerticalPair.matches(&r.text)
        })
        .take(64)
    {
        let Some(rect) = tag.rect.clipped_local(page.crop) else {
            continue;
        };
        let (tx, ty, ex, ey) = rect.to_pixel_rect(w, h);
        let glyph = (ey - ty).max(5);
        let (left, top, right, bottom) = (
            tx.saturating_sub(glyph * 3),
            ey,
            (ex + glyph * 3).min(w),
            (ey + glyph * 7).min(h),
        );
        let (sw, sh) = ((right - left) as usize, (bottom - top) as usize);
        if sw * sh == 0 || sw * sh > 262_144 {
            continue;
        }
        let red = |x: usize, y: usize| {
            let p = img.get_pixel(left + x as u32, top + y as u32).0;
            p[0] >= 150 && p[0] > p[1].saturating_add(70) && p[0] > p[2].saturating_add(70)
        };
        let blower = is_blower_tag(&tag.text);
        let inactive = |x: usize, y: usize| {
            blower && img.get_pixel(left + x as u32, top + y as u32).0 == [128; 3]
        };
        let mut seen = vec![false; sw * sh];
        for y in 0..sh {
            for x in 0..sw {
                let active = red(x, y);
                if seen[y * sw + x] || !(active || inactive(x, y)) {
                    continue;
                }
                let surface = |i, j| if active { red(i, j) } else { inactive(i, j) };
                let cc = flood.take((sw, sh), (x, y), &mut seen, 1, |xx, yy, dx, dy| {
                    dx.abs() + dy.abs() == 1 && surface(xx, yy)
                });
                let (a, b, c, d) = cc.bounds;
                let (width, height) = ((c - a + 1) as u32, (d - b + 1) as u32);
                if a == 0
                    || b == 0
                    || c + 1 == sw
                    || d + 1 == sh
                    || width < 7
                    || height < 7
                    || width.max(height) > glyph * 2
                    || width * 10 < height * 6
                    || width * 10 > height * 13
                    || cc.points.len() * 100 < (width * height) as usize * 55
                    || ![b, d].into_iter().all(|yy| {
                        (a..=c).filter(|&xx| surface(xx, yy)).count() * 5 >= width as usize * 4
                    })
                    || ![a, c].into_iter().all(|xx| {
                        (b..=d).filter(|&yy| surface(xx, yy)).count() * 5 >= height as usize * 4
                    })
                {
                    continue;
                }
                let (x, y) = (left + a as u32, top + b as u32);
                let hint = BoxN {
                    x: x as f32 / w as f32,
                    y: y.saturating_sub(height + glyph / 4) as f32 / h as f32,
                    w: width as f32 / w as f32,
                    h: height as f32 / h as f32,
                };
                let Some(first) = crate::cv::mode_cell::gray_cell(img, hint)
                    .or_else(|| connected_gray_partner(img, x, y, width, height))
                else {
                    continue;
                };
                let (fa, fb, fc, fd) = filled_cell_pixels(first, w, h);
                if fa.abs_diff(x) > 2
                    || (fc - fa).abs_diff(width) > 2
                    || (fd - fb).abs_diff(height) > 2
                    || fd > y
                    || y - fd > height / 2
                {
                    continue;
                }
                let group = BoxN {
                    x: fa as f32 / w as f32,
                    y: fb as f32 / h as f32,
                    w: width as f32 / w as f32,
                    h: (y + height - fb) as f32 / h as f32,
                };
                let mut pair = ModeBlock {
                    x: fa,
                    y: fb,
                    width,
                    height,
                    pitch_x: 0,
                    pitch_y: y - fb,
                    count: 2,
                    cols: 1,
                    mirror_x: false,
                };
                let standby = fa == x && pair.standby_letters(img, page);
                if !active && !standby {
                    continue;
                }
                if page.regions.iter().any(|r| {
                    if active && standby && pair.weak_voltage_shadow(r, page, w, h) {
                        return false;
                    }
                    (r.kind == Kind::Protect
                        || r.kind == Kind::Unit
                        || r.manual
                        || r.review_choice == Some(crate::model::ReviewChoice::Keep)
                            && !(matches!(r.kind, Kind::Alarm | Kind::Label | Kind::Status)
                                && r.text.trim() == "L")
                        || crate::model::seals::is_safety(r)
                            && !(matches!(r.kind, Kind::Alarm | Kind::Label | Kind::Status)
                                && r.text.trim() == "L"))
                        && r.rect
                            .clipped_local(page.crop)
                            .is_some_and(|rect| rect.iou(group) > 0.)
                }) {
                    continue;
                }
                let white_glyph = |a: u32, b: u32| {
                    let base = img.get_pixel(a + 1, b + 1).0;
                    let ink = (b + height / 6..b + height - height / 6)
                        .flat_map(|yy| {
                            (a + width / 6..a + width - width / 6).map(move |xx| (xx, yy))
                        })
                        .filter(|&(xx, yy)| {
                            let p = img.get_pixel(xx, yy).0;
                            px_sat(p) <= 24 && luma(p) > luma(base).saturating_add(40).max(180)
                        })
                        .count();
                    ink >= 5 && ink * 2 < (width * height) as usize
                };
                if white_glyph(fa, fb)
                    && white_glyph(x, y)
                    && !blocks
                        .iter()
                        .any(|q: &ModeBlock| q.x.abs_diff(fa) < 3 && q.y.abs_diff(fb) < 3)
                {
                    // Without evidence of a standby group the blower's
                    // upper plate remains static, as before.
                    if blower && !standby {
                        pair.y = y;
                        pair.count = 1;
                    }
                    blocks.push(pair);
                }
            }
        }
    }
    blocks
}

/// Use the same proof for the inventory and the renderer. A V is a volt
/// unless a two-cell standby group actually contains the strokes of a U.
pub(crate) fn correct_standby_units(img: &RgbImage, regions: &mut [crate::model::Region]) {
    let candidate = |r: &crate::model::Region| {
        r.kind == Kind::Unit
            && r.text.trim() == "V"
            && r.review_choice.is_none()
            && !r.removal_requested
            && !r.manual
            && !r.independently_confirmed
            && r.confidence.is_some_and(|c| c < 0.5)
    };
    if !regions.iter().any(candidate) {
        return;
    }
    let mut page = Page::new(
        0,
        "mode context".into(),
        crate::model::Source::Image("unused.png".into()),
    );
    page.regions = regions.to_vec();
    let pairs = vertical_pair_blocks(img, &page);
    for r in regions.iter_mut().filter(|r| candidate(r)) {
        if pairs.iter().any(|&pair| {
            pair.weak_voltage_shadow(r, &page, img.width(), img.height())
                && img.get_pixel(pair.x, pair.y + pair.pitch_y).0 == [255, 0, 0]
                && pair.standby_letters(img, &page)
        }) {
            r.kind = Kind::Label;
            r.text = "U".into();
            r.numeric_only = false;
            r.number_bbox = None;
        }
    }
}

pub(crate) fn ruto_blocks(img: &RgbImage, page: &Page) -> Vec<ModeBlock> {
    let (w, h) = img.dimensions();
    let protected: Vec<_> = page
        .regions
        .iter()
        .filter(|r| {
            r.kind == Kind::Protect
                || (r.manual && !r.remove)
                || r.kind == Kind::Unit
                || r.kind == Kind::Interlock
                || crate::model::seals::preserved_badge(r)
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
            && PumpContext::Ruto.matches(&r.text)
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
            if let Some(trio) = ModeBlock::trio(img, sx, sy, sw, sh) {
                // source_grid proves either three subpixel glyphs or none.
                // Only the new subpixel path needs the extra veto. In a
                // neutral trio OCR can initially classify the L as an alarm.
                let subpixel = (sy + 1..sy + sh - 1).any(|y| {
                    (sx + 1..sx + sw - 1).any(|x| {
                        let p = img.get_pixel(x, y);
                        p[1] != p[2]
                    })
                });
                if trio.cells().all(|(x, y)| {
                    let cell = BoxN {
                        x: x as f32 / w as f32,
                        y: y as f32 / h as f32,
                        w: sw as f32 / w as f32,
                        h: sh as f32 / h as f32,
                    };
                    !protected.iter().any(|r| r.iou(cell) > 0.)
                        && (!subpixel
                            || !page.regions.iter().any(|r| {
                                (r.manual || r.kind == Kind::Alarm)
                                    && r.rect
                                        .clipped_local(page.crop)
                                        .is_some_and(|q| q.iou(cell) > 0.)
                            }))
                }) {
                    blocks.push(trio);
                    break 'grid;
                }
            }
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
                        let block = ModeBlock {
                            x: a,
                            y: b,
                            width: sw,
                            height: sh,
                            pitch_x,
                            pitch_y,
                            count: 4,
                            cols: 2,
                            mirror_x: false,
                        }
                        .complete_red_row(img);
                        let sh = block.height;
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
                        if !letter_proof && !block.source_grid(img) {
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
                        blocks.push(block);
                        break 'grid;
                    }
                }
            }
        }
    }
    blocks.extend(ar_blocks(img, page));
    blocks.extend(vertical_pair_blocks(img, page));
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

/// Preserve detector order so that overlapping proposals keep the same priority.
pub(crate) fn source_blocks(source: &RgbImage, page: &Page) -> Vec<(ModeBlock, Option<u64>)> {
    let mut blocks: Vec<_> = ruto_blocks(source, page)
        .into_iter()
        .map(|block| (block, None))
        .collect();
    blocks.extend(
        single_a_blocks(source, page)
            .into_iter()
            .map(|(block, uid)| (block, Some(uid))),
    );
    blocks.extend(isolated_mode_blocks(source, page));
    blocks
}
