//! Acceptance regressions for A01–A21; historical audit probes asserted the defects.
use crate::{export, inventory, model::*, processing, review};
use image::{Rgb, RgbImage};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
};

static FIXTURE: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "hmi-fix21-{}-{}",
            std::process::id(),
            FIXTURE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn ready(&self, name: &str, image: &RgbImage) -> Page {
        let path = self.0.join(format!("{name}.png"));
        image.save(&path).unwrap();
        let mut p = Page::new(0, name.into(), Source::Image(path));
        p.selected = true;
        p.confirm_crop();
        p.apply_ocr_result(vec![], 0., p.source.version().unwrap());
        p
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn region(kind: Kind, text: &str, rect: BoxN) -> Region {
    Region {
        uid: new_region_id(),
        removal_requested: false,
        kind,
        text: text.into(),
        rect,
        manual: false,
        remove: true,
        numeric_only: kind == Kind::Value,
        number_bbox: (kind == Kind::Value).then_some(rect),
        confidence: Some(1.),
        independently_confirmed: true,
        review_choice: None,
    }
}
fn settings() -> Settings {
    Settings {
        deskew: false,
        trim_system_chrome: false,
        clean_experion_controls: false,
        remove_colored_borders: false,
        ..Settings::default()
    }
}

#[test]
#[ignore = "Requires an explicitly supplied private review fixture"]
fn local_review_replay() {
    let root = PathBuf::from(std::env::var_os("HMI_TEST_REPLAY").unwrap());
    let mut page: Page =
        serde_json::from_slice(&std::fs::read(root.join("page.json")).unwrap()).unwrap();
    let version = page.source.version().unwrap();
    page.analyzed = true;
    page.pipeline_version = crate::versions::PAGE_ANALYSIS;
    page.analysis_source_version = Some(version);
    page.analysis_recognition = Some(crate::ocr::recognition_identity());
    let original = crate::ingest::load(&page.source, 3200).unwrap();
    let output = processing::render_final(&original, &page, &Settings::default());
    output.image.save(root.join("normalized.png")).unwrap();
    std::fs::write(
        root.join("qa.json"),
        serde_json::to_vec_pretty(&output.qa).unwrap(),
    )
    .unwrap();
    eprintln!("QA {:?}", output.qa);
    assert!(output.qa.passed);
}

#[test]
fn a15_inspection_baseline_suspends_explicit_removals_even_when_global_removal_is_off() {
    use ab_glyph::FontRef;
    let f = Fixture::new();
    let mut image = RgbImage::from_pixel(400, 200, Rgb([192; 3]));
    for y in 75..115 {
        for x in 70..300 {
            image.put_pixel(x, y, Rgb([221; 3]));
        }
    }
    let font =
        FontRef::try_from_slice(include_bytes!("../runtime/models/NotoSans-Regular.ttf")).unwrap();
    imageproc::drawing::draw_text_mut(&mut image, Rgb([20; 3]), 95, 80, 30., &font, "12.5 bar");
    let mut page = f.ready("baseline", &image);
    let mut r = region(
        Kind::Value,
        "12.5",
        BoxN {
            x: 94. / 400.,
            y: 80. / 200.,
            w: 61. / 400.,
            h: 32. / 200.,
        },
    );
    r.choose(ReviewChoice::Remove);
    page.regions = vec![r];
    let session = f.0.join("review.pivision");
    let s = Settings {
        remove_values: false,
        ..settings()
    };
    crate::session::write_session_file(&session, &[page], &s).unwrap();
    let out = f.0.join("inspection");
    crate::quality::inspect(&session, 1, &out, None).unwrap();
    let report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out.join("quality.json")).unwrap()).unwrap();
    assert_eq!(report["selected_numeric_values"], 1);
    assert!(report["pixels_changed_by_value_control"].as_u64().unwrap() > 0);
    assert_ne!(
        image::open(out.join("normalized.png")).unwrap(),
        image::open(out.join("values-preserved.png")).unwrap()
    );
}

