//! Local reference documents stay outside Git; the public CI uses synthetic fixtures.
use super::*;
use anyhow::{Context, Result};
use image::GenericImageView;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Arc},
};

fn paths() -> Result<(PathBuf, PathBuf, PathBuf)> {
    let root =
        PathBuf::from(std::env::var_os("HMI_V12_DATA_ROOT").context("Set HMI_V12_DATA_ROOT")?);
    let reference = PathBuf::from(
        std::env::var_os("HMI_V12_REFERENCE_ROOT").context("Set HMI_V12_REFERENCE_ROOT")?,
    );
    let output =
        PathBuf::from(std::env::var_os("HMI_V12_OUTPUT_ROOT").context("Set HMI_V12_OUTPUT_ROOT")?);
    fs::create_dir_all(&output)?;
    Ok((root, reference, output))
}

fn reference_page(root: &Path, sample: &serde_json::Value) -> Result<(Page, Settings)> {
    let sid = sample["id"].as_str().context("sample id")?;
    let metadata: serde_json::Value = serde_json::from_slice(&fs::read(
        root.join("app-baseline").join(sid).join("complete.json"),
    )?)?;
    let path = root.join(sample["image"].as_str().context("image")?);
    let mut page = Page::new(0, sid.into(), crate::model::Source::Image(path));
    page.selected = true;
    page.regions = serde_json::from_value(metadata["regions"].clone())?;
    page.analyzed = true;
    page.analysis_crop = Some(page.crop);
    anyhow::ensure!(page.confirm_crop(), "Cannot confirm reference crop");
    Ok((page, serde_json::from_value(metadata["settings"].clone())?))
}

#[test]
#[ignore = "requires the private frozen v12 reference screens"]
fn v12_native_and_final_match_validated_candidate() -> Result<()> {
    let (root, reference, output) = paths()?;
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("manifest.json"))?)?;
    let mut reports = Vec::new();
    for sample in manifest["samples"]
        .as_array()
        .context("samples")?
        .iter()
        .filter(|s| s["split"] != "train")
    {
        let sid = sample["id"].as_str().context("sample id")?;
        let split = sample["split"].as_str().context("sample split")?;
        let (page, settings) = reference_page(&root, sample)?;
        let original = crate::ingest::load_native(&page.source)?;
        let page = operational_page(&original, &page);
        let settings = settings.operational();
        let folder = output.join(sid);
        fs::create_dir_all(&folder)?;
        let native = clean_with_geometry_impl(&original, &page, &settings, None, true);
        let expected_native = image::open(
            reference
                .join(format!("comparison-{split}"))
                .join(sid)
                .join("candidate-native.png"),
        )?
        .to_rgb8();
        let native_differences = native
            .image
            .pixels()
            .zip(expected_native.pixels())
            .filter(|(a, b)| a != b)
            .count();
        native.image.save(folder.join("native.png"))?;
        anyhow::ensure!(
            native.image.dimensions() == expected_native.dimensions(),
            "Native dimensions changed: {sid}"
        );
        let native_report = native
            .neutral_fill
            .clone()
            .context("Missing embedded model stage")?;
        anyhow::ensure!(
            native_report.error.is_none(),
            "Model stage failed: {:?}",
            native_report.error
        );
        let frame = render_final(&original, &page, &settings);
        frame.image.save(folder.join("final.png"))?;
        let expected = image::open(
            reference
                .join(format!("comparison-{split}"))
                .join(sid)
                .join("candidate-final.png"),
        )?
        .to_rgb8();
        let final_differences = frame
            .image
            .pixels()
            .zip(expected.pixels())
            .filter(|(a, b)| a != b)
            .count();
        let reused = frame
            .report
            .neutral_fill
            .as_ref()
            .context("Missing render model report")?;
        anyhow::ensure!(reused.error.is_none(), "Render model stage failed");
        anyhow::ensure!(
            reused.inferences == 0 && reused.cache_hits == reused.eligible,
            "Repeat render duplicated inference: {sid}"
        );
        reports.push(serde_json::json!({"screen":sid,"split":split,"native_pixel_differences":native_differences,
            "final_pixel_differences":final_differences,"dimensions":frame.image.dimensions(),
            "first_model_report":native_report,"repeated_model_report":reused,"qa_passed":frame.qa.passed}));
        eprintln!("v12 reference {sid}: native={native_differences}, final={final_differences}");
    }
    fs::write(
        output.join("reference-parity.json"),
        serde_json::to_vec_pretty(&reports)?,
    )?;
    anyhow::ensure!(
        reports.len() == 40,
        "Expected all 40 validation/test screens"
    );
    anyhow::ensure!(
        reports
            .iter()
            .all(|r| r["native_pixel_differences"] == 0 && r["final_pixel_differences"] == 0),
        "Embedded application output differs from the validated v12 prototype"
    );
    Ok(())
}

