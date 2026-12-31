use super::*;
use image::Rgb;
mod glyphs;

fn region(kind: Kind, text: &str, x: u32, y: u32, width: u32) -> Region {
    let remove = matches!(kind, Kind::Value | Kind::Status);
    Region {
        uid: crate::model::new_region_id(),
        kind,
        text: text.into(),
        rect: BoxN {
            x: x as f32 / 800.,
            y: y as f32 / 300.,
            w: width as f32 / 800.,
            h: 20. / 300.,
        },
        manual: false,
        remove,
        numeric_only: kind == Kind::Value,
        number_bbox: None,
        confidence: Some(0.998),
        independently_confirmed: true,
        removal_requested: remove,
        review_choice: None,
    }
}

fn canvas() -> (Page, RgbImage) {
    let page = Page::new(
        0,
        "fixture".into(),
        crate::model::Source::Image("unused".into()),
    );
    let img = RgbImage::from_pixel(800, 300, Rgb([192; 3]));
    (page, img)
}

fn paint(img: &mut RgbImage, x: u32, y: u32, width: u32, height: u32, gray: u8) {
    for i in x..x + width {
        for j in y..y + height {
            img.put_pixel(i, j, Rgb([gray; 3]));
        }
    }
}

#[test]
fn a_flat_field_cannot_override_damage_at_the_adjacent_units_rails() {
    let field = region(Kind::Value, "123.4", 100, 100, 60);
    let mut out = RgbImage::from_pixel(800, 300, Rgb([221; 3]));
    for j in [100, 120] {
        paint(&mut out, 95, j, 75, 1, 150);
    }
    let mut src = out.clone();
    paint(&mut src, 100, 101, 57, 19, 0);
    for x in (103..155).step_by(6) {
        paint(&mut src, x, 104, 1, 12, 192);
    }
    for (i, (background, stem, final_tone)) in [
        (156, 127, 192),
        (235, 150, 136),
        (218, 0, 0),
        (221, 130, 130),
    ]
    .into_iter()
    .enumerate()
    {
        let x = 157 + i as u32;
        paint(&mut src, x, 101, 1, 19, background);
        paint(&mut src, x, 106, 1, 8, stem);
        paint(&mut out, x, 106, 1, 8, final_tone);
    }
    let check =
        |a: &RgbImage, b: &RgbImage| evidence::verify(a, b, field.rect, field.kind, &field, None);
    assert_eq!(
        check(&src, &out).unwrap().1.method,
        "restored_readout_adjacent_ink"
    );
    for (i, j) in [(159, 102), (159, 117), (160, 101), (165, 119)] {
        let mut clipped = src.clone();
        clipped.put_pixel(i, j, Rgb([0; 3]));
        assert!(check(&clipped, &out).is_none(), "erased unit at ({i}, {j})");
        let mut residue = out.clone();
        residue.put_pixel(i, j, Rgb([0; 3]));
        assert!(check(&src, &residue).is_none(), "residue at ({i}, {j})");
    }
}

#[test]
fn tiny_fragment_requires_unchanged_ink_in_the_box_and_its_surroundings() {
    let (_, mut src) = canvas();
    let mut unit = region(Kind::Unit, "C", 120, 100, 2);
    unit.rect.h = 2. / 300.;
    unit.independently_confirmed = false;
    let check =
        |a: &RgbImage, b: &RgbImage, u: &Region| evidence::verify(a, b, u.rect, u.kind, u, None);
    assert!(check(&src, &src, &unit).is_none());
    for k in 0..6 {
        paint(&mut src, 118 + k, 98 + k, 1, 1, 32);
        if k < 5 {
            paint(&mut src, 119 + k, 98 + k, 1, 1, 70);
        }
    }
    let (decision, proof) = check(&src, &src, &unit).unwrap();
    assert_eq!(decision, OccurrenceResult::UnchangedFragment);
    assert_eq!((proof.samples, proof.matched), (36, 36));
    for (x, y) in [(120, 100), (123, 103), (118, 102)] {
        let mut changed = src.clone();
        changed.get_pixel_mut(x, y)[0] += 1;
        assert!(check(&src, &changed, &unit).is_none());
    }
    let mut hole = src.clone();
    paint(&mut hole, 120, 100, 2, 2, 192);
    assert!(check(&hole, &hole, &unit).is_none());
    unit.kind = Kind::Value;
    assert!(check(&src, &src, &unit).is_none());
    unit.kind = Kind::Unit;
    unit.manual = true;
    assert!(check(&src, &src, &unit).is_none());
    unit.manual = false;
    unit.independently_confirmed = true;
    assert!(check(&src, &src, &unit).is_none());
    unit.independently_confirmed = false;
    unit.rect.x = 0.;
    assert!(check(&src, &src, &unit).is_none());
}

#[test]
fn flat_field_check_requires_source_contrast_and_rejects_retained_ink() {
    for (bg, fg) in [(0, 220), (128, 0), (192, 56)] {
        let (_, mut source) = canvas();
        let field = region(Kind::Value, "0.00", 100, 100, 54);
        paint(&mut source, 100, 100, 54, 20, bg);
        paint(&mut source, 100, 102, 54, 2, fg);
        let output = source.clone();
        for x in [108, 120, 132] {
            paint(&mut source, x, 107, 5, 9, fg);
        }
        let check = |a, b| evidence::verify(a, b, field.rect, field.kind, &field, None);
        let (result, proof) = check(&source, &output).unwrap();
        assert_eq!(result, OccurrenceResult::Cleared);
        assert_eq!(proof.method, "flat_field_excluding_edge");
        assert!(check(&source, &source).is_none());
        assert!(check(&output, &output).is_none());
        let mut missed = output.clone();
        paint(&mut missed, 132, 107, 4, 7, fg);
        assert!(check(&source, &missed).is_none());
        let mut line = output.clone();
        paint(&mut line, 100, 110, 54, 2, fg);
        assert!(check(&source, &line).is_none());
        let mut ghost = output.clone();
        paint(&mut ghost, 132, 107, 4, 7, bg.abs_diff(24));
        assert!(check(&source, &ghost).is_none());
        let mut new_edge = output.clone();
        paint(&mut new_edge, 100, 104, 54, 1, fg);
        assert!(check(&source, &new_edge).is_none());
    }
}