#[test]
fn bundle_contains_lossless_preview_quality_100_jpg_and_literal_excel_tags_at_final_coordinates() {
    use calamine::Reader;
    use image::ImageEncoder;
    use std::io::{Cursor, Read};
    let f = Fixture::new();
    let mut image = RgbImage::from_fn(400, 200, |x, y| {
        let gray = if x % 17 == 0 || y % 19 == 0 {
            74
        } else {
            190 + (x % 13) as u8
        };
        Rgb([gray; 3])
    });
    // Cleanup is mandatory in product output. This readout must therefore have
    // real removable glyphs, rather than declaring a value over the grid image.
    for y in 58..92 {
        for x in 90..215 {
            image.put_pixel(x, y, Rgb([221; 3]));
        }
    }
    let font =
        ab_glyph::FontRef::try_from_slice(include_bytes!("../runtime/models/NotoSans-Regular.ttf"))
            .unwrap();
    imageproc::drawing::draw_text_mut(&mut image, Rgb([20; 3]), 100, 63, 18., &font, "12.5");
    imageproc::drawing::draw_text_mut(&mut image, Rgb([20; 3]), 177, 63, 18., &font, "bar");
    let mut page = f.ready("bundle", &image);
    page.label = "=SUM(1,2)".into();
    page.set_crop(BoxN {
        x: 0.1,
        y: 0.1,
        w: 0.8,
        h: 0.8,
    });
    page.confirm_crop();
    page.apply_ocr_result(vec![], 0., page.source.version().unwrap());
    page.regions = vec![
        region(
            Kind::Tag,
            "PT-1001",
            BoxN {
                x: 0.2,
                y: 0.27,
                w: 0.15,
                h: 0.03,
            },
        ),
        region(
            Kind::Value,
            "12.5",
            BoxN {
                x: 0.25,
                y: 0.315,
                w: 0.11,
                h: 0.1,
            },
        ),
        region(
            Kind::Unit,
            "bar",
            BoxN {
                x: 0.4425,
                y: 0.315,
                w: 0.08,
                h: 0.1,
            },
        ),
    ];
    let settings = Settings {
        remove_values: false,
        remove_dynamic_status: false,
        ..settings()
    };
    let frame = processing::render_final(&image::DynamicImage::ImageRgb8(image), &page, &settings);
    assert!(frame.qa.passed, "{:?}", frame.qa);
    let coordinate = frame.geometry.map_rect(page.regions[0].rect).unwrap();
    page.preview_pixels = Some(export::pixel_proof(&frame.image));
    let approval = export::review_configuration(&[page.clone()], &settings);
    let path = f.0.join("bundle.zip");
    let report = export::export_reviewed(
        vec![page],
        settings,
        &path,
        Arc::new(AtomicBool::new(false)),
        |_, _, _| {},
        &approval,
    )
    .unwrap();
    assert_eq!(report.format, OutputFormat::Both);
    assert_eq!(report.tags, 1);
    let mut archive = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let names: Vec<_> = archive
        .file_names()
        .map(Result::unwrap)
        .map(|n| n.into_owned())
        .collect();
    assert_eq!(names.len(), 3);
    let mut read = |name: &str| {
        let mut b = vec![];
        archive.by_name(name).unwrap().read_to_end(&mut b).unwrap();
        b
    };
    let png = read(names.iter().find(|n| n.ends_with(".png")).unwrap());
    assert!(
        image::load_from_memory(&png).unwrap().to_rgb8() == frame.image,
        "PNG must equal review pixels"
    );
    let jpg = read(names.iter().find(|n| n.ends_with(".jpg")).unwrap());
    let workbook = read("Tags.xlsx");
    let mut expected = vec![];
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut expected, 100);
    encoder
        .set_icc_profile(include_bytes!("../assets/sRGB.icc").to_vec())
        .unwrap();
    encoder
        .encode(
            frame.image.as_raw(),
            frame.image.width(),
            frame.image.height(),
            image::ExtendedColorType::Rgb8,
        )
        .unwrap();
    assert!(
        jpg == expected,
        "JPG must be quality 100 directly from final RGB"
    );
    let mut excel = calamine::Xlsx::new(Cursor::new(workbook.clone())).unwrap();
    let sheet = excel.worksheet_range("Tags").unwrap();
    assert_eq!(sheet.height(), 2);
    assert_eq!(sheet[(1, 0)], calamine::Data::String("=SUM(1,2)".into()));
    assert_eq!(sheet[(1, 1)], calamine::Data::String("PT-1001".into()));
    assert_eq!(sheet[(1, 2)], calamine::Data::String("12.5".into()));
    assert_eq!(sheet[(1, 3)], calamine::Data::String("bar".into()));
    let calamine::Data::Float(x) = sheet[(1, 4)] else {
        panic!("numeric output coordinate")
    };
    assert!((x - f64::from(coordinate.x)).abs() < 1e-6);
    let mut inner = zip::ZipArchive::new(Cursor::new(workbook)).unwrap();
    let mut xml = String::new();
    inner
        .by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(
        !xml.contains("<f>"),
        "Tag text must never become an Excel formula"
    );
}

