use crate::{
    cache::{ThumbnailCache, THUMB_WIDTH},
    export::{self, ExportReport},
    ingest,
    model::{BoxN, Page, Settings, Source, SourceVersion},
    ocr, processing,
};
mod preparation;
use eframe::egui;
use image::DynamicImage;
#[cfg(test)]
pub(crate) use preparation::prepare as prepare_for_review;
pub(crate) use preparation::PreparationScan;
pub use preparation::{preparation_key, PreparationJob, PreparedPage};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
};

pub enum Task {
    Import(Vec<PathBuf>, usize, usize),
    Thumbnails(Vec<Page>, Vec<Page>),
    LoadZoom(usize, Source),
    SearchText(Vec<Page>, String, u64),
    Preview(Box<Page>, Settings, u64, bool),
    PreparePage(Box<PreparationJob>),
    PrioritizePreparation(usize),
    RecognizeDraft {
        request: u64,
        page_id: usize,
        source: Source,
        region_uid: u64,
        rect: BoxN,
    },
    ValidateReview(Vec<Page>, Settings, u64, Vec<PreparedValidation>),
    SuggestFigure(usize, Source, BoxN),
    AutoCrop(Vec<Page>),
    Export(Vec<Page>, Settings, PathBuf, String),
    ExportInventory(
        Vec<Page>,
        Settings,
        PathBuf,
        Option<crate::session::DiskRevision>,
    ),
    ImportInventory(Vec<Page>, PathBuf),
    ControlCandidates(Vec<Page>, Settings, String),
    ReleaseDocuments,
}
pub type DraftOcrResult = Option<(String, BoxN, Option<(String, BoxN)>)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnalysisPhase {
    Recognizing,
    Reusing,
    Rendering,
}
impl AnalysisPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Recognizing => "Reconhecendo texto (OCR)",
            Self::Reusing => "Reutilizando OCR",
            Self::Rendering => "Preparando comparação",
        }
    }
}
pub type ImageRevision = (Option<crate::model::source_revision::Stamp>, u64);

pub fn image_revision(source: &Source) -> ImageRevision {
    (
        crate::model::source_revision::fingerprint(source.path())
            .ok()
            .flatten(),
        crate::privacy::generation(),
    )
}

pub enum Message {
    FigureSuggested(
        usize,
        Source,
        BoxN,
        Result<(SourceVersion, Option<BoxN>), String>,
    ),
    Imported(Vec<Page>, Vec<String>),
    Thumbnail(
        usize,
        Source,
        ImageRevision,
        Result<egui::ColorImage, String>,
    ),
    ZoomLoaded(
        usize,
        Source,
        ImageRevision,
        Result<egui::ColorImage, String>,
    ),
    SearchResults(String, Vec<usize>, u64),
    Preview(u64, Result<Box<UiPreview>, String>),
    DraftRecognized {
        request: u64,
        page_id: usize,
        region_uid: u64,
        rect: BoxN,
        source_version: Option<SourceVersion>,
        result: Result<DraftOcrResult, String>,
    },
    ControlCandidates(String, Result<Vec<(usize, Vec<u64>)>, String>),
    Updated(
        usize,
        Source,
        BoxN,
        Result<(SourceVersion, Option<BoxN>), String>,
    ),
    Prepared(u64, usize, Vec<u8>, Result<Box<PreparedPage>, String>),
    PreparationStarted(u64, usize),
    PreparationPhase(u64, usize, AnalysisPhase),
    OcrProgress(u64, usize, ocr::progress::Progress),
    DraftProgress(u64, ocr::progress::Progress),
    ReviewValidated(u64, Result<ValidatedReview, String>),
    Progress(usize, usize, String),
    Finished,
    Exported(Result<ExportReport, String>),
    InventoryExported(Result<PathBuf, String>),
    InventoryImported(Result<Vec<crate::inventory::Edit>, String>),
    Error(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewIssue {
    pub page_id: usize,
    pub region: Option<usize>,
    pub message: String,
}
#[derive(Clone)]
pub struct PreparedValidation {
    pub page_id: usize,
    pub configuration: String,
    pub qa: crate::experion_theme::QaGateReport,
}
pub struct ValidatedReview {
    pub pages: Vec<Page>,
    /// Advisory only. Invalid inputs and incomplete preparation return Err.
    pub issues: Vec<ReviewIssue>,
    pub configuration: String,
}

pub(crate) fn regional_issues(page: &Page, settings: &Settings) -> Vec<ReviewIssue> {
    let policy = crate::review::Policy::new(page);
    page.regions
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            r.rect.clipped_local(page.crop)?;
            let message = policy.requested_issue(i, settings)?;
            Some(ReviewIssue {
                page_id: page.id,
                region: Some(i),
                message: message.into(),
            })
        })
        .chain(
            crate::review::unresolved_links(page)
                .into_iter()
                .map(|region| ReviewIssue {
                    page_id: page.id,
                    region,
                    message: "Confira o vínculo manual após o novo reconhecimento".into(),
                }),
        )
        .collect()
}

/// A region is a destination only when this exact cause has spatial provenance.
/// `review_regions.first()` is intentionally not a fallback for global failures.
pub(crate) fn quality_issues(
    page: &Page,
    qa: &crate::experion_theme::QaGateReport,
) -> Vec<ReviewIssue> {
    let mut issues = Vec::new();
    for reason in &qa.reasons {
        let mut located = false;
        for finding in qa.findings.iter().filter(|f| {
            reason == &f.reason
                || reason
                    .strip_prefix(&f.reason)
                    .is_some_and(|tail| tail.starts_with(":"))
        }) {
            if let Some(index) = finding.region_uid.and_then(|uid| {
                page.regions
                    .iter()
                    .position(|r| r.uid == uid && r.rect.clipped_local(page.crop).is_some())
            }) {
                let issue = ReviewIssue {
                    page_id: page.id,
                    region: Some(index),
                    message: reason.clone(),
                };
                if !issues.contains(&issue) {
                    issues.push(issue);
                }
                located = true;
            }
        }
        if !located {
            issues.push(ReviewIssue {
                page_id: page.id,
                region: None,
                message: reason.clone(),
            });
        }
    }
    if !qa.passed && issues.is_empty() {
        issues.push(ReviewIssue {
            page_id: page.id,
            region: None,
            message: "Verificação de qualidade reprovada".into(),
        });
    }
    issues
}

/// The sidebar and batch validation must report the same issues. An unrelated
/// pending link or a pending value elsewhere cannot explain a QA finding.
pub(crate) fn distinct_quality_issues(
    page: &Page,
    qa: &crate::experion_theme::QaGateReport,
    regional: &[ReviewIssue],
) -> Vec<ReviewIssue> {
    let pending = regional
        .iter()
        .filter(|issue| {
            issue.page_id == page.id
                && matches!(
                    issue.message.as_str(),
                    "A análise da ocorrência aguarda confirmação"
                        | "A leitura solicitada não tem tinta numérica confirmada"
                )
        })
        .filter_map(|issue| issue.region)
        .collect::<std::collections::HashSet<_>>();
    let mut issues = quality_issues(page, qa);
    issues.retain(|issue| {
        !(issue.message.split(':').next() == Some("leituras numéricas sem confirmação")
            && issue.region.is_some_and(|index| pending.contains(&index)))
    });
    issues
}