fn assert_archive(
    path: &Path,
    preview: &RgbImage,
    expected_tags: &[crate::export::TagRow],
) -> Result<serde_json::Value> {
    let mut zip = zip::ZipArchive::new(fs::File::open(path)?)?;
    let names: Vec<_> = zip
        .file_names()
        .map(|name| name.map(|n| n.into_owned()))
        .collect::<std::result::Result<_, _>>()?;
    let png = names
        .iter()
        .find(|n| n.ends_with(".png"))
        .context("Missing PNG")?;
    let jpg = names
        .iter()
        .find(|n| n.ends_with(".jpg"))
        .context("Missing JPG")?;
    let mut bytes = Vec::new();
    zip.by_name(png)?.read_to_end(&mut bytes)?;
    anyhow::ensure!(
        image::load_from_memory(&bytes)?.to_rgb8() == *preview,
        "ZIP PNG differs from review preview"
    );
    anyhow::ensure!(
        preview.pixels().all(|p| p[0] == p[1] && p[1] == p[2]),
        "The normalized PNG contains chromatic pixels"
    );
    bytes.clear();
    zip.by_name(jpg)?.read_to_end(&mut bytes)?;
    anyhow::ensure!(
        image::load_from_memory(&bytes)?.dimensions() == preview.dimensions(),
        "JPEG dimensions differ"
    );
    anyhow::ensure!(
        image::load_from_memory(&bytes)?
            .to_rgb8()
            .pixels()
            .all(|p| p[0] == p[1] && p[1] == p[2]),
        "The JPEG contains chromatic pixels"
    );
    bytes.clear();
    zip.by_name("Tags.xlsx")?.read_to_end(&mut bytes)?;
    use calamine::{DataType, Reader};
    let mut workbook: calamine::Xlsx<_> =
        calamine::open_workbook_from_rs(std::io::Cursor::new(bytes))?;
    let sheet = workbook.worksheet_range("Tags")?;
    anyhow::ensure!(
        sheet.height() == expected_tags.len() + 1,
        "Workbook tag row count differs"
    );
    anyhow::ensure!(sheet.width() == 14, "Workbook columns differ");
    let occurrences = workbook.worksheet_range("Ocorrências")?;
    anyhow::ensure!(
        occurrences.height() == sheet.height() && occurrences.width() == 6,
        "Occurrence sheet dimensions differ"
    );
    for (index, (row, tag)) in occurrences.rows().skip(1).zip(expected_tags).enumerate() {
        anyhow::ensure!(
            row[0].as_f64() == Some((index + 2) as f64) && row[1].as_string().as_ref() == Some(png),
            "Occurrence reference differs"
        );
        let text = |i: usize| row[i].as_string().unwrap_or_default();
        anyhow::ensure!(
            text(2) == tag.tag_uid.to_string()
                && text(3) == tag.value_uid.map(|uid| uid.to_string()).unwrap_or_default()
                && text(4) == tag.unit_uid.map(|uid| uid.to_string()).unwrap_or_default()
                && text(5) == tag.role.code(),
            "Occurrence identifiers or reading role differ"
        );
    }
    for (row, tag) in sheet.rows().skip(1).zip(expected_tags) {
        for (cell, expected) in row[..4]
            .iter()
            .zip([&tag.screen, &tag.tag, &tag.value, &tag.unit])
        {
            anyhow::ensure!(
                cell.as_string().unwrap_or_default() == *expected,
                "Workbook OCR text/unit differs"
            );
        }
        for (cell, expected) in row[4..8].iter().zip([tag.x, tag.y, tag.w, tag.h]) {
            anyhow::ensure!(
                (cell.as_f64().context("Missing worksheet coordinate")? - f64::from(expected))
                    .abs()
                    < 0.000001,
                "Workbook geometry differs"
            );
        }
        anyhow::ensure!(
            row[12].as_string().as_ref() == Some(png) && row[13].as_string().as_ref() == Some(jpg),
            "Workbook filenames differ from archive"
        );
    }
    Ok(
        serde_json::json!({"png_pixel_exact":true,"jpeg_dimensions":preview.dimensions(),"tag_rows":expected_tags.len(),"ocr_text_units_and_coordinates_exact":true,"occurrences_exact":true}),
    )
}

