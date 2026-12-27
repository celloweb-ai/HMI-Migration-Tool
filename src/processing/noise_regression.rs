//! Neutral fixtures for weak numeric ink, explicit preservation and cleanup QA.
use super::*;
use crate::model::{Region, ReviewChoice, Source};

#[test]
#[ignore = "Private native stage audit; no OCR or external reference coordinates"]
fn private_native_readout_audit_replay() {
    let root = std::path::PathBuf::from(std::env::var_os("HMI_NUMERIC_AUDIT_ROOT").unwrap());
    let report = std::path::PathBuf::from(std::env::var_os("HMI_NUMERIC_AUDIT_REPORT").unwrap());
    let cases = std::env::var("HMI_NUMERIC_AUDIT_CASES").unwrap();
    assert!(!report.exists());
    let mut results = Vec::new();
    for name in cases.split(',') {
        let folder = root.join(name.trim());
        let q: serde_json::Value =
            serde_json::from_slice(&std::fs::read(folder.join("quality.json")).unwrap()).unwrap();
        let mut page = Page::new(0, name.into(), Source::Image("unused.png".into()));
        page.regions = serde_json::from_value(q["regions"].clone()).unwrap();
        let size = (
            q["source_dimensions"][0].as_u64().unwrap() as f32,
            q["source_dimensions"][1].as_u64().unwrap() as f32,
        );
        let g = &q["geometry"]["crop"];
        page.crop = BoxN {
            x: g[0].as_f64().unwrap() as f32 / size.0,
            y: g[1].as_f64().unwrap() as f32 / size.1,
            w: g[2].as_f64().unwrap() as f32 / size.0,
            h: g[3].as_f64().unwrap() as f32 / size.1,
        };
        let before = image::open(folder.join("stage-captured-audit.png"))
            .unwrap()
            .into_rgb8();
        let after = image::open(folder.join("stage-dynamic-status.png"))
            .unwrap()
            .into_rgb8();
        assert_eq!(before.dimensions(), after.dimensions());
        let settings = Settings::default();
        let audit = validation::Audit::capture(&before, &page, &settings, 0);
        let points = audit.static_points();
        let mut occurrences = Vec::new();
        for r in page.regions.iter().filter(|r| {
            r.remove && r.independently_confirmed && matches!(r.kind, Kind::Value | Kind::Status)
        }) {
            let rect = if r.kind == Kind::Value {
                r.effective_numeric_rect()
            } else {
                r.rect
            };
            let Some(rect) = rect.clipped_local(page.crop) else {
                continue;
            };
            let (a, b, c, d) = rect.to_pixel_rect(before.width(), before.height());
            let retained = points
                .iter()
                .copied()
                .filter(|&(x, y)| {
                    x >= a && x < c && y >= b && y < d && luma(after.get_pixel(x, y).0) < 175
                })
                .collect::<Vec<_>>();
            if !retained.is_empty() {
                occurrences.push(
                    serde_json::json!({"uid":r.uid,"text":r.text,"retained_static":retained}),
                );
            }
        }
        let cleanup = audit.finish(&after);
        let icons = valve_alarms::detect(&before, &page);
        let mut after_icons = after.clone();
        for icon in &icons {
            icon.erase(&mut after_icons);
        }
        let after_icon_cleanup =
            validation::Audit::capture(&before, &page, &settings, 0).finish(&after_icons);
        for unit in page.regions.iter().filter(|r| r.kind == Kind::Unit) {
            let Some(rect) = unit.rect.clipped_local(page.crop) else {
                continue;
            };
            let (a, b, c, d) = rect.to_pixel_rect(after.width(), after.height());
            for y in b..d {
                for x in a..c {
                    assert_eq!(
                        after.get_pixel(x, y),
                        after_icons.get_pixel(x, y),
                        "unit{}at{x},{y}",
                        unit.text
                    );
                }
            }
        }
        eprintln!(
            "native-audit {name}: numeric={} status={} static={}",
            cleanup.remaining_values,
            cleanup.remaining_status,
            occurrences.len()
        );
        results.push(serde_json::json!({"case":name,"remaining_values":cleanup.remaining_values,"remaining_status":cleanup.remaining_status,"residuals":cleanup.residuals,"static_inside_readouts":occurrences,"proved_warning_icons":icons.len(),"after_warning_icons":{"remaining_values":after_icon_cleanup.remaining_values,"remaining_status":after_icon_cleanup.remaining_status,"residuals":after_icon_cleanup.residuals}}));
    }
    std::fs::write(report, serde_json::to_vec_pretty(&results).unwrap()).unwrap();
}

#[test]
fn qa_rejects_a_decimal_prefix_omitted_by_two_agreeing_suffix_reads() {
    let size = (640, 260);
    let mut source = RgbImage::from_pixel(size.0, size.1, Rgb([192; 3]));
    for y in 85..155 {
        for x in 60..530 {
            source.put_pixel(
                x,
                y,
                Rgb([if x == 60 || x == 529 || y == 85 || y == 154 {
                    128
                } else {
                    221
                }; 3]),
            );
        }
    }
    let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
        "../../runtime/models/NotoSans-Regular.ttf"
    ))
    .unwrap();
    imageproc::drawing::draw_text_mut(&mut source, Rgb([20; 3]), 100, 98, 42., &font, "0.01 Barg");
    let suffix_x = 100 + imageproc::drawing::text_size(42., &font, "0.0").0;
    let unit_x = 100 + imageproc::drawing::text_size(42., &font, "0.01 ").0;
    let mut page = Page::new(0, "clipped compound".into(), Source::Image("unused".into()));
    page.regions = vec![
        region(Kind::Tag, "PI-1001", bounds(180, 45, 150, 28, size)),
        region(
            Kind::Value,
            "1",
            bounds(suffix_x, 98, unit_x - suffix_x - 3, 42, size),
        ),
        region(Kind::Unit, "Barg", bounds(unit_x, 98, 100, 42, size)),
    ];
    let settings = settings();
    let mut clipped = source.clone();
    for y in 98..140 {
        for x in suffix_x..unit_x - 3 {
            clipped.put_pixel(x, y, Rgb([221; 3]));
        }
    }
    let failed = validation::Audit::capture(&source, &page, &settings, 0).finish(&clipped);
    assert!(
        failed.remaining_values > 0,
        "The remaining 0.0 must block export even though the recognized 1 was removed"
    );
    let mut complete = clipped;
    for y in 98..140 {
        for x in 99..unit_x - 3 {
            complete.put_pixel(x, y, Rgb([221; 3]));
        }
    }
    assert_eq!(
        validation::Audit::capture(&source, &page, &settings, 0)
            .finish(&complete)
            .remaining_values,
        0
    );
    assert_rect_equal(&complete, &source, page.regions[2].rect);
    for x in 60..530 {
        assert_eq!(complete.get_pixel(x, 154), source.get_pixel(x, 154));
    }
}