#[test]
fn a08_shared_split_keeps_unit_across_session_reopen_and_gives_it_a_distinct_id() {
    let mut number = region(Kind::Value, "12.5 bar", BoxN::default());
    number.choose(ReviewChoice::Remove);
    let uid = number.uid;
    let unit = number.split_reading(
        "12.5".into(),
        "bar".into(),
        BoxN {
            x: 0.,
            y: 0.,
            w: 0.4,
            h: 0.1,
        },
        BoxN {
            x: 0.5,
            y: 0.,
            w: 0.2,
            h: 0.1,
        },
    );
    assert_ne!(uid, unit.uid);
    assert_eq!(uid, number.uid);
    let mut p = Page::new(0, "split".into(), Source::Image("unused.png".into()));
    p.regions = vec![number, unit];
    let mut loaded: Page = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
    loaded.normalize_loaded_session();
    assert!(loaded.regions[0].remove);
    assert!(!loaded.regions[1].remove);
    assert_eq!(loaded.regions[1].review_choice, Some(ReviewChoice::Keep));
}
#[test]
fn a09_existing_occurrence_decision_overrides_previous_keep() {
    let mut p = Page::new(0, "choice".into(), Source::Image("unused.png".into()));
    let mut r = region(Kind::Value, "12.5", BoxN::default());
    r.choose(ReviewChoice::Keep);
    p.regions.push(r);
    p.regions[0].choose(ReviewChoice::Remove);
    assert_eq!(
        processing::removal_action(&p.regions[0], &p, &settings()),
        "remove_value"
    );
    p.regions[0].choose(ReviewChoice::Keep);
    assert_eq!(
        processing::removal_action(&p.regions[0], &p, &settings()),
        "preserved"
    );
}

#[test]
fn a17_spreadsheet_safe_csv_and_typed_xlsx_preserve_literal_text_on_roundtrip() {
    let f = Fixture::new();
    let mut p = f.ready("formula", &RgbImage::from_pixel(80, 60, Rgb([192; 3])));
    for text in [
        "=1+1",
        "+SUM(A1:A2)",
        "-12.5",
        "@SUM(A1)",
        "\t=1+1",
        "  =1+1",
        "'literal",
        "''literal",
        "plain",
    ] {
        p.regions = vec![region(Kind::Label, text, BoxN::default())];
        let rows = inventory::collect(
            std::slice::from_ref(&p),
            &settings(),
            &AtomicBool::new(false),
            |_, _, _| {},
        )
        .unwrap();
        for format in ["csv", "xlsx", "json"] {
            let bytes = inventory::encode(&rows, format).unwrap();
            let decoded = inventory::decode(&bytes, format).unwrap();
            assert_eq!(decoded[0].text, text, "{format}: {text:?}");
            assert_eq!(decoded[0].region_uid, rows[0].region_uid);
            if format == "csv" {
                let mut reader = csv::Reader::from_reader(bytes.as_slice());
                let headers = reader.headers().unwrap().clone();
                let i = headers.iter().position(|s| s == "text").unwrap();
                let record = reader.records().next().unwrap().unwrap();
                if text.trim_start().starts_with(['=', '+', '-', '@'])
                    || text.starts_with(['\t', '\r', '\n', '\''])
                {
                    assert!(record[i].starts_with('\''));
                }
            }
            if format == "xlsx" {
                use std::io::Read;
                let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
                let mut sheet = String::new();
                zip.by_name("xl/worksheets/sheet1.xml")
                    .unwrap()
                    .read_to_string(&mut sheet)
                    .unwrap();
                assert!(
                    !sheet.contains("<f>"),
                    "Inventory text must never become executable formulas"
                );
            }
        }
    }
}

