use crate::{
    export::{self, ExportReport},
    ingest,
    model::{BoxN, Page, Settings, Source},
    ocr, processing,
};
use eframe::egui;
use image::DynamicImage;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
};

pub enum Task {
    Import(Vec<PathBuf>, usize),
    Thumb(Page),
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
        let send = |msg| {
            let _ = out.send(msg);
            ctx.request_repaint();
        };
        while let Ok(task) = rx.recv() {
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
                Task::Thumb(page) => {
                    send(Message::Thumbnail(
                        page.id,
                        page.source.clone(),
                        ingest::load(&page.source, 260).map_err(|e| format!("{e:#}")),
                    ));
                }
                Task::Preview(page, settings, rev, full) => {
                    let result = (|| -> anyhow::Result<_> {
                        let original = ingest::load(&page.source, 1600)?;
                        if full {
                            Ok((original.clone(), original))
                        } else {
                            let clean = processing::clean(&original, &page, &settings);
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
