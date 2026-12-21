//! Contrast normalization of closed, instrument-anchored numeric readouts.
//! A black pipe, caption or unbounded dark canvas is never a readout surface.
use super::*;

#[derive(Default)]
pub(crate) struct Plan {
    fields: Vec<(u32, u32, RgbImage)>,
}

fn unit_hint(text: &str) -> Option<String> {
    numeric::parse_numeric_reading(text)
        .and_then(|p| p.unit_suffix)
        .or_else(|| {
            text.char_indices().skip(1).find_map(|(i, _)| {
                let (number, unit) = text.split_at(i);
                (numeric::is_standalone_numeric(number) && numeric::is_known_unit(unit))
                    .then(|| unit.to_owned())
            })
        })
}

impl Plan {
    pub(super) fn from_detections(source: &RgbImage, detections: &[Detection]) -> Self {
        let mut page = Page::new(
            0,
            "readout contrast".into(),
            crate::model::Source::Image(PathBuf::new()),
        );
        page.regions = detections
            .iter()
            .map(|d| Region {
                uid: crate::model::new_region_id(),
                text: d.text.clone(),
                rect: d.rect,
                kind: classify(&d.text),
                confidence: Some(d.confidence),
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                independently_confirmed: false,
                removal_requested: false,
                review_choice: None,
            })
            .collect();
        Self::capture(source, &page)
    }