#[test]
fn red_psd_state_is_neutralized_with_its_letters_and_adjacent_valve_preserved() {
    let mut image = RgbImage::from_pixel(300, 150, Rgb([192; 3]));
    for x in 30..70 {
        for y in 40..60 {
            image.put_pixel(x, y, Rgb([220, 25, 25]));
        }
    }
    for x in 160..200 {
        for y in 40..60 {
            image.put_pixel(x, y, Rgb([220, 25, 25]));
        }
    }
    for y in 43..57 {
        image.put_pixel(45, y, Rgb([255; 3]));
        image.put_pixel(175, y, Rgb([255; 3]));
    }
    for x in 20..90 {
        image.put_pixel(x, 66, Rgb([70; 3]));
    }
    let mut p = Page::new(0, "seals".into(), Source::Image("unused.png".into()));
    p.regions = vec![
        region(
            Kind::Interlock,
            "PSD",
            BoxN {
                x: 0.1,
                y: 40. / 150.,
                w: 40. / 300.,
                h: 20. / 150.,
            },
        ),
        region(
            Kind::Interlock,
            "ESD",
            BoxN {
                x: 160. / 300.,
                y: 40. / 150.,
                w: 40. / 300.,
                h: 20. / 150.,
            },
        ),
    ];
    let snapshots = crate::safety::capture(&image, &p);
    let mut out = image.clone();
    let records = crate::safety::restore(&mut out, &snapshots, &Settings::default());
    assert_eq!(out.get_pixel(35, 45).0, [221; 3]);
    assert!(crate::pixel_ops::luma(out.get_pixel(45, 45).0) < 45);
    assert_eq!(out.get_pixel(165, 45).0, [221; 3]);
    assert!(crate::pixel_ops::luma(out.get_pixel(175, 45).0) < 45);
    assert_eq!(out.get_pixel(40, 66), image.get_pixel(40, 66));
    assert_eq!(records[0].action, "color_neutralized");
    assert_eq!(records[1].action, "color_neutralized");
    p.regions[0].choose(ReviewChoice::Keep);
    p.regions[1].choose(ReviewChoice::Keep);
    let protected = crate::safety::capture(&image, &p);
    let mut kept = image.clone();
    crate::safety::restore(&mut kept, &protected, &Settings::default());
    assert_eq!(kept, image, "A manual preservation remains authoritative");
}