#[test]
fn toolbar_icon_requires_the_actual_navigation_erase() {
    let (_, mut source) = canvas();
    let mut unit = region(Kind::Unit, "A", 540, 10, 18);
    unit.independently_confirmed = false;
    paint(&mut source, 540, 10, 18, 20, 221);
    let output = source.clone();
    for j in 15..25 {
        for i in 546..553 {
            source.put_pixel(i, j, Rgb([160, 174, 182]));
        }
    }
    let check = |nav, u: &Region| evidence::verify(&source, &output, u.rect, u.kind, u, nav);
    assert!(check(None, &unit).is_none());
    let other = region(Kind::Label, "nav", 500, 10, 24);
    assert!(check(Some(other.rect), &unit).is_none());
    let (result, proof) = check(Some(unit.rect), &unit).unwrap();
    assert_eq!(result, OccurrenceResult::Cleared);
    assert_eq!(proof.method, "station_navigation");
    unit.manual = true;
    assert!(check(Some(unit.rect), &unit).is_none());
}

#[test]
fn displaced_unit_suffix_cannot_pass_by_balancing_ink_counts() {
    let (_, mut src) = canvas();
    let unit = region(Kind::Unit, "Barg", 100, 100, 44);
    paint(&mut src, 109, 104, 9, 12, 65);
    paint(&mut src, 131, 104, 2, 12, 65);
    let mut dst = src.clone();
    paint(&mut dst, 132, 106, 1, 4, 221);
    let erased = sample(&src, &dst, unit.rect);
    assert!(!missing_unit_strokes("Barg", &erased));
    paint(&mut dst, 134, 106, 1, 4, 65);
    let moved = sample(&src, &dst, unit.rect);
    assert_eq!(moved.source, moved.dark_after);
    assert!(missing_unit_strokes("Barg", &moved));
    assert!(!missing_unit_strokes("%", &moved));
    assert!(!missing_unit_strokes("RUN", &moved));
    paint(&mut dst, 134, 106, 1, 4, 152);
    assert!(!missing_unit_strokes(
        "Barg",
        &sample(&src, &dst, unit.rect)
    ));
}

#[test]
fn partial_unit_loss_is_not_hidden_by_retained_majority_or_soft_fringe() {
    let (_, mut src) = canvas();
    let unit = region(Kind::Unit, "m3/h", 100, 100, 44);
    paint(&mut src, 109, 104, 13, 12, 65);
    let mut dst = src.clone();
    paint(&mut dst, 109, 106, 1, 8, 221);
    let ink = sample(&src, &dst, unit.rect);
    assert!(ink.retained * 10 > ink.source * 9);
    assert!(missing_unit_strokes("m3/h", &ink));
    assert!(missing_unit_strokes("barg", &ink));
    assert!(missing_unit_strokes("DegC", &ink));
    assert!(missing_unit_strokes("%", &ink));
    assert!(missing_unit_strokes("A", &ink));
    assert!(missing_unit_strokes("V", &ink));
    paint(&mut dst, 109, 106, 1, 8, 147);
    assert!(!missing_unit_strokes("%", &sample(&src, &dst, unit.rect)));
    paint(&mut src, 100, 100, 44, 20, 128);
    paint(&mut src, 109, 104, 13, 12, 65);
    assert!(!missing_unit_strokes("%", &sample(&src, &dst, unit.rect)));
}

#[test]
fn percent_after_zero_requires_both_rings_and_the_entire_slash() {
    let (mut page, mut src) = canvas();
    page.regions.push(region(Kind::Value, "10", 88, 100, 16));
    let unit = region(Kind::Unit, "%", 104, 100, 24);
    page.regions.push(unit.clone());
    // The OCR split crosses the zero. Its right stroke is inside the
    // unit box, but the actual percent starts after a blank column.
    paint(&mut src, 90, 102, 2, 16, 0);
    paint(&mut src, 99, 102, 10, 16, 0);
    paint(&mut src, 101, 104, 6, 12, 192);
    for (x, y) in [(110, 102), (120, 111)] {
        paint(&mut src, x, y, 7, 7, 0);
        paint(&mut src, x + 2, y + 2, 3, 3, 192);
    }
    for j in 0..16 {
        paint(&mut src, 122 - j / 2, 102 + j, 2, 1, 0);
    }
    let mut clean = src.clone();
    paint(&mut clean, 90, 102, 19, 16, 192);
    assert!(missing_unit_strokes("%", &sample(&src, &clean, unit.rect)));
    for case in 0..9 {
        let mut image = clean.clone();
        let mut source = src.clone();
        let mut reviewed = page.clone();
        match case {
            1 => paint(&mut image, 110, 103, 2, 5, 192),
            2 => paint(&mut image, 125, 112, 2, 5, 192),
            3 => paint(&mut image, 118, 110, 2, 1, 192),
            4 => reviewed.regions[0].independently_confirmed = false,
            5 => paint(&mut source, 101, 104, 6, 12, 0),
            6..=8 => {
                reviewed.regions.push(region(Kind::Unit, "%", 104, 100, 24));
                let text = if case == 8 { "20" } else { "10" };
                reviewed
                    .regions
                    .push(region(Kind::Value, text, 88, 100, 16));
                if case == 7 {
                    paint(&mut image, 118, 110, 2, 1, 192);
                }
            }
            _ => (),
        }
        let mut frame = FinalFrame {
            geometry: ImageGeometry::new((800, 300), (0, 0, 800, 300), 0., (800, 300)),
            report: Default::default(),
            qa: crate::experion_theme::run_qa_gate(&image, (800, 300), 0),
            safety_records: Vec::new(),
            image,
        };
        verify(
            &reviewed,
            &Settings::default().operational(),
            &source,
            &mut frame,
            &HashMap::new(),
        );
        let check = frame
            .qa
            .occurrences
            .iter()
            .find(|o| o.region_uid == unit.uid)
            .unwrap();
        if matches!(case, 0 | 6) {
            assert_eq!(check.result, OccurrenceResult::Preserved);
            assert_eq!(
                check.evidence.as_ref().unwrap().method,
                "percent_after_zero"
            );
        } else {
            assert_eq!(check.result, OccurrenceResult::LostUnit, "case {case}");
        }
    }
}