pub(crate) fn validate_review(
    pages: Vec<Page>,
    settings: &Settings,
    cancel: &AtomicBool,
    cached: Vec<PreparedValidation>,
    mut progress: impl FnMut(usize, usize, String),
) -> anyhow::Result<ValidatedReview> {
    let mut issues = Vec::new();
    let total = pages.len();
    let configuration = export::review_configuration(&pages, settings);
    crate::experion_theme::validate_control_rules(&settings.interactive_controls.join("\n"))
        .map_err(|e| anyhow::anyhow!("Regras da estação inválidas: {e}"))?;
    for (index, page) in pages.iter().enumerate() {
        anyhow::ensure!(!cancel.load(Ordering::Relaxed), "Revisão cancelada");
        progress(index, total, format!("Validando · {}", page.label));
        anyhow::ensure!(
            !page.needs_ocr(),
            "{} · A análise desta tela precisa ser retomada",
            page.label
        );
        let key = export::review_configuration(std::slice::from_ref(page), settings);
        let prepared = cached
            .iter()
            .find(|entry| entry.page_id == page.id && entry.configuration == key)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "{} · A origem ou a revisão mudou. Prepare esta tela novamente.",
                    page.label
                )
            })?;
        let invalid = export::validate_for_export(std::slice::from_ref(page), settings);
        anyhow::ensure!(
            invalid.is_empty(),
            "Retirada sem confirmação numérica ou separação de unidade em {}",
            invalid.join(", ")
        );
        prepared
            .qa
            .check_integrity()
            .map_err(|error| anyhow::anyhow!("{} · {error}", page.label))?;
        let regional = regional_issues(page, settings);
        issues.extend(distinct_quality_issues(page, &prepared.qa, &regional));
        issues.extend(regional);
    }
    ocr::check_cancel(cancel)?;
    anyhow::ensure!(
        configuration == export::review_configuration(&pages, settings),
        "A origem ou a revisão mudou durante a validação."
    );
    progress(total, total, "Revisão do lote concluída".into());
    Ok(ValidatedReview {
        pages,
        issues,
        configuration,
    })
}
// Raster results are kept for diagnostics and pixel comparisons. Convert only
// frames crossing the UI channel, never off-screen preparation results.
pub struct PreviewImages<T = DynamicImage, O = Arc<DynamicImage>> {
    pub geometry: Option<processing::ImageGeometry>,
    pub analyzed_page: Option<Box<Page>>,
    pub original: O,
    pub source_version: Option<SourceVersion>,
    pub normalized: Option<T>,
    pub comparison_original: Option<T>,
    pub warning: String,
    pub qa_gate: Option<crate::experion_theme::QaGateReport>,
    pub filters_applied: Vec<String>,
}

pub struct OriginalTexture {
    pub pixels: Arc<DynamicImage>,
    pub image: egui::ColorImage,
}

pub type UiPreview = PreviewImages<egui::ColorImage, OriginalTexture>;

pub(super) fn color_image(img: &DynamicImage) -> egui::ColorImage {
    let size = [img.width() as usize, img.height() as usize];
    if let Some(rgb) = img.as_rgb8() {
        egui::ColorImage::from_rgb(size, rgb.as_raw())
    } else if let Some(rgba) = img.as_rgba8() {
        egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw())
    } else {
        egui::ColorImage::from_rgba_unmultiplied(size, img.to_rgba8().as_raw())
    }
}

impl PreviewImages {
    pub(super) fn into_ui(self) -> Box<UiPreview> {
        Box::new(PreviewImages {
            geometry: self.geometry,
            analyzed_page: self.analyzed_page,
            normalized: self.normalized.map(|i| color_image(&i)),
            comparison_original: self.comparison_original.map(|i| color_image(&i)),
            original: OriginalTexture {
                image: color_image(&self.original),
                pixels: self.original,
            },
            source_version: self.source_version,
            warning: self.warning,
            qa_gate: self.qa_gate,
            filters_applied: self.filters_applied,
        })
    }
}

/// Keep source pixels through crop and cleaning. A low-resolution proxy cannot be used for
/// OCR masks: it merges neighboring strokes and makes the review disagree with the source.
pub(crate) fn render_preview(
    page: &Page,
    original: impl Into<Arc<DynamicImage>>,
    settings: &Settings,
    full: bool,
) -> anyhow::Result<PreviewImages> {
    let original = original.into();
    let source_version = page.source.version().ok();
    if full {
        return Ok(PreviewImages {
            geometry: None,
            analyzed_page: None,
            comparison_original: None,
            original,
            source_version,
            normalized: None,
            warning: String::new(),
            qa_gate: None,
            filters_applied: vec![],
        });
    }
    let (page, changed) = prepare_preview_page(page.clone(), &original)?;
    preview_from_operational(page, original, settings, source_version, changed)
}

pub(crate) fn prepare_preview_page(
    mut page: Page,
    original: &DynamicImage,
) -> anyhow::Result<(Page, bool)> {
    let needs_ocr = page.needs_ocr();
    if needs_ocr {
        ocr::analyze(&mut page)?;
    }
    let operational = processing::operational_page(original, &page);
    let changed = needs_ocr || page.regions != operational.regions;
    Ok((operational, changed))
}

pub(crate) fn preview_from_operational(
    page: Page,
    original: Arc<DynamicImage>,
    settings: &Settings,
    source_version: Option<SourceVersion>,
    return_page: bool,
) -> anyhow::Result<PreviewImages> {
    let (images, _) =
        preview_with_diagnostics(page, original, settings, source_version, return_page, None)?;
    Ok(images)
}

pub(crate) fn preview_with_diagnostics(
    mut page: Page,
    original: Arc<DynamicImage>,
    settings: &Settings,
    source_version: Option<SourceVersion>,
    return_page: bool,
    trace: processing::TraceCallback<'_>,
) -> anyhow::Result<(PreviewImages, Option<crate::neutral_fill::Report>)> {
    let (processed, comparison, fill) =
        processing::render_with_diagnostics(&original, &page, settings, trace);
    // A failed fill remains visible in QA. Keep the rolled-back image
    // and its diagnostic available to the reviewer and to --inspect.
    for record in &processed.safety_records {
        if record.action == "color_neutralized" && record.kind == crate::model::Kind::Interlock {
            let notice = format!(
                "Selo {}: cor neutralizada conforme a política de selos ({:.4}, {:.4}).",
                record.text, record.rect.x, record.rect.y
            );
            if !page.warnings.contains(&notice) {
                page.warnings.push(notice);
            }
        }
    }
    let clean = processed.image;
    let qa = processed.qa;
    let report = processed.report;
    Ok((
        PreviewImages {
            geometry: Some(processed.geometry),
            warning: page.warnings.join(" · "),
            analyzed_page: return_page.then(|| Box::new(page)),
            original,
            source_version,
            normalized: Some(DynamicImage::ImageRgb8(clean)),
            comparison_original: Some(DynamicImage::ImageRgb8(comparison)),
            qa_gate: Some(qa),
            filters_applied: report.filters_applied,
        },
        fill,
    ))
}

type AnalysisCache = Option<(Vec<u8>, Page)>;
type OriginalCache = Option<(Source, SourceVersion, Arc<DynamicImage>)>;

