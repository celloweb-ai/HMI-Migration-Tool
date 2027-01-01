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
    evidence: Vec<SmokeEvidence>,
    pending_evidence: Option<SmokeEvidence>,
    executable_sha256: String,
    stable_frames: usize,
    started: Instant,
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

#[derive(serde::Deserialize)]
struct SmokePlan {
    schema_version: u8,
    stages: Vec<SmokeStage>,
    windows: SmokeWindows,
}
#[derive(serde::Deserialize)]
struct SmokeWindows {
    default: [f32; 2],
    minimum: [f32; 2],
}
#[derive(serde::Deserialize)]
struct SmokeStage {
    name: String,
    language: String,
    theme: String,
    about: bool,
    step: usize,
    view: String,
    target_zoom: Option<f32>,
    split: Option<f32>,
    minimum_window: bool,
    pane: String,
    prepared_pages: Option<usize>,
    selected_pages: Option<usize>,
    help_close_visible: Option<bool>,
}
fn plan() -> &'static SmokePlan {
    static PLAN: std::sync::OnceLock<SmokePlan> = std::sync::OnceLock::new();
    PLAN.get_or_init(|| {
        let plan: SmokePlan = serde_json::from_str(include_str!("../assets/ui-smoke-stages.json"))
            .expect("embedded smoke schema");
        assert_eq!(plan.schema_version, 1);
        assert!(plan
            .windows
            .default
            .iter()
            .chain(&plan.windows.minimum)
            .all(|v| v.is_finite() && *v > 0.));
        plan
    })
}
fn stages() -> &'static [SmokeStage] {
    &plan().stages
}
fn window_size(spec: &SmokeStage) -> Vec2 {
    let size = if spec.minimum_window {
        plan().windows.minimum
    } else {
        plan().windows.default
    };
    Vec2::new(size[0], size[1])
}
#[derive(serde::Serialize, PartialEq)]
struct SmokeEvidence {
    name: String,
    observed_step: usize,
    observed_prepared_pages: usize,
    observed_selected_pages: usize,
    observed_help_close_visible: Option<bool>,
    observed_help_close_rect: Option<[f32; 4]>,
    observed_help_clip_rect: Option<[f32; 4]>,
    observed_view: String,
    observed_pane: String,
    observed_zoom: Option<f32>,
    observed_split: Option<f32>,
    focus_page_id: Option<usize>,
    revision: u64,
    observed_language: String,
    observed_theme: String,
    verified: bool,
    screenshot_sha256: String,
    observed_viewport_width: f32,
    observed_viewport_height: f32,
    pixels_per_point: f32,
    screenshot_width: usize,
    screenshot_height: usize,
}
fn file_sha256(path: &std::path::Path) -> anyhow::Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut input = std::fs::File::open(path)?;
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 65536];
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        digest.update(&buffer[..n]);
    }
    Ok(format!("{:x}", digest.finalize()))
}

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
            evidence: Vec::new(),
            pending_evidence: None,
            executable_sha256: file_sha256(&std::env::current_exe()?)?,
            stable_frames: 0,
            started: Instant::now(),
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
        let spec = &stages()[stage];
        let language = if spec.language == "en-US" {
            Language::English
        } else {
            Language::Portuguese
        };
        let theme = if spec.theme == "dark" {
            Theme::Dark
        } else {
            Theme::Light
        };
        let (about, step) = (spec.about, spec.step);
        let smoke = self.shell.diagnostics.smoke.as_mut().unwrap();
        smoke.started = Instant::now();
        smoke.stable_frames = 0;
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
        configure_normalized_view(&mut self.views, stages()[stage].name.as_str());
        self.views.comparison_view.fit();
        self.views.expanded_view.fit();
        self.views.expanded = if stage == 11 { Some(true) } else { None };
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(window_size(spec)));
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
        let Some(stage) = stages().get(smoke.stage) else {
            return;
        };
        let target = stage.step;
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

    fn drive_smoke_presentation(&mut self) {
        let Some(smoke) = &self.shell.diagnostics.smoke else {
            return;
        };
        let Some(spec) = stages().get(smoke.stage) else {
            return;
        };
        if self.flow.step != spec.step
            || self.worker.busy
            || self.preview.inflight
            || self.preview.due.is_some()
            || (self.flow.step == 2
                && !self
                    .selection
                    .focus
                    .is_some_and(|id| self.preparation_ready(id)))
        {
            return;
        }
        if self.flow.step == 2 {
            self.review.workspace.collapsed = false;
        }
        self.views.comparison = spec.view == "comparison";
        self.views.expanded = (spec.view == "expanded_normalized").then_some(true);
        if let Some(split) = spec.split {
            self.views.split = split;
        }
        if let Some(zoom) = spec.target_zoom {
            self.views.synced = false;
            if self.views.comparison {
                self.views.comparison_view.scale = Some(zoom);
            } else {
                self.views.normalized.scale = Some(zoom);
            }
        }
        if spec.pane == "adjustments"
            && (self.review.workspace.pane != app_review_workspace::Pane::Adjustments
                || self.review.workspace.adjustment.is_none())
        {
            self.review.workspace.pane = app_review_workspace::Pane::Adjustments;
            self.open_adjustment();
        }
        if spec.pane == "editor" && self.review.workspace.draft.is_none() {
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
    }
    fn smoke_observation(&self, ctx: &egui::Context) -> Option<SmokeEvidence> {
        let smoke = self.shell.diagnostics.smoke.as_ref()?;
        let spec = stages().get(smoke.stage)?;
        let view = if self.views.expanded == Some(true) {
            "expanded_normalized"
        } else if self.views.comparison {
            "comparison"
        } else {
            "two_panels"
        };
        let pane = if self.shell.show_about {
            "about"
        } else if self.shell.show_help {
            "help"
        } else if self.flow.step == 3 {
            "export"
        } else if self.flow.step == 2 && self.review.workspace.collapsed {
            "collapsed"
        } else if self.review.workspace.draft.is_some() {
            "editor"
        } else if self.review.workspace.pane == app_review_workspace::Pane::Adjustments {
            "adjustments"
        } else if self.review.workspace.pane == app_review_workspace::Pane::Queue {
            "queue"
        } else {
            "other"
        };
        let state = if view == "comparison" {
            &self.views.comparison_view
        } else if view == "expanded_normalized" {
            &self.views.expanded_view
        } else {
            &self.views.normalized
        };
        let zoom = state.effective_scale();
        let language = if self.shell.preferences.language == Language::English {
            "en-US"
        } else {
            "pt-BR"
        };
        let theme = if self.shell.preferences.theme == Theme::Dark {
            "dark"
        } else {
            "light"
        };
        let view_ready = self.flow.step != 2
            || (state.initialized()
                && self.preview.cleaned.is_some()
                && (view != "comparison" || self.preview.comparison_original.is_some()));
        let viewport = ctx.input(|input| {
            input
                .viewport()
                .inner_rect
                .unwrap_or(input.content_rect())
                .size()
        });
        let pixels_per_point = ctx.pixels_per_point();
        let size = window_size(spec);
        let viewport_ready = pixels_per_point.is_finite()
            && pixels_per_point > 0.
            && (viewport.x - size.x).abs() <= 2.
            && (viewport.y - size.y).abs() <= 2.;
        let selected_pages = self.project.pages.iter().filter(|p| p.selected).count();
        let prepared_pages = self
            .project
            .pages
            .iter()
            .enumerate()
            .filter(|(id, p)| p.selected && self.preparation_ready(*id))
            .count();
        let counts_ready = spec
            .prepared_pages
            .is_none_or(|expected| prepared_pages == expected)
            && spec
                .selected_pages
                .is_none_or(|expected| selected_pages == expected);
        let pane_ready = pane != "adjustments" || self.review.workspace.adjustment.is_some();
        let help_close_visible =
            (pane == "help").then(|| self.shell.help.guide_close_visible(ctx.content_rect()));
        let help_geometry = (pane == "help")
            .then(|| self.shell.help.guide_close_geometry())
            .flatten();
        let rect_array = |r: Rect| [r.min.x, r.min.y, r.max.x, r.max.y];
        let verified = viewport_ready
            && spec
                .help_close_visible
                .is_none_or(|expected| help_close_visible == Some(expected))
            && counts_ready
            && pane_ready
            && self.flow.step == spec.step
            && view == spec.view
            && pane == spec.pane
            && language == spec.language
            && theme == spec.theme
            && view_ready
            && spec
                .target_zoom
                .is_none_or(|wanted| zoom.is_some_and(|v| (v - wanted).abs() < 0.0001))
            && spec
                .split
                .is_none_or(|wanted| (self.views.split - wanted).abs() < 0.0001)
            && !self.worker.busy
            && !self.preview.inflight
            && self.preview.due.is_none()
            && (self.flow.step != 2
                || self
                    .selection
                    .focus
                    .is_some_and(|id| self.preparation_ready(id)));
        Some(SmokeEvidence {
            name: spec.name.clone(),
            observed_step: self.flow.step,
            observed_prepared_pages: prepared_pages,
            observed_selected_pages: selected_pages,
            observed_help_close_visible: help_close_visible,
            observed_help_close_rect: help_geometry.map(|(button, _)| rect_array(button)),
            observed_help_clip_rect: help_geometry.map(|(_, clip)| rect_array(clip)),
            observed_view: view.into(),
            observed_pane: pane.into(),
            observed_zoom: zoom,
            observed_split: self.views.comparison.then_some(self.views.split),
            focus_page_id: self
                .selection
                .focus
                .and_then(|id| self.project.pages.get(id))
                .map(|p| p.id),
            revision: self.project.content_rev,
            observed_language: language.into(),
            observed_theme: theme.into(),
            verified,
            observed_viewport_width: viewport.x,
            observed_viewport_height: viewport.y,
            pixels_per_point,
            screenshot_sha256: String::new(),
            screenshot_width: 0,
            screenshot_height: 0,
        })
    }
    fn finish_smoke(&mut self, ctx: &egui::Context, failure: Option<String>) {
        if let Some(failure) = failure {
            self.feedback.errors.push(failure);
        }
        let smoke = self.shell.diagnostics.smoke.as_ref().unwrap();
        let report = serde_json::json!({
            "schema_version": plan().schema_version, "version": env!("CARGO_PKG_VERSION"),
            "source_exe_sha256": smoke.executable_sha256,
            "capture_sha256": smoke.captures,
            "screenshots": smoke.evidence.iter().map(|s| &s.name).collect::<Vec<_>>(),
            "stages": smoke.evidence, "errors": self.feedback.errors,
            "preferences_written": smoke.preferences.changed()
        });
        if let Err(error) = std::fs::write(
            smoke.directory.join("ui-smoke.json"),
            serde_json::to_vec_pretty(&report).expect("serializable smoke report"),
        ) {
            eprintln!("UI smoke report: {error}");
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
    pub(super) fn capture_ui_smoke(&mut self, ctx: &egui::Context) {
        if self.shell.diagnostics.smoke.is_none() {
            return;
        }
        self.drive_smoke_workflow();
        if !self.feedback.errors.is_empty() {
            self.finish_smoke(ctx, None);
            return;
        }
        self.drive_smoke_presentation();
        let observed = self.smoke_observation(ctx);
        let Some(smoke) = self.shell.diagnostics.smoke.as_mut() else {
            return;
        };
        if smoke.stage >= stages().len() {
            return;
        }
        smoke.frames += 1;
        if smoke.started.elapsed() > Duration::from_secs(120) {
            let name = stages()[smoke.stage].name.clone();
            self.finish_smoke(
                ctx,
                Some(format!("UI smoke did not reach verified state: {name}")),
            );
            return;
        }
        let ready = observed.as_ref().is_some_and(|state| state.verified);
        if !ready {
            smoke.pending_evidence = None;
        }
        if smoke.capture.pending.is_none() && ready {
            smoke.pending_evidence = observed;
        } else if smoke.pending_evidence.as_ref() != observed.as_ref() {
            // A screenshot callback belongs to the requested rendered revision,
            // never to metadata from a later ready frame.
            smoke.capture = FrameCapture::default();
            smoke.pending_evidence = None;
            smoke.stable_frames = 0;
            return;
        }
        smoke.stable_frames = if ready { smoke.stable_frames + 1 } else { 0 };
        if let Some(image) = smoke
            .capture
            .poll(ctx, ready && smoke.frames >= 5 && smoke.stable_frames >= 3)
        {
            let Some(mut evidence) = smoke.pending_evidence.take().filter(|state| state.verified)
            else {
                return;
            };
            if (image.width() as f32 - evidence.observed_viewport_width * evidence.pixels_per_point)
                .abs()
                > 2.
                || (image.height() as f32
                    - evidence.observed_viewport_height * evidence.pixels_per_point)
                    .abs()
                    > 2.
            {
                self.finish_smoke(
                    ctx,
                    Some("UI capture dimensions do not match viewport/DPI".into()),
                );
                return;
            }
            let name = stages()[smoke.stage].name.clone();
            let path = smoke.directory.join(format!("{name}.png"));
            let hash = match save_rgba_screenshot(&path, &image).and_then(|_| file_sha256(&path)) {
                Ok(hash) => hash,
                Err(error) => {
                    self.finish_smoke(ctx, Some(format!("UI capture: {error}")));
                    return;
                }
            };
            evidence.screenshot_sha256 = hash.clone();
            evidence.screenshot_width = image.width();
            evidence.screenshot_height = image.height();
            smoke.captures.insert(name, hash);
            smoke.evidence.push(evidence);
            smoke.stage += 1;
            smoke.frames = 0;
            smoke.stable_frames = 0;
            if smoke.stage == stages().len() {
                self.finish_smoke(ctx, None);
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
        configure_normalized_view(&mut views, stages()[10].name.as_str());
        assert!(!views.synced);
        assert_eq!(views.normalized.scale, Some(1.0));
        configure_normalized_view(&mut views, stages()[11].name.as_str());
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
    #[test]
    fn named_comparison_and_zoom_are_verified_only_after_the_requested_view_renders() {
        let ctx = egui::Context::default();
        let mut app = regression::canvas_ux_fixture(&ctx);
        app.preview.comparison_original = app.preview.cleaned.clone();
        let source = regression::source("smoke-observation");
        app.shell.demo_temp_paths.push(source.path().to_path_buf());
        app.project.pages[0].source = source;
        app.project.pages[0].analysis_source_version = app.project.pages[0].source.version().ok();
        app.project.pages[0].analysis_crop = Some(app.project.pages[0].crop);
        app.project.pages[0].confirm_crop();
        let quality = crate::experion_theme::run_qa_gate(
            &image::RgbImage::from_pixel(1, 1, image::Rgb([192; 3])),
            (1, 1),
            0,
        );
        app.fixture_prepared(0, quality);
        app.shell.diagnostics.smoke = Some(UiSmoke {
            directory: PathBuf::new(),
            stage: 13,
            frames: 0,
            captures: Default::default(),
            capture: FrameCapture::default(),
            preferences: PreferenceProbe::start(crate::preferences::unique_temp_path(
                &std::env::temp_dir().join("smoke-evidence-prefs"),
            ))
            .unwrap(),
            initial_crop: app.project.pages[0].crop,
            started: Instant::now(),
            stable_frames: 0,
            executable_sha256: String::new(),
            evidence: vec![],
            pending_evidence: None,
        });
        assert!(
            !app.smoke_observation(&ctx).unwrap().verified,
            "A comparison filename is not evidence of comparison mode"
        );
        app.drive_smoke_presentation();
        assert!(
            !app.smoke_observation(&ctx).unwrap().verified,
            "The requested view must actually render"
        );
        for _ in 0..3 {
            regression::canvas_ux_frame(&ctx, &mut app, Vec2::new(1360., 860.), vec![]);
        }
        assert!(app.smoke_observation(&ctx).unwrap().verified);
        app.shell.diagnostics.smoke.as_mut().unwrap().stage = 10;
        app.shell.preferences.language = Language::English;
        app.shell.preferences.theme = Theme::Dark;
        app.shell.preferences.apply(&ctx);
        app.drive_smoke_presentation();
        assert!(
            !app.views.synced,
            "Synchronized geometry must not overwrite the requested normalized zoom"
        );
        for _ in 0..3 {
            regression::canvas_ux_frame(&ctx, &mut app, Vec2::new(1360., 860.), vec![]);
        }
        let observed = app.smoke_observation(&ctx).unwrap();
        assert!(observed.verified);
        assert_eq!(observed.observed_zoom, Some(1.));
        regression::canvas_ux_frame(&ctx, &mut app, Vec2::new(1120., 740.), vec![]);
        assert!(
            !app.smoke_observation(&ctx).unwrap().verified,
            "Default-size scenario must not accept a minimum-size window"
        );
        app.views.comparison = true;
        assert!(!app.smoke_observation(&ctx).unwrap().verified);
        app.drive_smoke_presentation();
        for _ in 0..3 {
            regression::canvas_ux_frame(&ctx, &mut app, Vec2::new(1360., 860.), vec![]);
        }
        let requested = app.smoke_observation(&ctx).unwrap();
        assert!(requested.verified);
        let directory =
            crate::preferences::unique_temp_path(&std::env::temp_dir().join("stale-ui-capture"));
        std::fs::create_dir(&directory).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(egui::ColorImage::filled([1360, 860], Color32::BLACK))
            .unwrap();
        let smoke = app.shell.diagnostics.smoke.as_mut().unwrap();
        smoke.directory = directory.clone();
        smoke.frames = 10;
        smoke.stable_frames = 4;
        smoke.pending_evidence = Some(requested);
        smoke.capture.previous = Some([1360, 860]);
        smoke.capture.pending = Some(rx);
        app.project.content_rev = app.project.content_rev.wrapping_add(1);
        assert!(app.smoke_observation(&ctx).unwrap().verified);
        app.capture_ui_smoke(&ctx);
        let smoke = app.shell.diagnostics.smoke.as_ref().unwrap();
        assert_eq!(smoke.stage, 10);
        assert!(smoke.evidence.is_empty() && smoke.capture.pending.is_none());
        assert!(app.feedback.errors.is_empty());
        assert_eq!(
            std::fs::read_dir(&directory).unwrap().count(),
            0,
            "Readback from an older rendered revision cannot certify new metadata"
        );
        std::fs::remove_dir(directory).unwrap();
        app.shell.diagnostics.smoke.as_mut().unwrap().stage = 17;
        app.shell.preferences.language = Language::Portuguese;
        app.shell.preferences.theme = Theme::Light;
        app.shell.preferences.apply(&ctx);
        app.drive_smoke_presentation();
        for _ in 0..3 {
            regression::canvas_ux_frame(&ctx, &mut app, Vec2::new(1360., 860.), vec![]);
        }
        let one_page = app.smoke_observation(&ctx).unwrap();
        assert_eq!(one_page.observed_selected_pages, 1);
        assert_eq!(one_page.observed_prepared_pages, 1);
        assert!(
            !one_page.verified,
            "A batch-three stage cannot certify a one-page prepared fixture"
        );
    }
}