#[test]
fn a_guard_does_not_certify_the_ink_of_an_overlapping_unit() {
    for guard in [Kind::Tag, Kind::Protect, Kind::Unit] {
        let (mut page, mut original) = canvas();
        page.regions.push(region(Kind::Unit, "barg", 100, 100, 40));
        page.regions.push(region(guard, "barg", 100, 100, 40));
        for x in [106, 114, 122, 130] {
            paint(&mut original, x, 104, 3, 12, 28);
        }
        for erased in [0, 10, 40] {
            let mut image = original.clone();
            paint(&mut image, 100, 100, erased, 20, 192);
            let mut frame = FinalFrame {
                geometry: ImageGeometry::new((800, 300), (0, 0, 800, 300), 0., (800, 300)),
                report: Default::default(),
                qa: crate::experion_theme::run_qa_gate(&image, (800, 300), 0),
                safety_records: Vec::new(),
                image,
            };
            verify(
                &page,
                &Settings::default().operational(),
                &original,
                &mut frame,
                &HashMap::new(),
            );
            let expected = if erased == 0 {
                OccurrenceResult::Preserved
            } else {
                OccurrenceResult::LostUnit
            };
            assert!(!frame.qa.occurrences.is_empty());
            assert!(frame.qa.occurrences.iter().all(|o| o.result == expected));
            assert_eq!(frame.qa.integrity_violation().is_some(), erased != 0);
        }
    }
}

#[test]
fn unit_polarity_requires_matching_foreground_and_background() {
    let (_, mut source) = canvas();
    let unit = region(Kind::Unit, "%", 100, 100, 24);
    paint(&mut source, 100, 100, 24, 20, 120);
    let mut output = source.clone();
    paint(&mut output, 100, 100, 24, 20, 221);
    let blank = output.clone();
    for x in [105, 114] {
        paint(&mut source, x, 105, 5, 8, 227);
        paint(&mut output, x, 105, 5, 8, 0);
    }
    let check = |a, b| evidence::verify(a, b, unit.rect, unit.kind, &unit, None);
    assert_eq!(
        check(&source, &source).unwrap().1.method,
        "identical_luminance"
    );
    assert_eq!(
        check(&source, &output).unwrap().1.method,
        "inverted_strokes"
    );
    assert!(check(&source, &blank).is_none());
    assert!(check(&blank, &blank).is_none());
    let mut solid = blank.clone();
    paint(&mut solid, 100, 100, 24, 20, 0);
    assert!(check(&source, &solid).is_none());
    let mut partial = output.clone();
    paint(&mut partial, 105, 105, 2, 8, 221);
    assert!(check(&source, &partial).is_none());
}

#[test]
fn narrow_percent_rim_needs_an_adjacent_glyph_matching_the_source() {
    let (_, blank) = canvas();
    let unit = region(Kind::Unit, "%", 100, 100, 3);
    let mut output = blank.clone();
    paint(&mut output, 92, 106, 2, 2, 0);
    paint(&mut output, 97, 111, 2, 2, 0);
    for i in 0..7 {
        output.put_pixel(98 - i, 106 + i, Rgb([0; 3]));
    }
    let mut source = output.clone();
    for x in 100..103 {
        for y in 100..120 {
            source.put_pixel(x, y, Rgb([0, 191, 191]));
        }
    }
    let check = |a, b| evidence::verify(a, b, unit.rect, unit.kind, &unit, None);
    let (result, proof) = check(&source, &output).unwrap();
    assert_eq!(result, OccurrenceResult::Preserved);
    assert_eq!(proof.method, "adjacent_percent");
    assert!(check(&source, &blank).is_none());
    assert!(check(&blank, &output).is_none());
    let mut line = blank.clone();
    paint(&mut line, 93, 106, 2, 7, 0);
    assert!(check(&source, &line).is_none());
    let mut square = source.clone();
    paint(&mut square, 92, 106, 7, 7, 0);
    assert!(check(&square, &square).is_none());
    let mut hollow = square.clone();
    paint(&mut hollow, 93, 107, 5, 5, 192);
    assert!(check(&hollow, &hollow).is_none());
    let mut partial = output.clone();
    paint(&mut partial, 92, 106, 1, 2, 192);
    assert!(check(&source, &partial).is_none());
}