fn analysis_key(page: &Page) -> anyhow::Result<Vec<u8>> {
    analysis_key_at(
        page,
        page.source.version()?,
        &ocr::fresh_recognition_identity(),
        &ocr::recognition_content_identity(),
    )
}
fn analysis_key_at(
    page: &Page,
    version: SourceVersion,
    engine: &[u8],
    content: &[u8],
) -> anyhow::Result<Vec<u8>> {
    Ok(serde_json::to_vec(&(
        &page.source,
        version,
        page.crop,
        crate::versions::PAGE_ANALYSIS,
        crate::privacy::generation(),
        engine,
        content,
    ))?)
}

fn load_cached_original(
    source: &Source,
    cache: &mut OriginalCache,
) -> anyhow::Result<(Arc<DynamicImage>, SourceVersion)> {
    let version = source.version()?;
    let image = if let Some((_, _, image)) = cache
        .as_ref()
        .filter(|(s, v, _)| s == source && *v == version)
    {
        Arc::clone(image)
    } else {
        let image = Arc::new(ingest::load_native(source)?);
        anyhow::ensure!(
            source.version()? == version,
            "O arquivo de origem mudou durante o processamento. Tente novamente."
        );
        *cache = Some((source.clone(), version, Arc::clone(&image)));
        image
    };
    Ok((image, version))
}

fn render_cached_preview(
    page: &Page,
    original: impl Into<Arc<DynamicImage>>,
    settings: &Settings,
    full: bool,
    analysis: &mut AnalysisCache,
    report: impl FnMut(AnalysisPhase),
) -> anyhow::Result<PreviewImages> {
    if full {
        return render_preview(page, original, settings, true);
    }
    let mut current = page.clone();
    let needs_ocr = current.needs_ocr();
    preparation::ensure_ocr(&mut current, analysis, &AtomicBool::new(false), report)?;
    let mut result = render_preview(&current, original, settings, false)?;
    if needs_ocr && result.analyzed_page.is_none() {
        result.analyzed_page = Some(Box::new(current));
    }
    Ok(result)
}
pub(crate) fn compute_auto_crop(source: &Source, img: &DynamicImage) -> BoxN {
    let pdf_box = match ingest::largest_pdf_image_crop(source) {
        Ok(Some(b)) if b != BoxN::default() => Some(processing::trim_margin(img, b)),
        Ok(None) => None,
        Ok(Some(_)) | Err(_) => return BoxN::default(),
    };
    let raster_box = processing::auto_crop(img);
    match (pdf_box, raster_box) {
        (Some(pb), rb) if rb != BoxN::default() => {
            let ix0 = pb.x.max(rb.x);
            let iy0 = pb.y.max(rb.y);
            let ix1 = (pb.x + pb.w).min(rb.x + rb.w);
            let iy1 = (pb.y + pb.h).min(rb.y + rb.h);
            let inter = (ix1 - ix0).max(0.) * (iy1 - iy0).max(0.);
            if rb.w * rb.h > pb.w * pb.h && inter >= pb.w * pb.h * 0.70 {
                rb
            } else {
                pb
            }
        }
        (Some(pb), _) => pb,
        (None, rb) => rb,
    }
}

type TextKey = (PathBuf, SourceVersion);

// A failed document remains ineligible only for this search and source revision.
// Retrying it for each page would multiply the XML/PDF parsing budget.
fn search_text_once<T>(
    failed: &mut HashSet<TextKey>,
    key: &TextKey,
    read: impl FnOnce(&std::path::Path) -> anyhow::Result<T>,
) -> Option<T> {
    if failed.contains(key) {
        return None;
    }
    match read(&key.0) {
        Ok(value) => Some(value),
        Err(_) => {
            failed.insert(key.clone());
            None
        }
    }
}

pub type TaskSender = Sender<(u64, Task)>;
pub type MessageReceiver = Receiver<(u64, Message)>;
// Import is one transaction. IDs and page counts have different domains.
fn import_batch_with(
    paths: Vec<PathBuf>,
    start: usize,
    existing_pages: usize,
    cancel: &AtomicBool,
    mut import: impl FnMut(&std::path::Path, usize) -> anyhow::Result<Vec<Page>>,
) -> (Vec<Page>, Vec<String>) {
    let mut pages = Vec::new();
    let mut errors = Vec::new();
    if existing_pages > crate::session::MAX_PAGES {
        return (pages, vec!["Projeto excede 10.000 páginas".into()]);
    }
    for path in paths {
        if cancel.load(Ordering::Relaxed) {
            return (Vec::new(), errors);
        }
        let Some(next) = start.checked_add(pages.len()) else {
            errors.push("Identificadores de páginas excedem o limite".into());
            return (Vec::new(), errors);
        };
        match import(&path, next) {
            Ok(imported) => {
                let total = existing_pages
                    .checked_add(pages.len())
                    .and_then(|count| count.checked_add(imported.len()));
                if total.is_none_or(|count| count > crate::session::MAX_PAGES) {
                    errors.push("Projeto excede 10.000 páginas".into());
                    return (Vec::new(), errors);
                }
                for warning in imported
                    .iter()
                    .flat_map(|p| &p.warnings)
                    .filter(|w| w.starts_with("DOCX:"))
                {
                    if !errors.contains(warning) {
                        errors.push(warning.clone());
                    }
                }
                pages.extend(imported);
            }
            Err(error) => errors.push(format!("{}: {error:#}", path.display())),
        }
    }
    if cancel.load(Ordering::Relaxed) {
        pages.clear();
    }
    (pages, errors)
}

