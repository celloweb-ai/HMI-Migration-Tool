//! Normalize repeated status-table squares, including faint empty outlines.
//! Text anchors, four closed sides and a matching neighbor exclude typography.
use super::*;

pub(super) struct Squares {
    frames: Vec<(u32, u32, u32, u32)>,
    panel_frames: Vec<(u32, u32, u32, u32)>,
    canvas: [u8; 3],
}

// The local control panel is lighter than the page. RUNNING is the
// second caption line, below XI-...-97, beside a lamp spanning both lines.
// Require the entire original rim, a uniform interior and clear panel on
// all four sides. A command glyph or a connected outline cannot qualify.
fn panel_lamps(image: &RgbImage, page: &Page) -> Vec<(u32, u32, u32, u32)> {
    let (w, h) = image.dimensions();
    let pixel = |x, y| image.get_pixel(x, y).0;
    let rim = [105; 3];
    let mut lamps = Vec::new();
    for label in page
        .regions
        .iter()
        .filter(|r| {
            r.kind == Kind::Label
                && r.text.trim() == "RUNNING"
                && r.confidence.unwrap_or_default() >= 0.95
        })
        .take(128)
    {
        let Some(rect) = label.rect.clipped_local(page.crop) else {
            continue;
        };
        let (_, top, end, bottom) = rect.to_pixel_rect(w, h);
        let g = bottom - top;
        if !(12..=80).contains(&g) || top < 3 * g || end + 4 * g >= w {
            continue;
        }
        let Some((group, letter)) = page.regions.iter().find_map(|tag| {
            if tag.kind != Kind::Tag || tag.confidence.unwrap_or_default() < 0.9 {
                return None;
            }
            let code = tag.text.trim().strip_suffix("-97")?;
            let id = code
                .strip_prefix("XI-")
                .or_else(|| code.strip_prefix("X-"))?;
            let (letter, group) = id.as_bytes().split_last()?;
            let (_, t, right, b) = tag.rect.clipped_local(page.crop)?.to_pixel_rect(w, h);
            (group.len() == 4
                && group.iter().all(u8::is_ascii_digit)
                && letter.is_ascii_uppercase()
                && end.abs_diff(right) <= g / 2
                && b <= top
                && top - b < g
                && top - t <= 2 * g)
                .then_some((group, *letter))
        }) else {
            continue;
        };
        let mid = top - g / 3;
        let Some(x) = (end + g / 6..end + 2 * g).find(|&i| pixel(i, mid) != [210; 3]) else {
            continue;
        };
        if pixel(x, mid) != rim {
            continue;
        }
        let mut y = mid;
        while y > mid - 2 * g && pixel(x, y - 1) == rim {
            y -= 1;
        }
        let Some(right) = (x..(x + 3 * g).min(w)).find(|&i| pixel(i, y) != rim) else {
            continue;
        };
        let Some(base) = (mid..(mid + 2 * g).min(h)).find(|&j| pixel(x, j) != rim) else {
            continue;
        };
        let side = base - y;
        if !(g..=g * 5 / 2).contains(&side)
            || (right - x).abs_diff(side) > 1
            || (y + base).abs_diff(2 * mid) > g
            || y == 0
            || x == 0
        {
            continue;
        }
        let (cx, cy) = ((x + right) / 2, (y + base) / 2);
        let fill = pixel(cx, cy);
        if fill != [192; 3] && fill != [128; 3] {
            continue;
        }
        let left = (x..cx).find(|&i| pixel(i, cy) != rim).unwrap_or(cx);
        let last = (cx..right)
            .rev()
            .find(|&i| pixel(i, cy) != rim)
            .unwrap_or(cx);
        let first = (y..cy).find(|&j| pixel(cx, j) != rim).unwrap_or(cy);
        let final_row = (cy..base)
            .rev()
            .find(|&j| pixel(cx, j) != rim)
            .unwrap_or(cy);
        if ![left - x, right - 1 - last, first - y, base - 1 - final_row]
            .iter()
            .all(|d| (2..=5).contains(d))
            || !(y - 1..=base).all(|j| {
                (x - 1..=right).all(|i| {
                    let expected = if i < x || i == right || j < y || j == base {
                        [210; 3]
                    } else if (left..=last).contains(&i) && (first..=final_row).contains(&j) {
                        fill
                    } else {
                        rim
                    };
                    pixel(i, j) == expected
                })
            })
            || page.regions.iter().any(|r| {
                r.rect.clipped_local(page.crop).is_some_and(|q| {
                    let (a, b, c, d) = q.to_pixel_rect(w, h);
                    a < right && c > x && b < base && d > y
                })
            })
        {
            continue;
        }
        lamps.push(((x, y, right, base), group, letter));
    }
    let mut frames = Vec::new();
    for &(frame @ (x, y, right, base), group, letter) in &lamps {
        let side = base - y;
        if !frames.contains(&frame)
            && lamps.iter().any(|&((a, b, c, d), other, id)| {
                let dx = (x + right).abs_diff(a + c);
                let dy = (y + base).abs_diff(b + d);
                other == group
                    && id != letter
                    && side.abs_diff(d - b) <= 2
                    && dx.min(dy) <= side / 4
                    && (3 * side..=24 * side).contains(&dx.max(dy))
            })
        {
            frames.push(frame);
        }
    }
    frames
}