#[test]
fn a01_reviewed_export_rejects_changed_source_before_reanalysis_and_publication() {
    let f = Fixture::new();
    let img = RgbImage::from_pixel(160, 100, Rgb([192; 3]));
    let p = f.ready("source", &img);
    let s = settings();
    let approval = export::review_configuration(std::slice::from_ref(&p), &s);
    RgbImage::from_pixel(161, 100, Rgb([192; 3]))
        .save(p.source.path())
        .unwrap();
    let zip = f.0.join("rejected.zip");
    let result = export::export_reviewed(
        vec![p],
        s,
        &zip,
        Arc::new(AtomicBool::new(false)),
        |_, _, _| {},
        &approval,
    );
    assert!(result.is_err());
    assert!(!zip.exists());
    assert!(!zip.with_extension("zip.partial").exists());
}
#[test]
fn a01_reviewed_export_rechecks_after_dispatch_and_rejects_policy_drift() {
    let f = Fixture::new();
    let img = RgbImage::from_pixel(160, 100, Rgb([192; 3]));
    let p = f.ready("dispatch", &img);
    let s = settings();
    let approval = export::review_configuration(std::slice::from_ref(&p), &s);
    let source = p.source.path().to_owned();
    let zip = f.0.join("race.zip");
    let result = export::export_reviewed(
        vec![p.clone()],
        s.clone(),
        &zip,
        Arc::new(AtomicBool::new(false)),
        |i, _, _| {
            if i == 0 {
                RgbImage::from_pixel(162, 100, Rgb([192; 3]))
                    .save(&source)
                    .unwrap();
            }
        },
        &approval,
    );
    assert!(result.is_err());
    assert!(!zip.exists());
    let mut changed = s;
    changed.remove_values = !changed.remove_values;
    assert!(export::export_reviewed(
        vec![p],
        changed,
        &zip,
        Arc::new(AtomicBool::new(false)),
        |_, _, _| {},
        &approval
    )
    .is_err());
}
#[test]
fn advisory_qa_mixed_batch_keeps_failed_qa_visible_and_exports_every_image() {
    let f = Fixture::new();
    let img = RgbImage::from_fn(400, 220, |x, y| {
        if (140..260).contains(&x) && (60..160).contains(&y) {
            Rgb([20; 3])
        } else {
            Rgb([192; 3])
        }
    });
    let mut p = f.ready("qa", &img);
    // Palette conversion legitimately removes color-only failures. Exercise
    // a real final cleanup-audit failure instead: valid overlapping readings
    // exceed the bounded source-reference budget. Both PNGs must still be present.
    p.regions = (0..160)
        .map(|_| {
            region(
                Kind::Value,
                "1",
                BoxN {
                    x: 0.35,
                    y: 60. / 220.,
                    w: 0.30,
                    h: 100. / 220.,
                },
            )
        })
        .collect();
    let s = settings();
    let frame = processing::render_final(&image::DynamicImage::ImageRgb8(img), &p, &s);
    assert!(!frame.qa.passed);
    assert!(frame.qa.cleanup_audit_limited);
    let zip = f.0.join("qa.zip");
    let mut clean = f.ready("clean", &RgbImage::from_pixel(400, 220, Rgb([192; 3])));
    clean.id = 1;
    p.preview_pixels = Some(export::pixel_proof(&frame.image));
    let original = crate::ingest::load_native(&clean.source).unwrap();
    clean.preview_pixels = Some(export::pixel_proof(
        &processing::render_final(&original, &clean, &s).image,
    ));
    let pages = vec![p, clean];
    let key = export::review_configuration(&pages, &s);
    let report =
        export::export_reviewed(pages, s, &zip, Default::default(), |_, _, _| {}, &key).unwrap();
    assert_eq!(
        (report.exported, report.requested, report.failed),
        (2, 2, 0)
    );
    assert_eq!(report.qa_warning_screens, 1);
    assert!(report
        .warnings
        .iter()
        .any(|w| w.contains("qa") && w.contains("amostragem")));
    assert!(!zip.with_extension("zip.partial").exists());
    let mut archive = zip::ZipArchive::new(std::fs::File::open(zip).unwrap()).unwrap();
    assert_eq!(archive.len(), 5);
    assert!(archive.by_name("Tags.xlsx").is_ok());
    let mut png = Vec::new();
    use std::io::Read;
    archive.by_index(1).unwrap().read_to_end(&mut png).unwrap();
    assert_eq!(
        image::load_from_memory(&png).unwrap().to_rgb8(),
        frame.image
    );
}

#[test]
fn advisory_qa_pending_region_can_be_exported_from_a_valid_session_without_clearing_it() {
    let f = Fixture::new();
    let mut p = f.ready("pending", &RgbImage::from_pixel(180, 120, Rgb([192; 3])));
    let mut label = region(Kind::Label, "ASUO", BoxN::default());
    label.review_choice = Some(ReviewChoice::Pending);
    label.remove = false;
    p.regions.push(label);
    let settings = settings();
    let session = f.0.join("input.pivision");
    let zip = f.0.join("pending.zip");
    let original = crate::ingest::load_native(&p.source).unwrap();
    p.preview_pixels = Some(export::pixel_proof(
        &processing::render_final(&original, &p, &settings).image,
    ));
    let pages = vec![p];
    crate::session::write_session_file(&session, &pages, &settings).unwrap();
    assert!(crate::cli::export_session(&session, &zip).is_err());
    assert!(!zip.exists());
    let workflow = crate::session::Workflow {
        approval: Some(export::review_configuration(&pages, &settings)),
        step: 3,
        reached: 3,
    };
    crate::session::write_session_with_workflow(&session, &pages, &settings, Some(workflow))
        .unwrap();
    let saved = std::fs::read(&session).unwrap();
    let loaded = crate::session::load_validated_session(&session).unwrap();
    assert_eq!(
        crate::worker::regional_issues(&loaded.pages[0], &settings).len(),
        1
    );
    crate::cli::export_session(&session, &zip).unwrap();
    assert_eq!(saved, std::fs::read(&session).unwrap());
    assert!(zip.is_file());
    assert!(crate::cli::export_session(&session, &zip).is_err());
}

