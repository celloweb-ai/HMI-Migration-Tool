use super::*;

#[derive(Clone, Copy)]
pub(super) struct Seed {
    pub minx: usize,
    pub miny: usize,
    pub maxx: usize,
    pub maxy: usize,
    pub count: usize,
}

/// Find a gauge by its capped parallel walls when its interior has exactly the
/// vessel's fill color. Such a gauge has no separate bright component to flood.
pub(super) fn wall_seeds(img: &RgbImage, page: &Page) -> Vec<Seed> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let tone = crate::cv::Tone::new(img);
    let scale = crate::cv::Scale::for_page(w, h, page);
    let dark = |x: usize, y: usize| {
        let p = img.get_pixel(x as u32, y as u32).0;
        tone.luma(p) <= 145 && sat(p) <= 20
    };
    let mut candidates: Vec<Seed> = Vec::new();
    for tag in page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Tag && r.confidence.unwrap_or(1.) >= 0.75)
    {
        let prefix = tag
            .text
            .split('-')
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        if crate::model::is_valve_tag(&tag.text.to_ascii_uppercase())
            || ["PIC", "TIC", "FIC", "LIC", "PI", "TI", "FI", "LI"].contains(&prefix.as_str())
        {
            continue;
        }
        let Some(r) = tag.rect.clipped_local(page.crop) else {
            continue;
        };
        let x0 = (r.x * w as f32 - (w as f32 * 0.13).max(r.h * h as f32 * 10.)).max(0.) as usize;
        let x1 = (((r.x + r.w + 0.05).min(1.) * w as f32) as usize).min(w);
        let cy = (r.y + r.h * 0.5) * h as f32;
        let reach = (r.h * h as f32 * 14.).max(h as f32 * 0.09);
        let y0 = (cy - reach).max(0.) as usize;
        let y1 = ((cy + reach).min(h as f32) as usize).min(h);
        let mut walls = Vec::new();
        for x in x0..x1 {
            let mut y = y0;
            while y < y1 {
                if !dark(x, y) {
                    y += 1;
                    continue;
                }
                let start = y;
                let mut last = y;
                while y < y1 && y - last <= scale.pixels(1.) {
                    if dark(x, y) {
                        last = y;
                    }
                    y += 1;
                }
                if last - start >= scale.pixels(55.) {
                    let mut levels: Vec<_> = (start..=last)
                        .map(|yy| tone.luma(img.get_pixel(x as u32, yy as u32).0))
                        .collect();
                    levels.sort_unstable();
                    walls.push((x, start, last, levels[levels.len() / 2]));
                }
            }
        }
        // Several adjacent columns can be the same thick rail. Pair the
        // inward-facing edges of those bands, never their outermost columns.
        // The tone test keeps a gray bar distinct even when it spans the
        // complete height between black caps.
        let mut bands: Vec<(usize, usize, usize, usize, u8)> = Vec::new();
        for (x, top, bottom, level) in walls {
            if let Some(band) = bands.last_mut() {
                if x == band.1 + 1
                    && top.abs_diff(band.2) <= scale.pixels(1.)
                    && bottom.abs_diff(band.3) <= scale.pixels(1.)
                    && level.abs_diff(band.4) <= 4
                {
                    band.1 = x;
                    band.2 = band.2.max(top);
                    band.3 = band.3.min(bottom);
                    continue;
                }
            }
            bands.push((x, x, top, bottom, level));
        }
        for (i, &(_, lx, ly0, ly1, _)) in bands.iter().enumerate() {
            for &(rx, _, ry0, ry1, _) in &bands[i + 1..] {
                if rx - lx > scale.pixels(26.) {
                    break;
                }
                if rx - lx < 3 {
                    continue;
                }
                let top = ly0.max(ry0);
                let bottom = ly1.min(ry1);
                if bottom <= top
                    || bottom - top < (rx - lx) * 4
                    || (bottom - top) * 100 < (ly1 - ly0).max(ry1 - ry0) * 75
                {
                    continue;
                }
                let cap = |center: usize| {
                    (center.saturating_sub(scale.pixels(2.)).max(y0)
                        ..=(center + scale.pixels(2.)).min(y1 - 1))
                        .find(|&y| {
                            (lx..=rx).filter(|&x| dark(x, y)).count() * 100 >= (rx - lx + 1) * 75
                        })
                };
                let (Some(top), Some(bottom)) = (cap(top), cap(bottom)) else {
                    continue;
                };
                if bottom <= top + scale.pixels(4.) {
                    continue;
                }
                // Parallel columns inside one thick process pipe are not two
                // gauge rails. Require actual chamber pixels lighter than its
                // walls, including a dark but distinct dynamic fill.
                let stride = ((bottom - top) / 32).max(1);
                let rows: Vec<_> = (top + 1..bottom).step_by(stride).collect();
                let distinct = rows
                    .iter()
                    .filter(|&&y| {
                        let edge = tone
                            .luma(img.get_pixel(lx as u32, y as u32).0)
                            .max(tone.luma(img.get_pixel(rx as u32, y as u32).0));
                        tone.luma(img.get_pixel(((lx + rx) / 2) as u32, y as u32).0)
                            > edge.saturating_add(20)
                    })
                    .count();
                if distinct * 100 < rows.len() * 15 {
                    continue;
                }
                let seed = Seed {
                    minx: lx + 1,
                    miny: top + scale.pixels(2.),
                    maxx: rx - 1,
                    maxy: bottom - scale.pixels(2.),
                    count: (rx - lx - 1) * (bottom - top - 1),
                };
                if seed.maxx <= seed.minx || seed.maxy <= seed.miny {
                    continue;
                }
                candidates.push(seed);
            }
        }
    }
    // A filled bar supplies many parallel dark columns. Prefer its complete
    // capped chamber, not the first narrow pair found inside the fill.
    candidates.sort_unstable_by_key(|s| std::cmp::Reverse(s.count));
    let mut seeds: Vec<Seed> = Vec::new();
    for seed in candidates {
        if !seeds.iter().any(|s| {
            s.minx <= seed.maxx && s.maxx >= seed.minx && s.miny <= seed.maxy && s.maxy >= seed.miny
        }) {
            seeds.push(seed);
        }
    }
    seeds
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Region, Source};
    fn vessel_page() -> Page {
        let mut page = Page::new(0, "gauge".into(), Source::Image("neutral.png".into()));
        page.regions.push(Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Tag,
            text: "VES-1001".into(),
            rect: BoxN {
                x: 155. / 360.,
                y: 120. / 260.,
                w: 65. / 360.,
                h: 14. / 260.,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        });
        page
    }

    #[test]
    fn thick_rails_caps_and_ticks_survive_partial_and_complete_level_bars() {
        for scale in [1u32, 2] {
            for inverted in [false, true] {
                for (left_width, right_width, cap_height) in [(1, 1, 1), (3, 3, 3), (4, 3, 3)] {
                    for (fill, full) in [(128, false), (0, false), (128, true), (221, false)] {
                        let native =
                            |level: u8| Rgb([if inverted { 255 - level } else { level }; 3]);
                        let mut image = RgbImage::from_pixel(360 * scale, 260 * scale, native(210));
                        let (left, right, top, bottom) =
                            (90 * scale, 117 * scale, 55 * scale, 215 * scale);
                        let inner_left = left + left_width * scale;
                        let inner_right = right - right_width * scale;
                        let inner_top = top + cap_height * scale;
                        let inner_bottom = bottom - cap_height * scale;
                        for y in top..bottom {
                            for x in left..right {
                                let inside = x >= inner_left
                                    && x < inner_right
                                    && y >= inner_top
                                    && y < inner_bottom;
                                let level = if !inside {
                                    0
                                } else if full
                                    || (y >= 150 * scale && (fill != 0 || y < 180 * scale))
                                {
                                    fill
                                } else {
                                    221
                                };
                                image.put_pixel(x, y, native(level));
                            }
                        }
                        for y in [100 * scale, 170 * scale] {
                            for x in 80 * scale..left {
                                image.put_pixel(x, y, native(0));
                            }
                        }
                        let original = image.clone();
                        let page = vessel_page();
                        clean_vessel_level_gauges(&mut image, &page);
                        for (x, y, before) in original.enumerate_pixels() {
                            let chamber = x >= inner_left
                                && x < inner_right
                                && y >= inner_top
                                && y < inner_bottom;
                            let bar = full || (y >= 150 * scale && (fill != 0 || y < 180 * scale));
                            let expected = if chamber && inverted {
                                Rgb([192; 3])
                            } else if chamber && bar && fill != 221 {
                                native(if full { 210 } else { 221 })
                            } else {
                                *before
                            };
                            assert_eq!(*image.get_pixel(x, y), expected,
                                "scale={scale}, dark={inverted}, rails={left_width}/{right_width}, cap={cap_height}, fill={fill}, full={full}, at {x},{y}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn completely_black_rectangle_without_a_separable_chamber_is_preserved() {
        let mut image = RgbImage::from_pixel(360, 260, Rgb([210; 3]));
        for y in 55..215 {
            for x in 90..104 {
                image.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        let original = image.clone();
        let page = vessel_page();
        assert!(wall_seeds(&image, &page).is_empty());
        clean_vessel_level_gauges(&mut image, &page);
        assert_eq!(image, original);
    }

    #[test]
    fn asymmetric_caps_are_preserved_when_a_black_bar_hides_either_boundary() {
        for (top_cap, bottom_cap) in [(1, 3), (3, 1)] {
            for touches_top in [false, true] {
                for fill in [0, 128] {
                    let mut image = RgbImage::from_pixel(360, 260, Rgb([210; 3]));
                    for y in 55..215 {
                        for x in 90..114 {
                            let chamber =
                                (93..111).contains(&x) && y >= 55 + top_cap && y < 215 - bottom_cap;
                            let bar = chamber && if touches_top { y < 130 } else { y >= 130 };
                            image.put_pixel(
                                x,
                                y,
                                Rgb([if !chamber {
                                    0
                                } else if bar {
                                    fill
                                } else {
                                    221
                                }; 3]),
                            );
                        }
                    }
                    let original = image.clone();
                    clean_vessel_level_gauges(&mut image, &vessel_page());
                    for (x, y, before) in original.enumerate_pixels() {
                        let expected = if fill == 128 && before.0 == [128; 3] {
                            Rgb([221; 3])
                        } else {
                            *before
                        };
                        assert_eq!(*image.get_pixel(x, y), expected,
                            "caps={top_cap}/{bottom_cap}, top={touches_top}, fill={fill}, at {x},{y}");
                    }
                }
            }
        }
    }
    #[test]
    fn thick_process_pipe_near_a_vessel_is_not_a_filled_level_chamber() {
        let mut image = RgbImage::from_pixel(360, 260, Rgb([210; 3]));
        for y in 55..215 {
            for x in 90..98 {
                image.put_pixel(x, y, Rgb([95; 3]));
            }
        }
        let original = image.clone();
        let page = vessel_page();
        assert!(wall_seeds(&image, &page).is_empty());
        clean_vessel_level_gauges(&mut image, &page);
        assert!(image == original);
    }
    #[test]
    fn emptying_a_pointer_at_the_vessel_end_preserves_the_short_left_wall() {
        let mut image = RgbImage::from_pixel(360, 260, Rgb([210; 3]));
        for y in 55..215 {
            for x in [90, 103] {
                image.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        for x in 90..104 {
            image.put_pixel(x, 55, Rgb([20; 3]));
        }
        for x in 75..280 {
            image.put_pixel(x, 214, Rgb([20; 3]));
        }
        for dy in 0i32..15 {
            let half = (7 - (dy - 7).abs()) * 5 / 7;
            for x in 80..=80 + half * 2 {
                image.put_pixel(x as u32, (205 + dy) as u32, Rgb([20; 3]));
            }
        }
        clean_vessel_level_gauges(&mut image, &vessel_page());
        for x in 75..280 {
            assert_eq!(image.get_pixel(x, 214).0, [20; 3], "wall {x}");
        }
        assert_eq!(image.get_pixel(84, 211).0, [210; 3]);
    }
    #[test]
    fn completely_filled_gauge_empties_the_complete_chamber_without_softening_rails() {
        let mut image = RgbImage::from_pixel(360, 260, Rgb([192; 3]));
        for y in 30..230 {
            for x in 40..150 {
                image.put_pixel(x, y, Rgb([210; 3]));
            }
        }
        for y in 55..215 {
            for x in 90..104 {
                image.put_pixel(
                    x,
                    y,
                    Rgb(if x == 90 || x == 103 || y == 55 || y == 214 {
                        [20; 3]
                    } else {
                        [128; 3]
                    }),
                );
            }
        }
        let mut page = Page::new(0, "gauge".into(), Source::Image("unused".into()));
        page.regions.push(Region {
            kind: Kind::Tag,
            text: "VES-1001".into(),
            rect: BoxN {
                x: 155. / 360.,
                y: 120. / 260.,
                w: 65. / 360.,
                h: 14. / 260.,
            },
            uid: crate::model::new_region_id(),
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        });
        let original = image.clone();
        clean_vessel_level_gauges(&mut image, &page);
        assert_eq!(image.get_pixel(96, 120).0, [210; 3]);
        for y in 56..214 {
            for x in 91..103 {
                assert_eq!(image.get_pixel(x, y).0, [210; 3], "level fill at {x},{y}");
            }
        }
        for y in 55..215 {
            for x in [90, 103] {
                assert_eq!(image.get_pixel(x, y), original.get_pixel(x, y));
            }
        }
        for x in 90..104 {
            assert_eq!(image.get_pixel(x, 55), original.get_pixel(x, 55));
            assert_eq!(image.get_pixel(x, 214), original.get_pixel(x, 214));
        }
    }
    #[test]
    fn narrow_level_chamber_is_detected_independently_of_large_tag_font_size() {
        let mut image = RgbImage::from_pixel(600, 400, Rgb([192; 3]));
        for y in 20..380 {
            for x in 50..250 {
                image.put_pixel(x, y, Rgb([210; 3]));
            }
        }
        for y in 50..350 {
            for x in 150..157 {
                image.put_pixel(
                    x,
                    y,
                    Rgb(if x == 150 || x == 156 || y == 50 || y == 349 {
                        [20; 3]
                    } else {
                        [128; 3]
                    }),
                );
            }
        }
        let mut page = Page::new(0, "narrow gauge".into(), Source::Image("unused".into()));
        page.regions.push(Region {
            kind: Kind::Tag,
            text: "VES-1001".into(),
            rect: BoxN {
                x: 260. / 600.,
                y: 180. / 400.,
                w: 130. / 600.,
                h: 42. / 400.,
            },
            uid: crate::model::new_region_id(),
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        });
        let original = image.clone();
        clean_vessel_level_gauges(&mut image, &page);
        assert_eq!(image.get_pixel(153, 180).0, [210; 3]);
        for y in 50..350 {
            for x in [150, 156] {
                assert_eq!(image.get_pixel(x, y), original.get_pixel(x, y));
            }
        }
    }
    #[test]
    fn equal_gauge_and_vessel_fills_still_allow_removing_the_pointer() {
        let mut img = RgbImage::from_pixel(360, 260, Rgb([192; 3]));
        for y in 30..230 {
            for x in 40..150 {
                img.put_pixel(x, y, Rgb([210; 3]));
            }
        }
        for y in 55..215 {
            for x in [90, 103] {
                img.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        for y in [55, 214] {
            for x in 90..=103 {
                img.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        // Tall, narrow pointer (the real raster ratio is about 0.77).
        for dy in 0i32..15 {
            let half = (7 - (dy - 7).abs()) * 5 / 7;
            for x in 80..=80 + half * 2 {
                img.put_pixel(x as u32, (160 + dy) as u32, Rgb([20; 3]));
            }
        }
        let mut page = Page::new(0, "gauge".into(), Source::Image("neutral.png".into()));
        page.regions.push(Region {
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "VES-1001".into(),
            kind: Kind::Tag,
            rect: BoxN {
                x: 155. / 360.,
                y: 120. / 260.,
                w: 65. / 360.,
                h: 14. / 260.,
            },
        });
        assert!(!wall_seeds(&img, &page).is_empty());
        clean_vessel_level_gauges(&mut img, &page);
        assert_eq!(img.get_pixel(84, 165).0, [210; 3]);
        assert_eq!(img.get_pixel(90, 120).0, [20; 3]);
        assert_eq!(img.get_pixel(103, 120).0, [20; 3]);
        assert_eq!(img.get_pixel(96, 55).0, [20; 3]);
    }
}