#[test]
fn prefix_yields_only_with_a_confirmed_number_gap_and_distinct_suffix() {
    let (mut page, mut img) = canvas();
    paint(&mut img, 105, 105, 13, 10, 0);
    for (number, composite) in [("1.0", "1.0 MSU"), ("-1.0", "-1.0 barg")] {
        let value = region(Kind::Value, number, 100, 100, 35);
        let label = region(Kind::Label, composite, 100, 100, 90);
        page.regions = vec![value.clone(), label.clone()];
        let mut render = Cow::Borrowed(&page);
        resolve(&img, &mut render, &Settings::default().operational());
        assert!(render.regions[1].rect.x >= 135. / 800.);
        assert_eq!(page.regions[1].rect, label.rect);
        assert_eq!(render.regions[1].uid, label.uid);
        for forbidden in ["1.01 MSU", "1.0-035", "1.0 PS-110", "1.0 12", "1.0"] {
            let mut other = label.clone();
            other.text = forbidden.into();
            assert!(suffix_box(&img, page.crop, &value, &other).is_none());
        }
        let mut explicit = label.clone();
        explicit.choose(crate::model::ReviewChoice::Keep);
        assert!(!label_can_yield(&explicit));
        let mut touching = img.clone();
        paint(&mut touching, 134, 105, 3, 10, 20);
        assert!(suffix_box(&touching, page.crop, &value, &label).is_none());
    }
    assert!(suffix_box(
        &img,
        page.crop,
        &region(Kind::Value, "7019", 100, 100, 35),
        &region(Kind::Label, "7019-035", 100, 100, 90)
    )
    .is_none());
}

#[test]
fn duplicate_status_is_scoped_to_the_same_text_in_the_same_place() {
    for (text, alt) in [("NORMAL", "NORMAI"), ("BAD", "B.AD"), ("OFF", "OFI")] {
        let mut target = region(Kind::Status, text, 100, 100, 110);
        let mut label = region(Kind::Label, alt, 103, 100, 99);
        target.confidence = Some(0.94);
        label.independently_confirmed = false;
        label.confidence = Some(if text == "NORMAL" { 0.95 } else { 0.85 });
        assert!(duplicate_status(&target, &label));
        label.rect.x += 0.15;
        assert!(!duplicate_status(&target, &label));
        label.rect = target.rect;
        label.text = "MOS".into();
        assert!(!duplicate_status(&target, &label));
        assert!(!label_can_yield(&label));
    }
}

#[test]
fn qa_measures_each_ink_footprint_even_when_unrelated_pixels_change() {
    let (mut page, mut img) = canvas();
    let value = region(Kind::Value, "1.0", 100, 100, 40);
    let unit = region(Kind::Unit, "barg", 145, 100, 50);
    let protected = region(Kind::Value, "7019", 300, 100, 40);
    let mut duplicate = region(Kind::Label, "1.0 MSU", 100, 100, 90);
    duplicate.confidence = Some(0.95);
    page.regions = vec![
        value,
        unit,
        protected,
        duplicate,
        region(Kind::Tag, "7019-035", 300, 100, 110),
    ];
    for x in [105, 150, 305] {
        paint(&mut img, x, 105, 12, 10, 20);
    }
    let mut out = img.clone();
    paint(&mut out, 150, 105, 12, 10, 221);
    let mut frame = FinalFrame {
        geometry: ImageGeometry::new((800, 300), (0, 0, 800, 300), 0., (800, 300)),
        report: Default::default(),
        qa: crate::experion_theme::run_qa_gate(&out, (800, 300), 0),
        safety_records: Vec::new(),
        image: out,
    };
    let settings = Settings::default().operational();
    verify(&page, &settings, &img, &mut frame, &HashMap::new());
    let q = &frame.qa;
    assert!(!q.passed);
    assert_eq!(q.occurrences.len(), 3);
    assert_eq!(q.occurrences[0].result, OccurrenceResult::Residual);
    assert_eq!(
        q.occurrences[0].overlapping_labels,
        vec![page.regions[3].uid]
    );
    assert_eq!(q.occurrences[1].result, OccurrenceResult::LostUnit);
    assert_eq!(q.occurrences[2].result, OccurrenceResult::Protected);
    assert_eq!(q.findings.len(), 2);
    frame.image = img.clone();
    paint(&mut frame.image, 105, 105, 12, 10, 221);
    frame.qa = crate::experion_theme::run_qa_gate(&frame.image, (800, 300), 0);
    verify(&page, &settings, &img, &mut frame, &HashMap::new());
    assert_eq!(frame.qa.occurrences[0].result, OccurrenceResult::Cleared);
    assert_eq!(frame.qa.occurrences[1].result, OccurrenceResult::Preserved);
    assert!(frame.qa.findings.is_empty());
}

#[test]
fn bright_states_require_local_evidence_and_never_modify_session_or_captions() {
    let (mut page, mut img) = canvas();
    paint(&mut img, 100, 95, 150, 30, 221);
    paint(&mut img, 188, 104, 48, 9, 30);
    let settings = Settings::default().operational();
    for (caption, word) in [
        ("RESET", "NONE"),
        ("MUL_GRP_SEL", "ALL"),
        ("MUL_ENABLE", "DISABLE"),
        ("SEQ STATUS", "TRIPPED"),
        ("XY-1545D-99", "NORMAL"),
        ("VAHH-1545D-99", "NORMAL"),
    ] {
        let kind = if caption.contains('-') {
            Kind::Tag
        } else {
            Kind::Label
        };
        let key = region(kind, caption, 125, 65, 118);
        let value = region(Kind::Label, word, 180, 100, 63);
        page.regions = vec![key.clone(), value.clone()];
        let mut render = Cow::Borrowed(&page);
        assert_eq!(
            resolve(&img, &mut render, &settings),
            vec![value.uid],
            "{word}"
        );
        assert!(render.regions[1].remove && !render.regions[1].manual);
        assert!(!render.regions[0].remove && !page.regions[1].remove);
        assert_eq!(page.regions[1].kind, Kind::Label);
        for guard in [Kind::Unit, Kind::Protect, Kind::Interlock, Kind::Alarm] {
            page.regions.push(region(guard, "protected", 110, 100, 20));
            assert!(resolve(&img, &mut Cow::Borrowed(&page), &settings).is_empty());
            page.regions.pop();
        }
        page.regions[1].choose(crate::model::ReviewChoice::Keep);
        assert!(resolve(&img, &mut Cow::Borrowed(&page), &settings).is_empty());
        page.regions = vec![value];
        assert!(resolve(&img, &mut Cow::Borrowed(&page), &settings).is_empty());
    }
}