/// Local integration check for a batch containing both clean and flagged displays.
/// No review decisions or approvals are persisted back into the input project.
#[test]
#[ignore = "requires a local mixed QA session and a new output directory"]
fn local_mixed_qa_export() -> anyhow::Result<()> {
    use crate::worker;
    let input = PathBuf::from(std::env::var_os("HMI_TEST_QA_SESSION").unwrap());
    let output = PathBuf::from(std::env::var_os("HMI_TEST_QA_OUTPUT").unwrap());
    let session = crate::session::load_validated_session(&input)?;
    let settings = session.settings;
    let pages = selected_pages(&session.pages);
    std::fs::create_dir(&output)?;
    let cancel = Arc::new(AtomicBool::new(false));
    let mut prepared = Vec::new();
    let mut previews = Vec::new();
    let mut flagged = 0;
    for mut page in pages {
        assert!(page.confirm_crop());
        let job = worker::PreparationJob {
            ticket: page.id as u64,
            input: worker::preparation_key(&page, &settings)?,
            page: Box::new(page),
            settings: settings.clone(),
            focused: false,
            cancel: cancel.clone(),
        };
        let result = worker::prepare_for_review(job, &mut None, &mut None)?;
        let qa = result.qa.unwrap();
        let page = *result.page;
        let pending = worker::regional_issues(&page, &settings).len();
        if !qa.passed || pending > 0 {
            flagged += 1;
        }
        eprintln!("{} · QA={} · pending={pending}", page.label, qa.passed);
        previews.push(worker::PreparedValidation {
            page_id: page.id,
            configuration: result.configuration,
            qa,
        });
        prepared.push(page);
    }
    assert!(flagged > 0 && flagged < prepared.len());
    let batch = worker::validate_review(prepared, &settings, &cancel, previews, |_, _, _| {})?;
    assert!(!batch.issues.is_empty());
    let report = export::export_reviewed(
        batch.pages,
        settings,
        &output.join("displays.zip"),
        cancel,
        |i, n, _| eprintln!("Export {i}/{n}"),
        &batch.configuration,
    )?;
    std::fs::write(
        output.join("report.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    assert_eq!(report.exported, report.requested);
    assert_eq!(report.failed, 0);
    assert_eq!(report.qa_warning_screens, flagged);
    Ok(())
}

#[test]
fn a03_analysis_pending_survives_ocr_session_and_legacy_flags_but_unsolicited_doubt_is_informational(
) {
    let mut p = Page::new(0, "pending".into(), Source::Image("unused.png".into()));
    let mut r = region(Kind::Value, "", BoxN::default());
    r.numeric_only = false;
    r.manual = true;
    r.choose(ReviewChoice::Remove);
    p.regions.push(r);
    p.replace_ocr_regions(vec![]);
    assert_eq!(review::choice(&p, 0, &settings()), ReviewChoice::Pending);
    assert_eq!(crate::worker::regional_issues(&p, &settings()).len(), 1);
    assert!(export::validate_for_export(std::slice::from_ref(&p), &settings()).is_empty());
    let mut loaded: Page = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
    loaded.normalize_loaded_session();
    assert!(loaded.regions[0].removal_requested);
    assert_eq!(
        review::choice(&loaded, 0, &settings()),
        ReviewChoice::Pending
    );
    let uid = loaded.regions[0].uid;
    assert!(
        !loaded.regions[0].confirm_analysis(),
        "An empty generic mask cannot be confirmed"
    );
    // The operator corrects the classification; no Keep/Remove choice is needed.
    loaded.regions[0].kind = Kind::Label;
    loaded.regions[0].text = "STATIC LABEL".into();
    loaded.regions[0].refresh_numeric_confirmation();
    assert!(loaded.regions[0].confirm_analysis());
    assert_eq!(loaded.regions[0].uid, uid);
    assert!(!loaded.regions[0].remove);
    assert!(export::validate_for_export(&[loaded], &settings()).is_empty());

    // Clearing legacy intent flags cannot erase an actual failed-analysis state.
    p.regions[0].removal_requested = false;
    let legacy_disabled = Settings {
        remove_values: false,
        remove_dynamic_status: false,
        ..settings()
    };
    assert_eq!(
        review::choice(&p, 0, &legacy_disabled),
        ReviewChoice::Pending
    );
    assert_eq!(
        crate::worker::regional_issues(&p, &legacy_disabled).len(),
        1
    );
    assert!(export::validate_for_export(&[p], &legacy_disabled).is_empty());

    // A weak, unrequested OCR hypothesis has never entered analysis Pending.
    let mut weak = region(Kind::Value, "?", BoxN::default());
    weak.remove = false;
    weak.numeric_only = false;
    weak.number_bbox = None;
    weak.confidence = Some(0.35);
    weak.independently_confirmed = false;
    let mut informational = Page::new(0, "weak OCR".into(), Source::Image("unused.png".into()));
    informational.regions = vec![weak];
    assert_eq!(
        review::choice(&informational, 0, &settings()),
        ReviewChoice::Keep
    );
    assert!(export::validate_for_export(&[informational], &settings()).is_empty());
}
#[test]
fn a04_stale_inventory_cannot_replace_a_protection_at_the_same_bounds() {
    let f = Fixture::new();
    let mut p = f.ready("identity", &RgbImage::from_pixel(80, 60, Rgb([192; 3])));
    p.regions = vec![
        region(Kind::Value, "12.5", BoxN::default()),
        region(Kind::Protect, "KEEP", BoxN::default()),
    ];
    let rows = inventory::collect(
        std::slice::from_ref(&p),
        &settings(),
        &AtomicBool::new(false),
        |_, _, _| {},
    )
    .unwrap();
    p.regions.remove(0);
    let before = p.regions[0].clone();
    assert!(inventory::apply(
        &rows[..1],
        std::slice::from_ref(&p),
        &AtomicBool::new(false)
    )
    .is_err());
    assert_eq!(p.regions[0], before);
    let mut reordered = vec![region(Kind::Label, "Other", BoxN::default())];
    reordered.extend(p.regions.clone());
    p.regions = reordered;
    assert!(inventory::apply(&rows[1..], &[p], &AtomicBool::new(false)).is_ok());
}
#[test]
fn a05_rotated_inventory_translation_and_resize_do_not_expand_masks() {
    for angle in [0., 1., -1., 2.5, -2.5, 5., -5.] {
        let g = processing::ImageGeometry::new((800, 400), (0, 0, 800, 400), angle, (3072, 1806));
        let mut source = BoxN {
            x: 0.2,
            y: 0.3,
            w: 0.2,
            h: 0.04,
        };
        for _ in 0..5 {
            let mut target = g.map_rect(source).unwrap();
            target.x += 0.005;
            let next = g.unmap_edit(source, target).unwrap();
            assert!(
                (next.w - source.w).abs() < 1e-6 && (next.h - source.h).abs() < 1e-6,
                "{angle}"
            );
            source = next;
        }
        let mut target = g.map_rect(source).unwrap();
        target.w *= 1.05;
        target.h *= 1.03;
        let resized = g.unmap_edit(source, target).unwrap();
        let projected = g.map_rect(resized).unwrap();
        for d in [
            target.x - projected.x,
            target.y - projected.y,
            target.w - projected.w,
            target.h - projected.h,
        ] {
            assert!(d.abs() < 1e-5, "{angle}: {d}");
        }
    }
}
