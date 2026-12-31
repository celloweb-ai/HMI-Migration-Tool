use super::*;

fn verify_glyph(
    source: &RgbImage,
    output: RgbImage,
    glyph: Region,
) -> crate::experion_theme::QaGateReport {
    let mut page = Page::new(
        0,
        "glyph".into(),
        crate::model::Source::Image("unused".into()),
    );
    page.regions.push(glyph);
    let mut frame = FinalFrame {
        geometry: ImageGeometry::new((800, 300), (0, 0, 800, 300), 0., (800, 300)),
        report: Default::default(),
        qa: crate::experion_theme::run_qa_gate(&output, (800, 300), 0),
        safety_records: Vec::new(),
        image: output,
    };
    verify(
        &page,
        &Settings::default().operational(),
        source,
        &mut frame,
        &HashMap::new(),
    );
    assert_eq!(frame.qa.occurrences.len(), 1);
    frame.qa
}

fn draw(text: &str) -> RgbImage {
    let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
        "../../../../runtime/models/NotoSans-Regular.ttf"
    ))
    .unwrap();
    let (_, mut source) = canvas();
    paint(&mut source, 90, 90, 75, 40, 221);
    imageproc::drawing::draw_text_mut(&mut source, Rgb([25; 3]), 102, 99, 21., &font, text);
    source
}

#[test]
fn progressive_unit_damage_stays_blocked_after_the_first_stroke_loss() {
    for text in ["A", "V", "%", "bar"] {
        let source = draw(text);
        let unit = region(Kind::Unit, text, 100, 100, 44);
        let mut blocked = false;
        for cols in 0..=44 {
            let mut image = source.clone();
            paint(&mut image, 100, 100, cols, 20, 221);
            let qa = verify_glyph(&source, image, unit.clone());
            let result = qa.occurrences[0].result;
            if cols == 0 {
                assert_eq!(result, OccurrenceResult::Preserved);
            }
            if blocked || cols >= 7 {
                assert_eq!(result, OccurrenceResult::LostUnit, "{text} {cols}");
                assert!(qa.integrity_violation().is_some());
                assert!(!qa.passed);
            }
            blocked = result == OccurrenceResult::LostUnit;
        }
    }
}

#[test]
fn a_single_crossbar_loss_does_not_pass_as_an_intact_electrical_unit() {
    let (_, mut source) = canvas();
    let unit = region(Kind::Unit, "A", 100, 100, 18);
    for x in [104, 112] {
        paint(&mut source, x, 104, 2, 12, 30);
    }
    paint(&mut source, 106, 110, 6, 1, 30);
    let mut output = source.clone();
    paint(&mut output, 106, 110, 6, 1, 192);
    let qa = verify_glyph(&source, output, unit);
    assert_eq!(qa.occurrences[0].result, OccurrenceResult::LostUnit);
}

#[test]
fn printed_and_active_limits_measure_both_letters() {
    for kind in [Kind::Alarm, Kind::ActiveAlarm] {
        for text in ["L", "LL", "H", "HH"] {
            let source = draw(text);
            let limit = region(kind, text, 100, 100, 44);
            let qa = verify_glyph(&source, source.clone(), limit.clone());
            assert_eq!(qa.occurrences[0].result, OccurrenceResult::Preserved);
            let proof = qa.occurrences[0].evidence.as_ref().unwrap();
            assert_eq!(proof.samples, proof.matched);
            for columns in [12, 44] {
                let mut image = source.clone();
                paint(&mut image, 100, 100, columns, 20, 221);
                let qa = verify_glyph(&source, image, limit.clone());
                assert_eq!(
                    qa.occurrences[0].result,
                    OccurrenceResult::LostAlarm,
                    "{kind:?} {text} {columns}"
                );
                assert!(!qa.passed);
                assert_eq!(
                    qa.integrity_violation(),
                    Some(crate::experion_theme::ALARM_STROKE_LOSS)
                );
            }
        }
    }
}

#[test]
fn inverted_limits_require_the_bright_strokes_to_be_retained_in_black() {
    let (_, mut source) = canvas();
    let mut output = source.clone();
    paint(&mut source, 100, 100, 32, 20, 125);
    for x in [107, 117] {
        for (img, gray) in [(&mut source, 220), (&mut output, 25)] {
            paint(img, x, 104, 2, 12, gray);
            paint(img, x + 2, 114, 5, 2, gray);
        }
    }
    let ll = region(Kind::ActiveAlarm, "LL", 100, 100, 32);
    let qa = verify_glyph(&source, output.clone(), ll.clone());
    let o = &qa.occurrences[0];
    assert_eq!(o.result, OccurrenceResult::Preserved);
    assert_eq!(
        o.evidence.as_ref().unwrap().method,
        "alarm_inverted_strokes"
    );
    paint(&mut output, 116, 100, 16, 20, 192);
    let qa = verify_glyph(&source, output, ll.clone());
    assert_eq!(qa.occurrences[0].result, OccurrenceResult::LostAlarm);
    let mut tiled = source.clone();
    paint(&mut tiled, 116, 100, 16, 20, 125);
    let qa = verify_glyph(&source, tiled, ll);
    assert_eq!(qa.occurrences[0].result, OccurrenceResult::LostAlarm);
}

#[test]
fn no_ink_cannot_certify_an_alarm_or_manufacture_a_loss() {
    let (_, source) = canvas();
    let limit = region(Kind::Alarm, "L", 100, 100, 22);
    let qa = verify_glyph(&source, source.clone(), limit.clone());
    assert_eq!(qa.occurrences[0].result, OccurrenceResult::Inconclusive);
    assert!(qa.integrity_violation().is_none());
    let (mut page, _) = canvas();
    let id = limit.uid;
    page.regions.push(limit);
    for checks in [qa.occurrences.as_slice(), &[]] {
        let actions = actions::AppliedActions::from_checks(
            &page,
            &Settings::default().operational(),
            checks,
            &[],
        );
        assert!(actions.0[&id].unverified);
    }
}