#[test]
fn release_and_alarm_fields_require_local_context_and_keep_captions() {
    let (mut page, mut img) = canvas();
    let settings = Settings::default().operational();
    paint(&mut img, 300, 165, 150, 30, 221);
    paint(&mut img, 386, 172, 47, 12, 25);
    paint(&mut img, 300, 164, 150, 1, 35);
    for word in ["N RELSD", "N_RELSD", "NORMAL"] {
        let mut value = region(Kind::Label, word, 380, 170, 63);
        page.regions = if word == "NORMAL" {
            vec![
                region(Kind::Label, "And Alarmw ill be", 225, 103, 235),
                region(Kind::Label, "generated.", 225, 130, 88),
            ]
        } else {
            value.confidence = Some(0.958);
            value.independently_confirmed = false;
            vec![
                region(Kind::Tag, "XI-8888-76F", 340, 135, 103),
                region(Kind::Label, "RELEASE", 165, 170, 77),
            ]
        };
        page.regions.push(value.clone());
        let mut render = Cow::Borrowed(&page);
        assert_eq!(
            resolve(&img, &mut render, &settings),
            vec![value.uid],
            "{word}"
        );
        assert_eq!(&render.regions[..2], &page.regions[..2]);
        page.regions[1].text = "legend".into();
        assert!(resolve(&img, &mut Cow::Borrowed(&page), &settings).is_empty());
    }
}

#[test]
fn negative_permissive_needs_a_hand_switch_and_the_matching_row_caption() {
    let (mut page, mut img) = canvas();
    let settings = Settings::default().operational();
    paint(&mut img, 300, 165, 150, 30, 221);
    paint(&mut img, 365, 172, 74, 12, 25);
    paint(&mut img, 379, 193, 12, 2, 25);
    for text in ["N_PERM", "N PERM"] {
        let mut word = region(Kind::Label, text, 360, 170, 84);
        word.independently_confirmed = false;
        for variant in 0..7 {
            page.regions = vec![
                region(Kind::Tag, "HS-1111-96", 336, 135, 105),
                region(Kind::Label, "PERMISSIVE", 127, 170, 100),
                word.clone(),
            ];
            match variant {
                1 => page.regions[0].text = "XI-1111-96".into(),
                2 => page.regions[1].text = "PERMISSIVE NOTES".into(),
                3 => page.regions[2].manual = true,
                4 => page.regions[2].review_choice = Some(crate::model::ReviewChoice::Keep),
                5 => page.regions.push(region(Kind::Protect, "", 357, 170, 30)),
                6 => page.regions[2].confidence = Some(0.93),
                _ => (),
            }
            let mut render = Cow::Borrowed(&page);
            let changed = resolve(&img, &mut render, &settings);
            if variant == 0 {
                assert_eq!(changed, [word.uid]);
                assert_eq!(&render.regions[..2], &page.regions[..2]);
                assert!(render.regions[2].remove);
            } else {
                assert!(changed.is_empty(), "{text} variant {variant}");
                assert_eq!(render.regions, page.regions);
            }
        }
    }
}

