//! Normalize repeated status-table squares, including faint empty outlines.
//! Text anchors, four closed sides and a matching neighbor exclude typography.
use super::*;

pub(super) struct Squares {
    frames: Vec<(u32, u32, u32, u32)>,
    canvas: [u8; 3],
}

impl Squares {
    pub(super) fn capture(image: &RgbImage, page: &Page) -> Self {
        let (w, h) = image.dimensions();
        let canvas = dominant(image);
        let mut frames: Vec<(u32, u32, u32, u32)> = Vec::new();
        let mut flood = crate::cv::components::FloodFill::default();
        for r in page
            .regions
            .iter()
            .filter(|r| {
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
                // Diagnostic captions are often classified as tags because
                // they contain the complete PLC address. The heading and
                // closed repeated source squares supply the table context.
                let diagnostic = r.kind == Kind::Tag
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
                r.confidence.unwrap_or(0.) >= 0.85 && (ordinary || diagnostic)
            })
            .take(128)
        {
            let Some(rect) = r.rect.clipped_local(page.crop) else {
                continue;
            };
            let (_, b, c, d) = rect.to_pixel_rect(w, h);
            let glyph = d - b;
            if !(6..=96).contains(&glyph) {
                continue;
            }
            let (x0, y0, x1, y1) = (
                (c + glyph / 5).min(w),
                b.saturating_sub(glyph / 2),
                (c + glyph * if r.kind == Kind::Tag { 12 } else { 7 }).min(w),
                (d + glyph * if r.kind == Kind::Tag { 1 } else { 3 }).min(h),
            );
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
        Self {
            frames: eligible,
            canvas: if luma(canvas) >= 180 {
                canvas
            } else {
                [192; 3]
            },
        }
    }

    pub(super) fn apply(&self, image: &mut RgbImage) {
        for &(a, b, c, d) in &self.frames {
            let size = d - b;
            // At the fixed output size a native 3px rim can occupy only a
            // fraction of one output pixel. Keep two visible output samples
            // for typical native PDF squares, independent of grid alignment.
            let stroke = (size / 15).clamp(2, 6);
            for y in b..d {
                for x in a..c {
                    let rim =
                        x < a + stroke || x + stroke >= c || y < b + stroke || y + stroke >= d;
                    image.put_pixel(x, y, Rgb(if rim { [128; 3] } else { self.canvas }));
                }
            }
        }
    }

    pub(super) fn protect(&self, mask: &mut image::GrayImage) {
        for &(a, b, c, d) in &self.frames {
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
