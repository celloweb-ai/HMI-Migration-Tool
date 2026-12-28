use super::*;
use image::Rgb;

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