#[test]
fn instrument_health_and_equipment_states_need_a_matching_readout() {
    let (mut page, mut img) = canvas();
    let settings = Settings::default().operational();
    paint(&mut img, 100, 95, 150, 30, 221);
    paint(&mut img, 186, 102, 47, 12, 25);
    paint(&mut img, 100, 94, 150, 1, 35);
    for (kind, caption, word) in [
        (Kind::Tag, "PAL-1000-09", "HEALTHY"),
        (Kind::Tag, "PDAH-1000-19", "HEALTHY"),
        (Kind::Tag, "XA-1000-01", "HEALTY"),
        (Kind::Tag, "SCA-1000-02", "AUTO"),
        (Kind::Tag, "SCA-1000-0;", "MAN"),
        (Kind::Tag, "XI-1000-02", "INACTVE"),
        (Kind::Tag, "TSHH-1000-03", "INACTVE"),
        (Kind::Tag, "HS-1000-88", "ICSS"),
        (Kind::Tag, "XAM-1000-01", "HEALTHY"),
        (Kind::Tag, "ZSF-1000-02", "HEALTHY"),
        (Kind::Tag, "ZIC-1000-02", "N CLOSE"),
        (Kind::Tag, "ZIC-1000-02", "N_CLOSE"),
        (Kind::Tag, "ZIO-1000-02", "N_OPEN"),
        (Kind::Label, "ENABLE AIRDRF", "ENABLE"),
        (Kind::Label, "ENABLE_AIRCMA", "ENABLE"),
        (Kind::Label, "AIRDRH_COMM_LOSS", "NORMAL"),
        (Kind::Label, "COMP07 COMM LOSS", "NORMAL"),
    ] {
        let key = region(kind, caption, 125, 65, 118);
        let mut value = region(Kind::Label, word, 180, 100, 63);
        value.independently_confirmed =
            !caption.starts_with("PDAH") && !matches!(word, "ICSS" | "N CLOSE" | "MAN" | "AUTO");
        page.regions = vec![key.clone(), value.clone()];
        if framed_status::controller_mode(word) {
            page.regions[0].text = "PI-1000-02".into();
            assert!(resolve(&img, &mut Cow::Borrowed(&page), &settings).is_empty());
            page.regions[0] = key.clone();
            let other = if word == "MAN" { "AUTO" } else { "MAN" };
            page.regions.push(region(Kind::Label, other, 106, 100, 52));
            assert!(resolve(&img, &mut Cow::Borrowed(&page), &settings).is_empty());
            page.regions.pop();
        }
        if word == "INACTVE" {
            page.regions[1].independently_confirmed = false;
            assert!(resolve(&img, &mut Cow::Borrowed(&page), &settings).is_empty());
            page.regions[1] = value.clone();
        }
        if word == "ENABLE" {
            let companion = format!("{}_COMM_LOSS", &caption[7..]);
            page.regions
                .push(region(Kind::Label, &companion, 100, 136, 142));
        }
        if word == "ICSS" {
            assert!(resolve(&img, &mut Cow::Borrowed(&page), &settings).is_empty());
            page.regions
                .push(region(Kind::Label, "CONTROL MODE", 102, 35, 144));
            page.regions[0].text = "XI-1000-88".into();
            assert!(resolve(&img, &mut Cow::Borrowed(&page), &settings).is_empty());
            page.regions[0] = key.clone();
        }
        if framed_status::limit_switch(word).is_some() {
            page.regions[0].text = if word == "N_OPEN" {
                "ZIC-1000-02"
            } else {
                "ZIO-1000-02"
            }
            .into();
            assert!(resolve(&img, &mut Cow::Borrowed(&page), &settings).is_empty());
            page.regions[0] = key.clone();
        }
        let mut render = Cow::Borrowed(&page);
        assert_eq!(
            resolve(&img, &mut render, &settings),
            vec![value.uid],
            "{caption}"
        );
        assert_eq!(render.regions[0], key);
        assert_eq!(page.regions[1], value);
        assert!(!resolve(
            &img,
            &mut Cow::Borrowed(&page),
            &Settings {
                remove_dynamic_status: false,
                ..settings.clone()
            }
        )
        .contains(&value.uid));
        let cleaned = clean(
            &image::DynamicImage::ImageRgb8(img.clone()),
            &page,
            &Settings {
                deskew: false,
                trim_system_chrome: false,
                ..Settings::default()
            },
        );
        for x in 100..250 {
            assert_eq!(img.get_pixel(x, 94), cleaned.get_pixel(x, 94));
            for y in 95..125 {
                assert_eq!(cleaned.get_pixel(x, y)[0], 221, "{caption} at {x},{y}");
            }
        }
        page.regions.push(region(Kind::Unit, "bar", 110, 98, 34));
        assert!(resolve(&img, &mut Cow::Borrowed(&page), &settings).is_empty());
        page.regions[0] = region(Kind::Label, "START COMMAND", 125, 65, 118);
        page.regions.pop();
        assert!(resolve(&img, &mut Cow::Borrowed(&page), &settings).is_empty());
    }
}

#[test]
fn normal_and_enable_captions_legends_and_commands_survive() {
    let (mut page, mut img) = canvas();
    let settings = Settings::default().operational();
    paint(&mut img, 100, 95, 150, 30, 221);
    paint(&mut img, 182, 105, 49, 11, 30);
    for word in ["NORMAL", "ENABLE"] {
        let fixed = region(Kind::Label, word, 180, 100, 63);
        for heading in [
            "LEGEND",
            "NORMAL",
            "ENABLE",
            "ENABLE BUTTON",
            "NORMAL OPERATION",
        ] {
            page.regions = vec![region(Kind::Label, heading, 125, 65, 118), fixed.clone()];
            let mut plan = Cow::Borrowed(&page);
            assert!(
                resolve(&img, &mut plan, &settings).is_empty(),
                "{word} under {heading}"
            );
            assert_eq!(plan.regions, page.regions);
        }
        let anchor = if word == "ENABLE" {
            "ENABLE DRYER"
        } else {
            "DRYER_COMM_LOSS"
        };
        page.regions = vec![
            region(Kind::Label, anchor, 125, 65, 118),
            fixed.clone(),
            region(Kind::Label, "DRYER_COMM_LOSS", 105, 135, 138),
            region(Kind::Label, "OPERATING RANGE", 107, 100, 68),
        ];
        // The text shares a bright area with a separate fixed label.
        assert!(resolve(&img, &mut Cow::Borrowed(&page), &settings).is_empty());
        page.regions.pop();
        let mut duplicate = fixed.clone();
        duplicate.uid = crate::model::new_region_id();
        duplicate.choose(crate::model::ReviewChoice::Keep);
        page.regions.push(duplicate);
        assert!(resolve(&img, &mut Cow::Borrowed(&page), &settings).is_empty());
        page.regions.pop();
        if word == "ENABLE" {
            page.regions[2].text = "OTHER_COMM_LOSS".into();
            assert!(resolve(&img, &mut Cow::Borrowed(&page), &settings).is_empty());
        }
    }
}

#[test]
fn compressor_order_requires_the_heading_and_every_letter_once() {
    let (mut page, mut img) = canvas();
    let settings = Settings::default().operational();
    paint(&mut img, 120, 110, 100, 30, 221);
    for x in [145, 160, 175, 190] {
        paint(&mut img, x, 118, 8, 13, 20);
    }
    let mut order = region(Kind::Label, "ABDC", 138, 115, 66);
    order.independently_confirmed = false;
    page.regions = vec![
        region(Kind::Label, "COMPRESSOR", 110, 60, 120),
        region(Kind::Label, "SEQUENCE", 124, 82, 92),
        order.clone(),
    ];
    let mut render = Cow::Borrowed(&page);
    assert_eq!(resolve(&img, &mut render, &settings), vec![order.uid]);
    assert_eq!(render.regions[..2], page.regions[..2]);
    assert_eq!(page.regions[2], order);
    for variant in 0..6 {
        let mut other = page.clone();
        match variant {
            0 => other.regions[2].text = "ABDA".into(),
            1 => other.regions[0].text = "VALVE".into(),
            2 => other.regions[1].text = "STATUS".into(),
            3 => other.regions[2].manual = true,
            4 => other.regions[2].choose(crate::model::ReviewChoice::Keep),
            _ => other.regions.push(region(Kind::Protect, "", 125, 115, 18)),
        }
        assert!(resolve(&img, &mut Cow::Borrowed(&other), &settings).is_empty());
    }
    page.regions = vec![
        region(Kind::Label, "COMPRESSOR SEQUENCE", 100, 82, 140),
        order,
    ];
    page.regions[1].text = "DCBA".into();
    assert_eq!(resolve(&img, &mut Cow::Borrowed(&page), &settings).len(), 1);
    paint(&mut img, 120, 110, 100, 30, 192);
    assert!(resolve(&img, &mut Cow::Borrowed(&page), &settings).is_empty());
}

