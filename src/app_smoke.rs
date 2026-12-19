use super::*;

/// Command-line diagnostics are isolated from document and editing state.
pub(super) struct Diagnostics {
    pub(super) smoke: Option<UiSmoke>,
    pub(super) screenshot: Option<PathBuf>,
    pub(super) capture_sent: bool,
}
impl Diagnostics {
    pub(super) fn new(screenshot: Option<PathBuf>) -> Self {
        Self {
            smoke: None,
            screenshot,
            capture_sent: false,
        }
    }
}

pub(super) struct UiSmoke {
    pub(super) directory: PathBuf,
    pub(super) stage: usize,
    pub(super) frames: usize,
    pub(super) capture_sent: bool,
    pub(super) initial_crop: BoxN,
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
        "19-partial-export-warning",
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
        self.pages = (0..3)
            .map(|id| {
                let mut p = page.clone();
                p.id = id;
                p.selected = true;
                p.label = format!("Demo_{:02}.jpg", id + 1);
                p
            })
            .collect();
        let initial_crop = self.pages[0].crop;
        self.range = range_text(&self.pages);
        self.set_focus(0);
        self.preferences_path = None;
        self.diagnostics.smoke = Some(UiSmoke {
            directory,
            stage: 0,
            frames: 0,
            capture_sent: false,
            initial_crop,
        });
        self.configure_smoke_stage(ctx);
        Ok(())
    }

    pub(super) fn configure_smoke_stage(&mut self, ctx: &egui::Context) {
        let (stage, initial_crop) = {
            let smoke = self.diagnostics.smoke.as_ref().unwrap();
            (smoke.stage, smoke.initial_crop)
        };
        let (_, language, theme, about, step) = SMOKE_STAGES[stage];
        self.preferences = Preferences {
            language,
            theme,
            ..self.preferences.clone()
        };
        self.preferences.apply(ctx);
        self.show_about = about;
        self.show_help = stage == 19;
        self.show_errors = false;
        self.confirm_close = false;
        self.thumb_zoom = None;
        self.report = None;
        self.errors.clear();
        self.notice = "Processamento concluído. Confira os resultados e eventuais avisos.".into();
        self.notice_kind = NoticeKind::Info;
        self.workspace = app_review_workspace::Workspace::default();
        if stage == 9 {
            self.workspace.pane = app_review_workspace::Pane::Adjustments;
            self.open_adjustment();
        }
        self.settings = Settings::default();
        self.normalized_view.fit();
        self.comparison_view.fit();
        self.expanded_view.fit();
        self.expanded = if stage == 11 { Some(true) } else { None };
        if stage == 10 {
            self.normalized_view.scale = Some(1.);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(if stage == 12 {
            Vec2::new(1120., 740.)
        } else {
            Vec2::new(1360., 860.)
        }));
        self.review_comparison = (13..=16).contains(&stage);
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
        if self.pages[0].crop != desired_crop {
            self.pages[0].set_crop(desired_crop);
            self.invalidate();
        }
        self.comparison_split = if stage == 15 {
            1.0
        } else if stage == 16 {
            0.0
        } else {
            0.5
        };
        if stage == 14 {
            self.comparison_view.scale = Some(0.8);
        }
        if stage == 18 {
            self.report = Some(ExportReport {
                path: PathBuf::from("Fixture_Partial.zip"),
                format: OutputFormat::Png,
                dimensions: (3072, 1806),
                configuration: "smoke-fixture".into(),
                requested: 3,
                exported: 1,
                failed: 2,
                tags: 6,
                warnings: vec![
                    "Demo_02.jpg: Arquivo de origem não encontrado".into(),
                    "Demo_03.jpg: Arquivo de origem não encontrado".into(),
                ],
                filters_applied: vec![
                    "Background Snap (#C0C0C0 / paleta ±4)".into(),
                    "Area Filter (escala da tela)".into(),
                    "Grayscale Guard (AA neutro)".into(),
                    "Unsharp Mask (força 40%, σ=1.1)".into(),
                ],
                bytes: 100000,
            });
        }
        if self.step > step {
            self.go(step);
        }
        self.drive_smoke_workflow();
        self.dirty = false;
    }

    fn drive_smoke_workflow(&mut self) {
        let Some(smoke) = &self.diagnostics.smoke else {
            return;
        };
        let Some(stage) = SMOKE_STAGES.get(smoke.stage) else {
            return;
        };
        let target = stage.4;
        if self.busy {
            return;
        }
        if target >= 2
            && self.pages.iter().any(|p| p.selected && !p.crop_confirmed())
            && self.step > 1
        {
            self.go(1);
        }
        for _ in 0..3 {
            if self.busy || self.step >= target {
                break;
            }
            // Exercise the same confirmations and QA task as the visible primary action.
            if self.step == 2
                && self
                    .review_validation
                    .as_ref()
                    .is_some_and(|v| !v.issues.is_empty())
            {
                break;
            }
            self.advance_workflow();
        }
    }

    pub(super) fn capture_ui_smoke(&mut self, ctx: &egui::Context) {
        self.drive_smoke_workflow();
        if self
            .diagnostics
            .smoke
            .as_ref()
            .is_some_and(|s| s.stage == 22)
            && self.step == 2
            && self.workspace.draft.is_none()
        {
            if let Some((page, index)) = self.focus.and_then(|p| {
                self.pages[p]
                    .regions
                    .iter()
                    .position(|r| r.kind == Kind::Value)
                    .map(|i| (p, i))
            }) {
                self.focus_region(page, index);
            }
        }
        let review_ready = self.step != 2 || self.focus.is_none_or(|id| self.preparation_ready(id));
        let Some(smoke) = self.diagnostics.smoke.as_mut() else {
            return;
        };
        if smoke.stage >= SMOKE_STAGES.len() {
            return;
        }
        smoke.frames += 1;
        ctx.request_repaint_after(Duration::from_millis(30));
        if smoke.capture_sent {
            for event in ctx.input(|i| i.events.clone()) {
                if let egui::Event::Screenshot { image, .. } = event {
                    let path = smoke
                        .directory
                        .join(format!("{}.png", SMOKE_STAGES[smoke.stage].0));
                    save_rgba_screenshot(&path, &image).expect("Save UI screenshot");
                    smoke.stage += 1;
                    smoke.frames = 0;
                    smoke.capture_sent = false;
                    if smoke.stage == SMOKE_STAGES.len() {
                        let report = serde_json::json!({
                            "version": env!("CARGO_PKG_VERSION"),
                            "screenshots": SMOKE_STAGES.iter().map(|s| s.0).collect::<Vec<_>>(),
                            "errors": self.errors,
                            "preferences_written": false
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
                    return;
                }
            }
        } else if smoke.frames >= (if smoke.stage == 9 { 12 } else { 5 })
            && self.step == SMOKE_STAGES[smoke.stage].4
            && !self.busy
            && !self.preview_inflight
            && self.preview_due.is_none()
            && review_ready
        {
            smoke.capture_sent = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
    }
}
