use crate::{
    cache::{ThumbnailCache, THUMB_WIDTH},
    export::{self, ExportReport},
    ingest,
    model::{BoxN, Page, Settings, Source},
    ocr, processing,
};
use eframe::egui;
use image::DynamicImage;
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
};

pub enum Task {
    Import(Vec<PathBuf>, usize),
    Thumbnails(Vec<Page>, Vec<Page>),
    LoadZoom(usize, Source),
    SearchText(Vec<Page>, String, u64),
    Preview(Box<Page>, Settings, u64, bool),
    Analyze(Vec<Page>),
    AutoCrop(Vec<Page>),
    Export(Vec<Page>, Settings, PathBuf),
}
pub enum Message {
    Imported(Vec<Page>, Vec<String>),
    Thumbnail(usize, Source, Result<DynamicImage, String>),
    ZoomLoaded(usize, Source, Result<DynamicImage, String>),
    SearchResults(String, Vec<usize>, u64),
    Preview(u64, Result<PreviewImages, String>),
    Updated(Box<Page>),
    Progress(usize, usize, String),
    Finished,
    Exported(Result<ExportReport, String>),
    Error(String),
}
pub struct PreviewImages {
    pub original: DynamicImage,
    pub normalized: DynamicImage,
    pub warning: String,
    pub qa_gate: Option<crate::experion_theme::QaGateReport>,
    pub filters_applied: Vec<String>,
}
pub fn start(ctx: egui::Context, cancel: Arc<AtomicBool>) -> (Sender<Task>, Receiver<Message>) {
    let (tx, rx) = mpsc::channel();
    let (out, input) = mpsc::channel();
    std::thread::spawn(move || {
        let mut thumbnails = ThumbnailCache::local();
        type TextKey = (PathBuf, u64, Option<std::time::SystemTime>);
        let mut pdf_text_cache: HashMap<TextKey, Vec<String>> = HashMap::new();
        let mut docx_text_cache: HashMap<TextKey, HashMap<String, String>> = HashMap::new();
        let mut original_preview: Option<(
            Source,
            u64,
            Option<std::time::SystemTime>,
            DynamicImage,
        )> = None;
        let mut scheduler = Scheduler::default();
        let send = |msg| {
            let _ = out.send(msg);
            ctx.request_repaint();
        };
        loop {
            if scheduler.empty() {
                match rx.recv() {
                    Ok(task) => scheduler.enqueue(task),
                    Err(_) => break,
                }
            }
            while let Ok(task) = rx.try_recv() {
                scheduler.enqueue(task);
            }
            let Some(work) = scheduler.next() else {
                continue;
            };
            let task = match work {
                Work::Thumbnail(page, visible) => {
                    let result =
                        thumbnails.load(&page.source, || ingest::load(&page.source, THUMB_WIDTH));
                    if visible {
                        send(Message::Thumbnail(
                            page.id,
                            page.source.clone(),
                            result.map_err(|e| format!("{e:#}")),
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
                Task::Import(paths, start) => {
                    let mut pages = vec![];
                    let mut errors = vec![];
                    for path in paths {
                        match ingest::import(&path, start + pages.len()) {
                            Ok(p) => pages.extend(p),
                            Err(e) => errors.push(format!("{}: {e:#}", path.display())),
                        }
                    }
                    send(Message::Imported(pages, errors));
                }
                Task::Thumbnails(..) => {
                    unreachable!("Thumbnail batches are handled by the scheduler")
                }
                Task::LoadZoom(id, source) => {
                    let result = ingest::load(&source, 2400).map_err(|e| format!("{e:#}"));
                    send(Message::ZoomLoaded(id, source, result));
                }
                Task::SearchText(pages, query, search_rev) => {
                    let needle = query.trim().to_lowercase();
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
                                        if let Ok(meta) = path.metadata() {
                                            let key =
                                                (path.clone(), meta.len(), meta.modified().ok());
                                            if !pdf_text_cache.contains_key(&key) {
                                                if pdf_text_cache.len() >= 8 {
                                                    pdf_text_cache.clear();
                                                }
                                                if let Ok(texts) =
                                                    ingest::extract_pdf_page_texts(path)
                                                {
                                                    pdf_text_cache.insert(key.clone(), texts);
                                                }
                                            }
                                            if let Some(text) = pdf_text_cache
                                                .get(&key)
                                                .and_then(|texts| texts.get(*idx as usize))
                                            {
                                                hit = text.to_lowercase().contains(&needle);
                                            }
                                        }
                                    }
                                    Source::Docx { path, member } => {
                                        if let Ok(meta) = path.metadata() {
                                            let key =
                                                (path.clone(), meta.len(), meta.modified().ok());
                                            if !docx_text_cache.contains_key(&key) {
                                                if docx_text_cache.len() >= 8 {
                                                    docx_text_cache.clear();
                                                }
                                                if let Ok(map) =
                                                    ingest::extract_docx_figure_texts(path)
                                                {
                                                    docx_text_cache.insert(key.clone(), map);
                                                }
                                            }
                                            if let Some(text) = docx_text_cache
                                                .get(&key)
                                                .and_then(|map| map.get(member))
                                            {
                                                hit = text.to_lowercase().contains(&needle);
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
                Task::Preview(page, settings, rev, full) => {
                    let result = (|| -> anyhow::Result<_> {
                        let metadata = page.source.path().metadata()?;
                        let modified = metadata.modified().ok();
                        let original = if let Some((_, _, _, image)) = original_preview
                            .as_ref()
                            .filter(|(source, length, time, _)| {
                                source == &page.source
                                    && *length == metadata.len()
                                    && *time == modified
                            }) {
                            image.clone()
                        } else {
                            let image = ingest::load(&page.source, 1600)?;
                            original_preview = Some((
                                page.source.clone(),
                                metadata.len(),
                                modified,
                                image.clone(),
                            ));
                            image
                        };
                        if full {
                            Ok(PreviewImages {
                                original: original.clone(),
                                normalized: original,
                                warning: String::new(),
                                qa_gate: None,
                                filters_applied: vec![],
                            })
                        } else {
                            // Fast ~1000px proxy rendering for responsive slider/filter previews;
                            // full-resolution rendering runs strictly during final ZIP export.
                            let proxy_source = if original.width() > 1000 {
                                let proxy_h = ((original.height() as f64 * 1000.0)
                                    / original.width().max(1) as f64)
                                    .round()
                                    .max(1.0) as u32;
                                DynamicImage::ImageRgb8(image::imageops::resize(
                                    &original.to_rgb8(),
                                    1000,
                                    proxy_h,
                                    image::imageops::FilterType::Triangle,
                                ))
                            } else {
                                original.clone()
                            };
                            let mut clean = processing::clean(&proxy_source, &page, &settings);
                            let bg = settings
                                .background
                                .unwrap_or_else(|| processing::dominant(&clean));
                            let target_w = settings.size().0;
                            let was_upscaled = target_w > original.width();
                            let post_report = processing::apply_post_filters_proxy(
                                &mut clean,
                                bg,
                                &settings,
                                was_upscaled,
                            );
                            let qa = crate::experion_theme::run_qa_gate(&clean, clean.dimensions());
                            Ok(PreviewImages {
                                original,
                                normalized: DynamicImage::ImageRgb8(clean),
                                warning: String::new(),
                                qa_gate: Some(qa),
                                filters_applied: post_report.filters_applied,
                            })
                        }
                    })();
                    send(Message::Preview(rev, result.map_err(|e| format!("{e:#}"))));
                }
                Task::Analyze(pages) => {
                    let total = pages.len();
                    for (i, mut p) in pages.into_iter().enumerate() {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        send(Message::Progress(
                            i,
                            total,
                            format!("OCR original · {}", p.label),
                        ));
                        if let Err(e) = ocr::analyze(&mut p) {
                            p.warnings = vec![format!("OCR: {e:#}")];
                            send(Message::Error(format!("{}: {e:#}", p.label)));
                        }
                        send(Message::Updated(Box::new(p)));
                    }
                    send(Message::Finished);
                }
                Task::AutoCrop(pages) => {
                    let total = pages.len();
                    for (i, mut p) in pages.into_iter().enumerate() {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        send(Message::Progress(
                            i,
                            total,
                            format!("Detectando moldura · {}", p.label),
                        ));
                        match ingest::load(&p.source, 1600) {
                            Ok(img) => {
                                let raster_box = processing::auto_crop(&img);
                                let pdf_box = ingest::largest_pdf_image_crop(&p.source)
                                    .ok()
                                    .flatten()
                                    .map(|b| processing::trim_margin(&img, b));
                                let b = match (pdf_box, raster_box) {
                                    (Some(pb), rb) if rb != BoxN::default() => {
                                        let ix0 = pb.x.max(rb.x);
                                        let iy0 = pb.y.max(rb.y);
                                        let ix1 = (pb.x + pb.w).min(rb.x + rb.w);
                                        let iy1 = (pb.y + pb.h).min(rb.y + rb.h);
                                        let inter = (ix1 - ix0).max(0.) * (iy1 - iy0).max(0.);
                                        if rb.w * rb.h > pb.w * pb.h && inter >= pb.w * pb.h * 0.70
                                        {
                                            rb
                                        } else {
                                            pb
                                        }
                                    }
                                    (Some(pb), _) => pb,
                                    (None, rb) => rb,
                                };
                                p.set_crop(b);
                                if b == BoxN::default() {
                                    p.warnings.push("Moldura não identificada com confiança. Ajuste o recorte manualmente.".into());
                                }
                                send(Message::Updated(Box::new(p)));
                            }
                            Err(e) => send(Message::Error(format!("{e:#}"))),
                        }
                    }
                    send(Message::Finished);
                }
                Task::Export(pages, settings, path) => {
                    let result =
                        export::export(pages, settings, &path, cancel.clone(), |i, n, s| {
                            send(Message::Progress(i, n, s))
                        });
                    send(Message::Exported(result.map_err(|e| format!("{e:#}"))));
                }
            }
        }
    });
    (tx, input)
}

#[derive(Default)]
struct Scheduler {
    jobs: VecDeque<Task>,
    visible: VecDeque<Page>,
    prefetch: VecDeque<Page>,
}
enum Work {
    Task(Box<Task>),
    Thumbnail(Box<Page>, bool),
}
impl Scheduler {
    fn enqueue(&mut self, task: Task) {
        match task {
            Task::Thumbnails(visible, prefetch) => {
                self.visible = visible.into();
                self.prefetch = prefetch.into();
            }
            task => self.jobs.push_back(task),
        }
    }
    fn empty(&self) -> bool {
        self.jobs.is_empty() && self.visible.is_empty() && self.prefetch.is_empty()
    }
    fn next(&mut self) -> Option<Work> {
        self.jobs
            .pop_front()
            .map(|task| Work::Task(Box::new(task)))
            .or_else(|| {
                self.visible
                    .pop_front()
                    .map(|p| Work::Thumbnail(Box::new(p), true))
            })
            .or_else(|| {
                self.prefetch
                    .pop_front()
                    .map(|p| Work::Thumbnail(Box::new(p), false))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn page(id: usize) -> Page {
        Page::new(id, format!("{id}"), Source::Image("fixture.jpg".into()))
    }
    #[test]
    fn viewport_changes_replace_stale_work_and_user_commands_take_priority() {
        let mut queue = Scheduler::default();
        queue.enqueue(Task::Thumbnails(vec![page(0), page(1)], vec![page(2)]));
        queue.enqueue(Task::Thumbnails(vec![page(100)], vec![page(99), page(101)]));
        queue.enqueue(Task::Preview(
            Box::new(page(200)),
            Settings::default(),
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