// ROP lamps occupy a distant table column. The XA address on the same
// row must identify the same group as the other rows of the column.
fn rop_row<'a>(
    page: &'a Page,
    label: &crate::model::Region,
    w: u32,
    h: u32,
) -> Option<(&'a str, u32)> {
    if label.kind != Kind::Label || label.confidence.unwrap_or_default() < 0.9 {
        return None;
    }
    let row = match label.text.trim() {
        "ROP NUALM" => 0,
        "ROP UALM" => 1,
        "ROP RUN" => 2,
        "ROP TRP" => 3,
        _ => return None,
    };
    let (x, top, _, bottom) = label.rect.clipped_local(page.crop)?.to_pixel_rect(w, h);
    let glyph = bottom - top;
    page.regions.iter().find_map(|tag| {
        if tag.kind != Kind::Tag || tag.confidence.unwrap_or_default() < 0.9 {
            return None;
        }
        let (group, code) = tag.text.trim().strip_prefix("XA-")?.split_once('-')?;
        if group.is_empty()
            || code.len() != 2
            || !group
                .bytes()
                .chain(code.bytes())
                .all(|c| c.is_ascii_digit())
        {
            return None;
        }
        let (_, t, right, b) = tag.rect.clipped_local(page.crop)?.to_pixel_rect(w, h);
        (right < x && x - right <= glyph * 6 && (t + b).abs_diff(top + bottom) <= glyph)
            .then_some((group, row))
    })
}