#[test]
fn v12_synthetic_conversion_export_round_trip() -> Result<()> {
    let _cache = crate::privacy::cache_test_lock();
    let directory = std::env::temp_dir().join(format!("hmi-v12-export-{}", std::process::id()));
    fs::create_dir_all(&directory)?;
    let mut image = RgbImage::from_pixel(384, 256, image::Rgb([192; 3]));
    // The heuristic already clears the larger, black-framed engine fixture.
    // This smaller unframed surface specifically exercises additional v12 edits.
    for y in 30..54 {
        for x in 40..54 {
            image.put_pixel(x, y, image::Rgb([135; 3]));
        }
    }
    let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
        "../../runtime/models/NotoSans-Regular.ttf"
    ))?;
    for (text, x, y) in [("PT-901", 240, 180), ("12.5", 240, 200), ("bar", 285, 200)] {
        imageproc::drawing::draw_text_mut(&mut image, image::Rgb([0; 3]), x, y, 14., &font, text);
    }
    let path = directory.join("synthetic.png");
    image.save(&path)?;
    let mut page = Page::new(0, "Synthetic v12".into(), crate::model::Source::Image(path));
    page.selected = true;
    page.analyzed = true;
    page.analysis_crop = Some(page.crop);
    anyhow::ensure!(page.confirm_crop(), "Cannot confirm synthetic crop");
    for (text, kind, x, y, width) in [
        ("PT-901", crate::model::Kind::Tag, 240., 180., 50.),
        ("12.5", crate::model::Kind::Value, 240., 200., 32.),
        ("bar", crate::model::Kind::Unit, 285., 200., 25.),
    ] {
        let rect = BoxN {
            x: x / 384.,
            y: y / 256.,
            w: width / 384.,
            h: 18. / 256.,
        };
        page.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            text: text.into(),
            kind,
            rect,
            remove: kind == crate::model::Kind::Value,
            manual: false,
            numeric_only: kind == crate::model::Kind::Value,
            number_bbox: (kind == crate::model::Kind::Value).then_some(rect),
            confidence: Some(1.),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        });
    }
    let settings = Settings::default();
    let original = Arc::new(DynamicImage::ImageRgb8(image));
    let prepared_page = operational_page(&original, &page);
    let before = clean_with_geometry(&original, &prepared_page, &settings.operational(), None);
    anyhow::ensure!(
        before.image.get_pixel(45, 35).0 == [135; 3],
        "Fixture must exercise a residual heuristic fill"
    );
    for background in [[100; 3], [210; 3], [185, 195, 205]] {
        let custom = Settings {
            background: Some(background),
            contrast: false,
            ..settings.clone()
        }
        .operational();
        let prepared_page = operational_page(&original, &page);
        let native = clean_with_geometry_impl(&original, &prepared_page, &custom, None, true);
        anyhow::ensure!(
            native
                .neutral_fill
                .as_ref()
                .is_some_and(|r| r.error.is_none() && r.changed_pixels > 0),
            "Custom profile skipped valid fill normalization: {:?}",
            native.neutral_fill
        );
        anyhow::ensure!(
            native.image.get_pixel(45, 35).0 == [luma(background); 3],
            "Fill reintroduced source palette on custom background"
        );
    }
    let frame = render_final(&original, &page, &settings);
    let model = frame
        .report
        .neutral_fill
        .as_ref()
        .context("Missing v12 stage")?;
    anyhow::ensure!(
        model.error.is_none() && model.changed_pixels > 0,
        "Synthetic fill did not reach production render: {model:?}"
    );
    anyhow::ensure!(
        frame.qa.passed,
        "Synthetic QA failed: {:?}",
        frame.qa.reasons
    );
    let tags = crate::export::output_tags(&page, &frame.geometry);
    anyhow::ensure!(
        tags.len() == 1
            && tags[0].tag == "PT-901"
            && tags[0].value == "12.5"
            && tags[0].unit == "bar",
        "OCR inventory differs"
    );
    anyhow::ensure!(
        !page.needs_ocr(),
        "Synthetic OCR must be compatible before review"
    );
    let ocr_before = serde_json::to_value(crate::ocr::last_timing_report())?;
    let preview = crate::worker::render_preview(&page, original, &settings, false)?;
    // Analyzed_page can also carry policy-only updates; it is not an OCR counter.
    anyhow::ensure!(
        serde_json::to_value(crate::ocr::last_timing_report())? == ocr_before,
        "Compatible OCR was unexpectedly repeated"
    );
    let page = preview.analyzed_page.map(|p| *p).unwrap_or(page);
    let normalized = preview
        .normalized
        .context("Missing synthetic preview")?
        .to_rgb8();
    anyhow::ensure!(normalized == frame.image, "Preview differs");
    let mut page = page;
    page.preview_pixels = Some(crate::export::pixel_proof(&frame.image));
    let approved = crate::export::review_configuration(std::slice::from_ref(&page), &settings);
    let path = directory.join("conversion.zip");
    let session = directory.join("review.pivision");
    let pages = std::slice::from_ref(&page);
    crate::session::write_session_file(&session, pages, &settings)?;
    let cli_path = directory.join("cli.zip");
    assert!(crate::cli::export_session(&session, &cli_path).is_err());
    assert!(!cli_path.exists());
    let workflow = Some(crate::session::Workflow {
        approval: Some(approved.clone()),
        step: 3,
        reached: 3,
    });
    let mut renamed = page.clone();
    renamed.label.push_str("-changed");
    crate::session::write_session_with_workflow(&session, &[renamed], &settings, workflow.clone())?;
    assert!(crate::cli::export_session(&session, &cli_path).is_err());
    assert!(!cli_path.exists());
    crate::session::write_session_with_workflow(&session, pages, &settings, workflow)?;
    crate::cli::export_session(&session, &cli_path)?;
    assert_archive(&cli_path, &normalized, &tags)?;
    let report = crate::export::export_reviewed(
        vec![page],
        settings,
        &path,
        Arc::new(AtomicBool::new(false)),
        |_, _, _| {},
        &approved,
    )?;
    anyhow::ensure!(
        report.exported == 1 && report.failed == 0,
        "Synthetic export failed"
    );
    assert_archive(&path, &normalized, &tags)?;
    fs::remove_dir_all(directory)?;
    Ok(())
}