#[test]
fn sequence_banner_only_loses_the_final_state_across_duplicate_tag_reads() {
    let (mut page, mut img) = canvas();
    paint(&mut img, 40, 90, 680, 40, 221);
    let full = region(
        Kind::Tag,
        "SEQ STATUS: SWLP PBE-4205C TRIPPED",
        50,
        100,
        500,
    );
    let duplicate = region(Kind::Tag, "SWLP PBE-4205C TRIPPED", 210, 100, 340);
    paint(&mut img, 50, 102, 388, 16, 12);
    let expected = img.clone();
    for i in 0..7 {
        paint(&mut img, 448 + i * 15, 105, 12, 10, 12);
    }
    page.regions = vec![full, duplicate];
    let mut cleaned = img.clone();
    let suffixes = super::super::sequence_status::erase(&mut cleaned, &page);
    assert_eq!(cleaned, expected);
    for (image, result) in [
        (cleaned, OccurrenceResult::Cleared),
        (img.clone(), OccurrenceResult::Residual),
    ] {
        let mut frame = FinalFrame {
            geometry: ImageGeometry::new((800, 300), (0, 0, 800, 300), 0., (800, 300)),
            report: Default::default(),
            qa: crate::experion_theme::run_qa_gate(&image, (800, 300), 0),
            safety_records: Vec::new(),
            image,
        };
        verify(
            &page,
            &Settings::default().operational(),
            &img,
            &mut frame,
            &suffixes,
        );
        assert_eq!(frame.qa.occurrences.len(), 1);
        assert_eq!(frame.qa.occurrences[0].result, result);
    }
    assert_eq!(page.regions[0].text, "SEQ STATUS: SWLP PBE-4205C TRIPPED");
    for variant in 0..6 {
        let mut blocked = page.clone();
        let mut untouched = img.clone();
        match variant {
            0 => blocked.regions[0].text = "TRIPPED STATUS".into(),
            1 => blocked.regions[0].text.push_str(" STATUS"),
            2 => blocked
                .regions
                .push(region(Kind::Protect, "", 460, 100, 20)),
            3 => blocked.regions[1].choose(crate::model::ReviewChoice::Keep),
            4 => paint(&mut untouched, 438, 102, 10, 16, 12),
            _ => paint(&mut untouched, 40, 90, 680, 40, 192),
        }
        let before = untouched.clone();
        super::super::sequence_status::erase(&mut untouched, &blocked);
        assert_eq!(untouched, before, "case {variant}");
    }
}

#[test]
fn duplicate_unit_cannot_protect_the_last_arc_of_a_zero() {
    let (mut page, mut img) = canvas();
    let v = region(Kind::Value, "0.0", 100, 100, 40);
    let mut y = region(Kind::Label, ") B arg", 130, 100, 57);
    y.confidence = Some(0.91);
    y.independently_confirmed = false;
    let u = region(Kind::Unit, "Barg", 140, 100, 47);
    page.regions = vec![v.clone(), y.clone(), u.clone()];
    paint(&mut img, 95, 95, 110, 30, 221);
    assert_eq!(clipped_unit(&img, &page, &v, &y), Some(u.rect));
    paint(&mut img, 139, 100, 1, 20, 0);
    assert_eq!(clipped_unit(&img, &page, &v, &y), None);
    paint(&mut img, 139, 100, 1, 20, 221);
    page.regions.pop();
    assert_eq!(clipped_unit(&img, &page, &v, &y), None);
}

#[test]
fn weak_terminal_y_only_yields_inside_an_authorized_duty_badge() {
    let (mut page, img) = canvas();
    let status = region(Kind::Status, "DTY", 100, 100, 66);
    let mut shadow = region(Kind::Label, "y", 137, 100, 22);
    shadow.confidence = Some(0.52);
    shadow.independently_confirmed = false;
    for v in 0..5 {
        page.regions = vec![status.clone(), shadow.clone()];
        match v {
            1 => page.regions[1].manual = true,
            2 => page.regions[1].confidence = Some(0.99),
            3 => page.regions[1].rect.x += 0.02,
            4 => page.regions[1].independently_confirmed = true,
            _ => {}
        }
        let mut render = Cow::Borrowed(&page);
        resolve(&img, &mut render, &Settings::default().operational());
        assert_eq!(render.regions.len(), if v == 0 { 1 } else { 2 });
        assert_eq!(page.regions.len(), 2);
    }
}