pub fn start(ctx: egui::Context, cancel: Arc<AtomicBool>) -> (TaskSender, MessageReceiver) {
    let (tx, rx) = mpsc::channel();
    let (out, input) = mpsc::channel();
    std::thread::spawn(move || {
        let mut thumbnails = ThumbnailCache::local();
        const TEXT_CACHE_CAP: usize = 16;
        let mut pdf_text_cache: HashMap<TextKey, Vec<String>> = HashMap::new();
        let mut pdf_text_order: VecDeque<TextKey> = VecDeque::new();
        let mut docx_text_cache: HashMap<TextKey, HashMap<(String, usize), String>> =
            HashMap::new();
        let mut docx_text_order: VecDeque<TextKey> = VecDeque::new();
        let mut preview_analysis: AnalysisCache = None;
        let mut original_preview: OriginalCache = None;
        let mut scheduler = Scheduler::default();
        loop {
            if scheduler.empty() {
                match rx.recv() {
                    Ok((generation, task)) => scheduler.enqueue_project(generation, task),
                    Err(_) => break,
                }
            }
            while let Ok((generation, task)) = rx.try_recv() {
                scheduler.enqueue_project(generation, task);
            }
            let Some(work) = scheduler.next() else {
                continue;
            };
            let generation = scheduler.generation;
            let send = |msg| {
                let _ = out.send((generation, msg));
                ctx.request_repaint();
            };
            let task = match work {
                Work::Thumbnail(page, visible) => {
                    let revision = image_revision(&page.source);
                    let result =
                        thumbnails.load(&page.source, || ingest::load(&page.source, THUMB_WIDTH));
                    if visible {
                        send(Message::Thumbnail(
                            page.id,
                            page.source.clone(),
                            revision,
                            result
                                .map(|i| color_image(&i))
                                .map_err(|e| format!("{e:#}")),
                        ));
                    }
                    if let Some(warning) = thumbnails.warning.take() {
                        send(Message::Error(warning));
                    }
                    continue;
                }
                Work::Task(task) => *task,
            };
            match task {
                Task::Import(paths, start, existing_pages) => {
                    let (pages, errors) =
                        import_batch_with(paths, start, existing_pages, &cancel, ingest::import);
                    send(Message::Imported(pages, errors));
                }
                Task::Thumbnails(..) => {
                    unreachable!("Thumbnail batches are handled by the scheduler")
                }
                Task::LoadZoom(id, source) => {
                    let revision = image_revision(&source);
                    let result = ingest::load_native(&source).map_err(|e| format!("{e:#}"));
                    send(Message::ZoomLoaded(
                        id,
                        source,
                        revision,
                        result.map(|i| color_image(&i)),
                    ));
                }
                Task::SearchText(pages, query, search_rev) => {
                    let needle = query.trim().to_lowercase();
                    let mut failed = HashSet::new();
                    let mut matches = Vec::new();
                    if !needle.is_empty() {
                        // The batch-cancel flag is deliberately ignored here: a stale `true`
                        // left by a cancelled batch must never turn every later search empty.
                        for (page_idx, page) in pages.iter().enumerate() {
                            let mut hit = page.label.to_lowercase().contains(&needle)
                                || page
                                    .regions
                                    .iter()
                                    .any(|r| r.text.to_lowercase().contains(&needle));
                            if !hit {
                                match &page.source {
                                    Source::Pdf { path, page: idx } => {
                                        if let Ok(version) = page.source.version() {
                                            let key = (path.clone(), version);
                                            if !pdf_text_cache.contains_key(&key) {
                                                if let Some(texts) = search_text_once(
                                                    &mut failed,
                                                    &key,
                                                    ingest::extract_pdf_page_texts,
                                                ) {
                                                    if pdf_text_cache.len() >= TEXT_CACHE_CAP {
                                                        if let Some(evict) =
                                                            pdf_text_order.pop_front()
                                                        {
                                                            pdf_text_cache.remove(&evict);
                                                        }
                                                    }
                                                    let lowered: Vec<String> = texts
                                                        .into_iter()
                                                        .map(|t| t.to_lowercase())
                                                        .collect();
                                                    pdf_text_order.push_back(key.clone());
                                                    pdf_text_cache.insert(key.clone(), lowered);
                                                }
                                            }
                                            if let Some(text) = pdf_text_cache
                                                .get(&key)
                                                .and_then(|texts| texts.get(*idx as usize))
                                            {
                                                hit = text.contains(&needle);
                                            }
                                        }
                                    }
                                    Source::Docx {
                                        path,
                                        member,
                                        occurrence,
                                        ..
                                    } => {
                                        if let Ok(version) = page.source.version() {
                                            let key = (path.clone(), version);
                                            if !docx_text_cache.contains_key(&key) {
                                                if let Some(map) = search_text_once(
                                                    &mut failed,
                                                    &key,
                                                    ingest::extract_docx_figure_texts,
                                                ) {
                                                    if docx_text_cache.len() >= TEXT_CACHE_CAP {
                                                        if let Some(evict) =
                                                            docx_text_order.pop_front()
                                                        {
                                                            docx_text_cache.remove(&evict);
                                                        }
                                                    }
                                                    let lowered: HashMap<(String, usize), String> =
                                                        map.into_iter()
                                                            .map(|(k, v)| (k, v.to_lowercase()))
                                                            .collect();
                                                    docx_text_order.push_back(key.clone());
                                                    docx_text_cache.insert(key.clone(), lowered);
                                                }
                                            }
                                            if let Some(text) =
                                                docx_text_cache.get(&key).and_then(|map| {
                                                    let ordinal = occurrence.or_else(|| {
                                                        page.label
                                                            .rsplit("Fig. ")
                                                            .next()
                                                            .and_then(|s| {
                                                                s.trim().parse::<usize>().ok()
                                                            })
                                                            .and_then(|n| n.checked_sub(1))
                                                    });
                                                    if let Some(ordinal) = ordinal {
                                                        return map.get(&(member.clone(), ordinal));
                                                    }
                                                    let mut matches = map
                                                        .iter()
                                                        .filter(|((m, _), _)| m == member);
                                                    let first = matches.next()?;
                                                    matches.next().is_none().then_some(first.1)
                                                })
                                            {
                                                hit = text.contains(&needle);
                                            }
                                        }
                                    }
                                    Source::Image(_) => {}
                                }
                            }
                            if hit {
                                matches.push(page_idx);
                            }
                        }
                    }
                    send(Message::SearchResults(query, matches, search_rev));
                }
                Task::PreparePage(job) => {
                    let (ticket, id, key) = (job.ticket, job.page.id, job.input.clone());
                    let progress_out = out.clone();
                    let progress_ctx = ctx.clone();
                    let token = job.cancel.clone();
                    let _progress = ocr::progress::observe(move |progress| {
                        if !token.load(Ordering::Relaxed) {
                            let _ = progress_out
                                .send((generation, Message::OcrProgress(ticket, id, progress)));
                            progress_ctx.request_repaint();
                        }
                    });
                    send(Message::PreparationStarted(ticket, id));
                    let result = preparation::prepare_with_progress(
                        *job,
                        &mut preview_analysis,
                        &mut original_preview,
                        |phase| send(Message::PreparationPhase(ticket, id, phase)),
                    );
                    send(Message::Prepared(
                        ticket,
                        id,
                        key,
                        result.map(Box::new).map_err(|e| format!("{e:#}")),
                    ));
                }
                Task::PrioritizePreparation(_) => unreachable!("Handled by scheduler"),
                Task::Preview(page, settings, rev, full) => {
                    let result = (|| -> anyhow::Result<_> {
                        let (original, version) =
                            load_cached_original(&page.source, &mut original_preview)?;
                        let mut result = render_cached_preview(
                            &page,
                            original,
                            &settings,
                            // Recognition belongs to the preparation queue.
                            // A source can change after this preview was queued.
                            full || page.needs_ocr(),
                            &mut preview_analysis,
                            |phase| send(Message::Progress(0, 1, phase.label().into())),
                        )?;
                        anyhow::ensure!(
                            page.source.version()? == version,
                            "O arquivo de origem mudou durante o processamento. Tente novamente."
                        );
                        result.source_version = Some(version);
                        Ok(result)
                    })();
                    send(Message::Preview(
                        rev,
                        result
                            .map(PreviewImages::into_ui)
                            .map_err(|e| format!("{e:#}")),
                    ));
                }
                Task::ControlCandidates(pages, settings, configuration) => {
                    let result = (|| -> anyhow::Result<_> {
                        let mut out = Vec::new();
                        for page in pages {
                            anyhow::ensure!(
                                !cancel.load(Ordering::Relaxed),
                                "Verificação cancelada"
                            );
                            anyhow::ensure!(
                                !page.needs_ocr(),
                                "Prepare o OCR de todas as telas antes de conferir as regras."
                            );
                            let version = page.source.version()?;
                            let original = ingest::load_native(&page.source)?;
                            let frame = processing::render_final(&original, &page, &settings);
                            anyhow::ensure!(
                                page.source.version()? == version,
                                "A origem mudou durante a verificação das regras."
                            );
                            out.push((page.id, frame.qa.station_candidates));
                        }
                        Ok(out)
                    })()
                    .map_err(|e| format!("{e:#}"));
                    send(Message::ControlCandidates(configuration, result));
                }
                Task::RecognizeDraft {
                    request,
                    page_id,
                    source,
                    region_uid,
                    rect,
                } => {
                    let progress_out = out.clone();
                    let progress_ctx = ctx.clone();
                    let token = cancel.clone();
                    let _progress = ocr::progress::observe(move |progress| {
                        if !token.load(Ordering::Relaxed) {
                            let _ = progress_out
                                .send((generation, Message::DraftProgress(request, progress)));
                            progress_ctx.request_repaint();
                        }
                    });
                    let result = (|| -> anyhow::Result<_> {
                        let (original, version) =
                            load_cached_original(&source, &mut original_preview)?;
                        send(Message::Progress(
                            0,
                            1,
                            "Reconhecendo texto da área (OCR)".into(),
                        ));
                        let result = ocr::recognize_manual_value_patch(&original, rect)?;
                        anyhow::ensure!(
                            source.version()? == version,
                            "O arquivo de origem mudou durante o processamento. Tente novamente."
                        );
                        Ok((result, Some(version)))
                    })();
                    let (result, source_version) = match result {
                        Ok((result, version)) => (Ok(result), version),
                        Err(error) => (
                            Err(format!("Falha no reconhecimento da área: {error:#}")),
                            None,
                        ),
                    };
                    send(Message::DraftRecognized {
                        request,
                        page_id,
                        region_uid,
                        rect,
                        source_version,
                        result,
                    });
                }
                Task::ValidateReview(pages, settings, revision, cached) => {
                    let result =
                        validate_review(pages, &settings, &cancel, cached, |i, n, text| {
                            send(Message::Progress(i, n, text))
                        });
                    send(Message::ReviewValidated(
                        revision,
                        result.map_err(|e| format!("{e:#}")),
                    ));
                }
                Task::SuggestFigure(id, source, crop) => {
                    let result = source
                        .version()
                        .map_err(|e| e.to_string())
                        .and_then(|version| {
                            let suggestion = match &source {
                                Source::Pdf { .. } => ingest::suggest_pdf_figure_crop(&source),
                                _ => ingest::load(&source, 1600).map(|img| {
                                    let rect = compute_auto_crop(&source, &img);
                                    (rect != BoxN::default()).then_some(rect)
                                }),
                            };
                            suggestion
                                .map(|rect| (version, rect))
                                .map_err(|e| e.to_string())
                        });
                    send(Message::FigureSuggested(id, source, crop, result));
                }
                Task::AutoCrop(pages) => {
                    let total = pages.len();
                    for (i, p) in pages.into_iter().enumerate() {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        send(Message::Progress(
                            i,
                            total,
                            format!("Detectando moldura · {}", p.label),
                        ));
                        let result = (|| -> anyhow::Result<_> {
                            let version = p.source.version()?;
                            let img = ingest::load(&p.source, 1600)?;
                            let b = compute_auto_crop(&p.source, &img);
                            Ok((version, (b != BoxN::default() && b.valid()).then_some(b)))
                        })()
                        .map_err(|e| format!("{e:#}"));
                        send(Message::Updated(p.id, p.source, p.crop, result));
                    }
                    send(Message::Finished);
                }
                Task::Export(pages, settings, path, approved) => {
                    let result = export::export_reviewed(
                        pages,
                        settings,
                        &path,
                        cancel.clone(),
                        |i, n, s| send(Message::Progress(i, n, s)),
                        &approved,
                    );
                    send(Message::Exported(result.map_err(|e| format!("{e:#}"))));
                }
                Task::ExportInventory(pages, settings, path, expected) => {
                    let result = (|| -> anyhow::Result<_> {
                        let rows =
                            crate::inventory::collect(&pages, &settings, &cancel, |i, n, text| {
                                send(Message::Progress(i, n, text))
                            })?;
                        crate::inventory::write_file(&path, &rows, expected, &pages, &cancel)?;
                        Ok(path)
                    })();
                    send(Message::InventoryExported(
                        result.map_err(|e| format!("{e:#}")),
                    ));
                }
                Task::ImportInventory(pages, path) => {
                    let result = (|| -> anyhow::Result<_> {
                        let rows = crate::inventory::read_file(&path)?;
                        crate::inventory::import_edits(&rows, pages, &cancel)
                    })();
                    send(Message::InventoryImported(
                        result.map_err(|e| format!("{e:#}")),
                    ));
                }
                Task::ReleaseDocuments => {
                    pdf_text_cache.clear();
                    pdf_text_order.clear();
                    docx_text_cache.clear();
                    docx_text_order.clear();
                    original_preview = None;
                    preview_analysis = None;
                    ingest::release_thread_documents();
                }
            }
        }
    });
    (tx, input)
}