impl Squares {
    pub(super) fn capture(image: &RgbImage, page: &Page) -> Self {
        let (w, h) = image.dimensions();
        let canvas = dominant(image);
        let mut frames: Vec<(u32, u32, u32, u32)> = Vec::new();
        let mut rop_frames = Vec::new();
        let mut flood = crate::cv::components::FloodFill::default();
        let rop = page
            .regions
            .iter()
            .filter_map(|r| Some((r, false, Some(rop_row(page, r, w, h)?))));
        for (r, diagnostic, rop) in page
            .regions
            .iter()
            .filter_map(|r| {
                let t = r.text.to_ascii_uppercase();
                let ordinary = r.kind == Kind::Label
                    && t.split(|c: char| !c.is_ascii_alphabetic()).any(|word| {
                        matches!(
                            word,
                            "STATUS"
                                | "READY"
                                | "REQ"
                                | "DONE"
                                | "ALARM"
                                | "TRIP"
                                | "TRIPPED"
                                | "PERMISSIVE"
                                | "RUNNING"
                                | "LOCAL"
                                | "REMOTE"
                                | "START"
                        )
                    });
                // The same diagnostic column can mix address tags and labels
                // whose PLC address was extracted separately. Both need the
                // diagnostic search window to reach the aligned squares.
                let diagnostic = matches!(r.kind, Kind::Tag | Kind::Label)
                    && !ordinary
                    && t.split_whitespace()
                        .any(|word| matches!(word, "FLT" | "FAULT"))
                    && page.regions.iter().any(|heading| {
                        heading.kind == Kind::Label
                            && heading.confidence.unwrap_or(0.) >= 0.9
                            && matches!(
                                heading.text.trim().to_ascii_uppercase().as_str(),
                                "SYSTEM DIAGNOSTIC" | "SYSTEM DIAGNOSTICS"
                            )
                            && heading.rect.y < r.rect.y
                            && r.rect.y - heading.rect.y <= r.rect.h.max(heading.rect.h) * 20.
                            && (heading.rect.x + heading.rect.w * 0.5 - r.rect.x - r.rect.w * 0.5)
                                .abs()
                                <= heading.rect.w
                    });
                (r.confidence.unwrap_or(0.) >= 0.85 && (ordinary || diagnostic))
                    .then_some((r, diagnostic, None))
            })
            .take(128)
            .chain(rop.take(128))
        {
            let Some(rect) = r.rect.clipped_local(page.crop) else {
                continue;
            };
            let (_, b, c, d) = rect.to_pixel_rect(w, h);
            let glyph = d - b;
            if !(6..=96).contains(&glyph) {
                continue;
            }
            let (x0, y0, x1, y1) = if rop.is_some() {
                // Search only the remote part of this row. This keeps
                // the same per-window work limit as the nearby controls.
                let middle = (b + d) / 2;
                (
                    (c + glyph * 11).min(w),
                    middle.saturating_sub(glyph * 5 / 4),
                    (c + glyph * 22).min(w),
                    (middle + glyph * 5 / 4).min(h),
                )
            } else {
                (
                    (c + glyph / 5).min(w),
                    b.saturating_sub(glyph / 2),
                    (c + glyph * if diagnostic { 12 } else { 7 }).min(w),
                    (d + glyph * if diagnostic { 1 } else { 3 }).min(h),
                )
            };
            let (sw, sh) = ((x1 - x0) as usize, (y1 - y0) as usize);
            if sw * sh == 0 || sw * sh > 65_536 {
                continue;
            }
            let ink = |x: usize, y: usize| {
                let p = image.get_pixel(x0 + x as u32, y0 + y as u32).0;
                (px_sat(p) <= 18 || px_sat(p) >= 35)
                    && p.iter().zip(canvas).any(|(a, b)| a.abs_diff(b) >= 6)
            };
            let mut seen = vec![false; sw * sh];
            for y in 0..sh {
                for x in 0..sw {
                    if seen[y * sw + x] || !ink(x, y) {
                        continue;
                    }
                    let cc = flood.take((sw, sh), (x, y), &mut seen, 1, |xx, yy, _, _| ink(xx, yy));
                    let (a, b, c, d) = cc.bounds;
                    let (bw, bh) = (c - a + 1, d - b + 1);
                    if a == 0
                        || b == 0
                        || c + 1 == sw
                        || d + 1 == sh
                        || bw * 10 < bh * 8
                        || bw * 10 > bh * 12
                        || bh < glyph as usize
                        || bh * 10 > glyph as usize * 25
                    {
                        continue;
                    }
                    let band = (bh / 15).clamp(1, 4);
                    if ![(a, b, c, d, true), (a, b, c, d, false)].into_iter().all(
                        |(a, b, c, d, top)| {
                            (a..=c)
                                .filter(|&xx| {
                                    (0..band).any(|k| ink(xx, if top { b + k } else { d - k }))
                                })
                                .count()
                                * 100
                                >= bw * 80
                        },
                    ) || ![true, false].into_iter().all(|left| {
                        (b..=d)
                            .filter(|&yy| {
                                (0..band).any(|k| ink(if left { a + k } else { c - k }, yy))
                            })
                            .count()
                            * 100
                            >= bh * 80
                    }) {
                        continue;
                    }
                    let frame = (
                        x0 + a as u32,
                        y0 + b as u32,
                        x0 + c as u32 + 1,
                        y0 + d as u32 + 1,
                    );
                    if let Some((group, row)) = rop {
                        let (x, y, right, bottom) = frame;
                        let rim = |i, j| {
                            let p = image.get_pixel(i, j).0;
                            px_sat(p) <= 4 && (120..=180).contains(&p[0])
                        };
                        let inset = (bottom - y) / 8;
                        let fill = image.get_pixel((x + right) / 2, (y + bottom) / 2).0;
                        if rop_frames.len() < 128
                            && bw.abs_diff(bh) <= bh / 10
                            && (fill == canvas || fill == [128; 3])
                            && (x..right).all(|i| rim(i, y) && rim(i, bottom - 1))
                            && (y..bottom).all(|j| rim(x, j) && rim(right - 1, j))
                            && (y + inset..bottom - inset).all(|j| {
                                (x + inset..right - inset).all(|i| image.get_pixel(i, j).0 == fill)
                            })
                        {
                            rop_frames.push((frame, group, row));
                        }
                        continue;
                    }
                    if frames.len() < 128
                        && !frames.iter().any(|f| {
                            f.0 <= frame.0 && f.1 <= frame.1 && f.2 >= frame.2 && f.3 >= frame.3
                        })
                    {
                        frames.retain(|f| {
                            !(frame.0 <= f.0 && frame.1 <= f.1 && frame.2 >= f.2 && frame.3 >= f.3)
                        });
                        frames.push(frame);
                    }
                    if frames.len() >= 128 {
                        break;
                    }
                }
            }
            if frames.len() >= 128 {
                break;
            }
        }
        // Reject text-bearing tiles before pairing. An unrecognized
        // command must neither be redrawn nor qualify a nearby square.
        // A beveled lamp can have a broad second rim on its lower edge.
        frames.retain(|&(x, y, end, base)| {
            let inset = ((end - x).min(base - y) / 6).clamp(2, 16);
            let fill = image.get_pixel((x + end) / 2, (y + base) / 2).0;
            (y + inset..base - inset).all(|j| {
                (x + inset..end - inset).all(|i| color_dist(image.get_pixel(i, j).0, fill) <= 8.)
            })
        });
        let keep: Vec<_> = page
            .regions
            .iter()
            .filter(|r| {
                matches!(r.kind, Kind::Protect | Kind::Unit | Kind::Tag)
                    || crate::safety::is_safety(r)
                    || (r.manual && !r.remove)
                    || r.review_choice == Some(crate::model::ReviewChoice::Keep)
            })
            .filter_map(|r| r.rect.clipped_local(page.crop).map(|rect| (r, rect)))
            .collect();
        let mut eligible = Vec::new();
        for &(a, b, c, d) in &frames {
            let size = d - b;
            if !frames.iter().any(|&(x, y, z, e)| {
                (x, y, z, e) != (a, b, c, d)
                    && size.abs_diff(e - y) <= size / 4
                    && (((a + c) / 2).abs_diff((x + z) / 2) <= size / 3
                        && (b + d).abs_diff(y + e) > size
                        && (b + d).abs_diff(y + e) < size * 14
                        || ((b + d) / 2).abs_diff((y + e) / 2) <= size / 2
                            && (a + c).abs_diff(x + z) < size * 48)
            }) {
                continue;
            }
            let rect = BoxN {
                x: a as f32 / w as f32,
                y: b as f32 / h as f32,
                w: (c - a) as f32 / w as f32,
                h: size as f32 / h as f32,
            };
            let blank = || {
                let inset = (size / 8).clamp(2, 8);
                let inner = imageops::crop_imm(
                    image,
                    a + inset,
                    b + inset,
                    c - a - inset * 2,
                    size - inset * 2,
                )
                .to_image();
                let fill = dominant(&inner);
                inner
                    .pixels()
                    .filter(|p| color_dist(p.0, fill) > 8.)
                    .take(3)
                    .count()
                    < 3
            };
            if keep.iter().any(|(r, bounds)| {
                bounds.iou(rect) > 0.
                    // A low-confidence C on a completely uniform source
                    // square is a detector artefact, not a Celsius glyph.
                    // Real unit ink, an explicit choice or protection wins.
                    && !(r.kind == Kind::Unit && !r.manual
                        && r.text.trim() == "C" && r.confidence.unwrap_or(0.) < 0.5
                        && rect.contains_center(*bounds) && blank())
            }) {
                continue;
            }
            eligible.push((a, b, c, d));
        }
        // ROP must prove its own column. It cannot serve as a matching
        // neighbour for an ordinary alarm square or a diagnostic table.
        for &(frame @ (a, b, c, d), group, row) in &rop_frames {
            let side = d - b;
            let mut rows = 1u8 << row;
            for &((x, y, right, bottom), other, index) in &rop_frames {
                let offset = row.abs_diff(index);
                if other == group
                    && offset > 0
                    && side.abs_diff(bottom - y) <= side / 10
                    && (a + c).abs_diff(x + right) <= side / 4
                    && (side * offset * 5..=side * offset * 7)
                        .contains(&((b + d).abs_diff(y + bottom) * 2))
                {
                    rows |= 1 << index;
                }
            }
            if rows.count_ones() < 3
                || eligible.len() >= 128
                || page.regions.iter().any(|r| {
                    r.rect.clipped_local(page.crop).is_some_and(|q| {
                        let (l, t, right, bottom) = q.to_pixel_rect(w, h);
                        l < c && right > a && t < d && bottom > b
                    })
                })
            {
                continue;
            }
            eligible.push(frame);
        }
        Self {
            panel_frames: panel_lamps(image, page),
            frames: eligible,
            canvas: if luma(canvas) >= 180 {
                canvas
            } else {
                [192; 3]
            },
        }
    }