#[test]
fn qa_rejects_a_remaining_letter_of_a_qualified_bad_flag() {
    let size = (600, 260);
    let mut source = RgbImage::from_pixel(size.0, size.1, Rgb([192; 3]));
    let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
        "../../runtime/models/NotoSans-Regular.ttf"
    ))
    .unwrap();
    imageproc::drawing::draw_text_mut(&mut source, Rgb([20; 3]), 300, 100, 38., &font, "BAD");
    imageproc::drawing::draw_text_mut(&mut source, Rgb([20; 3]), 230, 100, 38., &font, "V");
    let width = imageproc::drawing::text_size(38., &font, "BAD").0;
    let last = 300 + imageproc::drawing::text_size(38., &font, "BA").0;
    let mut page = Page::new(0, "quality flag".into(), Source::Image("unused".into()));
    let mut flag = region(Kind::Status, "BAD", bounds(300, 100, width, 42, size));
    flag.remove = true;
    page.regions = vec![
        flag,
        region(Kind::Unit, "V", bounds(230, 100, 28, 42, size)),
    ];
    let mut settings = settings();
    settings.remove_dynamic_status = true;
    let after = clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings);
    assert_eq!(
        validation::Audit::capture(&source, &page, &settings, 0)
            .finish(&after)
            .remaining_status,
        0
    );
    assert_rect_equal(&after, &source, page.regions[1].rect);
    let mut residual = after;
    for y in 100..142 {
        for x in last..300 + width {
            residual.put_pixel(x, y, *source.get_pixel(x, y));
        }
    }
    let report = validation::Audit::capture(&source, &page, &settings, 0).finish(&residual);
    assert!(report.remaining_status > 0, "A partial D must block export");
    let mut qa = crate::experion_theme::run_qa_gate(&residual, size, 0);
    validation::apply(&mut qa, &report);
    assert!(!qa.passed);
}

#[test]
fn duty_and_standby_plates_are_removed_after_loading_old_label_roles_without_touching_a_unit_or_pipe(
) {
    let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
        "../../runtime/models/NotoSans-Regular.ttf"
    ))
    .unwrap();
    for text in ["SBY", "DTY"] {
        let mut source = RgbImage::from_pixel(480, 260, Rgb([192; 3]));
        for y in 90..130 {
            for x in 140..230 {
                source.put_pixel(x, y, Rgb([128; 3]));
            }
        }
        imageproc::drawing::draw_text_mut(&mut source, Rgb([255; 3]), 145, 92, 30., &font, text);
        for x in 50..420 {
            source.put_pixel(x, 180, Rgb([80; 3]));
        }
        imageproc::drawing::draw_text_mut(&mut source, Rgb([20; 3]), 280, 92, 30., &font, "mm");
        let mut p = Page::new(0, "equipment state".into(), Source::Image("unused".into()));
        p.regions = vec![
            region(Kind::Label, text, bounds(140, 90, 90, 40, (480, 260))),
            region(Kind::Unit, "mm", bounds(280, 92, 65, 35, (480, 260))),
        ];
        p.apply_operational_policy();
        let mut s = settings();
        s.remove_dynamic_status = true;
        let after = clean(&DynamicImage::ImageRgb8(source.clone()), &p, &s);
        for y in 90..130 {
            for x in 140..230 {
                assert_eq!(after.get_pixel(x, y).0, [192; 3], "{text} residue {x},{y}");
            }
        }
        for x in 50..420 {
            assert_eq!(after.get_pixel(x, 180), source.get_pixel(x, 180));
        }
        assert_rect_equal(&after, &source, p.regions[1].rect);
        let audit = validation::Audit::capture(&source, &p, &s, 0).finish(&after);
        assert_eq!(
            audit.remaining_status + audit.damaged_edges + audit.damaged_protected,
            0
        );
    }
}

#[test]
fn confirmed_discrete_state_cleans_the_complete_last_letter_below_a_clipped_ocr_box() {
    let size = (440, 220);
    let mut source = RgbImage::from_pixel(size.0, size.1, Rgb([192; 3]));
    for y in 75..148 {
        for x in 60..380 {
            source.put_pixel(
                x,
                y,
                Rgb([if x == 60 || x == 379 || y == 75 || y == 147 {
                    150
                } else {
                    221
                }; 3]),
            );
        }
    }
    for x in [100, 140, 180, 220, 260, 300] {
        for y in 93..133 {
            for xx in x..x + 4 {
                source.put_pixel(xx, y, Rgb([0; 3]));
            }
        }
    }
    for y in 129..134 {
        for x in 300..322 {
            source.put_pixel(x, y, Rgb([0; 3]));
        }
    }
    for x in 0..440 {
        source.put_pixel(x, 180, Rgb([70; 3]));
    }
    let mut p = Page::new(0, "discrete state".into(), Source::Image("unused".into()));
    let mut r = region(Kind::Status, "NORMAL", bounds(95, 92, 230, 37, size));
    r.remove = true;
    r.independently_confirmed = true;
    p.regions.push(r);
    let mut s = settings();
    s.remove_dynamic_status = true;
    let after = clean(&DynamicImage::ImageRgb8(source.clone()), &p, &s);
    for y in 93..134 {
        for x in 95..325 {
            assert_eq!(after.get_pixel(x, y).0, [221; 3], "state residue {x},{y}");
        }
    }
    for x in 0..440 {
        assert_eq!(after.get_pixel(x, 180), source.get_pixel(x, 180));
    }
    let report = validation::Audit::capture(&source, &p, &s, 0).finish(&after);
    assert_eq!(
        report.remaining_status + report.damaged_edges + report.damaged_protected,
        0
    );
    let mut residual = after.clone();
    for x in 305..320 {
        residual.put_pixel(x, 131, Rgb([0; 3]));
    }
    assert!(
        validation::Audit::capture(&source, &p, &s, 0)
            .finish(&residual)
            .remaining_status
            > 0
    );
    p.regions[0].remove = false;
    let kept = clean(&DynamicImage::ImageRgb8(source.clone()), &p, &s);
    assert_eq!(kept, source);
}