#[derive(Default)]
struct Scheduler {
    generation: u64,
    jobs: VecDeque<Task>,
    background: VecDeque<PreparationJob>,
    visible: VecDeque<Page>,
    prefetch: VecDeque<Page>,
    visible_run: u8,
}
enum Work {
    Task(Box<Task>),
    Thumbnail(Box<Page>, bool),
}
impl Scheduler {
    fn enqueue_project(&mut self, generation: u64, task: Task) {
        if generation < self.generation {
            return;
        }
        if generation != self.generation {
            *self = Self {
                generation,
                ..Self::default()
            };
        }
        self.enqueue(task);
    }
    fn enqueue(&mut self, task: Task) {
        match task {
            Task::PreparePage(job) => {
                self.background.retain(|old| old.page.id != job.page.id);
                self.background.push_back(*job);
            }
            Task::PrioritizePreparation(id) => {
                if let Some(index) = self.background.iter().position(|job| job.page.id == id) {
                    let mut job = self.background.remove(index).unwrap();
                    job.focused = true;
                    self.background.push_front(job);
                }
            }
            Task::Thumbnails(visible, prefetch) => {
                self.visible = visible.into();
                self.prefetch = prefetch.into();
            }
            Task::Preview(..) => {
                self.jobs.retain(|task| !matches!(task, Task::Preview(..)));
                self.jobs.push_back(task);
            }
            Task::SearchText(..) => {
                self.jobs.retain(|t| !matches!(t, Task::SearchText(..)));
                self.jobs.push_back(task);
            }
            task => self.jobs.push_back(task),
        }
    }
    fn empty(&self) -> bool {
        self.jobs.is_empty()
            && self.background.is_empty()
            && self.visible.is_empty()
            && self.prefetch.is_empty()
    }
    fn next(&mut self) -> Option<Work> {
        if let Some(task) = self.jobs.pop_front() {
            return Some(Work::Task(Box::new(task)));
        }
        // Four visible thumbnails at most before advancing preparation once.
        if self.visible_run < 4 || self.background.is_empty() {
            if let Some(page) = self.visible.pop_front() {
                self.visible_run = self.visible_run.saturating_add(1);
                return Some(Work::Thumbnail(Box::new(page), true));
            }
        }
        while let Some(job) = self.background.pop_front() {
            if !job.cancel.load(Ordering::Relaxed) {
                self.visible_run = 0;
                return Some(Work::Task(Box::new(Task::PreparePage(Box::new(job)))));
            }
        }
        if let Some(page) = self.visible.pop_front() {
            self.visible_run = 1;
            return Some(Work::Thumbnail(Box::new(page), true));
        }
        self.prefetch
            .pop_front()
            .map(|p| Work::Thumbnail(Box::new(p), false))
    }
}

