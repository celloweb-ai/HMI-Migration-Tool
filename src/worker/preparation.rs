//! One bounded background job per page; rendering uses the normal final pipeline.
use super::*;
pub struct PreparationJob {
    pub ticket: u64,
    pub input: Vec<u8>,
    pub page: Box<Page>,
    pub settings: Settings,
    pub focused: bool,
    pub cancel: Arc<AtomicBool>,
}
pub struct PreparedPage {
    pub page: Box<Page>,
    pub ocr_regions: Option<Vec<crate::model::Region>>,
    pub configuration: String,
    pub qa: Option<crate::experion_theme::QaGateReport>,
    pub effective: String,
    pub images: Option<Box<PreviewImages>>,
    pub cancelled: bool,
}
pub fn preparation_key(page: &Page, settings: &Settings) -> anyhow::Result<Vec<u8>> {
    Ok(serde_json::to_vec(&(
        &page.source,
        page.source.version()?,
        page.crop,
        page.manual_angle.then_some(page.angle),
        crate::model::PIPELINE_VERSION,
        settings.trim_system_chrome,
        settings.onnx_seg_mode,
        (settings.onnx_seg_mode != crate::model::OnnxSegMode::Off)
            .then(crate::hmi_seg::model_identity),
    ))?)
}
pub(super) fn ensure_ocr(
    page: &mut Page,
    cache: &mut AnalysisCache,
    cancel: &AtomicBool,
) -> anyhow::Result<()> {
    ensure_ocr_with(page, cache, cancel, ocr::analyze_with_cancel)
}
fn ensure_ocr_with(
    page: &mut Page,
    cache: &mut AnalysisCache,
    cancel: &AtomicBool,
    mut recognize: impl FnMut(&mut Page, &AtomicBool) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    if !page.needs_ocr() {
        return Ok(());
    }
    ocr::check_cancel(cancel)?;
    let key = analysis_key(page)?;
    if cache.as_ref().is_none_or(|(old, _)| *old != key) {
        // Cache recognition before applying any screen's keep/remove decisions or
        // manual angle. Otherwise one screen can hide a reading in another.
        let mut recognized = Page::new(page.id, page.label.clone(), page.source.clone());
        recognized.crop = page.crop;
        recognize(&mut recognized, cancel)?;
        *cache = Some((key, recognized));
    }
    let recognized = &cache.as_ref().unwrap().1;
    page.apply_ocr_result(
        recognized.regions.clone(),
        recognized.angle,
        recognized
            .analysis_source_version
            .ok_or_else(|| anyhow::anyhow!("OCR sem versão da origem"))?,
    );
    for warning in &recognized.warnings {
        if !page.warnings.contains(warning) {
            page.warnings.push(warning.clone());
        }
    }
    Ok(())
}
pub(crate) fn prepare(
    mut job: PreparationJob,
    analysis: &mut AnalysisCache,
    original: &mut OriginalCache,
) -> anyhow::Result<PreparedPage> {
    ocr::check_cancel(&job.cancel)?;
    anyhow::ensure!(
        preparation_key(&job.page, &job.settings)? == job.input,
        "A entrada de preparação mudou"
    );
    let needs_ocr = job.page.needs_ocr();
    ensure_ocr(&mut job.page, analysis, &job.cancel)?;
    // Return the raw recognition too: decisions may have changed in the UI while
    // the worker was running, including a generic region resolved to a number.
    let ocr_regions = needs_ocr.then(|| analysis.as_ref().unwrap().1.regions.clone());
    if job.cancel.load(Ordering::Relaxed) {
        return Ok(PreparedPage {
            page: job.page,
            ocr_regions,
            configuration: String::new(),
            qa: None,
            effective: "Preparação cancelada".into(),
            images: None,
            cancelled: true,
        });
    }
    let (source, version) = load_cached_original(&job.page.source, original)?;
    let images = render_preview(&job.page, source, &job.settings, false)?;
    anyhow::ensure!(
        job.page.source.version()? == version
            && preparation_key(&job.page, &job.settings)? == job.input,
        "A origem ou o modelo mudou durante a preparação"
    );
    let effective = if job.settings.onnx_seg_mode == crate::model::OnnxSegMode::Off {
        "OCR concluído · ONNX desligado · heurísticas ativas"
    } else if images
        .filters_applied
        .iter()
        .any(|f| f == crate::hmi_seg::FILTER_DESCRIPTION)
    {
        "OCR e segmentação ONNX concluídos · confiança 95%"
    } else {
        "OCR concluído · modelo indisponível · heurísticas ativas"
    }
    .into();
    Ok(PreparedPage {
        configuration: export::review_configuration(
            std::slice::from_ref(job.page.as_ref()),
            &job.settings,
        ),
        qa: images.qa_gate.clone(),
        page: job.page,
        ocr_regions,
        effective,
        images: job.focused.then(|| Box::new(images)),
        cancelled: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_recognition_keeps_every_reading_and_reapplies_only_the_current_screens_decisions() {
        use crate::model::{Kind, Region, ReviewChoice};
        let path =
            std::env::temp_dir().join(format!("prep-manual-cache-{}.png", std::process::id()));
        image::RgbImage::from_pixel(32, 32, image::Rgb([192; 3]))
            .save(&path)
            .unwrap();
        let source = Source::Image(path.clone());
        let version = source.version().unwrap();
        let region = Region {
            kind: Kind::Value,
            text: "12.5".into(),
            rect: BoxN::default(),
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: Some(BoxN::default()),
            confidence: Some(1.),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        };
        let mut first = Page::new(0, "first".into(), source.clone());
        let mut keep = region.clone();
        keep.choose(ReviewChoice::Keep);
        first.regions.push(keep);
        first.manual_angle = true;
        first.angle = 2.;
        let mut calls = 0;
        let mut recognize = |page: &mut Page, _: &AtomicBool| {
            calls += 1;
            assert!(page.regions.is_empty());
            assert!(!page.manual_angle);
            page.apply_ocr_result(vec![region.clone()], -0.8, version);
            page.warnings.push("Recognition diagnostic".into());
            Ok(())
        };
        let mut cache = None;
        let cancel = AtomicBool::new(false);
        ensure_ocr_with(&mut first, &mut cache, &cancel, &mut recognize).unwrap();
        assert_eq!(first.regions.len(), 1);
        assert_eq!(first.regions[0].review_choice, Some(ReviewChoice::Keep));
        assert_eq!(first.angle, 2.);
        let mut second = Page::new(1, "second".into(), source);
        ensure_ocr_with(&mut second, &mut cache, &cancel, &mut recognize).unwrap();
        assert_eq!(calls, 1);
        assert_eq!(second.regions.len(), 1);
        assert!(second.regions[0].remove);
        assert!(!second.regions[0].manual);
        assert_eq!(second.regions[0].review_choice, None);
        assert_eq!(second.angle, -0.8);
        assert!(second
            .warnings
            .iter()
            .any(|w| w == "Recognition diagnostic"));
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn recognition_is_reused_after_policy_edits_and_repeated_requests_but_not_after_crop_change() {
        let path =
            std::env::temp_dir().join(format!("prep-ocr-counter-{}.png", std::process::id()));
        image::RgbImage::from_pixel(20, 20, image::Rgb([192; 3]))
            .save(&path)
            .unwrap();
        let mut initial = Page::new(0, "counter".into(), Source::Image(path.clone()));
        let version = initial.source.version().unwrap();
        let mut cache = None;
        let mut calls = 0;
        let mut recognize = |p: &mut Page, _: &AtomicBool| {
            calls += 1;
            p.apply_ocr_result(Vec::new(), 0., version);
            Ok(())
        };
        ensure_ocr_with(
            &mut initial,
            &mut cache,
            &AtomicBool::new(false),
            &mut recognize,
        )
        .unwrap();
        let mut stale = Page::new(0, "counter".into(), Source::Image(path.clone()));
        ensure_ocr_with(
            &mut stale,
            &mut cache,
            &AtomicBool::new(false),
            &mut recognize,
        )
        .unwrap();
        stale.set_crop(BoxN {
            x: 0.1,
            y: 0.,
            w: 0.9,
            h: 1.,
        });
        ensure_ocr_with(
            &mut stale,
            &mut cache,
            &AtomicBool::new(false),
            &mut recognize,
        )
        .unwrap();
        assert_eq!(calls, 2);
        let off = Settings {
            onnx_seg_mode: crate::model::OnnxSegMode::Off,
            ..Settings::default()
        };
        let key = preparation_key(&stale, &off).unwrap();
        let mut filter = off.clone();
        filter.sharpness = true;
        filter.detail = 40;
        filter.background = Some([30; 3]);
        assert_eq!(key, preparation_key(&stale, &filter).unwrap());
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
#[test]
#[ignore = "Requires the isolated synthetic-model runner and verified OCR/ORT assets"]
fn preparation_reuses_ocr_and_segmentation_for_preview_and_png_export() {
    use ab_glyph::FontRef;
    use image::{Rgb, RgbImage};
    let root = PathBuf::from(
        std::env::var_os("HMI_TEST_PREPARATION_ROOT").expect("Run tools/accept_preparation.py"),
    );
    let source = root.join("source.png");
    let font = FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
        .unwrap();
    let mut image = RgbImage::from_pixel(800, 300, Rgb([195, 204, 211]));
    for y in 140..195 {
        for x in 80..400 {
            image.put_pixel(x, y, Rgb([221; 3]));
        }
    }
    imageproc::drawing::draw_text_mut(&mut image, Rgb([20; 3]), 90, 70, 36., &font, "PT-100");
    imageproc::drawing::draw_text_mut(&mut image, Rgb([20; 3]), 120, 147, 36., &font, "12.5 bar");
    image.save(&source).unwrap();
    let mut page = Page::new(0, "Synthetic preparation".into(), Source::Image(source));
    page.selected = true;
    page.confirm_crop();
    let settings = Settings::default();
    let input = preparation_key(&page, &settings).unwrap();
    let mut analysis = None;
    let mut original = None;
    let before_ocr = ocr::TEST_ANALYSES.load(Ordering::Relaxed);
    let before_seg = crate::hmi_seg::TEST_INFERENCES.load(Ordering::Relaxed);
    let prepared = prepare(
        PreparationJob {
            ticket: 1,
            input,
            page: Box::new(page),
            settings: settings.clone(),
            focused: true,
            cancel: Arc::new(AtomicBool::new(false)),
        },
        &mut analysis,
        &mut original,
    )
    .unwrap();
    assert!(
        prepared.effective.contains("ONNX concluídos"),
        "{}",
        prepared.effective
    );
    assert!(prepared.page.analyzed);
    assert!(
        prepared
            .page
            .regions
            .iter()
            .any(|r| r.authorized_for_removal()),
        "{:?}",
        prepared.page.regions
    );
    assert_eq!(ocr::TEST_ANALYSES.load(Ordering::Relaxed) - before_ocr, 1);
    assert_eq!(
        crate::hmi_seg::TEST_INFERENCES.load(Ordering::Relaxed) - before_seg,
        1
    );
    let images = prepared.images.unwrap();
    let expected = images.normalized.unwrap().to_rgb8();
    let keep = Settings {
        remove_values: false,
        ..settings.clone()
    };
    let _ = render_preview(
        &prepared.page,
        image::DynamicImage::ImageRgb8(image),
        &keep,
        false,
    )
    .unwrap();
    assert_eq!(
        crate::hmi_seg::TEST_INFERENCES.load(Ordering::Relaxed) - before_seg,
        1,
        "Policy changes must reuse the same segmentation input"
    );
    let zip_path = root.join("images.zip");
    let report = export::export(
        vec![*prepared.page.clone()],
        settings.clone(),
        &zip_path,
        Arc::new(AtomicBool::new(false)),
        |_, _, _| {},
    )
    .unwrap();
    assert_eq!(report.exported, 1);
    assert_eq!(report.dimensions, (3072, 1806));
    let mut archive = zip::ZipArchive::new(std::fs::File::open(zip_path).unwrap()).unwrap();
    let mut png = archive.by_index(0).unwrap();
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut png, &mut bytes).unwrap();
    assert_eq!(image::load_from_memory(&bytes).unwrap().to_rgb8(), expected);
    assert_eq!(
        ocr::TEST_ANALYSES.load(Ordering::Relaxed) - before_ocr,
        1,
        "Export must reuse reviewed OCR"
    );
    assert_eq!(
        crate::hmi_seg::TEST_INFERENCES.load(Ordering::Relaxed) - before_seg,
        1,
        "Export must reuse the map"
    );
    for (ticket, enabled) in [(2, false), (3, true)] {
        let mut next = (*prepared.page).clone();
        next.analyzed = false;
        let mut configuration = settings.clone();
        configuration.onnx_seg_mode = if enabled {
            crate::model::OnnxSegMode::ForceOn
        } else {
            crate::model::OnnxSegMode::Off
        };
        if enabled {
            let previous =
                export::review_configuration(std::slice::from_ref(&next), &configuration);
            let contract = root.join("models/hmi_canvas_seg.json");
            let mut json: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&contract).unwrap()).unwrap();
            json["model_sha256"] = "invalid".into();
            std::fs::write(contract, serde_json::to_vec_pretty(&json).unwrap()).unwrap();
            assert_ne!(
                previous,
                export::review_configuration(std::slice::from_ref(&next), &configuration,),
                "Changing the model contract invalidates review before export"
            );
        }
        let input = preparation_key(&next, &configuration).unwrap();
        let mut cache = None;
        let fallback = prepare(
            PreparationJob {
                ticket,
                input,
                page: Box::new(next),
                settings: configuration,
                focused: false,
                cancel: Arc::new(AtomicBool::new(false)),
            },
            &mut cache,
            &mut original,
        )
        .unwrap();
        assert!(fallback.page.analyzed);
        assert!(fallback.effective.contains(if enabled {
            "modelo indisponível"
        } else {
            "ONNX desligado"
        }));
    }
    assert_eq!(
        ocr::TEST_ANALYSES.load(Ordering::Relaxed) - before_ocr,
        3,
        "Off and invalid ONNX must not suppress OCR"
    );
}