#[test]
fn a_faint_unit_bridge_cannot_move_the_last_decimal_digit_into_the_unit() {
    let mut image = RgbImage::from_pixel(240, 100, Rgb([221; 3]));
    for (a, b, c, d) in [
        (10, 30, 36, 60),
        (43, 57, 46, 60),
        (56, 24, 69, 60),
        (83, 30, 106, 60),
        (113, 37, 143, 60),
        (149, 37, 176, 60),
        (182, 47, 192, 60),
        (196, 40, 212, 60),
    ] {
        for y in b..d {
            for x in a..c {
                image.put_pixel(x, y, Rgb([20; 3]));
            }
        }
    }
    for x in 176..182 {
        image.put_pixel(x, 54, Rgb([170; 3]));
    }
    let (number, unit) =
        split_number_unit_by_ink_projection(&image, BoxN::default(), 4, 4).unwrap();
    assert_eq!(
        number.to_pixel_rect(240, 100).2,
        106,
        "The 9 must belong to 0.19"
    );
    assert_eq!(
        unit.to_pixel_rect(240, 100).0,
        113,
        "The complete mm/s starts after 9"
    );
}

#[test]
fn complete_faint_duty_state_is_erased_and_restoring_its_letters_still_blocks_qa() {
    let mut original = RgbImage::from_pixel(400, 220, Rgb([192; 3]));
    for y in 80..122 {
        for x in 120..210 {
            if x == 120 || x == 209 || y == 80 || y == 121 {
                original.put_pixel(x, y, Rgb([150; 3]));
            }
        }
    }
    for y in 89..113 {
        for x in [135, 150, 165, 180] {
            original.put_pixel(x, y, Rgb([166; 3]));
        }
    }
    let rect = bounds(120, 80, 90, 42, original.dimensions());
    let mut page = Page::new(0, "faint override".into(), Source::Image("unused".into()));
    let mut status = region(Kind::Status, "DTY", rect);
    status.choose(ReviewChoice::Remove);
    page.regions.push(status);
    let reference = framed_status::Reference::capture(&original, rect, "DTY").unwrap();
    let mut cleaned = original.clone();
    reference.erase(&mut cleaned, &[], &[], &[]);
    let result = validation::Audit::capture(&original, &page, &settings(), 0).finish(&cleaned);
    assert_eq!(result.remaining_status, 0);
    // A discrete duty cell owns the interior only, unlike a removable
    // standalone badge. Its thin source border is part of the drawing.
    for y in 80..122 {
        for x in 120..210 {
            let edge = matches!(x, 120 | 209) || matches!(y, 80 | 121);
            assert_eq!(cleaned.get_pixel(x, y).0, [if edge { 150 } else { 192 }; 3]);
        }
    }
    // These letters are lighter than the generic numeric-ink threshold.
    // Source-reference QA must still reject their reappearance.
    for y in 89..113 {
        cleaned.put_pixel(150, y, Rgb([166; 3]));
    }
    let restored = validation::Audit::capture(&original, &page, &settings(), 0).finish(&cleaned);
    assert!(
        restored.remaining_status > 0,
        "Faint status letters escaped final QA"
    );
}

#[test]
fn qa_medium_gray_fields_distinguish_a_clean_surface_from_strong_and_weak_readings() {
    let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
        "../../runtime/models/NotoSans-Regular.ttf"
    ))
    .unwrap();
    for surface in [110u8, 128, 150, 170] {
        for ink in [20, if surface <= 150 { surface - 8 } else { 20 }] {
            let mut original = RgbImage::from_pixel(240, 120, Rgb([192; 3]));
            for y in 25..85 {
                for x in 65..175 {
                    original.put_pixel(x, y, Rgb([surface; 3]));
                }
            }
            imageproc::drawing::draw_text_mut(
                &mut original,
                Rgb([ink; 3]),
                90,
                40,
                30.,
                &font,
                "0.00",
            );
            let rect = bounds(85, 35, 85, 45, (240, 120));
            let mut page = Page::new(0, "medium-field".into(), Source::Image("unused.png".into()));
            page.regions.push(region(Kind::Value, "0.00", rect));
            let audit = validation::Audit::capture(&original, &page, &settings(), 0);
            assert!(
                audit.finish(&original).remaining_values > 0,
                "missed ink {ink} on {surface}"
            );
            let mut cleaned = original.clone();
            for y in 35..80 {
                for x in 85..170 {
                    cleaned.put_pixel(x, y, Rgb([surface; 3]));
                }
            }
            let result =
                validation::Audit::capture(&original, &page, &settings(), 0).finish(&cleaned);
            assert_eq!(
                result.remaining_values, 0,
                "blank surface {surface} became residual ink"
            );
            assert_eq!(result.damaged_edges, 0);
        }
    }
}

fn bounds(x: u32, y: u32, width: u32, height: u32, size: (u32, u32)) -> BoxN {
    BoxN {
        x: x as f32 / size.0 as f32,
        y: y as f32 / size.1 as f32,
        w: width as f32 / size.0 as f32,
        h: height as f32 / size.1 as f32,
    }
}