#[cfg(test)]
#[test]
fn advisory_qa_missing_preparation_is_a_technical_error() {
    let path = std::env::temp_dir().join(format!("hmi-qa-prep-{}.png", std::process::id()));
    image::RgbImage::new(16, 16).save(&path).unwrap();
    let mut page = Page::new(0, "Test".into(), Source::Image(path.clone()));
    page.apply_ocr_result(vec![], 0., page.source.version().unwrap());
    let result = validate_review(
        vec![page],
        &Settings::default(),
        &AtomicBool::new(false),
        vec![],
        |_, _, _| {},
    );
    assert!(result
        .err()
        .unwrap()
        .to_string()
        .contains("Prepare esta tela novamente"));
    std::fs::remove_file(path).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_text_extraction_is_not_retried_per_page_or_cached_across_queries() {
        let key = (
            PathBuf::from("sample.docx"),
            serde_json::from_str(r#"{"length":1,"modified":null}"#).unwrap(),
        );
        let mut failed = HashSet::new();
        assert_eq!(
            search_text_once::<u8>(&mut failed, &key, |_| anyhow::bail!("limit")),
            None
        );
        assert_eq!(search_text_once(&mut failed, &key, |_| Ok(1)), None);
        assert_eq!(
            search_text_once(&mut HashSet::new(), &key, |_| Ok(1)),
            Some(1)
        );
    }
    #[test]
    fn pending_numeric_qa_requires_the_same_location_and_cause_to_be_a_duplicate() {
        let mut p = page(1);
        p.regions = serde_json::from_value(serde_json::json!([{
            "uid": 7, "kind":"Value", "text":"5",
            "rect":{"x":0.3,"y":0.4,"w":0.1,"h":0.1}
        }]))
        .unwrap();
        let mut qa = crate::experion_theme::run_qa_gate(
            &image::RgbImage::from_pixel(1, 1, image::Rgb([192; 3])),
            (1, 1),
            0,
        );
        let cause = "leituras numéricas sem confirmação";
        qa.passed = false;
        qa.reasons = vec![format!("{cause}: 1")];
        let mut issue = ReviewIssue {
            page_id: 1,
            region: Some(0),
            message: "A análise da ocorrência aguarda confirmação".into(),
        };
        let count = |qa: &crate::experion_theme::QaGateReport, issue: &ReviewIssue| {
            distinct_quality_issues(&p, qa, std::slice::from_ref(issue)).len()
        };
        assert_eq!(count(&qa, &issue), 1, "unlocated warning");
        qa.findings.push(crate::experion_theme::QualityFinding {
            reason: cause.into(),
            region_uid: Some(p.regions[0].uid),
        });
        assert_eq!(count(&qa, &issue), 0);
        issue.region = Some(1);
        assert_eq!(count(&qa, &issue), 1);
        issue.region = Some(0);
        issue.message = "Confira o vínculo manual após o novo reconhecimento".into();
        assert_eq!(count(&qa, &issue), 1);
    }
    #[test]
    fn a12_visible_thumbnails_precede_preparation_with_a_bounded_fairness_quota() {
        let mut scheduler = Scheduler::default();
        scheduler.enqueue(Task::Thumbnails(
            (0..12).map(page).collect(),
            vec![page(99)],
        ));
        scheduler.enqueue(Task::PreparePage(Box::new(PreparationJob {
            ticket: 1,
            input: vec![],
            page: Box::new(page(20)),
            settings: Settings::default(),
            focused: false,
            cancel: Arc::new(AtomicBool::new(false)),
        })));
        for id in 0..4 {
            assert!(matches!(scheduler.next(), Some(Work::Thumbnail(p,true)) if p.id==id));
        }
        assert!(
            matches!(scheduler.next(),Some(Work::Task(task)) if matches!(*task, Task::PreparePage(_)))
        );
        for id in 4..12 {
            assert!(matches!(scheduler.next(), Some(Work::Thumbnail(p,true)) if p.id==id));
        }
        assert!(matches!(scheduler.next(), Some(Work::Thumbnail(p,false)) if p.id==99));
    }
    #[test]
    fn preparation_queue_deduplicates_prioritizes_focus_and_yields_to_user_commands() {
        let mut scheduler = Scheduler::default();
        let make = |id, ticket| PreparationJob {
            ticket,
            input: vec![id as u8],
            page: Box::new(page(id)),
            settings: heuristic_settings(),
            focused: false,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        scheduler.enqueue(Task::PreparePage(Box::new(make(1, 1))));
        scheduler.enqueue(Task::PreparePage(Box::new(make(2, 2))));
        scheduler.enqueue(Task::PreparePage(Box::new(make(1, 3))));
        assert_eq!(scheduler.background.len(), 2);
        scheduler.enqueue(Task::PrioritizePreparation(2));
        scheduler.enqueue(Task::Preview(
            Box::new(page(0)),
            heuristic_settings(),
            8,
            true,
        ));
        assert!(matches!(scheduler.next(),Some(Work::Task(t)) if matches!(*t,Task::Preview(..))));
        assert!(
            matches!(scheduler.next(),Some(Work::Task(t)) if matches!(&*t,Task::PreparePage(job) if job.page.id==2&&job.focused))
        );
        let token = scheduler.background[0].cancel.clone();
        token.store(true, Ordering::Relaxed);
        assert!(scheduler.next().is_none());
        assert!(scheduler.empty());
    }
    #[test]
    fn a_new_project_replaces_queued_work_and_rejects_old_generations() {
        let mut scheduler = Scheduler::default();
        scheduler.enqueue_project(1, Task::AutoCrop(vec![page(0)]));
        scheduler.enqueue_project(2, Task::ReleaseDocuments);
        scheduler.enqueue_project(1, Task::AutoCrop(vec![page(1)]));
        assert_eq!(scheduler.generation, 2);
        assert_eq!(scheduler.jobs.len(), 1);
        assert!(
            matches!(scheduler.next(),Some(Work::Task(task)) if matches!(*task,Task::ReleaseDocuments))
        );
        assert!(scheduler.empty());
    }
    #[test]
    fn latest_preview_replaces_queued_previews_without_discarding_other_work() {
        let mut scheduler = Scheduler::default();
        scheduler.enqueue(Task::AutoCrop(vec![page(1)]));
        scheduler.enqueue(Task::Preview(
            Box::new(page(0)),
            heuristic_settings(),
            1,
            false,
        ));
        scheduler.enqueue(Task::Preview(
            Box::new(page(2)),
            heuristic_settings(),
            2,
            false,
        ));
        assert_eq!(scheduler.jobs.len(), 2);
        assert!(
            matches!(scheduler.next(), Some(Work::Task(task)) if matches!(*task, Task::AutoCrop(_)))
        );
        assert!(
            matches!(scheduler.next(), Some(Work::Task(task)) if matches!(&*task, Task::Preview(page, _, 2, false) if page.id == 2))
        );
        assert!(scheduler.empty());
    }
    #[test]
    fn crop_preview_shares_original_pixels_without_a_duplicate_normalized_image() {
        let original = Arc::new(DynamicImage::new_rgb8(64, 32));
        let result =
            render_preview(&page(0), Arc::clone(&original), &heuristic_settings(), true).unwrap();
        assert!(Arc::ptr_eq(&original, &result.original));
        assert!(result.normalized.is_none());
    }

    #[test]
    fn oversized_fills_keep_the_preview_and_locate_both_components() {
        let path = std::env::temp_dir().join(format!("hmi-preview-{}.png", std::process::id()));
        let mut img = image::RgbImage::from_pixel(420, 260, image::Rgb([220; 3]));
        for left in [30, 225] {
            for y in 80..145 {
                for x in left..left + 120 {
                    img.put_pixel(x, y, image::Rgb([128; 3]));
                }
            }
        }
        img.save(&path).unwrap();
        let mut p = Page::new(0, "Synthetic".into(), Source::Image(path.clone()));
        p.analyzed = true;
        p.analysis_source_version = Some(p.source.version().unwrap());
        p.analysis_recognition = Some(ocr::recognition_identity());
        p.analysis_crop = Some(p.crop);
        let preview = render_preview(
            &p,
            DynamicImage::ImageRgb8(img),
            &Settings::default(),
            false,
        )
        .unwrap();
        let qa = preview.qa_gate.unwrap();
        assert!(!qa.passed);
        assert!(preview.normalized.is_some() && preview.comparison_original.is_some());
        let fields: Vec<_> = qa
            .pixel_findings
            .iter()
            .filter(|f| f.reason.contains("Preenchimento fora do limite"))
            .collect();
        assert_eq!(fields.len(), 2, "{:?}", qa.reasons);
        assert!(fields[0].rect.x < fields[1].rect.x);
        assert_eq!(fields[0].pixels, 120 * 65);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn source_pixel_cache_reuses_storage_and_reloads_changed_files() {
        let path = std::env::temp_dir().join(format!(
            "hmi-frame-cache-{}-{}.bmp",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        DynamicImage::new_rgb8(8, 4).save(&path).unwrap();
        let source = Source::Image(path.clone());
        let mut cache = None;
        let (first, v1) = load_cached_original(&source, &mut cache).unwrap();
        let (second, _) = load_cached_original(&source, &mut cache).unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        image::RgbImage::from_fn(128, 64, |x, y| {
            image::Rgb([x as u8, y as u8, (x * y) as u8])
        })
        .save(&path)
        .unwrap();
        let (changed, v2) = load_cached_original(&source, &mut cache).unwrap();
        assert_ne!(v1, v2);
        assert!(!Arc::ptr_eq(&first, &changed));
        assert_eq!(changed.width(), 128);
        let modified = path.metadata().unwrap().modified().unwrap();
        let length = path.metadata().unwrap().len();
        let mut reviewed = Page::new(0, "same metadata".into(), source.clone());
        reviewed.analyzed = true;
        image::RgbImage::from_pixel(128, 64, image::Rgb([200, 210, 220]))
            .save(&path)
            .unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(modified))
            .unwrap();
        assert!(reviewed.needs_ocr());
        assert_eq!(path.metadata().unwrap().len(), length);
        let (replaced, _) = load_cached_original(&source, &mut cache).unwrap();
        assert!(!Arc::ptr_eq(&changed, &replaced));
        assert_eq!(replaced.to_rgb8().get_pixel(0, 0).0, [200, 210, 220]);
        std::fs::remove_file(path).unwrap();
    }
    fn heuristic_settings() -> Settings {
        Settings {
            ..Settings::default()
        }
    }

    #[test]
    fn filter_changes_reuse_pending_ocr_but_crop_changes_do_not() {
        let path =
            std::env::temp_dir().join(format!("worker-analysis-reuse-{}.png", std::process::id()));
        image::RgbImage::from_pixel(32, 32, image::Rgb([192; 3]))
            .save(&path)
            .unwrap();
        let input = Page::new(0, "reuse".into(), Source::Image(path.clone()));
        let mut recognized = input.clone();
        recognized.apply_ocr_result(Vec::new(), 0., recognized.source.version().unwrap());
        let old_key = analysis_key(&input).unwrap();
        let mut analysis = Some((old_key.clone(), recognized));
        let result = render_cached_preview(
            &input,
            DynamicImage::new_rgb8(32, 32),
            &heuristic_settings(),
            false,
            &mut analysis,
            |_| {},
        )
        .unwrap();
        assert!(result.analyzed_page.unwrap().analyzed);
        let mut crop_changed = input;
        crop_changed.set_crop(BoxN {
            x: 0.,
            y: 0.,
            w: 0.5,
            h: 1.,
        });
        assert_ne!(analysis_key(&crop_changed).unwrap(), old_key);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn normalized_screen_keeps_the_process_title_above_the_canvas() {
        use crate::model::{Kind, Region};
        use image::{Rgb, RgbImage};
        let mut rgb = RgbImage::from_pixel(2500, 1000, Rgb([192; 3]));
        for y in 0..60 {
            for x in 0..2500 {
                rgb.put_pixel(x, y, Rgb([40; 3]));
            }
        }
        for y in 60..115 {
            for x in 0..2500 {
                rgb.put_pixel(x, y, Rgb([235; 3]));
            }
        }
        for y in 75..100 {
            for x in 800..1300 {
                rgb.put_pixel(x, y, Rgb([10; 3]));
            }
        }
        let mut page = page(0);
        page.analyzed = true;
        page.regions.push(Region {
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "OVERVIEW: GAS DEHYDRATION".into(),
            kind: Kind::Label,
            rect: BoxN {
                x: 800. / 2500.,
                y: 75. / 1000.,
                w: 500. / 2500.,
                h: 25. / 1000.,
            },
        });
        let settings = Settings {
            remove_values: false,
            remove_dynamic_status: false,
            remove_colored_borders: false,
            clean_experion_controls: false,
            sharpness: false,
            deskew: false,
            ..Default::default()
        };
        let result = render_preview(&page, DynamicImage::ImageRgb8(rgb), &settings, false).unwrap();
        let after = result.normalized.as_ref().unwrap().to_rgb8();
        assert!(
            !result.qa_gate.as_ref().unwrap().experion_chrome_detected,
            "The retained process title must not be reported as leftover system chrome"
        );
        let title_rows = (0..after.height())
            .filter(|&y| {
                after.get_pixel(after.width() / 2, y)[0] < 60 && after.get_pixel(860, y)[0] > 150
            })
            .count();
        assert!(
            (28..=33).contains(&title_rows),
            "Process title was cropped out of the normalized display"
        );
        let before = result.comparison_original.unwrap().to_rgb8();
        assert_eq!(before.dimensions(), after.dimensions());
        let heading = page.regions[0].rect;
        let normalized_box = result.geometry.unwrap().map_rect(heading).unwrap();
        assert!((normalized_box.x + normalized_box.w * 0.5 - 0.5).abs() < 0.001);
        assert!(
            before.pixels().zip(after.pixels()).any(|(a, b)| a != b),
            "The comparison retains the source title position; normalized title is centered"
        );
    }

    #[test]
    fn comparison_uses_the_same_crop_as_normalized_pixels() {
        use image::{Rgb, RgbImage};
        let mut rgb = RgbImage::from_pixel(1600, 1100, Rgb([192; 3]));
        for y in 0..80 {
            for x in 0..1600 {
                rgb.put_pixel(x, y, Rgb([40; 3]));
            }
        }
        for (x0, y0) in [(400, 300), (1200, 800)] {
            for y in y0..y0 + 12 {
                for x in x0..x0 + 12 {
                    rgb.put_pixel(x, y, Rgb([10; 3]));
                }
            }
        }
        let mut page = page(0);
        page.analyzed = true;
        let settings = Settings {
            remove_values: false,
            remove_dynamic_status: false,
            remove_colored_borders: false,
            clean_experion_controls: false,
            sharpness: false,
            deskew: false,
            ..Default::default()
        };
        let result = render_preview(&page, DynamicImage::ImageRgb8(rgb), &settings, false).unwrap();
        let before = result.comparison_original.unwrap().to_rgb8();
        let after = result.normalized.as_ref().unwrap().to_rgb8();
        assert!(
            after.dimensions() == settings.size(),
            "Review must use the export dimensions"
        );
        assert_eq!(before.dimensions(), after.dimensions());
        assert!(
            before.pixels().zip(after.pixels()).all(|(a, b)| a
                .0
                .iter()
                .zip(b.0)
                .all(|(a, b)| a.abs_diff(b) <= 4)),
            "Static features shifted between comparison layers"
        );
    }

    #[test]
    fn review_keeps_source_detail_and_legacy_toggle_cannot_disable_automatic_cleanup() {
        use crate::model::{Kind, Region};
        use image::{Rgb, RgbImage};
        let mut rgb = RgbImage::from_pixel(2500, 1000, Rgb([217, 217, 217]));
        for x in 0..2500 {
            rgb.put_pixel(x, 250, Rgb([32, 32, 32]));
        }
        for y in 450..470 {
            for x in 1010..1013 {
                rgb.put_pixel(x, y, Rgb([32, 32, 32]));
            }
        }
        let original = DynamicImage::ImageRgb8(rgb);
        let mut page = page(0);
        page.analyzed = true;
        page.regions = vec![Region {
            manual: true,
            remove: true,
            numeric_only: true,
            number_bbox: None,
            confidence: Some(1.0),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "12.5".into(),
            rect: BoxN {
                x: 0.4,
                y: 0.4,
                w: 0.04,
                h: 0.1,
            },
            kind: Kind::Value,
        }];
        let settings = Settings {
            sharpness: false,
            remove_dynamic_status: false,
            trim_system_chrome: false,
            remove_colored_borders: false,
            clean_experion_controls: false,
            resolution: crate::model::OutputResolution::FullHd1920x1080,
            ..heuristic_settings()
        };
        let dimensions = settings.size();
        let removed = render_preview(&page, original.clone(), &settings, false).unwrap();
        let preserved = render_preview(
            &page,
            original,
            &Settings {
                remove_values: false,
                ..settings
            },
            false,
        )
        .unwrap();
        assert_eq!(
            removed.normalized.as_ref().unwrap().width(),
            3072,
            "Review and export share the fixed resolution"
        );
        assert_eq!(
            (removed.original.width(), removed.original.height()),
            (2500, 1000)
        );
        assert_eq!(
            removed.original.to_rgb8().get_pixel(1011, 459).0,
            [32; 3],
            "The source digit remains intact at native resolution"
        );
        let removed = removed.normalized.as_ref().unwrap().to_rgb8();
        let preserved = preserved.normalized.as_ref().unwrap().to_rgb8();
        let geometry =
            crate::processing::ImageGeometry::new((2500, 1000), (0, 0, 2500, 1000), 0., dimensions);
        let point = geometry
            .map_rect(BoxN {
                x: 1011. / 2500.,
                y: 459. / 1000.,
                w: 1. / 2500.,
                h: 1. / 1000.,
            })
            .unwrap();
        let (x, y) = (
            (point.x * removed.width() as f32) as u32,
            (point.y * removed.height() as f32) as u32,
        );
        assert_eq!(removed.get_pixel(x, y).0, [217, 217, 217]);
        assert_eq!(
            removed, preserved,
            "A legacy toggle cannot change the effective cleanup policy"
        );
        let line = geometry
            .map_rect(BoxN {
                x: 0.2,
                y: 0.25,
                w: 0.001,
                h: 0.001,
            })
            .unwrap();
        let (lx, ly) = (
            (line.x * removed.width() as f32) as u32,
            (line.y * removed.height() as f32) as u32,
        );
        assert!(
            removed.get_pixel(lx, ly).0.iter().all(|c| *c < 160),
            "The static process line remains visible"
        );
    }
    fn page(id: usize) -> Page {
        Page::new(
            id,
            format!("{id}"),
            Source::Image("assets/Demo_Separacao.jpg".into()),
        )
    }
    #[test]
    fn viewport_changes_replace_stale_work_and_user_commands_take_priority() {
        let mut queue = Scheduler::default();
        queue.enqueue(Task::Thumbnails(vec![page(0), page(1)], vec![page(2)]));
        queue.enqueue(Task::Thumbnails(vec![page(100)], vec![page(99), page(101)]));
        queue.enqueue(Task::Preview(
            Box::new(page(200)),
            heuristic_settings(),
            1,
            true,
        ));
        assert!(matches!(queue.next(), Some(Work::Task(t)) if matches!(*t, Task::Preview(..))));
        assert!(matches!(
            queue.next(),
            Some(Work::Thumbnail(p, true)) if p.id == 100
        ));
        assert!(matches!(
            queue.next(),
            Some(Work::Thumbnail(p, false)) if p.id == 99
        ));
        assert!(matches!(
            queue.next(),
            Some(Work::Thumbnail(p, false)) if p.id == 101
        ));
        assert!(queue.empty());
    }
}

#[test]
fn worker_colors_match_the_previous_rgba_upload_for_opaque_and_transparent_pixels() {
    let rgb = image::RgbImage::from_fn(29, 23, |x, y| image::Rgb([x as u8, y as u8, 127]));
    let alpha =
        image::RgbaImage::from_fn(29, 23, |x, y| image::Rgba([5, x as u8, 21, (y * 10) as u8]));
    for img in [
        DynamicImage::ImageRgb8(rgb),
        DynamicImage::ImageRgba8(alpha),
        DynamicImage::new_luma8(29, 23),
    ] {
        let old = egui::ColorImage::from_rgba_unmultiplied([29, 23], img.to_rgba8().as_raw());
        let new = color_image(&img);
        assert_eq!(new.size, old.size);
        assert_eq!(new.pixels, old.pixels);
    }
}

#[cfg(test)]
mod import_transaction_tests {
    use super::*;
    fn page(id: usize) -> Page {
        Page::new(
            id,
            "page".into(),
            Source::Image("unavailable-test-source.png".into()),
        )
    }
    #[test]
    fn cumulative_limit_is_transactional_and_distinct_from_start_id() {
        let paths = vec!["a".into(), "b".into()];
        let mut calls = 0;
        let (pages, errors) = import_batch_with(
            paths,
            700,
            crate::session::MAX_PAGES - 1,
            &AtomicBool::new(false),
            |_, id| {
                calls += 1;
                Ok(vec![page(id)])
            },
        );
        assert_eq!(calls, 2);
        assert!(pages.is_empty());
        assert_eq!(errors, ["Projeto excede 10.000 páginas"]);
        let (pages, errors) = import_batch_with(
            vec!["a".into()],
            700,
            crate::session::MAX_PAGES - 1,
            &AtomicBool::new(false),
            |_, id| Ok(vec![page(id)]),
        );
        assert!(errors.is_empty());
        assert_eq!(pages[0].id, 700);
    }
    #[test]
    fn overflowing_next_id_stops_before_import_and_discards_partial_batch() {
        let mut calls = 0;
        let (pages, errors) = import_batch_with(
            vec!["a".into(), "b".into()],
            usize::MAX,
            0,
            &AtomicBool::new(false),
            |_, id| {
                calls += 1;
                Ok(vec![page(id)])
            },
        );
        assert_eq!(calls, 1);
        assert!(pages.is_empty());
        assert_eq!(errors, ["Identificadores de páginas excedem o limite"]);
    }
}
