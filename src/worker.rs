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
    collections::VecDeque,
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
    Preview(Page, Settings, u64, bool),
    Analyze(Vec<Page>),
    AutoCrop(Vec<Page>),
    Export(Vec<Page>, Settings, PathBuf),
}
pub enum Message {
    Imported(Vec<Page>, Vec<String>),
    Thumbnail(usize, Source, Result<DynamicImage, String>),
    Preview(u64, Result<(DynamicImage, DynamicImage), String>),
    Updated(Page),
    Progress(usize, usize, String),
    Finished,
    Exported(Result<ExportReport, String>),
    Error(String),
}
pub fn start(ctx: egui::Context, cancel: Arc<AtomicBool>) -> (Sender<Task>, Receiver<Message>) {
    let (tx, rx) = mpsc::channel();
    let (out, input) = mpsc::channel();
    std::thread::spawn(move || {
        let mut thumbnails = ThumbnailCache::local();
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
                Work::Task(task) => task,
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
                            Ok((original.clone(), original))
                        } else {
                            let mut clean = processing::clean(&original, &page, &settings);
                            if settings.sharpness {
                                processing::enhance_detail(&mut clean, settings.detail);
                            }
                            Ok((
                                processing::crop(&original, page.crop),
                                DynamicImage::ImageRgb8(clean),
                            ))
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
                        send(Message::Updated(p));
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
                        match ingest::load(&p.source, 1200) {
                            Ok(img) => {
                                let b = processing::auto_crop(&img);
                                p.set_crop(b);
                                if b == BoxN::default() {
                                    p.warnings.push("Moldura não identificada com confiança. Ajuste o recorte manualmente.".into());
                                }
                                send(Message::Updated(p));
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
    Task(Task),
    Thumbnail(Page, bool),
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
            .map(Work::Task)
            .or_else(|| self.visible.pop_front().map(|p| Work::Thumbnail(p, true)))
            .or_else(|| self.prefetch.pop_front().map(|p| Work::Thumbnail(p, false)))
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
        queue.enqueue(Task::Preview(page(200), Settings::default(), 1, true));
        assert!(matches!(queue.next(), Some(Work::Task(Task::Preview(..)))));
        assert!(matches!(
            queue.next(),
            Some(Work::Thumbnail(Page { id: 100, .. }, true))
        ));
        assert!(matches!(
            queue.next(),
            Some(Work::Thumbnail(Page { id: 99, .. }, false))
        ));
        assert!(matches!(
            queue.next(),
            Some(Work::Thumbnail(Page { id: 101, .. }, false))
        ));
        assert!(queue.empty());
    }
}