fn region(kind: Kind, text: &str, rect: BoxN) -> Region {
    Region {
        uid: crate::model::new_region_id(),
        removal_requested: false,
        review_choice: None,
        manual: false,
        remove: kind == Kind::Value,
        numeric_only: kind == Kind::Value,
        number_bbox: (kind == Kind::Value).then_some(rect),
        confidence: Some(0.99),
        independently_confirmed: true,
        text: text.into(),
        rect,
        kind,
    }
}

fn settings() -> Settings {
    let mut settings = Settings::default();
    settings.apply_preset_original();
    settings.remove_values = true;
    settings.remove_units = false;
    settings.remove_dynamic_status = false;
    settings.remove_colored_borders = false;
    settings.trim_system_chrome = false;
    settings.clean_experion_controls = false;
    settings.deskew = false;
    settings
}

#[test]
fn clipped_signal_dashes_survive_alarm_and_numeric_cleanup_without_false_residuals() {
    let size = (640, 440);
    let mut image = RgbImage::from_pixel(size.0, size.1, Rgb([192; 3]));
    let mut signals = Vec::new();
    // The OCR alarm box includes three rows of an unrelated horizontal dash.
    for left in (330..550).step_by(33) {
        for x in left..left + 26 {
            for y in 100..103 {
                image.put_pixel(x, y, Rgb([95; 3]));
                signals.push((x, y));
            }
        }
    }
    // A white readout interrupts the signal. Its oversized numeric OCR box
    // includes the first rows of the next dash below the field.
    for y in 238..306 {
        for x in 140..380 {
            image.put_pixel(x, y, Rgb([if y == 238 || y == 305 { 153 } else { 221 }; 3]));
        }
    }
    for (top, bottom) in [
        (131, 157),
        (164, 190),
        (197, 223),
        (306, 332),
        (339, 365),
        (372, 398),
    ] {
        for y in top..=bottom {
            for x in 205..208 {
                image.put_pixel(x, y, Rgb([95; 3]));
                signals.push((x, y));
            }
        }
    }
    // The final dash joins a process line; its widened endpoint is not text.
    for x in 80..600 {
        for y in 399..402 {
            image.put_pixel(x, y, Rgb([95; 3]));
            signals.push((x, y));
        }
    }
    let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
        "../../runtime/models/NotoSans-Regular.ttf"
    ))
    .unwrap();
    for (text, x, y, scale) in [
        ("LL", 330, 105, 40.),
        ("0.66", 180, 244, 42.),
        ("Barg", 290, 248, 35.),
    ] {
        imageproc::drawing::draw_text_mut(&mut image, Rgb([20; 3]), x, y, scale, &font, text);
    }
    let mut page = Page::new(
        0,
        "clipped signals".into(),
        Source::Image("unused.png".into()),
    );
    let mut alarm = region(Kind::Alarm, "LL", bounds(330, 100, 50, 46, size));
    alarm.choose(ReviewChoice::Remove);
    page.regions = vec![
        alarm,
        region(Kind::Value, "0.66", bounds(180, 240, 100, 75, size)),
        region(Kind::Unit, "Barg", bounds(287, 246, 85, 45, size)),
    ];
    let mut settings = settings();
    settings.remove_dynamic_status = true;
    let remaining = validation::Audit::capture(&image, &page, &settings, 0).finish(&image);
    assert_eq!(
        remaining.remaining_values, 1,
        "An actual digit still blocks export"
    );
    assert_eq!(
        remaining.remaining_status, 0,
        "Preserved alarm annotations are not a requested erasure"
    );
    let original = DynamicImage::ImageRgb8(image.clone());
    let cleaned = clean_with_geometry(&original, &page, &settings, None);
    assert_eq!(cleaned.cleanup_validation.remaining_values, 0);
    assert_eq!(cleaned.cleanup_validation.remaining_status, 0);
    assert_eq!(cleaned.cleanup_validation.damaged_edges, 0);
    // LL is now preserved, so its wide box no longer contributes erasure-audit
    // samples. The numeric target still has audited structural evidence; every
    // original dash below is checked pixel for pixel independently of the count.
    assert!(cleaned.cleanup_validation.checked_edges > 0);
    for y in 100..146 {
        for x in 330..380 {
            assert_eq!(
                cleaned.image.get_pixel(x, y),
                image.get_pixel(x, y),
                "The LL annotation must remain exact"
            );
        }
    }
    for (x, y) in signals {
        assert_eq!(
            cleaned.image.get_pixel(x, y),
            image.get_pixel(x, y),
            "signal {x},{y}"
        );
    }
    for y in 246..291 {
        for x in 287..372 {
            assert_eq!(
                cleaned.image.get_pixel(x, y),
                image.get_pixel(x, y),
                "unit {x},{y}"
            );
        }
    }
}

fn one(image: &mut RgbImage, x: u32, y: u32, level: u8) {
    for yy in y..y + 26 {
        for xx in x + 4..x + 7 {
            image.put_pixel(xx, yy, Rgb([level; 3]));
        }
    }
    for yy in y + 2..y + 5 {
        for xx in x + 1..x + 4 {
            image.put_pixel(xx, yy, Rgb([level; 3]));
        }
    }
    for yy in y + 24..y + 27 {
        for xx in x..x + 10 {
            image.put_pixel(xx, yy, Rgb([level; 3]));
        }
    }
}