#[test]
fn automatic_mode_shadow_requires_a_blank_gap_and_a_unique_tile() {
    let (mut page, mut img) = canvas();
    paint(&mut img, 100, 95, 150, 30, 221);
    paint(&mut img, 180, 100, 20, 20, 128);
    paint(&mut img, 185, 103, 4, 14, 196);
    let mut old = region(Kind::Label, "M", 150, 100, 52);
    old.review_choice = Some(crate::model::ReviewChoice::Pending);
    let state = region(Kind::Status, "M", 180, 100, 20);
    page.regions = vec![old.clone(), state.clone()];
    let mut ok = page.clone();
    retire_mode_shadows(&img, &mut ok);
    assert_eq!(ok.regions, vec![state.clone()]);
    for variant in 0..4 {
        let mut blocked = page.clone();
        match variant {
            0 => blocked.regions[0].manual = true,
            1 => blocked
                .regions
                .push(region(Kind::Protect, "", 180, 100, 20)),
            2 => blocked
                .regions
                .push(region(Kind::Status, "M", 180, 100, 20)),
            _ => paint(&mut img, 160, 105, 4, 5, 10),
        }
        retire_mode_shadows(&img, &mut blocked);
        assert!(blocked.regions.iter().any(|r| r.uid == old.uid));
    }
}

#[test]
#[ignore = "local Marine release panel and alarm note review session"]
fn replay_section_and_alarm_fields() {
    let root = std::path::PathBuf::from(std::env::var_os("HMI_RELEASE_PANEL_FIXTURE").unwrap());
    let session =
        crate::session::load_validated_session(&root.join("review-session.pivision")).unwrap();
    let img = image::open(root.join("original-crop.png"))
        .unwrap()
        .to_rgb8();
    let page = &session.pages[0];
    let mut render = Cow::Borrowed(page);
    let ids = resolve(&img, &mut render, &session.settings);
    let mut detected = render
        .regions
        .iter()
        .filter(|r| ids.contains(&r.uid))
        .map(|r| r.text.replace(' ', "_"))
        .collect::<Vec<_>>();
    detected.sort();
    assert_eq!(
        detected,
        ["NORMAL", "NORMAL", "N_RELSD", "N_RELSD", "N_RELSD", "N_RELSD", "N_RELSD", "N_RELSD"]
    );
    for r in &page.regions {
        if r.text == "RELEASE" || r.text.starts_with("SECTION ") || r.text.contains("generated") {
            assert!(render.regions.contains(r));
        }
    }
}

#[test]
#[ignore = "local Topside 163 unmodified review session and PNG"]
fn replay_selector_and_alarm_fields() {
    let root = std::path::PathBuf::from(std::env::var_os("HMI_STATE_FIXTURE").unwrap());
    let session =
        crate::session::load_validated_session(&root.join("review-session.pivision")).unwrap();
    let img = image::open(root.join("original-crop.png"))
        .unwrap()
        .to_rgb8();
    let page = &session.pages[0];
    let mut render = Cow::Borrowed(page);
    let ids = resolve(&img, &mut render, &session.settings);
    let mut detected = render
        .regions
        .iter()
        .filter(|r| ids.contains(&r.uid))
        .map(|r| r.text.as_str())
        .collect::<Vec<_>>();
    detected.sort();
    assert_eq!(detected, vec!["ALL", "DISABLE", "NONE", "NORMAL", "NORMAL"]);
    assert!(page.regions.iter().any(|r| r.text == "NORMAI"));
    assert!(!render.regions.iter().any(|r| r.text == "NORMAI"));
}

#[test]
fn contextual_engineering_units_keep_their_stems_prefix_and_slash() {
    for (label, width, lost_x) in [("m", 20, 105), ("μS/cm", 80, 110), ("µS/cm", 80, 136)] {
        let (mut page, mut original) = canvas();
        page.regions
            .push(region(Kind::Unit, label, 100, 100, width));
        page.regions.push(region(Kind::Label, "M", 260, 100, 20));
        paint(&mut original, 100, 100, width, 20, 220);
        for x in if width == 20 {
            vec![105, 110, 115]
        } else {
            vec![110, 116, 130, 136, 148, 158, 166]
        } {
            paint(&mut original, x, 104, 2, 12, 28);
        }
        for damaged in [false, true] {
            let mut image = original.clone();
            if damaged {
                paint(&mut image, lost_x, 104, 2, 12, 220);
            }
            let mut frame = FinalFrame {
                geometry: ImageGeometry::new((800, 300), (0, 0, 800, 300), 0., (800, 300)),
                report: Default::default(),
                qa: crate::experion_theme::run_qa_gate(&image, (800, 300), 0),
                safety_records: Vec::new(),
                image,
            };
            verify(
                &page,
                &Settings::default().operational(),
                &original,
                &mut frame,
                &HashMap::new(),
            );
            assert_eq!(frame.qa.occurrences.len(), 1);
            let result = frame.qa.occurrences[0].result;
            assert_eq!(
                result,
                if damaged {
                    OccurrenceResult::LostUnit
                } else {
                    OccurrenceResult::Preserved
                },
                "{label}"
            );
            assert_eq!(frame.qa.passed, !damaged);
        }
    }
}

#[test]
fn faint_reading_needs_strokes_and_flat_complete_output() {
    let (_, mut original) = canvas();
    let mut field = region(Kind::Value, "2.00", 100, 100, 40);
    let output = original.clone();
    for x in [104, 114, 124] {
        for y in [104, 111] {
            paint(&mut original, x, y, 4, 3, 164);
        }
    }
    let check = |a, b, r: &Region| evidence::verify(a, b, r.rect, r.kind, r, None);
    let (result, proof) = check(&original, &output, &field).unwrap();
    assert_eq!(result, OccurrenceResult::Cleared);
    assert_eq!(proof.method, "faint_strokes_on_flat_field");
    let mut residual = output.clone();
    paint(&mut residual, 101, 106, 1, 4, 162);
    assert!(check(&original, &residual, &field).is_none());
    assert!(check(&original, &original, &field).is_none());
    assert!(check(&output, &output, &field).is_none());
    field.independently_confirmed = false;
    assert!(check(&original, &output, &field).is_none());
}