#[test]
#[ignore = "requires private references and local OCR assets"]
fn v12_preview_export_png_jpg_and_tag_workbook() -> Result<()> {
    let (root, reference, output) = paths()?;
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("manifest.json"))?)?;
    let mut reports = Vec::new();
    for sample in manifest["samples"]
        .as_array()
        .context("samples")?
        .iter()
        .filter(|s| s["split"] != "train")
    {
        let sid = sample["id"].as_str().context("sample id")?;
        let split = sample["split"].as_str().context("sample split")?;
        let validated: serde_json::Value = serde_json::from_slice(&fs::read(
            reference
                .join(format!("comparison-{split}"))
                .join(sid)
                .join("report.json"),
        )?)?;
        if validated["qa_current_passed"] != true
            || validated["extra_changes_total"].as_u64().unwrap_or(0) == 0
        {
            continue;
        }
        let (page, settings) = reference_page(&root, sample)?;
        let original = Arc::new(crate::ingest::load_native(&page.source)?);
        let frame = render_final(&original, &page, &settings);
        anyhow::ensure!(
            frame.qa.passed
                && frame
                    .report
                    .neutral_fill
                    .as_ref()
                    .is_some_and(|r| r.changed_pixels > 0),
            "A validated model-improved reference regressed"
        );
        anyhow::ensure!(
            crate::export::validate_for_export(std::slice::from_ref(&page), &settings).is_empty()
                && crate::worker::regional_issues(&page, &settings).is_empty(),
            "A previously ready reference has unresolved review issues"
        );
        let preview = crate::worker::render_preview(&page, original, &settings, false)?;
        let page = preview.analyzed_page.map(|p| *p).unwrap_or(page);
        let normalized = preview.normalized.context("Missing preview")?.to_rgb8();
        let expected_tags = crate::export::output_tags(&page, &frame.geometry);
        anyhow::ensure!(!expected_tags.is_empty(), "Expected real OCR tags");
        let path = output.join(format!("{}.zip", page.label));
        let mut page = page;
        page.preview_pixels = Some(crate::export::pixel_proof(&frame.image));
        let approved = crate::export::review_configuration(std::slice::from_ref(&page), &settings);
        let report = crate::export::export_reviewed(
            vec![page.clone()],
            settings.clone(),
            &path,
            Arc::new(AtomicBool::new(false)),
            |_, _, _| {},
            &approved,
        )?;
        anyhow::ensure!(
            report.exported == 1 && report.failed == 0,
            "Reviewed export failed"
        );
        let archive = assert_archive(&path, &normalized, &expected_tags)?;
        let repeat = render_final(&crate::ingest::load_native(&page.source)?, &page, &settings);
        let cached = repeat.report.neutral_fill.context("Missing cache report")?;
        anyhow::ensure!(
            cached.inferences == 0 && cached.cache_hits > 0,
            "Export discarded valid inference"
        );
        reports.push(serde_json::json!({"screen":page.label,"archive":archive,"reused":cached}));
        if reports.len() == 3 {
            break;
        }
    }
    fs::write(
        output.join("zip-acceptance.json"),
        serde_json::to_vec_pretty(&reports)?,
    )?;
    anyhow::ensure!(
        !reports.is_empty(),
        "No analyzed, QA-ready model-improved reference was exported"
    );
    Ok(())
}