fn reading(size: (u32, u32), canvas: u8, tones: [u8; 2]) -> (RgbImage, Page) {
    let mut image = RgbImage::from_pixel(size.0, size.1, Rgb([canvas; 3]));
    for y in 40..105 {
        for x in 45..245 {
            image.put_pixel(x, y, Rgb([221; 3]));
        }
    }
    one(&mut image, 94, 58, tones[0]);
    one(&mut image, 116, 58, tones[1]);
    // An automatic unit adjacent to the value, with a genuine L-shaped glyph.
    for y in 58..85 {
        for x in 157..160 {
            image.put_pixel(x, y, Rgb([20; 3]));
        }
    }
    for y in 82..85 {
        for x in 157..170 {
            image.put_pixel(x, y, Rgb([20; 3]));
        }
    }
    // Weak text outside the target, inside the surrounding field. The cleanup
    // may recover fringes of a selected glyph, but cannot claim this occurrence.
    for y in 58..85 {
        for x in 84..87 {
            image.put_pixel(x, y, Rgb([175; 3]));
        }
    }
    for x in 45..245 {
        image.put_pixel(x, 96, Rgb([50; 3]));
    }
    let mut page = Page::new(
        0,
        "neutral numeric reading".into(),
        Source::Image("unused.png".into()),
    );
    page.regions = vec![
        region(Kind::Value, "11", bounds(90, 54, 60, 36, size)),
        region(Kind::Unit, "L", bounds(154, 54, 22, 36, size)),
    ];
    (image, page)
}

fn assert_rect_equal(actual: &RgbImage, expected: &RgbImage, rect: BoxN) {
    let (x0, y0, x1, y1) = rect.to_pixel_rect(actual.width(), actual.height());
    for y in y0..y1 {
        for x in x0..x1 {
            assert_eq!(
                actual.get_pixel(x, y),
                expected.get_pixel(x, y),
                "protected pixel {x},{y}"
            );
        }
    }
}