    pub(super) fn apply(&self, image: &mut RgbImage) {
        for (&(a, b, c, d), canvas) in self
            .frames
            .iter()
            .map(|f| (f, self.canvas))
            .chain(self.panel_frames.iter().map(|f| (f, [210; 3])))
        {
            let size = d - b;
            // At the fixed output size a native 3px rim can occupy only a
            // fraction of one output pixel. Keep two visible output samples
            // for typical native PDF squares, independent of grid alignment.
            let stroke = (size / 15).clamp(2, 6);
            for y in b..d {
                for x in a..c {
                    let rim =
                        x < a + stroke || x + stroke >= c || y < b + stroke || y + stroke >= d;
                    image.put_pixel(x, y, Rgb(if rim { [128; 3] } else { canvas }));
                }
            }
        }
    }

    pub(super) fn protect(&self, mask: &mut image::GrayImage) {
        for &(a, b, c, d) in self.frames.iter().chain(&self.panel_frames) {
            for y in b..d {
                for x in a..c {
                    mask.put_pixel(x, y, image::Luma([255]));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_panel_lamps_share_the_local_canvas_and_reject_letters_or_attached_edges() {
        for vertical in [false, true] {
            let mut page = Page::new(
                0,
                "panel".into(),
                crate::model::Source::Image("unused".into()),
            );
            let mut source = RgbImage::from_pixel(1200, 600, Rgb([192; 3]));
            let mut positions = Vec::new();
            for (i, id) in ["XI-1234A-97", "X-1234B-97", "XI-1234C-97"]
                .iter()
                .enumerate()
            {
                let (x, y) = if vertical {
                    (300, 150 + 132 * i as u32)
                } else {
                    (300 + 330 * i as u32, 150)
                };
                positions.push((x, y));
                for (kind, text, t) in [("Tag", *id, y - 6), ("Label", "RUNNING", y + 46)] {
                    page.regions.push(serde_json::from_value(serde_json::json!({
                        "kind":kind,"text":text,"confidence":0.99,
                        "rect":{"x":(x-220) as f32/1200.,"y":t as f32/600.,"w":200./1200.,"h":38./600.}
                    })).unwrap());
                }
                for j in y - 10..y + 90 {
                    for k in x - 20..x + 85 {
                        let tone = if (x + 3..x + 63).contains(&k) && (y + 3..y + 63).contains(&j) {
                            if i == 1 {
                                128
                            } else {
                                192
                            }
                        } else if (x..x + 67).contains(&k) && (y..y + 66).contains(&j) {
                            105
                        } else {
                            210
                        };
                        source.put_pixel(k, j, Rgb([tone; 3]));
                    }
                }
            }
            let squares = Squares::capture(&source, &page);
            assert_eq!(squares.panel_frames.len(), 3);
            let mut output = source.clone();
            squares.apply(&mut output);
            let mut mask = image::GrayImage::new(1200, 600);
            squares.protect(&mut mask);
            for (x, y) in positions {
                assert_eq!(output.get_pixel(x, y).0, [128; 3]);
                assert_eq!(output.get_pixel(x + 33, y + 33).0, [210; 3]);
                assert_eq!(mask.get_pixel(x + 33, y + 33)[0], 255);
            }
            for (x, y, p) in [(332, 181, 221), (299, 172, 105), (300, 175, 210)] {
                let mut changed = source.clone();
                changed.put_pixel(x, y, Rgb([p; 3]));
                let plan = Squares::capture(&changed, &page);
                assert_eq!(plan.panel_frames.len(), 2);
                let mut after = changed.clone();
                plan.apply(&mut after);
                assert_eq!(after.get_pixel(x, y), changed.get_pixel(x, y));
                assert_eq!(after.get_pixel(332, 181), changed.get_pixel(332, 181));
            }
        }
    }

    #[test]
    fn remote_rop_lamps_need_closed_uniform_squares_and_a_matching_xa_column() {
        let mut image = RgbImage::from_pixel(1280, 512, Rgb([192; 3]));
        let mut page = Page::new(
            0,
            "status".into(),
            crate::model::Source::Image("unused".into()),
        );
        for (y, label, tag, fill) in [
            (50, "ROP NUALM", "XA-1200-91", 128),
            (140, "ROP UALM", "XA-1200-92", 128),
            (230, "ROP RUN", "XA-1200-97", 192),
            (320, "ROP TRP", "XA-1200-99", 128),
        ] {
            for (kind, text, x, width) in [("Tag", tag, 28, 110), ("Label", label, 256, 160)] {
                page.regions.push(serde_json::from_value(serde_json::json!({
                    "kind":kind,"text":text,"remove":false,"confidence":0.99,
                    "rect":{"x":x as f32/1280.,"y":(y+12) as f32/512.,"w":width as f32/1280.,"h":32./512.}
                })).unwrap());
            }
            for j in y..y + 56 {
                image.put_pixel(924, j, Rgb([0; 3]));
                for i in 950..1006 {
                    let rim = !(953..1003).contains(&i) || j < y + 3 || j >= y + 53;
                    image.put_pixel(i, j, Rgb([if rim { 150 } else { fill }; 3]));
                }
            }
        }
        let mut clean = image.clone();
        let lamps = Squares::capture(&image, &page);
        assert_eq!(lamps.frames.len(), 4);
        lamps.apply(&mut clean);
        for y in [50, 140, 230, 320] {
            assert_eq!(clean.get_pixel(950, y + 20).0, [128; 3]);
            assert_eq!(clean.get_pixel(970, y + 20).0, [192; 3]);
            assert_eq!(clean.get_pixel(924, y + 20).0, [0; 3]);
        }
        let mut mismatch = page.clone();
        mismatch.regions[2].text = "XA-1300-92".into();
        mismatch.regions[6].text = "XA-1300-99".into();
        assert!(Squares::capture(&image, &mismatch).frames.is_empty());
        let mut protected = page.clone();
        let mut guard = page.regions[0].clone();
        guard.kind = Kind::Protect;
        guard.manual = true;
        guard.rect.x = 960. / 1280.;
        protected.regions.push(guard);
        let mut guarded = image.clone();
        Squares::capture(&image, &protected).apply(&mut guarded);
        assert_eq!(guarded.get_pixel(970, 70).0, [128; 3]);
        assert_eq!(guarded.get_pixel(970, 160).0, [192; 3]);
        image.put_pixel(970, 50, Rgb([192; 3]));
        assert_eq!(Squares::capture(&image, &page).frames.len(), 3);
        image.put_pixel(970, 160, Rgb([0; 3]));
        assert!(Squares::capture(&image, &page).frames.is_empty());
    }

    #[test]
    fn diagnostic_column_with_mixed_tags_and_labels_only_changes_the_four_squares() {
        let mut source = RgbImage::from_pixel(900, 500, Rgb([192; 3]));
        let mut page = Page::new(
            0,
            "diagnostics".into(),
            crate::model::Source::Image("unused".into()),
        );
        let caption = |kind, text: &str, y: u32| crate::model::Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: 80. / 900.,
                y: y as f32 / 500.,
                w: 430. / 900.,
                h: 28. / 500.,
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
        page.regions
            .push(caption(Kind::Label, "SYSTEM DIAGNOSTIC", 30));
        for (y, kind, text, fill) in [
            (90, Kind::Tag, "AA-LCP-1001-PS COMM FLT", 192),
            (190, Kind::Tag, "AA-LCP-1001-IO MOD COMM FLT", 128),
            (290, Kind::Label, "AA-LCP-1001 PLC COMMU FLT", 192),
            (390, Kind::Label, "AA-LCP-1001 CONTR COMM FLT", 128),
        ] {
            page.regions.push(caption(kind, text, y + 10));
            for x in 10..890 {
                source.put_pixel(x, y - 20, Rgb([0; 3]));
            }
            for yy in y..y + 48 {
                source.put_pixel(660, yy, Rgb([0; 3]));
                for x in 720..768 {
                    let rim = !(722..766).contains(&x) || yy < y + 2 || yy >= y + 46;
                    source.put_pixel(x, yy, Rgb([if rim { 158 } else { fill }; 3]));
                }
            }
        }
        let mut expected = source.clone();
        for y in [90, 190, 290, 390] {
            for yy in y..y + 48 {
                for x in 720..768 {
                    let rim = !(723..765).contains(&x) || yy < y + 3 || yy >= y + 45;
                    expected.put_pixel(x, yy, Rgb([if rim { 128 } else { 192 }; 3]));
                }
            }
        }
        let mut clean = source.clone();
        Squares::capture(&source, &page).apply(&mut clean);
        assert!(clean == expected);
        page.regions.remove(0);
        assert!(Squares::capture(&source, &page).frames.is_empty());
    }

    #[test]
    fn ordinary_lamps_cannot_erase_or_pair_with_an_unrecognized_command() {
        let mut page = Page::new(
            0,
            "command beside status".into(),
            crate::model::Source::Image("unused".into()),
        );
        let mut source = RgbImage::from_pixel(400, 280, Rgb([192; 3]));
        for y in [36, 96, 156] {
            page.regions.push(
                serde_json::from_value(serde_json::json!({
                    "kind": "Label", "text": "RUNNING", "confidence": 0.99,
                    "rect": {"x": 10./400., "y": (y+4) as f32/280., "w": 90./400., "h": 24./280.}
                }))
                .unwrap(),
            );
            for j in y..y + 36 {
                for i in 120..156 {
                    let rim = !(123..153).contains(&i) || j < y + 3 || j >= y + 33;
                    source.put_pixel(i, j, Rgb([if rim { 150 } else { 128 }; 3]));
                }
            }
        }
        // No OCR for the command. Both polarities are used in the source.
        for ink in [0, 221] {
            let mut marked = source.clone();
            for j in 44..64 {
                marked.put_pixel(131, j, Rgb([ink; 3]));
                marked.put_pixel(145, j, Rgb([ink; 3]));
            }
            for i in 131..146 {
                marked.put_pixel(i, 64, Rgb([ink; 3]));
            }
            let plan = Squares::capture(&marked, &page);
            assert_eq!(plan.frames.len(), 2);
            let mut out = marked.clone();
            plan.apply(&mut out);
            assert_eq!(out.get_pixel(138, 115).0, [192; 3]);
            for j in 36..72 {
                for i in 120..156 {
                    assert_eq!(out.get_pixel(i, j), marked.get_pixel(i, j));
                }
            }
            let mut single = page.clone();
            single.regions.pop();
            // The last square is physically absent as well as absent from OCR.
            for j in 156..192 {
                for i in 120..156 {
                    marked.put_pixel(i, j, Rgb([192; 3]));
                }
            }
            assert!(Squares::capture(&marked, &single).frames.is_empty());
        }
    }

    #[test]
    fn repeated_faint_and_filled_status_squares_get_identical_empty_surfaces_and_outlines() {
        let mut source = RgbImage::from_pixel(900, 500, Rgb([192; 3]));
        let mut p = Page::new(
            0,
            "status table".into(),
            crate::model::Source::Image("unused".into()),
        );
        for (row, fill, rim) in [(0, 192, 180), (1, 128, 160), (2, 192, 168)] {
            let y = 90 + row * 100;
            for yy in y..y + 48 {
                for x in 480..528 {
                    source.put_pixel(
                        x,
                        yy,
                        Rgb([if !(482..526).contains(&x) || yy < y + 2 || yy >= y + 46 {
                            rim
                        } else {
                            fill
                        }; 3]),
                    );
                }
            }
            p.regions.push(crate::model::Region {
                uid: crate::model::new_region_id(),
                kind: Kind::Label,
                text: "DAMPER OPEN STATUS".into(),
                rect: BoxN {
                    x: 200. / 900.,
                    y: (y - 10) as f32 / 500.,
                    // A shorter caption leaves more blank space before the
                    // aligned status column, without changing square identity.
                    w: if row == 2 { 180. / 900. } else { 250. / 900. },
                    h: 28. / 500.,
                },
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: false,
                removal_requested: false,
                review_choice: None,
            });
        }
        source.put_pixel(460, 440, Rgb([80; 3]));
        let original_regions = p.regions.clone();
        let mut clean = source.clone();
        Squares::capture(&source, &p).apply(&mut clean);
        for y in [90, 190, 290] {
            assert_eq!(clean.get_pixel(480, y + 20).0, [128; 3]);
            assert_eq!(clean.get_pixel(500, y + 20).0, [192; 3]);
        }
        let squares = Squares::capture(&source, &p);
        let mut mask = image::GrayImage::new(900, 500);
        squares.protect(&mut mask);
        assert_eq!(mask.get_pixel(480, 210)[0], 255);
        assert_eq!(mask.get_pixel(460, 440)[0], 0);
        let frame = crate::processing::render_final(
            &DynamicImage::ImageRgb8(source.clone()),
            &p,
            &Settings::default(),
        );
        assert!(frame
            .report
            .neutral_fill
            .as_ref()
            .is_some_and(|r| r.error.is_none()));
        let (fx, fy, fw, fh) = frame.geometry.fitted;
        for y in [110, 210, 310] {
            let x = fx + 481 * fw / 900;
            let y = fy + y * fh / 500;
            assert!(
                frame.image.get_pixel(x, y)[0] <= 145,
                "The model must keep the normalized outline"
            );
        }
        assert_eq!(clean.get_pixel(460, 440), source.get_pixel(460, 440));
        p.regions.truncate(1);
        let mut isolated = source.clone();
        Squares::capture(&source, &p).apply(&mut isolated);
        assert_eq!(isolated, source);
        p.regions[0].text = "DAMPER BODY".into();
        let mut no_status = source.clone();
        Squares::capture(&source, &p).apply(&mut no_status);
        assert_eq!(no_status, source);

        p.regions = original_regions;
        for r in &mut p.regions {
            r.kind = Kind::Tag;
            r.text = "AA-LCP-1001 COMM FLT".into();
            r.rect.x = 80. / 900.;
            r.rect.w = 120. / 900.;
            r.rect.y += 20. / 500.;
        }
        let mut heading = p.regions[0].clone();
        heading.kind = Kind::Label;
        heading.text = "SYSTEM DIAGNOSTIC".into();
        heading.rect = BoxN {
            x: 180. / 900.,
            y: 30. / 500.,
            w: 400. / 900.,
            h: 30. / 500.,
        };
        p.regions.push(heading);
        let mut false_unit = p.regions[0].clone();
        false_unit.kind = Kind::Unit;
        false_unit.text = "C".into();
        false_unit.rect = BoxN {
            x: 478. / 900.,
            y: 188. / 500.,
            w: 52. / 900.,
            h: 52. / 500.,
        };
        false_unit.confidence = Some(0.35);
        false_unit.review_choice = Some(crate::model::ReviewChoice::Keep);
        p.regions.push(false_unit);
        let mut diagnostic = source.clone();
        Squares::capture(&source, &p).apply(&mut diagnostic);
        for y in [90, 190, 290] {
            assert_eq!(diagnostic.get_pixel(500, y + 20).0, [192; 3]);
            assert_eq!(diagnostic.get_pixel(480, y + 20).0, [128; 3]);
        }
        let mut real_unit = source.clone();
        for y in 203..215 {
            real_unit.put_pixel(500, y, Rgb([20; 3]));
        }
        let mut preserved = real_unit.clone();
        Squares::capture(&real_unit, &p).apply(&mut preserved);
        for y in 190..238 {
            for x in 480..528 {
                assert_eq!(preserved.get_pixel(x, y), real_unit.get_pixel(x, y));
            }
        }
        p.regions.retain(|r| r.text != "SYSTEM DIAGNOSTIC");
        let mut without_heading = source.clone();
        Squares::capture(&source, &p).apply(&mut without_heading);
        assert_eq!(without_heading, source);
    }

    #[test]
    fn alarm_table_squares_with_colored_rims_share_a_gray_outline_and_keep_guards() {
        let mut image = RgbImage::from_pixel(800, 400, Rgb([192; 3]));
        let mut p = Page::new(
            0,
            "equipment status".into(),
            crate::model::Source::Image("unused".into()),
        );
        for (y, caption, rim) in [
            (80, "URGENT ALARM HEATER A", [255, 0, 0]),
            (180, "TRIP HEATER A", [170; 3]),
        ] {
            for yy in y..y + 40 {
                for x in 500..540 {
                    let edge = !(503..537).contains(&x) || yy < y + 3 || yy >= y + 37;
                    image.put_pixel(x, yy, Rgb(if edge { rim } else { [128; 3] }));
                }
            }
            let r = crate::model::Region {
                uid: crate::model::new_region_id(),
                kind: Kind::Label,
                text: caption.into(),
                rect: BoxN {
                    x: 220. / 800.,
                    y: (y - 5) as f32 / 400.,
                    w: 260. / 800.,
                    h: 25. / 400.,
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
            p.regions.push(r);
        }
        let source = image.clone();
        Squares::capture(&source, &p).apply(&mut image);
        for y in [80, 180] {
            assert_eq!(image.get_pixel(500, y + 15).0, [128; 3]);
            assert_eq!(image.get_pixel(520, y + 15).0, [192; 3]);
        }
        let mut guard = p.regions[0].clone();
        guard.kind = Kind::Protect;
        guard.manual = true;
        guard.rect = BoxN {
            x: 495. / 800.,
            y: 75. / 400.,
            w: 50. / 800.,
            h: 50. / 400.,
        };
        p.regions.push(guard);
        let mut protected = source.clone();
        Squares::capture(&source, &p).apply(&mut protected);
        assert_eq!(protected.get_pixel(520, 95), source.get_pixel(520, 95));
    }
}