#[test]
#[ignore = "requires the user's local PDF cases"]
fn v12_real_pdf_crop_ocr_conversion_and_export() -> Result<()> {
    let (_, _, output) = paths()?;
    let cases_path =
        PathBuf::from(std::env::var_os("HMI_V12_PDF_CASES").context("Set HMI_V12_PDF_CASES")?);
    let cases: Vec<serde_json::Value> = serde_json::from_slice(&fs::read(cases_path)?)?;
    let mut reports = Vec::new();
    for (index, case) in cases.into_iter().enumerate() {
        let started = std::time::Instant::now();
        let path = PathBuf::from(case["path"].as_str().context("PDF path")?);
        let number = case["page"].as_u64().context("PDF page")?;
        anyhow::ensure!(
            number > 0 && number <= u64::from(u16::MAX),
            "Invalid PDF page"
        );
        let mut page = crate::ingest::import(&path, 0)?
            .into_iter()
            .nth(number as usize - 1)
            .context("Page outside PDF")?;
        page.id = index;
        page.selected = true;
        eprintln!(
            "v12 PDF case {}: imported in {:?}",
            index + 1,
            started.elapsed()
        );
        let settings = Settings {
            output_canvas: case
                .get("output_canvas")
                .map(|v| serde_json::from_value(v.clone()))
                .transpose()?,
            ..Settings::default()
        };
        let original = Arc::new(crate::ingest::load_native(&page.source)?);
        // Exercise a recorded selection independently of automatic cropping.
        // Do not accept out-of-bounds selections or assume a passing gate.
        let crop = if let Some(value) = case.get("crop") {
            let rect: crate::model::BoxN = serde_json::from_value(value.clone())?;
            anyhow::ensure!(rect.valid(), "Invalid directed PDF crop");
            rect
        } else {
            crate::worker::compute_auto_crop(&page.source, &original)
        };
        page.set_crop(crop);
        anyhow::ensure!(page.confirm_crop(), "PDF crop not confirmed");
        eprintln!(
            "v12 PDF case {}: crop ready in {:?}",
            index + 1,
            started.elapsed()
        );
        let preview = crate::worker::render_preview(&page, original.clone(), &settings, false)?;
        eprintln!(
            "v12 PDF case {}: preview ready in {:?}",
            index + 1,
            started.elapsed()
        );
        let page = preview.analyzed_page.map(|p| *p).unwrap_or(page);
        anyhow::ensure!(page.analyzed && !page.needs_ocr(), "PDF OCR failed");
        let normalized = preview.normalized.context("PDF preview missing")?.to_rgb8();
        let frame = render_final(&original, &page, &settings);
        eprintln!(
            "v12 PDF case {}: repeated render ready in {:?}",
            index + 1,
            started.elapsed()
        );
        anyhow::ensure!(frame.image == normalized, "PDF repeated preview differs");
        let model = frame
            .report
            .neutral_fill
            .context("Missing PDF model stage")?;
        anyhow::ensure!(
            model.error.is_none() && model.inferences == 0,
            "PDF did not reuse valid model analysis"
        );
        let folder = output.join(format!("pdf-{}", index + 1));
        fs::create_dir_all(&folder)?;
        normalized.save(folder.join("normalized.png"))?;
        fs::write(
            folder.join("inspection.json"),
            serde_json::to_vec_pretty(
                &serde_json::json!({"page":&page,"qa":&frame.qa,"geometry":&frame.geometry}),
            )?,
        )?;
        let regional = crate::worker::regional_issues(&page, &settings);
        let blockers = crate::export::validate_for_export(std::slice::from_ref(&page), &settings);
        anyhow::ensure!(
            frame.qa.passed && blockers.is_empty() && regional.is_empty(),
            "PDF case {} failed reference inspection: QA={:?}, review={regional:?}, export={blockers:?}",
            index + 1,
            frame.qa.reasons
        );
        anyhow::ensure!(
            frame.qa.remaining_numeric_regions == 0
                && frame.qa.remaining_dynamic_regions == 0
                && frame.qa.damaged_static_edge_pixels == 0
                && frame.qa.damaged_protected_pixels == 0,
            "PDF cleanup did not preserve the export contract"
        );
        let tags = crate::export::output_tags(&page, &frame.geometry);
        // A valid drawing can contain only descriptive labels; its document
        // identifier may be outside the accepted display crop. The mandatory
        // workbook still needs its fourteen headers and exactly these rows,
        // including zero. assert_archive verifies that contract below.
        let mut page = page;
        page.preview_pixels = Some(crate::export::pixel_proof(&frame.image));
        let approved = crate::export::review_configuration(std::slice::from_ref(&page), &settings);
        let zip = folder.join("conversion.zip");
        let ocr_before = serde_json::to_value(crate::ocr::last_timing_report())?;
        crate::export::export_reviewed(
            vec![page.clone()],
            settings.clone(),
            &zip,
            Arc::new(AtomicBool::new(false)),
            |_, _, _| {},
            &approved,
        )?;
        anyhow::ensure!(
            serde_json::to_value(crate::ocr::last_timing_report())? == ocr_before,
            "Export repeated compatible PDF OCR"
        );
        let exported = assert_archive(&zip, &normalized, &tags)?;
        reports.push(serde_json::json!({"case":index+1,"source_page":number,"crop":page.crop,"tags":crate::export::tags(&page).len(),
            "model":model,"qa_passed":frame.qa.passed,"qa_reasons":frame.qa.reasons,"blockers":blockers,"archive":exported}));
        eprintln!("v12 PDF case {} complete", index + 1);
    }
    fs::write(
        output.join("pdf-acceptance.json"),
        serde_json::to_vec_pretty(&reports)?,
    )?;
    anyhow::ensure!(!reports.is_empty(), "No PDF cases exercised");
    Ok(())
}