#[test]
fn rn02_uniform_and_mixed_weak_components_are_removed_without_claiming_neighboring_ink() {
    for canvas in [192, 221, 30] {
        for tones in [[20, 20], [175, 175], [20, 175], [175, 20]] {
            let (source, page) = reading((320, 160), canvas, tones);
            let out = clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings());
            let (x0, y0, x1, y1) = page.regions[0].rect.to_pixel_rect(320, 160);
            for y in 0..160 {
                for x in 0..320 {
                    if x >= x0 && x < x1 && y >= y0 && y < y1 {
                        assert!(
                            color_dist(out.get_pixel(x, y).0, [221; 3]) <= 8.,
                            "canvas={canvas}, tones={tones:?}, numeric residue at {x},{y}: {:?}",
                            out.get_pixel(x, y)
                        );
                    } else {
                        assert_eq!(
                            out.get_pixel(x, y),
                            source.get_pixel(x, y),
                            "canvas={canvas}, tones={tones:?}, neighboring ink changed at {x},{y}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn rn02_manual_keep_and_protect_preserve_both_strong_and_weak_components() {
    for protect in [false, true] {
        let (source, mut page) = reading((320, 160), 192, [20, 175]);
        if protect {
            page.regions
                .push(region(Kind::Protect, "kept reading", page.regions[0].rect));
        } else {
            page.regions[0].choose(ReviewChoice::Keep);
        }
        let out = clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings());
        assert_eq!(out, source);
    }
}

#[test]
fn rn04_explicit_top_overlap_keeps_every_source_pixel_through_final_appearance() {
    let size = Settings::default().size();
    // Match the final canvas dimensions: every protected source pixel has an
    // exact final counterpart, including the boundary, with no resampling gap.
    let mut source = RgbImage::from_pixel(size.0, size.1, Rgb([192; 3]));
    let mut page = Page::new(
        0,
        "three independent protections".into(),
        Source::Image("unused.png".into()),
    );
    let mut guards = Vec::new();
    for (index, kind) in [Kind::Protect, Kind::Value, Kind::Unit]
        .into_iter()
        .enumerate()
    {
        let patch_size = (320, 160);
        let (mut patch, mut local_page) = reading(patch_size, 192, [20, 175]);
        let rect = bounds(90, 39, 60, 25, patch_size);
        let text = match kind {
            Kind::Value => "11",
            Kind::Unit => "h",
            _ => "kept top",
        };
        let mut keep = region(kind, text, rect);
        if kind != Kind::Protect {
            keep.choose(ReviewChoice::Keep);
        }
        local_page.regions.push(keep);
        // Non-neutral pixels and the field surface are part of the explicit
        // decision too; preserving only the dark core would miss RN-04.
        patch.put_pixel(108, 55, Rgb([30, 170, 50]));
        patch.put_pixel(109, 55, Rgb([180, 160, 160]));
        let cleaned = clean(
            &DynamicImage::ImageRgb8(patch.clone()),
            &local_page,
            &settings(),
        );
        assert_rect_equal(&cleaned, &patch, rect);
        let offset = index as u32 * 180;
        imageops::replace(&mut source, &patch, 0, i64::from(offset));
        let map = |b: BoxN| BoxN {
            x: b.x * patch_size.0 as f32 / size.0 as f32,
            y: (b.y * patch_size.1 as f32 + offset as f32) / size.1 as f32,
            w: b.w * patch_size.0 as f32 / size.0 as f32,
            h: b.h * patch_size.1 as f32 / size.1 as f32,
        };
        guards.push(map(rect));
        for mut r in local_page.regions {
            r.rect = map(r.rect);
            r.number_bbox = r.number_bbox.map(map);
            page.regions.push(r);
        }
    }
    let original = DynamicImage::ImageRgb8(source.clone());
    // Exercise all three independent decisions in each expensive final render.
    for background in [[30; 3], [195, 204, 211]] {
        let final_settings = Settings {
            background: Some(background),
            experion_monochrome: background != [30; 3],
            contrast: true,
            denoise: true,
            denoise_strength: 15,
            dark_boost: 35,
            sharpness: true,
            detail: 40,
            background_snap: true,
            ..settings()
        };
        let final_frame = render_final(&original, &page, &final_settings);
        assert_eq!(final_frame.image.dimensions(), size);
        let mut neutral_source = source.clone();
        for p in neutral_source.pixels_mut() {
            *p = Rgb([luma(p.0); 3]);
        }
        for &rect in &guards {
            assert_rect_equal(&final_frame.image, &neutral_source, rect);
        }
        assert_eq!(final_frame.qa.damaged_protected_pixels, 0);
        assert!(final_frame.qa.protected_pixels_checked > 0);
    }
}

#[test]
fn rn04_automatic_unit_overlapping_value_top_keeps_its_ink() {
    let (source, mut page) = reading((320, 160), 192, [20, 175]);
    let rect = bounds(90, 39, 60, 25, (320, 160));
    let unit = region(Kind::Unit, "h", rect);
    assert!(!unit.manual);
    page.regions.push(unit);
    let settings = settings();
    assert!(!settings.remove_units);
    let out = clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings);
    let (x0, y0, x1, y1) = rect.to_pixel_rect(320, 160);
    let mut checked = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            if source.get_pixel(x, y).0 != [221; 3] {
                checked += 1;
                assert_eq!(
                    out.get_pixel(x, y),
                    source.get_pixel(x, y),
                    "unit ink {x},{y}"
                );
            }
        }
    }
    assert!(checked > 20);
}

#[test]
fn rn04_reference_audit_reports_original_protection_damage_and_qa_retains_it() {
    let (source, mut page) = reading((320, 160), 192, [20, 175]);
    page.regions.push(region(
        Kind::Protect,
        "source reference",
        bounds(90, 54, 60, 12, (320, 160)),
    ));
    let audit = validation::Audit::capture(&source, &page, &settings(), 0);
    let mut damaged = source.clone();
    for y in 58..62 {
        for x in 98..101 {
            damaged.put_pixel(x, y, Rgb([221; 3]));
        }
    }
    let report = audit.finish(&damaged);
    assert!(report.checked_protected > 0);
    assert!(report.damaged_protected >= 12);
    let mut qa = crate::experion_theme::run_qa_gate(&damaged, damaged.dimensions(), 0);
    qa.damaged_protected_pixels = 7;
    validation::apply(&mut qa, &report);
    assert!(qa.damaged_protected_pixels >= report.damaged_protected + 7);
    assert!(!qa.passed);
}

#[test]
fn rn03_connected_stroke_below_twelve_percent_is_still_residual_ink() {
    for canvas in [192, 30] {
        for residual_tone in [20, 175] {
            let (source, page) = reading((320, 160), canvas, [20, 20]);
            let target = page.regions[0].rect;
            let (x0, y0, x1, y1) = target.to_pixel_rect(320, 160);
            let original_ink = (y0..y1)
                .flat_map(|y| (x0..x1).map(move |x| (x, y)))
                .filter(|&(x, y)| source.get_pixel(x, y).0 == [20; 3])
                .count();
            let audit = validation::Audit::capture(&source, &page, &settings(), 0);
            let mut after = source.clone();
            for y in y0..y1 {
                for x in x0..x1 {
                    after.put_pixel(x, y, Rgb([221; 3]));
                }
            }
            // A 3x6 connected remnant of the first digit's real stem. It is neither
            // isolated one-pixel noise nor a separate static line.
            for y in 74..80 {
                for x in 98..101 {
                    assert_eq!(source.get_pixel(x, y).0, [20; 3]);
                    after.put_pixel(x, y, Rgb([residual_tone; 3]));
                }
            }
            assert!(18 * 100 < original_ink * 12);
            let report = audit.finish(&after);
            assert!(
                report.remaining_values > 0,
                "canvas={canvas}, residual tone={residual_tone}, original ink={original_ink}"
            );
            let mut qa = crate::experion_theme::run_qa_gate(&after, after.dimensions(), 0);
            validation::apply(&mut qa, &report);
            assert!(!qa.passed);
            assert!(qa.remaining_numeric_regions > 0);
        }
    }
}

#[test]
fn source_dashed_signal_is_preserved_and_audited_separately_from_a_reading_or_timer() {
    let size = (360, 320);
    for kind in [Kind::Value, Kind::Status] {
        let (mut source, mut page) = reading(size, 192, [20, 20]);
        // OCR includes the first dash below a bright field. Repeated source
        // segments continue beyond the text box; they are not digit fragments.
        for y in 85..320 {
            for x in 45..245 {
                source.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        for top in [85, 119, 153, 187] {
            for y in top..top + 26 {
                for x in 110..113 {
                    source.put_pixel(x, y, Rgb([95; 3]));
                }
            }
        }
        let target = bounds(90, 54, 60, 40, size);
        page.regions[0] = region(
            kind,
            if kind == Kind::Value {
                "11"
            } else {
                "02:00:00"
            },
            target,
        );
        page.regions[0].remove = true;
        let mut s = settings();
        s.remove_dynamic_status = true;
        let reference = validation::Audit::capture(&source, &page, &s, 0);
        let after = clean(&DynamicImage::ImageRgb8(source.clone()), &page, &s);
        for top in [85, 119, 153, 187] {
            for y in top..top + 26 {
                for x in 110..113 {
                    assert_eq!(
                        after.get_pixel(x, y),
                        source.get_pixel(x, y),
                        "{kind:?} signal {x},{y}"
                    );
                }
            }
        }
        assert_eq!(
            after.get_pixel(99, 70).0,
            [221; 3],
            "Confirmed text must still disappear"
        );
        let report = reference.finish(&after);
        assert_eq!(report.remaining_values + report.remaining_status, 0);
        assert_eq!(report.damaged_edges, 0);
        assert!(report.checked_edges > 0);
        let reference = validation::Audit::capture(&source, &page, &s, 0);
        let mut damaged = after;
        damaged.put_pixel(110, 90, Rgb([192; 3]));
        assert!(
            reference.finish(&damaged).damaged_edges > 0,
            "Static signal damage must remain visible to QA"
        );
    }
}

fn paused_numeric_signal() -> (RgbImage, Page, Vec<(u32, u32)>) {
    let size = (360, 360);
    let mut source = RgbImage::from_pixel(size.0, size.1, Rgb([192; 3]));
    let mut pipe = Vec::new();
    for (top, bottom) in [(88, 114), (121, 147), (155, 164), (231, 257)] {
        for y in top..=bottom {
            for x in 98..101 {
                source.put_pixel(x, y, Rgb([95; 3]));
                pipe.push((x, y));
            }
        }
    }
    let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
        "../../runtime/models/NotoSans-Regular.ttf"
    ))
    .unwrap();
    imageproc::drawing::draw_text_mut(&mut source, Rgb([20; 3]), 112, 180, 30., &font, "28");
    imageproc::drawing::draw_text_mut(&mut source, Rgb([20; 3]), 115, 113, 22., &font, "TI-1001");
    imageproc::drawing::draw_text_mut(&mut source, Rgb([20; 3]), 164, 180, 22., &font, "DegC");
    let mut page = Page::new(
        0,
        "paused signal".into(),
        Source::Image("unused.png".into()),
    );
    let mut target = bounds(100, 160, 54, 82, size);
    // This fixture deliberately has exactly five plus eleven pipe pixels in
    // the readout; do not let f32 ceil add another boundary row.
    target.h -= 0.00001;
    page.regions = vec![
        region(Kind::Value, "28", target),
        region(Kind::Tag, "i TI-1001", bounds(96, 111, 214, 38, size)),
        region(Kind::Unit, "DegC", bounds(160, 175, 75, 36, size)),
    ];
    (source, page, pipe)
}

#[test]
fn readout_pause_keeps_sixteen_pipe_pixels_and_audits_source_damage_without_waiving_qa() {
    let (source, page, pipe) = paused_numeric_signal();
    let reference = validation::Audit::capture(&source, &page, &settings(), 0);
    let points = reference.static_points();
    for &point in &pipe {
        assert!(
            points.contains(&point),
            "missing source pipe proof {point:?}"
        );
    }
    let (x0, y0, x1, y1) = page.regions[0].rect.to_pixel_rect(360, 360);
    assert_eq!(
        pipe.iter()
            .filter(|&&(x, y)| (x0..x1).contains(&x) && (y0..y1).contains(&y))
            .count(),
        16
    );
    let after = clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings());
    for &(x, y) in &pipe {
        assert_eq!(
            after.get_pixel(x, y),
            source.get_pixel(x, y),
            "pipe {x},{y}"
        );
    }
    assert_rect_equal(&after, &source, page.regions[2].rect);
    let mut checked_ink = 0;
    for y in 170..225 {
        for x in 105..154 {
            let before = source.get_pixel(x, y).0;
            let actual = after.get_pixel(x, y).0;
            if color_dist(before, [192; 3]) >= 6. {
                checked_ink += 1;
                assert_eq!(actual, [192; 3], "numeric residue {x},{y}");
            } else {
                // The font rasterizer also emits coverage of only 1–3 gray
                // levels (for example 190 on 192). The established source-ink
                // floor is RGB distance 6: those pixels may be unchanged or
                // cleared, but cleanup must not create new weak ink here.
                assert!(
                    actual == before || actual == [192; 3],
                    "new weak ink {x},{y}: {before:?} -> {actual:?}"
                );
            }
        }
    }
    assert!(
        checked_ink > 100,
        "The fixture must contain real numeric ink"
    );
    let report = reference.finish(&after);
    assert_eq!(report.remaining_values, 0);
    assert_eq!(report.damaged_edges, 0);
    let mut qa = crate::experion_theme::run_qa_gate(&after, after.dimensions(), 0);
    validation::apply(&mut qa, &report);
    assert!(qa.passed, "{:?}", qa.reasons);
    let mut damaged = after;
    damaged.put_pixel(100, 160, Rgb([192; 3]));
    let report = validation::Audit::capture(&source, &page, &settings(), 0).finish(&damaged);
    assert_eq!(report.damaged_edges, 1);
    validation::apply(&mut qa, &report);
    assert!(!qa.passed);
}

