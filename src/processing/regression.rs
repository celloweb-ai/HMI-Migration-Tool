use super::*;
use ab_glyph::FontRef;
use imageproc::drawing::{draw_text_mut, text_size};

fn font() -> FontRef<'static> {
    FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf")).unwrap()
}

/// Each native Station strip is named <key>_<first banner row>_<heading offset>.png.
/// Only inspect pixels in memory. Report skipped strips separately from clean ones.
#[test]
#[ignore = "Requires local Station strips under HMI_TEST_TITLE_ROOT"]
fn native_station_title_edges() {
    let root = std::env::var_os("HMI_TEST_TITLE_ROOT").expect("Set HMI_TEST_TITLE_ROOT");
    let mut paths = std::fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.extension().is_some_and(|s| s == "png"))
        .collect::<Vec<_>>();
    paths.sort();
    assert!(!paths.is_empty());
    let mut skipped = Vec::new();
    let mut located = Vec::new();
    let mut residual = Vec::new();
    let mut changed = 0;
    let mut pixels = 0usize;
    for path in &paths {
        let stem = path.file_stem().unwrap().to_str().unwrap();
        let mut parts = stem.rsplitn(3, '_');
        let heading = parts.next().unwrap().parse::<i32>().unwrap();
        let top = parts.next().unwrap().parse::<i32>().unwrap();
        let key = parts.next().unwrap();
        let img = image::open(path).unwrap().to_rgb8();
        let (w, h) = img.dimensions();
        let (top, heading) = if top < 0 || heading < 5 {
            // A dense row of tabs can fool the strip index. Locate its
            // trailing edge without consulting the function under test.
            let found = (1..h.saturating_sub(6)).find_map(|y| {
                if !(w * 3 / 4..w * 19 / 20).all(|x| {
                    img.get_pixel(x, y - 1).0 == [192; 3] && img.get_pixel(x, y).0 == [221; 3]
                }) {
                    return None;
                }
                let first = (y..(y + 30).min(h)).find(|&j| {
                    (w / 20..w * 3 / 4)
                        .filter(|&x| img.get_pixel(x, j).0.iter().all(|&c| c < 120))
                        .count()
                        > w as usize / 50
                })?;
                (first >= y + 5).then_some((y, first - y))
            });
            let Some(pair) = found else {
                skipped.push(stem);
                continue;
            };
            located.push((key, pair));
            pair
        } else {
            (top as u32, heading as u32)
        };
        assert!(top + heading < h, "{key}");
        let before = imageops::crop_imm(&img, 0, top, w, h - top).to_image();
        let mut after = before.clone();
        let adjusted = title::align_tab_edge(&mut after, heading);
        let mut count = 0;
        let backed = |x, y| {
            (y + 1..heading - 2).any(|j| (j..j + 3).all(|i| before.get_pixel(x, i).0 == [221; 3]))
        };
        for (x, y, p) in after.enumerate_pixels() {
            let old = before.get_pixel(x, y);
            if old != p {
                assert!(y + 3 < heading && y < 20, "{key} at ({x},{y})");
                assert!(
                    matches!(
                        old.0,
                        [192, 192, 192] | [255, 198, 39] | [0, 191, 191] | [238, 49, 36]
                    ),
                    "{key}"
                );
                assert_eq!(p.0, [221; 3], "{key}");
                assert!(backed(x, y), "{key} at {x}");
                count += 1;
            }
        }
        assert_eq!(adjusted, count > 0, "{key}");
        assert!(!title::align_tab_edge(&mut after, heading), "{key}");
        if adjusted {
            changed += 1;
            pixels += count;
        }
        // Exclude only margins that continue unchanged behind the heading.
        let retained = (0..w)
            .filter(|&x| {
                let c = after.get_pixel(x, 0).0;
                (c == [192; 3] || c[0].abs_diff(c[1]) > 48) && backed(x, 0)
            })
            .count();
        if retained > 0 {
            residual.push((key, retained));
        }
    }
    eprintln!("{} strips, {changed} aligned, {pixels} pixels, relocated {located:?}, skipped {skipped:?}, remaining {residual:?}",paths.len());
    assert!(changed > 0);
    assert!(skipped.is_empty());
    assert!(residual.is_empty());
}