    pub(crate) fn capture(source: &RgbImage, page: &Page) -> Self {
        macro_rules! trace {
            ($($arg:tt)*) => { #[cfg(test)] if std::env::var_os("HMI_DEBUG_INVERSE_FIELDS").is_some() { eprintln!($($arg)*); } };
        }
        let (w, h) = source.dimensions();
        let canvas = processing::dominant(source);
        let mut result = Self::default();
        let mut bounds_seen = std::collections::HashSet::new();
        let mut pixels = 0usize;
        for reading in page
            .regions
            .iter()
            .filter(|r| {
                !r.manual
                    && r.confidence.unwrap_or(0.) >= 0.85
                    && matches!(r.kind, Kind::Value | Kind::Label)
                    && (unit_hint(&r.text).is_some()
                        || r.kind == Kind::Value && numeric::is_standalone_numeric(&r.text))
            })
            .take(256)
        {
            let Some(rect) = reading.rect.clipped_local(page.crop) else {
                continue;
            };
            let (a, b, c, d) = rect.to_pixel_rect(w, h);
            let glyph = d - b;
            if !(8..=128).contains(&glyph) {
                continue;
            }
            if !page.regions.iter().any(|tag| {
                tag.kind == Kind::Tag
                    && tag.confidence.unwrap_or(0.) >= 0.9
                    && is_measurement_tag(&tag.text)
                    && tag.rect.clipped_local(page.crop).is_some_and(|t| {
                        t.y < rect.y
                            && rect.y - t.y <= rect.h.max(t.h) * 5.
                            && (t.x + t.w * 0.5 - rect.x - rect.w * 0.5).abs() * w as f32
                                <= glyph as f32 * 6.
                    })
            }) {
                continue;
            }
            let frame = discrete_fields::bright_frame(source, rect)
                .map(|r| {
                    let (a, b, c, d) = r.to_pixel_rect(w, h);
                    (a as usize, b as usize, c as usize, d as usize)
                })
                .or_else(|| {
                    crate::experion_theme::control_frame(
                        source,
                        (a as usize, b as usize, c as usize, d as usize),
                        canvas,
                    )
                });
            let Some((left, top, right, bottom)) = frame else {
                trace!("INVERSE no frame {} {:?}", reading.text, rect);
                continue;
            };
            trace!(
                "INVERSE field {} {:?} frame {:?}",
                reading.text,
                rect,
                (left, top, right, bottom)
            );
            let (sw, sh) = (right - left, bottom - top);
            if sw < sh * 2 || sw > sh * 24 || sh > glyph as usize * 3 || sw * sh > 65_536 {
                continue;
            }
            let black = |x: usize, y: usize| {
                let p = source.get_pixel((left + x) as u32, (top + y) as u32).0;
                processing::px_sat(p) <= 24 && processing::luma(p) <= 60
            };
            let surface = |x: usize, y: usize| {
                black(x, y)
                    || processing::px_sat(source.get_pixel((left + x) as u32, (top + y) as u32).0)
                        > 24
            };
            let mut seen = vec![false; sw * sh];
            let mut flood = crate::cv::components::FloodFill::default();
            for y in 0..sh {
                for x in 0..sw {
                    if seen[y * sw + x] || !black(x, y) {
                        continue;
                    }
                    let cc =
                        flood.take((sw, sh), (x, y), &mut seen, 1, |xx, yy, _, _| black(xx, yy));
                    let (oa, ob, oc, od) = cc.bounds;
                    // A black unit glyph can touch the inverted number's
                    // background. Recover the dense surface core, rather
                    // than inverting that adjacent unit with the component.
                    // A component on the enclosing frame remains protected.
                    if oa == 0 || ob == 0 || oc + 1 == sw || od + 1 == sh {
                        continue;
                    }
                    let columns: Vec<_> = (oa..=oc)
                        .filter(|&x| {
                            (ob..=od).filter(|&y| surface(x, y)).count() * 5 >= (od - ob + 1) * 4
                        })
                        .collect();
                    let (Some(&a), Some(&c)) = (columns.first(), columns.last()) else {
                        continue;
                    };
                    let rows: Vec<_> = (ob..=od)
                        .filter(|&y| {
                            (a..=c).filter(|&x| surface(x, y)).count() * 5 >= (c - a + 1) * 4
                        })
                        .collect();
                    let (Some(&b), Some(&d)) = (rows.first(), rows.last()) else {
                        continue;
                    };
                    let (bw, bh) = (c - a + 1, d - b + 1);
                    let band = (bh / 8).clamp(1, 6);
                    if bh < 8
                        || bh > glyph as usize * 2
                        || bw < bh * 2
                        || bw > bh * 20
                        || cc.points.len() * 100 < bw * bh * 60
                        || ![b, d].into_iter().all(|yy| {
                            (a..=c)
                                .filter(|&xx| {
                                    (0..band).any(|k| {
                                        surface(
                                            xx,
                                            if yy == b {
                                                (b + k).min(d)
                                            } else {
                                                d.saturating_sub(k).max(b)
                                            },
                                        )
                                    })
                                })
                                .count()
                                * 10
                                >= bw * 9
                        })
                        || ![a, c].into_iter().all(|xx| {
                            (b..=d)
                                .filter(|&yy| {
                                    (0..band).any(|k| {
                                        surface(
                                            if xx == a {
                                                (a + k).min(c)
                                            } else {
                                                c.saturating_sub(k).max(a)
                                            },
                                            yy,
                                        )
                                    })
                                })
                                .count()
                                * 10
                                >= bh * 9
                        })
                    {
                        continue;
                    }
                    let core = (a - oa, b - ob, c - oa, d - ob);
                    let (bw, bh) = (c - oa + 1, od - ob + 1);
                    let (gx, gy) = ((left + oa) as u32, (top + ob) as u32);
                    let bounds = BoxN {
                        x: gx as f32 / w as f32,
                        y: gy as f32 / h as f32,
                        w: bw as f32 / w as f32,
                        h: bh as f32 / h as f32,
                    };
                    if bounds.iou(rect) == 0. || !bounds_seen.insert((gx, gy, bw, bh)) {
                        continue;
                    }
                    if page.regions.iter().any(|r| {
                        (r.kind == Kind::Protect
                            || r.manual
                            || r.review_choice == Some(crate::model::ReviewChoice::Keep)
                                && r.kind != Kind::Unit)
                            && r.rect
                                .clipped_local(page.crop)
                                .is_some_and(|r| r.iou(bounds) > 0.)
                    }) {
                        continue;
                    }
                    let patch =
                        image::imageops::crop_imm(source, gx, gy, bw as u32, bh as u32).to_image();
                    let bright = patch
                        .pixels()
                        .filter(|p| processing::px_sat(p.0) <= 24 && processing::luma(p.0) >= 180)
                        .count();
                    if bright < 8 || bright * 2 > bw * bh || pixels + bw * bh > 262_144 {
                        continue;
                    }
                    // Color encloses real alert glyphs. Preserve their complete
                    // source footprints for the independent alert classifiers.
                    let mut color_seen = vec![false; bw * bh];
                    let mut colored = Vec::new();
                    for yy in 0..bh {
                        for xx in 0..bw {
                            if color_seen[yy * bw + xx]
                                || processing::px_sat(patch.get_pixel(xx as u32, yy as u32).0) <= 24
                            {
                                continue;
                            }
                            let cc = flood.take(
                                (bw, bh),
                                (xx, yy),
                                &mut color_seen,
                                1,
                                |xx, yy, _, _| {
                                    processing::px_sat(patch.get_pixel(xx as u32, yy as u32).0) > 24
                                },
                            );
                            if cc.points.len() >= 3 {
                                let (a, b, c, d) = cc.bounds;
                                colored.push((
                                    a.saturating_sub(1),
                                    b.saturating_sub(1),
                                    (c + 2).min(bw),
                                    (d + 2).min(bh),
                                ));
                            }
                        }
                    }
                    let normalized = RgbImage::from_fn(bw as u32, bh as u32, |x, y| {
                        let p = patch.get_pixel(x, y).0;
                        if colored.iter().any(|&(a, b, c, d)| {
                            x as usize >= a
                                && (x as usize) < c
                                && y as usize >= b
                                && (y as usize) < d
                        }) {
                            image::Rgb(p)
                        } else if (x as usize) < core.0
                            || (y as usize) < core.1
                            || (y as usize) > core.3
                        {
                            if processing::px_sat(p) <= 24 && processing::luma(p) <= 60 {
                                image::Rgb([221; 3])
                            } else {
                                image::Rgb(p)
                            }
                        } else {
                            image::Rgb(
                                [((255. - f32::from(processing::luma(p))) / 255. * 221.).round()
                                    as u8; 3],
                            )
                        }
                    });
                    result.fields.push((gx, gy, normalized));
                    trace!("INVERSE accepted {} {:?}", reading.text, (gx, gy, bw, bh));
                    pixels += bw * bh;
                }
            }
        }
        result
    }

    pub(crate) fn apply(&self, image: &mut RgbImage) {
        for (x, y, patch) in &self.fields {
            image::imageops::replace(image, patch, i64::from(*x), i64::from(*y));
        }
    }

    pub(crate) fn protect(&self, mask: &mut image::GrayImage) {
        for (x, y, patch) in &self.fields {
            for yy in *y..*y + patch.height() {
                for xx in *x..*x + patch.width() {
                    mask.put_pixel(xx, yy, image::Luma([255]));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inverted_numeric_prefix_keeps_unit_frame_and_pipe_and_can_be_cleared() {
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let mut source = RgbImage::from_pixel(600, 260, image::Rgb([192; 3]));
        for y in 110..161 {
            for x in 80..460 {
                source.put_pixel(
                    x,
                    y,
                    image::Rgb(
                        [if x == 80 || x == 459 || y == 110 || y == 160 {
                            128
                        } else {
                            221
                        }; 3],
                    ),
                );
            }
        }
        for y in 113..158 {
            for x in 83..300 {
                source.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
        imageproc::drawing::draw_text_mut(
            &mut source,
            image::Rgb([235; 3]),
            105,
            118,
            30.,
            &font,
            "6553.50",
        );
        imageproc::drawing::draw_text_mut(
            &mut source,
            image::Rgb([0; 3]),
            310,
            118,
            30.,
            &font,
            "barg",
        );
        for y in 200..230 {
            source.put_pixel(250, y, image::Rgb([30; 3]));
        }
        let rect = |x: f32, y: f32, w: f32, h: f32| BoxN {
            x: x / 600.,
            y: y / 260.,
            w: w / 600.,
            h: h / 260.,
        };
        let region = |kind, text: &str, bounds| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: bounds,
            manual: false,
            remove: kind == Kind::Value,
            numeric_only: kind == Kind::Value,
            number_bbox: (kind == Kind::Value).then(|| rect(100., 114., 195., 42.)),
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: kind == Kind::Value,
            review_choice: None,
        };
        let mut page = Page::new(
            0,
            "inverse field".into(),
            crate::model::Source::Image(PathBuf::new()),
        );
        page.regions = vec![
            region(Kind::Tag, "PI-1001-01", rect(240., 70., 110., 25.)),
            region(Kind::Value, "6553.50 barg", rect(100., 114., 290., 42.)),
            region(Kind::Unit, "barg", rect(308., 114., 80., 42.)),
        ];
        let plan = Plan::capture(&source, &page);
        assert_eq!(plan.fields.len(), 1);
        let mut normalized = source.clone();
        plan.apply(&mut normalized);
        assert_eq!(normalized.get_pixel(90, 120).0, [221; 3]);
        for y in 0..260 {
            for x in 0..600 {
                if !(83..300).contains(&x) || !(113..158).contains(&y) {
                    assert_eq!(normalized.get_pixel(x, y), source.get_pixel(x, y));
                }
            }
        }
        let glyphs: Vec<_> = (120..150)
            .flat_map(|y| (105..285).map(move |x| (x, y)))
            .filter(|&(x, y)| source.get_pixel(x, y)[0] >= 220)
            .collect();
        assert!(glyphs.len() > 100);
        assert!(glyphs
            .iter()
            .all(|&(x, y)| normalized.get_pixel(x, y)[0] < 32));
        let frame = processing::render_final(
            &DynamicImage::ImageRgb8(source.clone()),
            &page,
            &crate::model::Settings {
                trim_system_chrome: false,
                deskew: false,
                ..Default::default()
            },
        );
        assert!(frame.qa.passed, "{:?}", frame.qa.reasons);
        for (x, y) in glyphs {
            let (a, b) = frame.geometry.map_point((x as f32 / 600., y as f32 / 260.));
            assert!(
                frame.image.get_pixel(
                    (a * frame.image.width() as f32) as u32,
                    (b * frame.image.height() as f32) as u32
                )[0] >= 180
            );
        }
        let mut connected = source.clone();
        for y in 113..158 {
            for x in 300..458 {
                connected.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        imageproc::drawing::draw_text_mut(
            &mut connected,
            image::Rgb([0; 3]),
            299,
            118,
            30.,
            &font,
            "V",
        );
        let mut electric = page.clone();
        electric.regions[0].text = "EI-1001-01".into();
        electric.regions[1].text = "6553.50 V".into();
        electric.regions[2].text = "V".into();
        electric.regions[2].rect = rect(300., 114., 80., 42.);
        let mut fixed = connected.clone();
        let connected_plan = Plan::capture(&connected, &electric);
        assert_eq!(
            connected_plan.fields.len(),
            1,
            "The touching unit is not part of the inverse background"
        );
        connected_plan.apply(&mut fixed);
        assert_eq!(fixed.get_pixel(90, 120).0, [221; 3]);
        for y in 110..161 {
            for x in 300..460 {
                assert_eq!(
                    fixed.get_pixel(x, y),
                    connected.get_pixel(x, y),
                    "Unit or frame at {x},{y}"
                );
            }
        }
        let mut alert = source.clone();
        for y in 120..151 {
            for x in 83..102 {
                alert.put_pixel(x, y, image::Rgb([255, 0, 0]));
            }
        }
        for y in 126..142 {
            alert.put_pixel(92, y, image::Rgb([0; 3]));
        }
        let mut retained = alert.clone();
        let alerts = Plan::capture(&alert, &page);
        assert_eq!(alerts.fields.len(), 1);
        alerts.apply(&mut retained);
        for y in 120..151 {
            for x in 83..102 {
                assert_eq!(retained.get_pixel(x, y), alert.get_pixel(x, y));
            }
        }
        let mut joined_frame = source.clone();
        for y in 110..161 {
            for x in [80, 459] {
                joined_frame.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
        for x in 80..460 {
            for y in [110, 160] {
                joined_frame.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
        for x in 80..85 {
            joined_frame.put_pixel(x, 120, image::Rgb([0; 3]));
        }
        assert!(
            Plan::capture(&joined_frame, &page).fields.is_empty(),
            "A connected structural frame must not be inverted"
        );
        let mut missing = page.clone();
        missing.regions.retain(|r| r.kind != Kind::Tag);
        assert!(Plan::capture(&source, &missing).fields.is_empty());
        let mut guard = page.regions[1].clone();
        guard.kind = Kind::Protect;
        guard.manual = true;
        page.regions.push(guard);
        assert!(Plan::capture(&source, &page).fields.is_empty());
    }
}