#[test]
fn a_real_digit_one_residue_inside_a_paused_signal_still_blocks_export_qa() {
    for flanks in [false, true] {
        let (mut source, mut page, pipe) = paused_numeric_signal();
        if !flanks {
            for &(x, y) in &pipe {
                source.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        // A genuine digit has its head and foot outside the clipped OCR edge.
        // Its stem occupies the same one-column intersection as the pipe.
        one(&mut source, 94, 181, 20);
        page.regions[0].text = "128".into();
        let reference = validation::Audit::capture(&source, &page, &settings(), 0);
        let mut after = source.clone();
        for y in 170..225 {
            for x in 105..154 {
                after.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        let report = reference.finish(&after);
        assert!(
            report.remaining_values > 0,
            "real 1 was waived, flanks={flanks}"
        );
        let mut qa = crate::experion_theme::run_qa_gate(&after, after.dimensions(), 0);
        validation::apply(&mut qa, &report);
        assert!(!qa.passed);
        assert!(qa.remaining_numeric_regions > 0);
    }
}

#[test]
fn numeric_qa_shares_the_existing_unit_aa_guard_without_waiving_a_real_zero_residue() {
    let size = (240, 140);
    let mut source = RgbImage::from_pixel(size.0, size.1, Rgb([192; 3]));
    // A clipped numeric OCR box and the zero's complete source outline.
    for y in 51..81 {
        for x in 80..97 {
            if !(54..78).contains(&y) || !(83..94).contains(&x) {
                source.put_pixel(x, y, Rgb([0; 3]));
            }
        }
    }
    for y in 58..75 {
        for x in 77..80 {
            source.put_pixel(x, y, Rgb([166; 3]));
        }
        for x in 97..100 {
            source.put_pixel(x, y, Rgb([147; 3]));
        }
    }
    // Like the native raster, adjacent AA connects the zero to the clipped
    // left edge of the percent sign before Unit protection separates them.
    for y in 55..65 {
        for x in 100..103 {
            source.put_pixel(x, y, Rgb([126; 3]));
        }
        for x in 103..106 {
            source.put_pixel(x, y, Rgb([0; 3]));
        }
        for x in 111..114 {
            source.put_pixel(x, y, Rgb([0; 3]));
        }
    }
    for y in [52, 53, 65, 66] {
        for x in 104..114 {
            source.put_pixel(x, y, Rgb([0; 3]));
        }
    }
    for y in 52..81 {
        let x = 129 - (y - 52) / 2;
        for xx in x..x + 3 {
            source.put_pixel(xx, y, Rgb([0; 3]));
        }
    }
    let mut page = Page::new(
        0,
        "zero and percent".into(),
        Source::Image("unused.png".into()),
    );
    let target = bounds(80, 50, 17, 32, size);
    let unit = bounds(103, 50, 30, 32, size);
    page.regions = vec![
        region(Kind::Value, "0", target),
        region(Kind::Unit, "%", unit),
        // A nearby valve makes the legacy canvas-percent raster heuristic
        // match. Keep must veto that heuristic before building the Unit guard,
        // just as it does in the actual cleanup caller.
        region(Kind::Tag, "PV-1001", bounds(108, 53, 22, 4, size)),
    ];
    page.apply_operational_policy();
    assert!(!page.regions[1].manual && !page.regions[1].remove);
    assert!(is_canvas_valve_percent_unit(
        &page.regions[1],
        &page,
        &source
    ));
    let mut settings = settings();
    settings.remove_dynamic_status = true;
    assert!(!canvas_valve_percent_removal_enabled(
        &page.regions[1],
        &page,
        &settings,
        &source
    ));
    let mut legacy_unit = page.regions[1].clone();
    legacy_unit.review_choice = None;
    assert!(canvas_valve_percent_removal_enabled(
        &legacy_unit,
        &page,
        &settings,
        &source
    ));
    let old_hard_only_reference = fringes::capture(&source, target, &[unit], &[]);
    let reference = validation::Audit::capture(&source, &page, &settings, 0);
    let after = clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings);
    assert_rect_equal(&after, &source, unit);
    for y in 55..65 {
        assert_eq!(
            after.get_pixel(102, y),
            source.get_pixel(102, y),
            "Existing Unit AA guard {y}"
        );
    }
    for y in 51..81 {
        for x in 80..97 {
            assert_eq!(after.get_pixel(x, y).0, [192; 3], "Zero residue {x},{y}");
        }
    }
    assert!(
        old_hard_only_reference.remaining(&after),
        "The fixture must reproduce the old false QA"
    );
    let report = reference.finish(&after);
    assert_eq!(report.remaining_values, 0);
    assert_eq!(report.damaged_edges + report.damaged_protected, 0);
    let mut qa = crate::experion_theme::run_qa_gate(&after, size, 0);
    validation::apply(&mut qa, &report);
    assert!(qa.passed, "{:?}", qa.reasons);
    for level in [0, 175] {
        let mut residual = after.clone();
        for y in 65..69 {
            for x in 80..83 {
                assert_eq!(source.get_pixel(x, y).0, [0; 3]);
                residual.put_pixel(x, y, Rgb([level; 3]));
            }
        }
        let report = validation::Audit::capture(&source, &page, &settings, 0).finish(&residual);
        assert!(
            report.remaining_values > 0,
            "Real zero stem at level {level} must block QA"
        );
        let mut qa = crate::experion_theme::run_qa_gate(&residual, size, 0);
        validation::apply(&mut qa, &report);
        assert!(!qa.passed);
    }
}

#[test]
fn boxed_status_preserves_source_signal_in_its_halo_without_a_neighboring_timer() {
    use ab_glyph::FontRef;
    use imageproc::drawing::draw_text_mut;
    let size = (360, 320);
    let mut source = RgbImage::from_pixel(size.0, size.1, Rgb([192; 3]));
    let font = FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
        .unwrap();
    draw_text_mut(&mut source, Rgb([150; 3]), 65, 100, 30., &font, "MSUO");
    for y in 95..149 {
        for x in 60..190 {
            if matches!(y, 95 | 148) || matches!(x, 60 | 189) {
                source.put_pixel(x, y, Rgb([150; 3]));
            }
        }
    }
    for top in [40, 76, 112, 148, 184, 220] {
        for y in top..top + 27 {
            for x in 202..206 {
                source.put_pixel(x, y, Rgb([95; 3]));
            }
        }
    }
    let mut page = Page::new(
        0,
        "neutral status".into(),
        Source::Image("unused.png".into()),
    );
    let mut badge = region(Kind::Status, "MSUO", bounds(60, 95, 130, 54, size));
    badge.remove = true;
    page.regions.push(badge);
    let mut s = settings();
    s.remove_dynamic_status = true;
    let reference = validation::Audit::capture(&source, &page, &s, 0);
    assert!(reference.static_points().contains(&(202, 112)));
    let after = clean(&DynamicImage::ImageRgb8(source.clone()), &page, &s);
    for top in [40, 76, 112, 148, 184, 220] {
        for y in top..top + 27 {
            for x in 202..206 {
                assert_eq!(after.get_pixel(x, y), source.get_pixel(x, y));
            }
        }
    }
    // MSUO remains legible inside a neutral compartment, just like MOS.
    let inner = image::imageops::crop_imm(&after, 64, 99, 122, 46).to_image();
    assert!(inner.pixels().any(|p| luma(p.0) < 170));
    assert!(inner.pixels().any(|p| luma(p.0) >= 190));
    let report = reference.finish(&after);
    assert_eq!(report.damaged_edges, 0);
    assert_eq!(report.remaining_status, 0);
    let reference = validation::Audit::capture(&source, &page, &s, 0);
    let mut missing_edge = after.clone();
    for x in 60..190 {
        missing_edge.put_pixel(x, 95, Rgb([192; 3]));
    }
    assert!(reference.finish(&missing_edge).damaged_edges > 0);
    let reference = validation::Audit::capture(&source, &page, &s, 0);
    let mut damaged = after;
    damaged.put_pixel(202, 112, Rgb([192; 3]));
    assert!(reference.finish(&damaged).damaged_edges > 0);
}