#[test]
fn legacy_mos_and_alarm_removals_keep_their_source_identifiers() {
    let mut image = RgbImage::from_pixel(800, 240, Rgb([221; 3]));
    let mut page = Page::new(
        0,
        "optional indicators".into(),
        crate::model::Source::Image("unused.png".into()),
    );
    for (i, text) in ["MOS", "L", "LL", "H", "HH"].iter().enumerate() {
        let x = 40 + i as u32 * 150;
        let (tw, th) = text_size(32., &font(), text);
        draw_text_mut(&mut image, Rgb([50; 3]), x as i32, 90, 32., &font(), text);
        page.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: if i == 0 { Kind::Status } else { Kind::Alarm },
            text: (*text).into(),
            rect: BoxN {
                x: x as f32 / 800.,
                y: 90. / 240.,
                w: tw as f32 / 800.,
                h: th as f32 / 240.,
            },
            manual: false,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        });
    }
    let settings = Settings {
        deskew: false,
        trim_system_chrome: false,
        remove_colored_borders: false,
        clean_experion_controls: false,
        remove_dynamic_status: false,
        denoise: false,
        sharpness: false,
        ..Settings::default()
    };
    let source = DynamicImage::ImageRgb8(image.clone());
    if let Some(dir) = std::env::var_os("HMI_TEST_FIDELITY_DIR") {
        image
            .save(std::path::Path::new(&dir).join("optional-source.png"))
            .unwrap();
    }
    for selected in 0..5 {
        for (i, r) in page.regions.iter_mut().enumerate() {
            r.choose(if i == selected {
                crate::model::ReviewChoice::Remove
            } else {
                crate::model::ReviewChoice::Keep
            });
        }
        let out = clean(&source, &page, &settings);
        if let Some(dir) = std::env::var_os("HMI_TEST_FIDELITY_DIR") {
            out.save(std::path::Path::new(&dir).join(format!("optional-{selected}.png")))
                .unwrap();
        }
        for (i, r) in page.regions.iter().enumerate() {
            let (x0, y0, x1, y1) = r.rect.to_pixel_rect(800, 240);
            for y in y0..y1 {
                for x in x0..x1 {
                    assert_eq!(
                        out.get_pixel(x, y),
                        image.get_pixel(x, y),
                        "Kept region {i} changed at {x},{y}"
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "Requires an explicitly supplied private session and pixel expectations"]
fn local_native_cleanup_regression() {
    #[derive(serde::Deserialize)]
    struct ExpectedPixel {
        stage: String,
        x: u32,
        y: u32,
        rgb: [u8; 3],
    }
    let root = std::path::PathBuf::from(std::env::var_os("HMI_TEST_NATIVE_REVIEW").unwrap());
    let session: crate::session::Session =
        serde_json::from_slice(&std::fs::read(root.join("review-session.pivision")).unwrap())
            .unwrap();
    let expected: Vec<ExpectedPixel> =
        serde_json::from_slice(&std::fs::read(root.join("expected-pixels.json")).unwrap()).unwrap();
    assert!(!expected.is_empty());
    let page = &session.pages[0];
    let original = crate::ingest::load_native(&page.source).unwrap();
    let out = root.join("replay");
    std::fs::create_dir_all(&out).unwrap();
    let (prepared, _, _) = prepare_canvas(&original, page, &session.settings);
    prepared.save(out.join("prepared.png")).unwrap();
    let mut checked = 0;
    let mut failures = Vec::new();
    clean_with_trace(&original, page, &session.settings, |stage, image| {
        if expected.iter().any(|p| p.stage == stage) {
            image.save(out.join(format!("stage-{stage}.png"))).unwrap();
        }
        for pixel in expected.iter().filter(|p| p.stage == stage) {
            checked += 1;
            let actual = image.get_pixel(pixel.x, pixel.y).0;
            if actual != pixel.rgb {
                failures.push(format!(
                    "{stage} ({},{}): {actual:?} != {:?}",
                    pixel.x, pixel.y, pixel.rgb
                ));
            }
        }
    });
    assert_eq!(checked, expected.len(), "Unknown expected stage");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn valve_position_status_obeys_both_cleanup_switches_and_manual_keep() {
    let page = Page::new(
        0,
        "valve".into(),
        crate::model::Source::Image("unused.png".into()),
    );
    let mut region = crate::model::Region {
        text: "0%".into(),
        kind: Kind::Status,
        rect: BoxN::default(),
        manual: false,
        remove: true,
        numeric_only: false,
        number_bbox: None,
        confidence: Some(0.99),
        independently_confirmed: true,
        uid: crate::model::new_region_id(),
        removal_requested: false,
        review_choice: None,
    };
    let mut settings = Settings::default();
    assert!(region_is_removable(&region, &page, &settings));
    settings.remove_values = false;
    assert!(!region_is_removable(&region, &page, &settings));
    assert!(region_is_hard_protected(&region, &settings));
    settings.remove_values = true;
    settings.remove_dynamic_status = false;
    assert!(!region_is_removable(&region, &page, &settings));
    settings.remove_dynamic_status = true;
    region.manual = true;
    region.remove = false;
    assert!(!region_is_removable(&region, &page, &settings));
}

#[test]
fn transparent_pixels_are_composited_before_original_preset_rendering() {
    let mut rgba = image::RgbaImage::from_pixel(2, 1, image::Rgba([200, 0, 0, 0]));
    rgba.put_pixel(1, 0, image::Rgba([200, 0, 0, 128]));
    let page = Page::new(
        0,
        "transparent".into(),
        crate::model::Source::Image("unused.png".into()),
    );
    let mut settings = Settings::default();
    settings.apply_preset_original();
    let out = clean(&DynamicImage::ImageRgba8(rgba), &page, &settings);
    assert_eq!(out.get_pixel(0, 0).0, [255; 3]);
    assert_eq!(out.get_pixel(1, 0).0, [227, 127, 127]);
}

#[test]
fn real_glyph_baselines_beside_units_do_not_become_protected_pipes() {
    for size in [18., 36.] {
        let mut source = RgbImage::from_pixel(640, 180, Rgb([221; 3]));
        let (number_width, glyph_height) = text_size(size, &font(), "28");
        let (unit_width, _) = text_size(size, &font(), "DegC");
        draw_text_mut(&mut source, Rgb([20; 3]), 100, 60, size, &font(), "28DegC");
        for x in 30..610 {
            source.put_pixel(x, 130, Rgb([40; 3]));
        }
        let bounds = BoxN {
            x: 100. / 640.,
            y: 60. / 180.,
            w: number_width as f32 / 640.,
            h: glyph_height as f32 / 180.,
        };
        let mut page = Page::new(
            0,
            "Synthetic glyphs".into(),
            crate::model::Source::Image("glyphs.png".into()),
        );
        let value = crate::model::Region {
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: Some(bounds),
            confidence: Some(0.99),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "28".into(),
            kind: Kind::Value,
            rect: bounds,
        };
        let unit = crate::model::Region {
            text: "DegC".into(),
            kind: Kind::Unit,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            rect: BoxN {
                x: (100 + number_width) as f32 / 640.,
                w: unit_width as f32 / 640.,
                ..bounds
            },
            ..value.clone()
        };
        page.regions = vec![value, unit];
        let mut settings = Settings::default();
        settings.apply_preset_original();
        settings.remove_values = true;
        let output = clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings);
        let mut original_ink = 0;
        for y in 60..60 + glyph_height {
            for x in 100..100 + number_width {
                original_ink += usize::from(luma(source.get_pixel(x, y).0) < 100);
                assert!(
                    luma(output.get_pixel(x, y).0) >= 210,
                    "residual glyph at size {size}: {x},{y}"
                );
            }
            for x in 100 + number_width..100 + number_width + unit_width {
                assert_eq!(
                    output.get_pixel(x, y),
                    source.get_pixel(x, y),
                    "unit changed"
                );
            }
        }
        assert!(original_ink > 30);
        for x in 30..610 {
            assert_eq!(output.get_pixel(x, 130), source.get_pixel(x, 130));
        }
        settings.remove_units = true;
        let output = clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings);
        for y in 60..60 + glyph_height {
            for x in 100..100 + number_width + unit_width {
                assert!(
                    luma(output.get_pixel(x, y).0) >= 210,
                    "residual value/unit at {size}: {x},{y}"
                );
            }
        }
    }
}

#[test]
fn a_long_heading_is_kept_without_any_ocr_region() {
    let mut source = RgbImage::from_pixel(1600, 900, Rgb([192; 3]));
    for y in 35..90 {
        for x in 0..1600 {
            source.put_pixel(x, y, Rgb([217; 3]));
        }
    }
    draw_text_mut(
        &mut source,
        Rgb([20; 3]),
        230,
        40,
        34.,
        &font(),
        "VISÃO GERAL : SEPARAÇÃO DE GÁS E CONTROLE DE NÍVEL",
    );
    let page = Page::new(
        0,
        "Synthetic heading".into(),
        crate::model::Source::Image("heading.png".into()),
    );
    let (bounds, title_height) = station_bounds_with_title(&source, &page);
    assert!(
        bounds.1 > 0 && bounds.1 <= 45,
        "heading trimmed: {bounds:?}"
    );
    assert!(title_height >= 30);
}

#[test]
fn raster_header_candidate_cannot_clip_a_complete_left_aligned_semantic_title() {
    let mut source = RgbImage::from_pixel(1000, 400, Rgb([192; 3]));
    for y in 0..40 {
        for x in 0..1000 {
            source.put_pixel(x, y, Rgb([221; 3]));
        }
    }
    draw_text_mut(
        &mut source,
        Rgb([20; 3]),
        15,
        5,
        24.,
        &font(),
        "UNIDADE DEMO / SEPARACAO",
    );
    draw_text_mut(&mut source, Rgb([20; 3]), 780, 5, 20., &font(), "TELA DEMO");
    let mut page = Page::new(
        0,
        "title".into(),
        crate::model::Source::Image("unused".into()),
    );
    let rect = BoxN {
        x: 0.015,
        y: 0.0125,
        w: 0.36,
        h: 0.07,
    };
    page.regions.push(crate::model::Region {
        text: "UNIDADE DEMO / SEPARACAO".into(),
        kind: Kind::Label,
        rect,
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
    let heading = title::heading_box(&source, &page, 40).unwrap();
    assert!(heading.x <= rect.x && heading.x + heading.w >= rect.x + rect.w);
    let before = source.clone();
    crate::experion_theme::clean_title_toolbar(&mut source, &page, 40, Some(heading));
    assert_eq!(
        source, before,
        "There is no proven station control in this heading"
    );
}

#[test]
fn safety_identifiers_and_manual_keep_survive_every_final_pass_and_dark_background() {
    let mut source = RgbImage::from_pixel(720, 300, Rgb([192; 3]));
    let mut page = Page::new(
        0,
        "Protected final pixels".into(),
        crate::model::Source::Image("unused.png".into()),
    );
    for (i, text) in ["PSD", "HIPPS", "ESD", "HH", "LL"].iter().enumerate() {
        let x = 20 + i as u32 * 130;
        let fill = if i < 3 { [210, 35, 35] } else { [221; 3] };
        for y in 80..115 {
            for xx in x..x + 100 {
                source.put_pixel(xx, y, Rgb(fill));
            }
        }
        draw_text_mut(
            &mut source,
            Rgb(if i < 3 { [255; 3] } else { [20; 3] }),
            x as i32 + 8,
            82,
            24.,
            &font(),
            text,
        );
        page.regions.push(crate::model::Region {
            text: text.to_string(),
            kind: if i < 3 { Kind::Interlock } else { Kind::Alarm },
            rect: BoxN {
                x: x as f32 / 720.,
                y: 80. / 300.,
                w: 100. / 720.,
                h: 35. / 300.,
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
    }
    let keep = BoxN {
        x: 0.1,
        y: 0.55,
        w: 0.15,
        h: 0.2,
    };
    let (x0, y0, x1, y1) = keep.to_pixel_rect(720, 300);
    for y in y0..y1 {
        for x in x0..x1 {
            source.put_pixel(x, y, Rgb([30, 170, 50]));
        }
    }
    page.regions.push(crate::model::Region {
        text: "Protected green symbol".into(),
        kind: Kind::Protect,
        rect: keep,
        manual: true,
        remove: false,
        numeric_only: false,
        number_bbox: None,
        confidence: None,
        independently_confirmed: false,
        uid: crate::model::new_region_id(),
        removal_requested: false,
        review_choice: None,
    });
    for x in 20..700 {
        source.put_pixel(x, 250, Rgb([82; 3]));
    }
    let original = DynamicImage::ImageRgb8(source);
    let control = Settings {
        trim_system_chrome: false,
        deskew: false,
        remove_dynamic_status: false,
        remove_values: false,
        ..Settings::default()
    };
    let evidence = std::env::var_os("HMI_TEST_FIDELITY_DIR").map(std::path::PathBuf::from);
    if let Some(dir) = &evidence {
        std::fs::create_dir_all(dir).unwrap();
        original.save(dir.join("source-identifiers.png")).unwrap();
    }
    let unchanged = render_final(&original, &page, &control);
    for background in [[30; 3], [195, 204, 211]] {
        for monochrome in [false, true] {
            let combined = background == [195, 204, 211] && monochrome;
            let settings = Settings {
                background: Some(background),
                experion_monochrome: monochrome,
                contrast: true,
                denoise: combined,
                denoise_strength: 15,
                dark_boost: if combined { 35 } else { 0 },
                sharpness: combined,
                detail: 40,
                background_snap: combined,
                ..control.clone()
            };
            let frame = render_final(&original, &page, &settings);
            if let Some(dir) = &evidence {
                frame
                    .image
                    .save(dir.join(format!(
                        "identifiers-{}-mono-{monochrome}.png",
                        background[0]
                    )))
                    .unwrap();
            }
            assert_eq!(
                frame.qa.red_pixels, 0,
                "Protected plate fringes must not be reported as residual alarms"
            );
            if background == [30; 3] && !monochrome {
                let mapped = frame
                    .geometry
                    .map_rect(BoxN {
                        x: 0.5,
                        y: 250.5 / 300.,
                        w: 0.001,
                        h: 0.001,
                    })
                    .unwrap();
                let x = (mapped.x * frame.image.width() as f32) as u32;
                let y = (mapped.y * frame.image.height() as f32) as u32;
                assert!(
                    luma(frame.image.get_pixel(x, y).0) > 120,
                    "An unprotected neutral stroke remains legible on the dark canvas"
                );
            }
            for region in page.regions.iter().filter(|r| r.kind != Kind::Alarm) {
                let area = frame.geometry.map_rect(region.rect).unwrap();
                let (x0, y0, x1, y1) =
                    area.to_pixel_rect(frame.image.width(), frame.image.height());
                // Interior avoids the resampler footprint outside the protected surface.
                for y in y0 + 3..y1 - 3 {
                    for x in x0 + 3..x1 - 3 {
                        assert_eq!(
                            frame.image.get_pixel(x, y),
                            unchanged.image.get_pixel(x, y),
                            "{} changed after final passes at {x},{y}; background={background:?}, mono={monochrome}",
                            region.text
                        );
                    }
                }
            }
            assert!(frame.qa.protected_pixels_checked > 0);
            assert_eq!(
                frame.qa.remaining_dynamic_regions, 0,
                "Confirmed HH and LL follow automatic cleanup"
            );
            assert_eq!(frame.qa.damaged_protected_pixels, 0);
            assert_eq!(
                frame.image.get_pixel(0, 0).0,
                [luma(background); 3],
                "Letterbox tone"
            );
            let canvas = frame
                .geometry
                .map_rect(BoxN {
                    x: 0.95,
                    y: 0.7,
                    w: 0.001,
                    h: 0.001,
                })
                .unwrap();
            let x = (canvas.x * frame.image.width() as f32) as u32;
            let y = (canvas.y * frame.image.height() as f32) as u32;
            assert_eq!(
                frame.image.get_pixel(x, y).0,
                [luma(background); 3],
                "Interior and margins disagree"
            );
        }
    }
}

#[test]
fn per_region_unit_removal_overrides_legacy_global_policy_and_manual_keep_wins() {
    let mut page = Page::new(
        0,
        "Units".into(),
        crate::model::Source::Image("unused".into()),
    );
    let unit = crate::model::Region {
        text: "bar".into(),
        rect: BoxN {
            x: 0.2,
            y: 0.2,
            w: 0.2,
            h: 0.1,
        },
        kind: Kind::Unit,
        manual: true,
        remove: true,
        numeric_only: false,
        number_bbox: None,
        confidence: None,
        independently_confirmed: false,
        uid: crate::model::new_region_id(),
        removal_requested: false,
        review_choice: None,
    };
    page.regions.push(unit.clone());
    let mut settings = Settings::default();
    assert!(region_is_removable(&unit, &page, &settings));
    page.regions[0].remove = false;
    settings.remove_units = true;
    assert!(!region_is_removable(&page.regions[0], &page, &settings));
}

#[test]
fn a_wide_number_unit_space_never_discards_the_number_or_splits_the_unit() {
    for (number, unit) in [("1", "m3/hr"), ("100.0", "bar"), ("-0.00", "MMSCFD")] {
        let mut rgb = RgbImage::from_pixel(800, 120, Rgb([221; 3]));
        let (nw, nh) = text_size(38., &font(), number);
        let (uw, uh) = text_size(38., &font(), unit);
        draw_text_mut(&mut rgb, Rgb([20; 3]), 50, 35, 38., &font(), number);
        let ux = 50 + nw + 30;
        draw_text_mut(&mut rgb, Rgb([20; 3]), ux as i32, 35, 38., &font(), unit);
        let parent = BoxN {
            x: 48. / 800.,
            y: 33. / 120.,
            w: (nw + uw + 34) as f32 / 800.,
            h: (nh.max(uh) + 4) as f32 / 120.,
        };
        let (numeric, engineering) = split_number_unit_by_ink_projection(
            &rgb,
            parent,
            number.chars().count(),
            unit.chars().count(),
        )
        .unwrap();
        let (x0, _, x1, _) = numeric.to_pixel_rect(800, 120);
        let (ux0, _, _, _) = engineering.to_pixel_rect(800, 120);
        assert!(
            x0 < 50 + nw / 2 && x1 <= ux,
            "numeric {number}: {numeric:?}"
        );
        assert!(
            ux0 <= ux + 5,
            "unit {unit} lost its leading glyph: {engineering:?}"
        );
    }
}

#[test]
fn product_output_converts_static_color_and_legacy_saturated_background_to_gray() {
    let mut source = RgbImage::from_pixel(300, 120, Rgb([192; 3]));
    for y in 40..65 {
        for x in 60..120 {
            source.put_pixel(x, y, Rgb([20, 175, 45]));
        }
    }
    let mut page = Page::new(
        0,
        "Static color".into(),
        crate::model::Source::Image("unused".into()),
    );
    page.regions.push(crate::model::Region {
        text: "PT-100".into(),
        kind: Kind::Tag,
        rect: BoxN {
            x: 0.2,
            y: 40. / 120.,
            w: 0.2,
            h: 25. / 120.,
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
    let original = DynamicImage::ImageRgb8(source);
    let settings = Settings {
        background: Some([180, 30, 30]),
        experion_monochrome: true,
        trim_system_chrome: false,
        deskew: false,
        ..Settings::default()
    };
    let frame = render_final(&original, &page, &settings);
    if let Some(dir) = std::env::var_os("HMI_TEST_FIDELITY_DIR") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        frame
            .image
            .save(dir.join("intentional-colored-canvas.png"))
            .unwrap();
    }
    let rect = frame.geometry.map_rect(page.regions[0].rect).unwrap();
    let x = ((rect.x + rect.w / 2.) * frame.image.width() as f32) as u32;
    let y = ((rect.y + rect.h / 2.) * frame.image.height() as f32) as u32;
    assert_eq!(frame.image.get_pixel(x, y).0, [luma([20, 175, 45]); 3]);
    assert_eq!(frame.image.get_pixel(0, 0).0, [luma([180, 30, 30]); 3]);
    assert!(frame.image.pixels().all(|p| p[0] == p[1] && p[1] == p[2]));
    assert_eq!(
        frame.qa.red_pixels + frame.qa.yellow_pixels + frame.qa.cyan_pixels,
        0,
        "Palette QA must inspect the actual grayscale product pixels"
    );
    assert!(
        frame.qa.passed,
        "Intentional protected colors/canvas: {:?}",
        frame.qa.reasons
    );
}

#[test]
fn blank_station_rows_above_title_are_reclaimed_by_shared_geometry_with_protection_priority() {
    let mut image = RgbImage::from_pixel(600, 1000, Rgb([192; 3]));
    for y in 0..80 {
        for x in 0..600 {
            image.put_pixel(x, y, Rgb([40; 3]));
        }
    }
    for y in 80..150 {
        for x in 0..600 {
            image.put_pixel(x, y, Rgb([221; 3]));
        }
    }
    draw_text_mut(
        &mut image,
        Rgb([20; 3]),
        120,
        110,
        28.,
        &font(),
        "OVERVIEW TEST DISPLAY",
    );
    for y in 300..500 {
        for x in 200..400 {
            image.put_pixel(x, y, Rgb([20; 3]));
        }
    }
    let mut page = Page::new(
        0,
        "blank header".into(),
        crate::model::Source::Image("unused".into()),
    );
    page.regions.push(crate::model::Region {
        uid: crate::model::new_region_id(),
        removal_requested: false,
        review_choice: None,
        manual: false,
        remove: false,
        numeric_only: false,
        number_bbox: None,
        confidence: Some(1.),
        independently_confirmed: true,
        text: "OVERVIEW TEST DISPLAY".into(),
        rect: BoxN {
            x: 0.2,
            y: 0.11,
            w: 0.65,
            h: 0.034,
        },
        kind: Kind::Label,
    });
    let (before, _) = station_bounds_with_title(&image, &page);
    let settings = Settings {
        deskew: false,
        ..Settings::default()
    };
    let original = DynamicImage::ImageRgb8(image);
    let (canvas, geometry, _) = prepare_canvas(&original, &page, &settings);
    assert!(
        geometry.crop.1 > before.1,
        "Blank leading rows should be removed"
    );
    assert!(geometry.crop.1 <= 110, "Title must remain inside the crop");
    assert_eq!(canvas.height(), geometry.crop.3);
    let old = ImageGeometry::new((600, 1000), before, 0., settings.size());
    assert!(
        geometry.fitted.2 > old.fitted.2,
        "A height-limited synoptic can use a larger proportional fit"
    );
    let region = BoxN {
        x: 0.4,
        y: 0.35,
        w: 0.02,
        h: 0.02,
    };
    let mapped = geometry.map_rect(region).unwrap();
    let restored = geometry.unmap_rect(mapped).unwrap();
    assert!((restored.y - region.y).abs() < 1e-5);
    let mut guard = page.regions[0].clone();
    guard.kind = Kind::Protect;
    guard.manual = true;
    guard.rect = BoxN {
        x: 0.,
        y: before.1 as f32 / 1000.,
        w: 1.,
        h: 0.02,
    };
    page.regions.push(guard);
    let (_, guarded, _) = prepare_canvas(&original, &page, &settings);
    assert_eq!(
        guarded.crop.1, before.1,
        "Explicit protection wins over space reclamation"
    );
}

/// Check both top cells against the local canvas, including very narrow margins.
#[test]
#[ignore = "requires archived native images and pairs of command boxes"]
fn archived_unboxed_commands() -> anyhow::Result<()> {
    type Bounds = [u32; 4];
    type Case = (std::path::PathBuf, Vec<[Bounds; 2]>);
    let cases: Vec<Case> = serde_json::from_str(&std::env::var("HMI_COMMAND_ARCHIVES")?)?;
    assert!(!cases.is_empty());
    for (dir, pairs) in cases {
        let report: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("quality.json"))?)?;
        let g: ImageGeometry = serde_json::from_value(report["geometry"].clone())?;
        let (x, y, w, h) = g.crop;
        let (sw, sh) = g.source_size;
        let file = dir.join("stage-capturing-audit.png");
        let mut img = image::open(&file)?.into_rgb8();
        assert_eq!(img.dimensions(), (w, h));
        let mut page = Page::new(0, "archive".into(), crate::model::Source::Image(file));
        page.crop = BoxN {
            x: x as f32 / sw as f32,
            y: y as f32 / sh as f32,
            w: w as f32 / sw as f32,
            h: h as f32 / sh as f32,
        };
        page.regions = serde_json::from_value(report["regions"].clone())?;
        let canvas = dominant(&img);
        pump_states::CommandCells::capture(&img, &page).apply(&mut img);
        assert!(!pairs.is_empty());
        for [a, b, w, h] in pairs.into_iter().flatten() {
            let cell = image::imageops::crop_imm(&img, a, b, w, h).to_image();
            let background = cell.pixels().filter(|p| p.0 == canvas).count();
            let dark = cell.pixels().filter(|p| luma(p.0) < 80).count();
            eprintln!("{dir:?} {a} {b}: {background} background, {dark} ink");
            assert!(background * 2 > (w * h) as usize && dark > 0);
        }
    }
    Ok(())
}
