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
    pub images: Option<Box<UiPreview>>,
    pub cancelled: bool,
}
pub fn preparation_key(page: &Page, settings: &Settings) -> anyhow::Result<Vec<u8>> {
    prepared_key_from(page, settings, analysis_key(page)?)
}

/// Discarded after one scheduling pass. Publication still reads fresh versions.
#[derive(Default)]
pub(crate) struct PreparationScan {
    sources: HashMap<PathBuf, Option<SourceVersion>>,
    runtime: Option<(Vec<u8>, Vec<u8>)>,
}
impl PreparationScan {
    pub(crate) fn confirmed_key(&mut self, page: &Page, settings: &Settings) -> Option<Vec<u8>> {
        let version = *self
            .sources
            .entry(page.source.path().clone())
            .or_insert_with(|| page.source.version().ok());
        if !page.crop_confirmed_at(version) {
            return None;
        }
        let (engine, content) = self.runtime.get_or_insert_with(|| {
            (
                ocr::fresh_recognition_identity(),
                ocr::recognition_content_identity(),
            )
        });
        let analysis = analysis_key_at(page, version?, engine, content).ok()?;
        prepared_key_from(page, settings, analysis).ok()
    }
}
fn prepared_key_from(
    page: &Page,
    settings: &Settings,
    analysis: Vec<u8>,
) -> anyhow::Result<Vec<u8>> {
    Ok(serde_json::to_vec(&(
        analysis,
        crate::neutral_fill::identity(),
        page.manual_angle.then_some(page.angle),
        settings.trim_system_chrome,
    ))?)
}
pub(super) fn ensure_ocr(
    page: &mut Page,
    cache: &mut AnalysisCache,
    cancel: &AtomicBool,
    report: impl FnMut(AnalysisPhase),
) -> anyhow::Result<()> {
    ensure_ocr_report(page, cache, cancel, ocr::analyze_with_cancel, report)
}
#[cfg(test)]
fn ensure_ocr_with(
    page: &mut Page,
    cache: &mut AnalysisCache,
    cancel: &AtomicBool,
    recognize: impl FnMut(&mut Page, &AtomicBool) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    ensure_ocr_report(page, cache, cancel, recognize, |_| {})
}
fn ensure_ocr_report(
    page: &mut Page,
    cache: &mut AnalysisCache,
    cancel: &AtomicBool,
    mut recognize: impl FnMut(&mut Page, &AtomicBool) -> anyhow::Result<()>,
    mut report: impl FnMut(AnalysisPhase),
) -> anyhow::Result<()> {
    ocr::check_cancel(cancel)?;
    if !page.needs_ocr() {
        report(AnalysisPhase::Reusing);
        return Ok(());
    }
    ocr::check_cancel(cancel)?;
    let key = analysis_key(page)?;
    if cache.as_ref().is_none_or(|(old, _)| *old != key) {
        // Cache recognition before applying any screen's keep/remove decisions or
        // manual angle. Otherwise one screen can hide a reading in another.
        let mut recognized = Page::new(page.id, page.label.clone(), page.source.clone());
        recognized.crop = page.crop;
        report(AnalysisPhase::Recognizing);
        recognize(&mut recognized, cancel)?;
        ocr::check_cancel(cancel)?;
        anyhow::ensure!(
            !recognized.needs_ocr() && analysis_key(&recognized)? == key,
            "OCR incompleto ou entrada alterada. Repita a análise."
        );
        *cache = Some((key, recognized));
    } else {
        report(AnalysisPhase::Reusing);
    }
    ocr::check_cancel(cancel)?;
    let (_, recognized) = cache
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("OCR indisponível"))?;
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
#[cfg(test)]
pub(crate) fn prepare(
    job: PreparationJob,
    analysis: &mut AnalysisCache,
    original: &mut OriginalCache,
) -> anyhow::Result<PreparedPage> {
    prepare_with_progress(job, analysis, original, |_| {})
}
pub(super) fn prepare_with_progress(
    mut job: PreparationJob,
    analysis: &mut AnalysisCache,
    original: &mut OriginalCache,
    mut report: impl FnMut(AnalysisPhase),
) -> anyhow::Result<PreparedPage> {
    ocr::check_cancel(&job.cancel)?;
    anyhow::ensure!(
        preparation_key(&job.page, &job.settings)? == job.input,
        "A entrada de preparação mudou"
    );
    crate::ocr::fresh_recognition_identity();
    let needs_ocr = job.page.needs_ocr();
    ensure_ocr(&mut job.page, analysis, &job.cancel, &mut report)?;
    // Return the raw recognition too: decisions may have changed in the UI while
    // the worker was running, including a generic region resolved to a number.
    let ocr_regions = if needs_ocr {
        let (_, recognized) = analysis
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("OCR indisponível"))?;
        Some(recognized.regions.clone())
    } else {
        None
    };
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
    report(AnalysisPhase::Rendering);
    let (source, version) = load_cached_original(&job.page.source, original)?;
    let mut images = render_preview(&job.page, source, &job.settings, false)?;
    if let Some(normalized) = images.analyzed_page.take() {
        job.page = normalized;
    }
    let preview = images
        .normalized
        .as_ref()
        .and_then(DynamicImage::as_rgb8)
        .ok_or_else(|| anyhow::anyhow!("Prévia RGB indisponível"))?;
    job.page.preview_pixels = Some(export::pixel_proof(preview));
    anyhow::ensure!(
        job.page.source.version()? == version
            && preparation_key(&job.page, &job.settings)? == job.input,
        "A origem ou o reconhecimento mudou durante a preparação"
    );
    Ok(PreparedPage {
        configuration: export::review_configuration(
            std::slice::from_ref(job.page.as_ref()),
            &job.settings,
        ),
        qa: images.qa_gate.clone(),
        page: job.page,
        ocr_regions,
        effective: "OCR concluído · comparação pronta".into(),
        images: job.focused.then(|| images.into_ui()),
        cancelled: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_cancelled_or_missing_source_never_enters_reuse() {
        let _lock = crate::privacy::cache_test_lock();
        let source = Source::Image("assets/Demo_Separacao.jpg".into());
        let mut page = Page::new(0, "partial".into(), source);
        let cancel = AtomicBool::new(false);
        let mut cache = None;
        assert!(ensure_ocr_with(&mut page, &mut cache, &cancel, |_, _| Ok(())).is_err());
        assert!(cache.is_none() && page.needs_ocr());
        assert!(ensure_ocr_with(&mut page, &mut cache, &cancel, |p, c| {
            p.apply_ocr_result(Vec::new(), 0., p.source.version()?);
            c.store(true, Ordering::Relaxed);
            Ok(())
        })
        .is_err());
        assert!(cache.is_none() && page.needs_ocr());
        page.apply_ocr_result(Vec::new(), 0., page.source.version().unwrap());
        assert!(!page.needs_ocr());
        page.source = Source::Image("unavailable-input.png".into());
        assert!(page.needs_ocr());
        assert!(analysis_key(&page).is_err());
    }
    #[test]
    fn progress_distinguishes_actual_recognition_from_both_forms_of_reuse() {
        let _cache = crate::privacy::cache_test_lock();
        let path = std::env::temp_dir().join(format!("hmi-phase-{}.png", std::process::id()));
        image::RgbImage::from_pixel(32, 32, image::Rgb([192; 3]))
            .save(&path)
            .unwrap();
        let source = Source::Image(path.clone());
        let version = source.version().unwrap();
        let mut page = Page::new(0, "first".into(), source.clone());
        let mut cache = None;
        let mut phases = Vec::new();
        let mut calls = 0;
        let mut recognize = |p: &mut Page, _: &AtomicBool| {
            calls += 1;
            p.apply_ocr_result(vec![], 0., version);
            Ok(())
        };
        let cancel = AtomicBool::new(false);
        ensure_ocr_report(&mut page, &mut cache, &cancel, &mut recognize, |p| {
            phases.push(p)
        })
        .unwrap();
        ensure_ocr_report(&mut page, &mut cache, &cancel, &mut recognize, |p| {
            phases.push(p)
        })
        .unwrap();
        let mut other = Page::new(1, "other".into(), source);
        ensure_ocr_report(&mut other, &mut cache, &cancel, &mut recognize, |p| {
            phases.push(p)
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(
            phases,
            vec![
                AnalysisPhase::Recognizing,
                AnalysisPhase::Reusing,
                AnalysisPhase::Reusing
            ]
        );
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn a10_clearing_ocr_invalidates_worker_recognition_but_preserves_project_decisions() {
        let _cache = crate::privacy::cache_test_lock();
        let path =
            std::env::temp_dir().join(format!("hmi-clear-worker-{}.png", std::process::id()));
        image::RgbImage::from_pixel(32, 32, image::Rgb([192; 3]))
            .save(&path)
            .unwrap();
        let mut page = Page::new(0, "first".into(), Source::Image(path.clone()));
        let version = page.source.version().unwrap();
        let mut calls = 0;
        let mut recognize = |p: &mut Page, _: &AtomicBool| {
            calls += 1;
            p.apply_ocr_result(vec![], 0., version);
            Ok(())
        };
        let mut cache = None;
        let cancel = AtomicBool::new(false);
        ensure_ocr_with(&mut page, &mut cache, &cancel, &mut recognize).unwrap();
        crate::privacy::clear_ocr().unwrap();
        assert!(
            !page.needs_ocr(),
            "An explicit current project is not a disposable OCR cache"
        );
        let mut fresh = Page::new(1, "fresh".into(), Source::Image(path.clone()));
        ensure_ocr_with(&mut fresh, &mut cache, &cancel, &mut recognize).unwrap();
        assert_eq!(calls, 2);
        let mut changed = fresh.clone();
        changed.analysis_recognition = Some(b"old-engine-contract".to_vec());
        assert!(changed.needs_ocr());
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn shared_recognition_keeps_every_reading_and_reapplies_only_the_current_screens_decisions() {
        let _cache = crate::privacy::cache_test_lock();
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
        assert_eq!(second.regions[0].review_choice, Some(ReviewChoice::Remove));
        assert_eq!(second.angle, -0.8);
        assert!(second
            .warnings
            .iter()
            .any(|w| w == "Recognition diagnostic"));
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn recognition_is_reused_after_policy_edits_and_repeated_requests_but_not_after_crop_change() {
        let _cache = crate::privacy::cache_test_lock();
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
#[ignore = "Requires verified OCR/ORT assets; run tools/accept_preparation.py"]
fn preparation_reuses_ocr_for_preview_and_png_export() {
    let _cache = crate::privacy::cache_test_lock();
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
        prepared.effective.contains("OCR concluído"),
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
    let images = prepared.images.unwrap();
    let expected = images.normalized.unwrap();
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
    let zip_path = root.join("images.zip");
    let report = export::export_reviewed(
        vec![*prepared.page.clone()],
        settings.clone(),
        &zip_path,
        Arc::new(AtomicBool::new(false)),
        |_, _, _| {},
        &prepared.configuration,
    )
    .unwrap();
    assert_eq!(report.exported, 1);
    assert_eq!(report.dimensions, (3072, 1806));
    let mut archive = zip::ZipArchive::new(std::fs::File::open(zip_path).unwrap()).unwrap();
    let png_name = archive
        .file_names()
        .filter_map(Result::ok)
        .find(|n| n.ends_with(".png"))
        .unwrap()
        .into_owned();
    let mut png = archive.by_name(&png_name).unwrap();
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut png, &mut bytes).unwrap();
    let png_pixels = image::load_from_memory(&bytes).unwrap().to_rgb8();
    assert_eq!(
        expected.size,
        [png_pixels.width() as usize, png_pixels.height() as usize]
    );
    assert!(expected
        .pixels
        .iter()
        .zip(png_pixels.pixels())
        .all(|(display, pixel)| display.to_array() == [pixel[0], pixel[1], pixel[2], 255]));
    assert_eq!(
        ocr::TEST_ANALYSES.load(Ordering::Relaxed) - before_ocr,
        1,
        "Export must reuse reviewed OCR"
    );
    // A new crop only invalidates this page's recognition dependencies.
    let mut changed = (*prepared.page).clone();
    changed.set_crop(BoxN {
        x: 0.,
        y: 0.,
        w: 0.75,
        h: 1.,
    });
    changed.confirm_crop();
    let input = preparation_key(&changed, &settings).unwrap();
    let cropped = prepare(
        PreparationJob {
            ticket: 2,
            input,
            page: Box::new(changed),
            settings,
            focused: false,
            cancel: Arc::new(AtomicBool::new(false)),
        },
        &mut analysis,
        &mut original,
    )
    .unwrap();
    assert!(cropped.page.analyzed);
    assert_eq!(ocr::TEST_ANALYSES.load(Ordering::Relaxed) - before_ocr, 2);
}
