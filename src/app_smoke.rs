use super::*;

fn configure_normalized_view(views: &mut DisplayViews, stage: &str) {
    // The first synchronized frame refits the normalized pane from the original.
    // Keep this single diagnostic view independent so it actually exercises 100%.
    views.normalized.fit();
    views.synced = stage != "11-normalized-zoom";
    if !views.synced {
        views.normalized.set_100();
    }
}

/// Command-line diagnostics are isolated from document and editing state.
pub(super) struct Diagnostics {
    pub(super) smoke: Option<UiSmoke>,
    pub(super) screenshot: Option<PathBuf>,
    pub(super) capture: FrameCapture,
}
impl Diagnostics {
    pub(super) fn new(screenshot: Option<PathBuf>) -> Self {
        Self {
            smoke: None,
            screenshot,
            capture: FrameCapture::default(),
        }
    }
}

pub(super) struct UiSmoke {
    pub(super) directory: PathBuf,
    pub(super) stage: usize,
    pub(super) frames: usize,
    captures: std::collections::BTreeMap<String, String>,
    capture: FrameCapture,
    pub(super) initial_crop: BoxN,
    preferences: PreferenceProbe,
}

struct PreferenceProbe {
    path: PathBuf,
    before: Option<SourceVersion>,
}

impl PreferenceProbe {
    fn snapshot(path: &std::path::Path) -> std::io::Result<Option<SourceVersion>> {
        match Source::Image(path.to_path_buf()).version() {
            Ok(value) => Ok(Some(value)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn start(path: PathBuf) -> std::io::Result<Self> {
        Ok(Self {
            before: Self::snapshot(&path)?,
            path,
        })
    }

    fn changed(&self) -> bool {
        // A failed final check cannot be reported as evidence of isolation.
        Self::snapshot(&self.path).map_or(true, |after| after != self.before)
    }
}

/// A viewport screenshot is deferred to another frame by eframe. On Windows
/// the drawable can disappear between request and readback during a resize.
/// Read at the end of the Glow paint pass using its actual physical dimensions.
#[derive(Default)]
pub(super) struct FrameCapture {
    previous: Option<[u32; 2]>,
    pending: Option<std::sync::mpsc::Receiver<egui::ColorImage>>,
}

fn readable_frame(expected: [u32; 2], actual: [u32; 2]) -> bool {
    let [w, h] = actual;
    expected == actual
        && w > 0
        && h > 0
        && w.checked_mul(h).and_then(|n| n.checked_mul(4)).is_some()
}

impl FrameCapture {
    pub(super) fn poll(&mut self, ctx: &egui::Context, ready: bool) -> Option<egui::ColorImage> {
        if ctx.will_discard() {
            ctx.request_repaint();
            return None;
        }
        let viewport = ctx.input(|i| {
            i.raw.screen_rect.filter(|rect| {
                ready
                    && i.viewport().minimized != Some(true)
                    && rect.is_finite()
                    && rect.is_positive()
            })
        });
        let Some(rect) = viewport else {
            *self = Self::default();
            ctx.request_repaint_after(Duration::from_millis(100));
            return None;
        };
        let px = (rect.size() * ctx.pixels_per_point()).round();
        let expected = [px.x as u32, px.y as u32];
        ctx.request_repaint_after(Duration::from_millis(30));
        if self.previous.replace(expected) != Some(expected) || expected.contains(&0) {
            self.pending = None;
            return None;
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(image) => {
                    *self = Self::default();
                    return Some(image);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return None,
                // A discarded pass or a resized surface produced no image.
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.pending = None,
            }
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.pending = Some(rx);
        ctx.debug_painter().add(egui::PaintCallback {
            rect,
            callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |info, painter| {
                if readable_frame(expected, info.screen_size_px) {
                    let _ = tx.try_send(painter.read_screen_rgba(info.screen_size_px));
                }
            })),
        });
        None
    }
}

pub(super) fn save_rgba_screenshot(
    path: &std::path::Path,
    image: &egui::ColorImage,
) -> anyhow::Result<()> {
    let pixels: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
    image::save_buffer(
        path,
        &pixels,
        image.width() as u32,
        image.height() as u32,
        image::ColorType::Rgba8,
    )?;
    Ok(())
}

const SMOKE_STAGES: [(&str, Language, Theme, bool, usize); 23] = [
    (
        "01-about-pt-light",
        Language::Portuguese,
        Theme::Light,
        true,
        0,
    ),
    ("02-about-en-dark", Language::English, Theme::Dark, true, 0),
    (
        "03-about-en-light",
        Language::English,
        Theme::Light,
        true,
        0,
    ),
    (
        "04-about-pt-dark",
        Language::Portuguese,
        Theme::Dark,
        true,
        0,
    ),
    (
        "05-select-en-light",
        Language::English,
        Theme::Light,
        false,
        0,
    ),
    (
        "06-select-pt-dark",
        Language::Portuguese,
        Theme::Dark,
        false,
        0,
    ),
    ("07-crop-en-dark", Language::English, Theme::Dark, false, 1),
    (
        "08-review-en-light",
        Language::English,
        Theme::Light,
        false,
        2,
    ),
    (
        "09-review-package-en-dark",
        Language::English,
        Theme::Dark,
        false,
        2,
    ),
    (
        "10-review-pt-dark",
        Language::Portuguese,
        Theme::Dark,
        false,
        2,
    ),
    (
        "11-normalized-zoom",
        Language::English,
        Theme::Dark,
        false,
        2,
    ),
    (
        "12-normalized-expanded",
        Language::English,
        Theme::Light,
        false,
        2,
    ),
    (
        "13-values-minimum-window",
        Language::Portuguese,
        Theme::Light,
        false,
        2,
    ),
    (
        "14-comparison-pt-light",
        Language::Portuguese,
        Theme::Light,
        false,
        2,
    ),
    (
        "15-comparison-en-dark-zoom",
        Language::English,
        Theme::Dark,
        false,
        2,
    ),
    (
        "16-comparison-full-original",
        Language::Portuguese,
        Theme::Dark,
        false,
        2,
    ),
    (
        "17-comparison-full-normalized",
        Language::Portuguese,
        Theme::Light,
        false,
        2,
    ),
    (
        "18-review-batch-three",
        Language::Portuguese,
        Theme::Light,
        false,
        2,
    ),
    (
        "19-export-error-pt-dark",
        Language::Portuguese,
        Theme::Dark,
        false,
        3,
    ),
    (
        "20-help-pt-light",
        Language::Portuguese,
        Theme::Light,
        false,
        0,
    ),
    (
        "21-export-pt-light",
        Language::Portuguese,
        Theme::Light,
        false,
        3,
    ),
    (
        "22-review-pt-light",
        Language::Portuguese,
        Theme::Light,
        false,
        2,
    ),
    (
        "23-region-editor-pt-light",
        Language::Portuguese,
        Theme::Light,
        false,
        2,
    ),
];

impl App {
    /// Capture real rendered windows without changing the user's saved preferences.
    pub fn configure_ui_smoke(
        &mut self,
        ctx: &egui::Context,
        directory: PathBuf,
    ) -> anyhow::Result<()> {
        std::fs::create_dir_all(&directory)?;
        let preferences = PreferenceProbe::start(
            self.shell
                .preferences_path
                .clone()
                .unwrap_or_else(Preferences::path),
        )?;
        let source = directory.join("Demo_Separacao.jpg");
        std::fs::write(&source, include_bytes!("../assets/Demo_Separacao.jpg"))?;
        let mut page = Page::new(0, "Demo_Separacao.jpg".into(), Source::Image(source));
        let mut page = std::thread::spawn(move || -> anyhow::Result<Page> {
            crate::ocr::analyze(&mut page)?;
            Ok(page)
        })
        .join()
        .map_err(|_| anyhow::anyhow!("UI fixture OCR thread failed"))??;
        if let Some(region) = page.regions.iter_mut().find(|r| r.numeric_value()) {
            region.remove = false;
            region.manual = true;
        }
        self.project.pages = (0..3)
            .map(|id| {
                let mut p = page.clone();
                p.id = id;
                p.selected = true;
                p.label = format!("Demo_{:02}.jpg", id + 1);
                p
            })
            .collect();
        let initial_crop = self.project.pages[0].crop;
        self.selection.range = range_text(&self.project.pages);
        self.set_focus(0);
        self.shell.preferences_path = None;
        self.shell.diagnostics.smoke = Some(UiSmoke {
            preferences,
            directory,
            stage: 0,
            captures: Default::default(),
            frames: 0,
            capture: FrameCapture::default(),
            initial_crop,
        });
        self.configure_smoke_stage(ctx);
        Ok(())
    }

    pub(super) fn configure_smoke_stage(&mut self, ctx: &egui::Context) {
        let (stage, initial_crop) = {
            let smoke = self.shell.diagnostics.smoke.as_ref().unwrap();
            (smoke.stage, smoke.initial_crop)
        };
        let (_, language, theme, about, step) = SMOKE_STAGES[stage];
        self.shell.preferences = Preferences {
            language,
            theme,
            ..self.shell.preferences.clone()
        };
        self.shell.preferences.apply(ctx);
        self.shell.show_about = about;
        self.shell.show_help = stage == 19;
        self.feedback.show_errors = false;
        self.shell.confirm_close = false;
        self.thumbnails.zoom = None;
        self.export.report = None;
        self.export.last_error = None;
        self.feedback.errors.clear();
        self.feedback.notice =
            "Processamento concluído. Confira os resultados e eventuais avisos.".into();
        self.feedback.notice_kind = NoticeKind::Info;
        self.review.workspace = app_review_workspace::Workspace::default();
        if stage == 9 {
            self.review.workspace.pane = app_review_workspace::Pane::Adjustments;
            self.open_adjustment();
        }
        self.project.settings = Settings::default();
        configure_normalized_view(&mut self.views, SMOKE_STAGES[stage].0);
        self.views.comparison_view.fit();
        self.views.expanded_view.fit();
        self.views.expanded = if stage == 11 { Some(true) } else { None };
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(if stage == 12 {
            Vec2::new(1120., 740.)
        } else {
            Vec2::new(1360., 860.)
        }));
        self.views.comparison = (13..=16).contains(&stage);
        let desired_crop = if stage == 13 {
            BoxN {
                x: 0.08,
                y: 0.1,
                w: 0.84,
                h: 0.8,
            }
        } else {
            initial_crop
        };
        if self.project.pages[0].crop != desired_crop {
            self.project.pages[0].set_crop(desired_crop);
            self.invalidate();
        }
        self.views.split = if stage == 15 {
            1.0
        } else if stage == 16 {
            0.0
        } else {
            0.5
        };
        if stage == 14 {
            self.views.comparison_view.scale = Some(0.8);
        }
        if stage == 18 {
            self.export.last_error = Some("Demo_02.jpg · Arquivo de origem indisponível".into());
        }
        if self.flow.step > step {
            self.go(step);
        }
        self.drive_smoke_workflow();
        self.project.dirty = false;
    }

    fn drive_smoke_workflow(&mut self) {
        let Some(smoke) = &self.shell.diagnostics.smoke else {
            return;
        };
        let Some(stage) = SMOKE_STAGES.get(smoke.stage) else {
            return;
        };
        let target = stage.4;
        if self.worker.busy {
            return;
        }
        if target >= 2
            && self
                .project
                .pages
                .iter()
                .any(|p| p.selected && !p.crop_confirmed())
            && self.flow.step > 1
        {
            self.go(1);
        }
        for _ in 0..3 {
            if self.worker.busy || self.flow.step >= target {
                break;
            }
            // Exercise the same validation and advisory QA flow as the primary action.
            self.advance_workflow();
        }
    }

    pub(super) fn capture_ui_smoke(&mut self, ctx: &egui::Context) {
        self.drive_smoke_workflow();
        if self
            .shell
            .diagnostics
            .smoke
            .as_ref()
            .is_some_and(|s| s.stage == 22)
            && self.flow.step == 2
            && self.review.workspace.draft.is_none()
        {
            if let Some((page, index)) = self.selection.focus.and_then(|p| {
                self.project.pages[p]
                    .regions
                    .iter()
                    .position(|r| r.kind == Kind::Value)
                    .map(|i| (p, i))
            }) {
                self.focus_region(page, index);
            }
        }
        let review_ready = self.flow.step != 2
            || self
                .selection
                .focus
                .is_none_or(|id| self.preparation_ready(id));
        let Some(smoke) = self.shell.diagnostics.smoke.as_mut() else {
            return;
        };
        if smoke.stage >= SMOKE_STAGES.len() {
            return;
        }
        smoke.frames += 1;
        ctx.request_repaint_after(Duration::from_millis(30));
        let ready = smoke.frames >= (if smoke.stage == 9 { 12 } else { 5 })
            && self.flow.step == SMOKE_STAGES[smoke.stage].4
            && !self.worker.busy
            && !self.preview.inflight
            && self.preview.due.is_none()
            && review_ready;
        if let Some(image) = smoke.capture.poll(ctx, ready) {
            let path = smoke
                .directory
                .join(format!("{}.png", SMOKE_STAGES[smoke.stage].0));
            save_rgba_screenshot(&path, &image).expect("Save UI screenshot");
            use sha2::{Digest, Sha256};
            let capture = std::fs::read(&path).expect("Read UI screenshot");
            smoke.captures.insert(
                SMOKE_STAGES[smoke.stage].0.to_owned(),
                format!("{:x}", Sha256::digest(capture)),
            );
            smoke.stage += 1;
            smoke.frames = 0;
            if smoke.stage == SMOKE_STAGES.len() {
                let report = serde_json::json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "capture_sha256": smoke.captures,
                    "screenshots": SMOKE_STAGES.iter().map(|s| s.0).collect::<Vec<_>>(),
                    "errors": self.feedback.errors,
                    "preferences_written": smoke.preferences.changed()
                });
                std::fs::write(
                    smoke.directory.join("ui-smoke.json"),
                    serde_json::to_vec_pretty(&report).unwrap(),
                )
                .unwrap();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                self.configure_smoke_stage(ctx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_zoom_stays_at_native_scale_and_does_not_leak_to_the_next_stage() {
        let mut views = DisplayViews::default();
        configure_normalized_view(&mut views, SMOKE_STAGES[10].0);
        assert!(!views.synced);
        assert_eq!(views.normalized.scale, Some(1.0));
        configure_normalized_view(&mut views, SMOKE_STAGES[11].0);
        assert!(views.synced);
        assert_eq!(views.normalized.scale, None);
    }

    #[test]
    fn smoke_probe_detects_new_changed_and_removed_preferences() {
        let path = crate::preferences::unique_temp_path(&std::env::temp_dir().join("smoke-prefs"));
        let empty = PreferenceProbe::start(path.clone()).unwrap();
        assert!(!empty.changed());
        std::fs::write(&path, b"{}").unwrap();
        assert!(empty.changed());
        let initial = PreferenceProbe::start(path.clone()).unwrap();
        assert!(!initial.changed());
        std::fs::write(&path, b"{\"theme\":1}").unwrap();
        assert!(initial.changed());
        std::fs::remove_file(path).unwrap();
        assert!(initial.changed());
    }

    #[test]
    fn capture_checks_the_drawable_at_readback_including_minimum_window_transition() {
        let small = [1120, 740];
        let normal = [1360, 860];
        assert!(readable_frame(small, small));
        assert!(readable_frame(normal, normal));
        assert!(!readable_frame(small, normal));
        assert!(!readable_frame(normal, small));
        for invalid in [[0, 740], [1360, 0], [0, 0], [u32::MAX, 860], [65536, 16384]] {
            assert!(!readable_frame(normal, invalid));
            assert!(!readable_frame(invalid, invalid));
        }
    }

    #[test]
    fn capture_retries_discarded_frames_and_rejects_stale_pixels_after_resize() {
        let ctx = egui::Context::default();
        let mut capture = FrameCapture::default();
        let frame = |capture: &mut FrameCapture, size: Vec2, minimized: bool| {
            let mut raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            };
            raw.viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .minimized = Some(minimized);
            let mut image = None;
            let _ = ctx.run(raw, |ctx| image = capture.poll(ctx, true));
            image
        };
        let small = Vec2::new(1120., 740.);
        let normal = Vec2::new(1360., 860.);
        assert!(frame(&mut capture, small, false).is_none());
        assert!(capture.pending.is_none());
        // Dropping the output without painting simulates a discarded pass.
        for _ in 0..2 {
            assert!(frame(&mut capture, small, false).is_none());
            assert!(capture.pending.is_some());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(egui::ColorImage::filled([1120, 740], Color32::BLACK))
            .unwrap();
        capture.pending = Some(rx);
        assert!(frame(&mut capture, normal, false).is_none());
        assert!(capture.pending.is_none());
        assert!(frame(&mut capture, normal, true).is_none());
        assert!(capture.previous.is_none());
        assert!(frame(&mut capture, normal, false).is_none());
        assert!(frame(&mut capture, normal, false).is_none());
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(egui::ColorImage::filled([1360, 860], Color32::WHITE))
            .unwrap();
        capture.pending = Some(rx);
        assert_eq!(
            frame(&mut capture, normal, false).unwrap().size,
            [1360, 860]
        );
        assert!(capture.pending.is_none());
        assert!(frame(&mut capture, normal, false).is_none());
    }
}
