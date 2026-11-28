use crate::localization::tr;
use crate::localization::Language;
use crate::preferences::{palette, Preferences, Theme};
use crate::{
    export::{self, ExportReport},
    model::*,
    worker::{self, Message, Task},
};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, StrokeKind, TextureHandle, Vec2};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender},
        Arc,
    },
    time::{Duration, Instant},
};

const TEAL: Color32 = Color32::from_rgb(13, 112, 119);
const INK: Color32 = Color32::from_rgb(22, 45, 51);

const STEPS: [&str; 4] = [
    "Selecionar telas",
    "Delimitar display",
    "Configurar e revisar",
    "Exportar ZIP",
];

#[derive(Clone, Serialize, Deserialize)]
struct Session {
    version: u32,
    pages: Vec<Page>,
    settings: Settings,
}
struct UiSmoke {
    directory: PathBuf,
    stage: usize,
    frames: usize,
    capture_sent: bool,
}
const SMOKE_STAGES: [(&str, Language, Theme, bool, usize); 19] = [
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
        "09-export-en-dark",
        Language::English,
        Theme::Dark,
        false,
        3,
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
        1,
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
        "18-export-batch-three",
        Language::Portuguese,
        Theme::Light,
        false,
        3,
    ),
    (
        "19-partial-export-warning",
        Language::Portuguese,
        Theme::Dark,
        false,
        3,
    ),
];
pub struct App {
    preferences: Preferences,
    preferences_path: Option<PathBuf>,
    show_about: bool,
    app_icon: TextureHandle,
    ui_smoke: Option<UiSmoke>,
    pages: Vec<Page>,
    settings: Settings,
    step: usize,
    focus: Option<usize>,
    range: String,
    range_error: String,
    filter: String,
    tx: Sender<Task>,
    rx: Receiver<Message>,
    cancel: Arc<AtomicBool>,
    busy: bool,
    progress: (usize, usize, String),
    thumbs: HashMap<usize, Option<TextureHandle>>,
    lru: VecDeque<usize>,
    visible_thumbs: Vec<usize>,
    original: Option<TextureHandle>,
    cleaned: Option<TextureHandle>,
    comparison_original: Option<TextureHandle>,
    review_comparison: bool,
    comparison_split: f32,
    comparison_view: crate::viewer::ViewState,
    preview_error: String,
    rev: u64,
    preview_inflight: bool,
    preview_due: Option<Instant>,
    original_view: crate::viewer::ViewState,
    normalized_view: crate::viewer::ViewState,
    expanded_view: crate::viewer::ViewState,
    expanded: Option<bool>,
    show_boxes: bool,
    drag: Option<Pos2>,
    draw: Option<Kind>,
    lock_aspect: bool,
    selected_region: Option<usize>,
    history: VecDeque<Session>,
    notice: String,
    errors: Vec<String>,
    show_errors: bool,
    report: Option<ExportReport>,
    hex: String,
    eyedropper: bool,
    pixels: Option<image::RgbImage>,
    session_path: Option<PathBuf>,
    dirty: bool,
    confirm_close: bool,
    screenshot: Option<PathBuf>,
    capture_sent: bool,
}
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
                p.label = format!("Demo_{:02}.jpg", id + 1);
                p
            })
            .collect();
        self.range = range_text(&self.pages);
        self.set_focus(0);
        self.preferences_path = None;
        self.ui_smoke = Some(UiSmoke {
            directory,
            stage: 0,
            frames: 0,
            capture_sent: false,
        });
        self.configure_smoke_stage(ctx);
        Ok(())
    }
    fn configure_smoke_stage(&mut self, ctx: &egui::Context) {
        let stage = self.ui_smoke.as_ref().unwrap().stage;
        let (_, language, theme, about, step) = SMOKE_STAGES[stage];
        self.preferences = Preferences { language, theme };
        self.preferences.apply(ctx);
        self.show_about = about;
        self.go(step);
        self.normalized_view.fit();
        self.comparison_view.fit();
        self.expanded_view.fit();
        self.expanded = if stage == 11 { Some(true) } else { None };
        if stage == 10 {
            self.normalized_view.scale = Some(1.);
        }
        if stage == 12 {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(1120., 740.)));
        }
        self.review_comparison = (13..=16).contains(&stage);
        if stage == 13 {
            self.pages[0].crop = BoxN {
                x: 0.08,
                y: 0.1,
                w: 0.84,
                h: 0.8,
            };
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
                requested: 3,
                exported: 1,
                failed: 2,
                tags: 6,
                warnings: vec![
                    "Demo_02.jpg: Arquivo de origem não encontrado".into(),
                    "Demo_03.jpg: Arquivo de origem não encontrado".into(),
                ],
                bytes: 100000,
            });
        }
        self.dirty = false;
    }
    fn capture_ui_smoke(&mut self, ctx: &egui::Context) {
        let Some(smoke) = self.ui_smoke.as_mut() else {
            return;
        };
        smoke.frames += 1;
        ctx.request_repaint_after(Duration::from_millis(30));
        if smoke.capture_sent {
            for event in ctx.input(|i| i.events.clone()) {
                if let egui::Event::Screenshot { image, .. } = event {
                    let pixels: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                    let path = smoke
                        .directory
                        .join(format!("{}.png", SMOKE_STAGES[smoke.stage].0));
                    image::save_buffer(
                        path,
                        &pixels,
                        image.width() as u32,
                        image.height() as u32,
                        image::ColorType::Rgba8,
                    )
                    .expect("Save UI screenshot");
                    smoke.stage += 1;
                    smoke.frames = 0;
                    smoke.capture_sent = false;
                    if smoke.stage == SMOKE_STAGES.len() {
                        let report = serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"screenshots":SMOKE_STAGES.iter().map(|s|s.0).collect::<Vec<_>>(),"errors":self.errors,"preferences_written":false});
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
        } else if smoke.frames >= 5
            && !self.busy
            && !self.preview_inflight
            && self.preview_due.is_none()
        {
            smoke.capture_sent = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
    }
    pub fn configure_start(&mut self, step: Option<usize>, session: Option<PathBuf>) {
        if let Some(path) = session {
            if let Ok(bytes) = std::fs::read(path) {
                if let Ok(s) = serde_json::from_slice::<Session>(&bytes) {
                    if s.version == 1 && s.pages.iter().all(|p| p.crop.valid()) {
                        self.pages = s.pages;
                        self.settings = s.settings;
                        self.range = range_text(&self.pages);
                        if !self.pages.is_empty() {
                            self.set_focus(0);
                        }
                    }
                }
            }
        }
        if let Some(step) = step {
            self.step = step.min(3);
        }
    }
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        paths: Vec<PathBuf>,
        screenshot: Option<PathBuf>,
    ) -> Self {
        let ctx = &cc.egui_ctx;
        let preferences_path = Preferences::path();
        let (preferences, preferences_error) = match Preferences::load(&preferences_path) {
            Ok(value) => (value, None),
            Err(error) => (
                Preferences::default(),
                Some(format!("Não foi possível ler as preferências: {error}")),
            ),
        };
        let mut style = egui::Style::default();
        style.visuals = egui::Visuals::light();
        style.visuals.override_text_color = Some(INK);
        style.visuals.panel_fill = Color32::WHITE;
        style.visuals.window_fill = Color32::WHITE;
        style.visuals.selection.bg_fill = TEAL;
        style.visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
        style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(241, 246, 246);
        style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(217, 239, 238);
        style.visuals.widgets.active.bg_fill = Color32::from_rgb(194, 229, 226);
        style.spacing.item_spacing = Vec2::new(10., 10.);
        style.spacing.button_padding = Vec2::new(13., 9.);
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(15.));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(14.));
        style
            .text_styles
            .insert(egui::TextStyle::Heading, egui::FontId::proportional(26.));
        style
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(12.));
        ctx.set_style(style);
        preferences.apply(ctx);
        if let Ok(bytes) = std::fs::read("C:/Windows/Fonts/segoeui.ttf") {
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert("Segoe".into(), egui::FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "Segoe".into());
            ctx.set_fonts(fonts);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = worker::start(ctx.clone(), cancel.clone());
        let icon = crate::branding::icon();
        let app_icon = ctx.load_texture(
            "application-icon",
            egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            ),
            egui::TextureOptions::LINEAR,
        );
        let mut app = Self {
            preferences,
            preferences_path: Some(preferences_path),
            show_about: true,
            app_icon,
            ui_smoke: None,
            pages: vec![],
            settings: Settings::default(),
            step: 0,
            focus: None,
            range: String::new(),
            range_error: String::new(),
            filter: String::new(),
            tx,
            rx,
            cancel,
            busy: false,
            progress: (0, 0, String::new()),
            thumbs: HashMap::new(),
            lru: VecDeque::new(),
            visible_thumbs: Vec::new(),
            original: None,
            cleaned: None,
            comparison_original: None,
            review_comparison: false,
            comparison_split: 0.5,
            comparison_view: Default::default(),
            preview_error: String::new(),
            rev: 0,
            preview_inflight: false,
            preview_due: None,
            original_view: Default::default(),
            normalized_view: Default::default(),
            expanded_view: Default::default(),
            expanded: None,
            show_boxes: true,
            drag: None,
            draw: None,
            lock_aspect: false,
            selected_region: None,
            history: VecDeque::new(),
            notice: tr("Adicione documentos ou arraste os arquivos para esta janela.").into(),
            errors: vec![],
            show_errors: false,
            report: None,
            hex: "#D9D9D9".into(),
            eyedropper: false,
            pixels: None,
            session_path: None,
            dirty: false,
            confirm_close: false,
            screenshot,
            capture_sent: false,
        };
        if !paths.is_empty() {
            app.import(paths);
        }
        if let Some(error) = preferences_error {
            app.error(error);
        }
        app
    }
    fn preferences_controls(&mut self, ui: &mut egui::Ui) {
        let before = self.preferences;
        ui.horizontal(|ui| {
            ui.label(tr("Idioma"));
            egui::ComboBox::from_id_salt(ui.id().with("interface-language"))
                .width(195.)
                .selected_text(match self.preferences.language {
                    Language::Portuguese => "Português (Brasil) · pt-BR",
                    Language::English => "English (US) · en-US",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.preferences.language,
                        Language::Portuguese,
                        "Português (Brasil) · pt-BR",
                    );
                    ui.selectable_value(
                        &mut self.preferences.language,
                        Language::English,
                        "English (US) · en-US",
                    );
                });
            ui.separator();
            ui.label(tr("Tema"));
            ui.selectable_value(&mut self.preferences.theme, Theme::Light, tr("Claro"));
            ui.selectable_value(&mut self.preferences.theme, Theme::Dark, tr("Escuro"));
        });
        if before != self.preferences {
            self.preferences.apply(ui.ctx());
            if let Some(path) = &self.preferences_path {
                if let Err(error) = self.preferences.save(path) {
                    self.error(format!("Não foi possível salvar as preferências: {error}"));
                }
            }
        }
    }
    fn about(&mut self, ctx: &egui::Context) {
        if !self.show_about || self.confirm_close {
            return;
        }
        egui::Modal::new(egui::Id::new("startup-about"))
            .frame(
                egui::Frame::new()
                    .fill(palette().panel)
                    .corner_radius(16.)
                    .stroke(Stroke::new(1.0_f32, palette().border))
                    .inner_margin(26.),
            )
            .show(ctx, |ui| {
                ui.set_width(620.);
                ui.horizontal(|ui| {
                    ui.add(egui::Image::new(&self.app_icon).fit_to_exact_size(Vec2::splat(88.)));
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("PI Vision Display Extractor")
                                .size(26.)
                                .strong()
                                .color(palette().text),
                        );
                        ui.label(
                            RichText::new("& Upscaler")
                                .size(21.)
                                .color(palette().accent),
                        );
                        ui.label(format!("{} {}", tr("Versão"), env!("CARGO_PKG_VERSION")));
                    });
                });
                ui.add_space(10.);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("Desenvolvedor")).color(palette().muted));
                    ui.label(RichText::new(crate::branding::DEVELOPER).strong());
                });
                ui.label(
                    RichText::new(tr("Processamento local. Não requer conexão durante o uso."))
                        .small()
                        .color(palette().muted),
                );
                ui.add_space(8.);
                ui.label(
                    RichText::new(tr("Bibliotecas utilizadas"))
                        .strong()
                        .color(palette().accent),
                );
                egui::ScrollArea::vertical()
                    .id_salt("about-libraries")
                    .max_height(245.)
                    .show(ui, |ui| {
                        egui::Grid::new("library-versions")
                            .num_columns(2)
                            .striped(true)
                            .min_col_width(270.)
                            .show(ui, |ui| {
                                ui.label(RichText::new(tr("Biblioteca")).strong());
                                ui.label(RichText::new(tr("Versão")).strong());
                                ui.end_row();
                                for (name, version) in crate::branding::LIBRARIES {
                                    ui.label(*name);
                                    ui.label(*version);
                                    ui.end_row();
                                }
                            });
                    });
                ui.separator();
                ui.label(
                    RichText::new(tr(
                        "Inventário completo e licenças: THIRD_PARTY.md e licenses/ no pacote.",
                    ))
                    .small()
                    .color(palette().muted),
                );
                self.preferences_controls(ui);
                ui.label(
                    RichText::new(tr(
                        "As preferências de idioma e tema são salvas automaticamente.",
                    ))
                    .small()
                    .color(palette().muted),
                );
                ui.add_space(6.);
                if ui
                    .add_sized(
                        [ui.available_width(), 40.],
                        egui::Button::new(
                            RichText::new(tr("Fechar")).strong().color(Color32::WHITE),
                        )
                        .fill(TEAL),
                    )
                    .clicked()
                {
                    self.show_about = false;
                }
            });
    }
    fn selected(&self) -> Vec<Page> {
        selected_pages(&self.pages)
    }
    fn count(&self) -> usize {
        self.pages.iter().filter(|p| p.selected).count()
    }
    fn snapshot(&mut self) {
        self.history.push_back(Session {
            version: 1,
            pages: self.pages.clone(),
            settings: self.settings.clone(),
        });
        if self.history.len() > 20 {
            self.history.pop_front();
        }
        self.dirty = true;
    }
    fn undo(&mut self) {
        if let Some(s) = self.history.pop_back() {
            self.pages = s.pages;
            self.settings = s.settings;
            self.range = range_text(&self.pages);
            self.thumbs.clear();
            self.lru.clear();
            self.visible_thumbs.clear();
            let _ = self.tx.send(Task::Thumbnails(vec![], vec![]));
            self.original = None;
            self.comparison_original = None;
            self.cleaned = None;
            self.selected_region = None;
            self.focus = self.focus.filter(|i| *i < self.pages.len());
            if self.focus.is_none() && !self.pages.is_empty() {
                self.focus = Some(0);
            }
            self.invalidate();
            self.notice = tr("Última alteração desfeita.").into();
        }
    }
    fn invalidate(&mut self) {
        self.rev += 1;
        self.preview_due = Some(Instant::now() + Duration::from_millis(120));
        self.dirty = true;
    }
    fn set_focus(&mut self, i: usize) {
        if self.focus != Some(i) {
            let dirty = self.dirty;
            self.focus = Some(i);
            self.original = None;
            self.comparison_original = None;
            self.cleaned = None;
            self.selected_region = None;
            self.original_view.fit();
            self.normalized_view.fit();
            self.comparison_view.fit();
            self.expanded_view.fit();
            self.invalidate();
            self.dirty = dirty;
        }
    }
    fn go(&mut self, step: usize) {
        if self.step != step {
            let dirty = self.dirty;
            self.step = step;
            self.draw = None;
            self.drag = None;
            self.original_view.fit();
            self.normalized_view.fit();
            self.comparison_view.fit();
            self.invalidate();
            self.dirty = dirty;
        }
    }
    fn dispatch(&mut self, task: Task) {
        self.cancel.store(false, Ordering::Relaxed);
        self.busy = true;
        self.progress = (0, 1, tr("Preparando…").into());
        let _ = self.tx.send(task);
    }
    fn import(&mut self, paths: Vec<PathBuf>) {
        self.snapshot();
        self.dispatch(Task::Import(paths, self.pages.len()));
    }
    fn dialog_import(&mut self) {
        if let Some(files) = rfd::FileDialog::new()
            .add_filter(
                tr("Documentos e telas"),
                &["pdf", "docx", "jpg", "jpeg", "png", "bmp", "tif", "tiff"],
            )
            .pick_files()
        {
            self.import(files);
        }
    }
    fn error(&mut self, s: String) {
        self.notice = s.clone();
        if self.errors.contains(&s) {
            return;
        }
        self.errors.push(s);
        if self.errors.len() > 200 {
            self.errors.remove(0);
        }
    }
    fn save(&mut self) {
        let path = self.session_path.clone().or_else(|| {
            rfd::FileDialog::new()
                .add_filter(tr("Sessão PI Vision"), &["pivision"])
                .set_file_name("Meu_projeto.pivision")
                .save_file()
        });
        if let Some(path) = path {
            let result = (|| -> anyhow::Result<()> {
                let bytes = serde_json::to_vec_pretty(&Session {
                    version: 1,
                    pages: self.pages.clone(),
                    settings: self.settings.clone(),
                })?;
                let temp = path.with_extension("pivision.tmp");
                std::fs::write(&temp, bytes)?;
                std::fs::rename(&temp, &path)?;
                Ok(())
            })();
            match result {
                Ok(()) => {
                    self.session_path = Some(path);
                    self.dirty = false;
                    self.notice = tr(
                        "Sessão salva. Os arquivos de origem permanecem nos caminhos originais.",
                    )
                    .into();
                }
                Err(e) => self.error(tr(format!("Erro ao salvar: {e:#}"))),
            }
        }
    }
    fn open(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(tr("Sessão PI Vision"), &["pivision"])
            .pick_file()
        {
            let result = (|| -> anyhow::Result<Session> {
                if path.metadata()?.len() > 50 * 1024 * 1024 {
                    anyhow::bail!(tr("Sessão excede 50 MiB"));
                }
                let s: Session = serde_json::from_slice(&std::fs::read(&path)?)?;
                if s.version != 1
                    || s.pages.len() > 10000
                    || s.pages.iter().any(|p| {
                        !p.crop.valid()
                            || p.regions.len() > 50000
                            || !p.angle.is_finite()
                            || p.angle.abs() > 5.
                            || p.regions.iter().any(|r| !r.rect.valid())
                    })
                {
                    anyhow::bail!(tr("Sessão inválida/incompatível"));
                }
                Ok(s)
            })();
            match result {
                Ok(mut s) => {
                    self.snapshot();
                    for (i, p) in s.pages.iter_mut().enumerate() {
                        p.id = i;
                    }
                    self.pages = s.pages;
                    self.settings = s.settings;
                    self.thumbs.clear();
                    self.lru.clear();
                    self.visible_thumbs.clear();
                    let _ = self.tx.send(Task::Thumbnails(vec![], vec![]));
                    self.range = range_text(&self.pages);
                    self.focus = None;
                    if !self.pages.is_empty() {
                        self.set_focus(0);
                    }
                    self.session_path = Some(path);
                    self.step = 0;
                    self.dirty = false;
                    self.notice = tr("Sessão aberta.").into();
                }
                Err(e) => self.error(tr(format!("Erro ao abrir: {e:#}"))),
            }
        }
    }
    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Message::Imported(mut pages, errors) => {
                    let old = self.pages.len();
                    self.pages.append(&mut pages);
                    self.range = range_text(&self.pages);
                    self.busy = false;
                    if self.focus.is_none() && !self.pages.is_empty() {
                        self.set_focus(old);
                    }
                    self.notice = tr(format!(
                        "{} itens disponíveis. Selecione as telas desejadas.",
                        self.pages.len()
                    ));
                    for e in errors {
                        self.error(e);
                    }
                }
                Message::Thumbnail(id, source, result) => {
                    if self.pages.get(id).is_none_or(|p| p.source != source) {
                        continue;
                    }
                    if !self.visible_thumbs.contains(&id) {
                        continue;
                    }
                    match result {
                        Ok(img) => {
                            let rgba = img.to_rgba8();
                            let tex = ctx.load_texture(
                                format!("thumb-{id}"),
                                egui::ColorImage::from_rgba_unmultiplied(
                                    [rgba.width() as usize, rgba.height() as usize],
                                    rgba.as_raw(),
                                ),
                                egui::TextureOptions::LINEAR,
                            );
                            self.thumbs.insert(id, Some(tex));
                        }
                        Err(e) => {
                            self.thumbs.insert(id, None);
                            self.error(tr(format!(
                                "Miniaturas de {}: {e}",
                                source
                                    .path()
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                            )));
                        }
                    }
                    self.lru.retain(|old| *old != id);
                    self.lru.push_back(id);
                    self.trim_thumbnails();
                }
                Message::Preview(rev, result) => {
                    self.preview_inflight = false;
                    if rev != self.rev {
                        continue;
                    }
                    match result {
                        Ok((a, b)) => {
                            if let Some(i) = self.focus {
                                self.comparison_original = Some(texture(
                                    ctx,
                                    "comparison-before",
                                    crate::processing::crop(&a, self.pages[i].crop),
                                ));
                            }
                            self.pixels = Some(a.to_rgb8());
                            self.original = Some(texture(ctx, "preview-before", a));
                            self.cleaned = Some(texture(ctx, "preview-after", b));
                            self.preview_error.clear();
                        }
                        Err(e) => {
                            self.preview_error = e;
                            self.original = None;
                            self.comparison_original = None;
                            self.cleaned = None;
                        }
                    }
                }
                Message::Updated(page) => {
                    let id = page.id;
                    if let Some(p) = self.pages.get_mut(id) {
                        *p = page;
                    }
                    if self.focus == Some(id) {
                        self.invalidate();
                    }
                }
                Message::Progress(i, n, s) => self.progress = (i, n, s),
                Message::Finished => {
                    self.busy = false;
                    self.notice =
                        tr("Processamento concluído. Confira os resultados e eventuais avisos.")
                            .into();
                }
                Message::Exported(result) => {
                    self.busy = false;
                    match result {
                        Ok(report) => {
                            self.notice = tr(format!(
                                "ZIP gerado: {} de {} telas; {} falhas.",
                                report.exported, report.requested, report.failed
                            ));
                            self.report = Some(report);
                        }
                        Err(e) => self.error(e),
                    }
                }
                Message::Error(e) => self.error(e),
            }
        }
        if self.preview_due.is_some_and(|t| t <= Instant::now())
            && !self.preview_inflight
            && !self.busy
        {
            self.preview_due = None;
            if matches!(self.step, 1 | 2) {
                if let Some(i) = self.focus {
                    if let Some(p) = self.pages.get(i) {
                        self.preview_inflight = true;
                        let _ = self.tx.send(Task::Preview(
                            p.clone(),
                            self.settings.clone(),
                            self.rev,
                            self.step < 2,
                        ));
                    }
                }
            }
        }
        if let Some(t) = self
            .preview_due
            .filter(|_| !self.preview_inflight && !self.busy)
        {
            ctx.request_repaint_after(t.saturating_duration_since(Instant::now()));
        }
    }
    fn trim_thumbnails(&mut self) {
        let budget = 40.max(self.visible_thumbs.len());
        while self.thumbs.len() > budget {
            let Some(index) = self
                .lru
                .iter()
                .position(|id| !self.visible_thumbs.contains(id))
            else {
                break;
            };
            if let Some(id) = self.lru.remove(index) {
                self.thumbs.remove(&id);
            }
        }
    }
    fn request_thumbnails(&mut self, visible: Vec<usize>, prefetch: Vec<usize>) {
        if self.busy || self.visible_thumbs == visible {
            return;
        }
        let missing = visible
            .iter()
            .filter(|id| !self.thumbs.contains_key(id))
            .map(|id| self.pages[*id].clone())
            .collect();
        let prefetch = prefetch
            .into_iter()
            .filter(|id| !self.thumbs.contains_key(id))
            .map(|id| self.pages[id].clone())
            .collect();
        self.visible_thumbs = visible;
        self.trim_thumbnails();
        let _ = self.tx.send(Task::Thumbnails(missing, prefetch));
    }
    fn top(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("brand")
            .frame(
                egui::Frame::new()
                    .fill(INK)
                    .inner_margin(egui::Margin::symmetric(26, 16)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Image::new(&self.app_icon).fit_to_exact_size(Vec2::splat(52.)));
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("VISION EXTRACTOR")
                                .size(19.)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        ui.label(
                            RichText::new(tr("Do documento ao display industrial"))
                                .size(12.)
                                .color(Color32::from_rgb(165, 191, 194)),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("RUST  /  v{}", env!("CARGO_PKG_VERSION")))
                                .size(12.)
                                .color(Color32::from_rgb(165, 191, 194)),
                        );
                        ui.label(
                            RichText::new("●  100% LOCAL")
                                .color(Color32::from_rgb(117, 221, 187))
                                .strong()
                                .size(12.),
                        );
                    });
                });
            });
        egui::TopBottomPanel::top("appearance-preferences")
            .frame(
                egui::Frame::new()
                    .fill(palette().panel)
                    .inner_margin(egui::Margin::symmetric(26, 9)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    self.preferences_controls(ui);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(tr("Sobre")).clicked() {
                            self.show_about = true;
                        }
                    });
                });
            });
        egui::TopBottomPanel::top("steps")
            .frame(
                egui::Frame::new()
                    .fill(palette().panel)
                    .inner_margin(egui::Margin::symmetric(26, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (i, label) in STEPS.iter().enumerate() {
                        let label = tr(label);
                        let active = self.step == i;
                        let text = RichText::new(format!("{}   {label}", i + 1))
                            .color(if active {
                                Color32::WHITE
                            } else {
                                palette().muted
                            })
                            .strong();
                        let button = egui::Button::new(text)
                            .fill(if active { TEAL } else { palette().inactive })
                            .min_size(Vec2::new(210., 38.));
                        if ui
                            .add_enabled(!self.busy && (i == 0 || self.count() > 0), button)
                            .clicked()
                        {
                            self.go(i);
                        }
                    }
                });
            });
    }
    fn footer(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("footer")
            .frame(
                egui::Frame::new()
                    .fill(palette().panel)
                    .inner_margin(egui::Margin::symmetric(26, 12)),
            )
            .show(ctx, |ui| {
                if self.busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr(&self.progress.2));
                        if ui.button(tr("Cancelar")).clicked() {
                            self.cancel.store(true, Ordering::Relaxed);
                        }
                    });
                    ui.add(
                        egui::ProgressBar::new(
                            self.progress.0 as f32 / self.progress.1.max(1) as f32,
                        )
                        .desired_height(5.),
                    );
                }
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tr(format!(
                            "{} selecionadas / {} itens",
                            self.count(),
                            self.pages.len()
                        )))
                        .strong()
                        .color(palette().accent),
                    );
                    ui.separator();
                    ui.label(
                        RichText::new(format!(
                            "RAM {:.0} MiB",
                            crate::metrics::memory().0 as f64 / 1048576.
                        ))
                        .small()
                        .color(palette().muted),
                    );
                    let actions_width = if self.step == 3 { 360.0_f32 } else { 260.0_f32 };
                    ui.add_sized(
                        [(ui.available_width() - actions_width).max(40.), 20.],
                        egui::Label::new(
                            RichText::new(tr(&self.notice))
                                .small()
                                .color(palette().muted),
                        )
                        .truncate(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.step == 3
                            && ui
                                .add_enabled(
                                    !self.busy && self.count() > 0,
                                    egui::Button::new(
                                        RichText::new(tr(format!(
                                            "Exportar {} telas",
                                            self.count()
                                        )))
                                        .color(Color32::WHITE),
                                    )
                                    .fill(TEAL),
                                )
                                .clicked()
                        {
                            self.choose_export();
                        }
                        if self.step < 3 {
                            if ui
                                .add_enabled(
                                    !self.busy && self.count() > 0,
                                    egui::Button::new(
                                        RichText::new(tr("Avançar  →")).color(Color32::WHITE),
                                    )
                                    .fill(TEAL),
                                )
                                .clicked()
                            {
                                self.go(self.step + 1);
                            }
                        }
                        if self.step > 0
                            && ui
                                .add_enabled(!self.busy, egui::Button::new(tr("←  Voltar")))
                                .clicked()
                        {
                            self.go(self.step - 1);
                        }
                        if !self.errors.is_empty()
                            && ui
                                .button(tr(format!("{} avisos", self.errors.len())))
                                .clicked()
                        {
                            self.show_errors = true;
                        }
                    });
                });
            });
    }
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !self.busy,
                    egui::Button::new(
                        RichText::new(tr("+  Adicionar arquivos")).color(Color32::WHITE),
                    )
                    .fill(TEAL),
                )
                .clicked()
            {
                self.dialog_import();
            }
            if ui
                .add_enabled(!self.busy, egui::Button::new(tr("Abrir sessão")))
                .clicked()
            {
                self.open();
            }
            if ui
                .add_enabled(
                    !self.busy && !self.pages.is_empty(),
                    egui::Button::new(tr("Salvar sessão")),
                )
                .clicked()
            {
                self.save();
            }
            if ui
                .add_enabled(
                    !self.busy && !self.history.is_empty(),
                    egui::Button::new(tr("Desfazer")),
                )
                .clicked()
            {
                self.undo();
            }
        });
    }
    fn selection(&mut self, ui: &mut egui::Ui) {
        ui.heading(tr("Suas telas, em um só lugar"));
        ui.label(
            RichText::new(tr(
                "PDF, imagens do Word e capturas de supervisório. Os originais são preservados.",
            ))
            .color(palette().muted),
        );
        ui.add_space(8.);
        self.toolbar(ui);
        ui.add_space(6.);
        if self.pages.is_empty() {
            ui.add_space(65.);
            egui::Frame::new()
                .stroke(Stroke::new(1.0_f32, palette().border))
                .corner_radius(14.)
                .inner_margin(44.)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width() - 90.);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("PDF  +  DOCX  +  JPG")
                                .size(28.)
                                .color(palette().accent)
                                .strong(),
                        );
                        ui.add_space(12.);
                        ui.label(tr("Arraste seus arquivos para começar"));
                        ui.label(
                            RichText::new(tr(
                                "Sem Word, sem Acrobat, sem enviar documentos para a nuvem.",
                            ))
                            .small()
                            .color(palette().muted),
                        );
                        ui.add_space(20.);
                        if ui.button(tr("Escolher arquivos…")).clicked() {
                            self.dialog_import();
                        }
                        if ui.button(tr("Abrir demonstração")).clicked() {
                            let path = std::env::temp_dir()
                                .join(format!("PI_Vision_Demo_{}.jpg", std::process::id()));
                            match std::fs::write(
                                &path,
                                include_bytes!("../assets/Demo_Separacao.jpg"),
                            ) {
                                Ok(()) => self.import(vec![path]),
                                Err(e) => self.error(e.to_string()),
                            }
                        }
                    });
                });
            return;
        }
        ui.horizontal(|ui| {
            ui.label(tr("Intervalo:"));
            let r = ui.add_enabled(
                !self.busy,
                egui::TextEdit::singleline(&mut self.range)
                    .hint_text("1, 3-5")
                    .desired_width(230.),
            );
            if r.changed() {
                match parse_range(&self.range, self.pages.len()) {
                    Ok(ids) => {
                        for (i, p) in self.pages.iter_mut().enumerate() {
                            p.selected = ids.contains(&i);
                        }
                        self.range_error.clear();
                        self.dirty = true;
                    }
                    Err(e) => self.range_error = e.to_string(),
                }
            }
            if ui
                .add_enabled(!self.busy, egui::Button::new(tr("Todas")))
                .clicked()
            {
                for p in &mut self.pages {
                    p.selected = true;
                }
                self.range = range_text(&self.pages);
            }
            if ui
                .add_enabled(!self.busy, egui::Button::new(tr("Nenhuma")))
                .clicked()
            {
                for p in &mut self.pages {
                    p.selected = false;
                }
                self.range.clear();
            }
        });
        if !self.range_error.is_empty() {
            ui.colored_label(palette().warning, tr(&self.range_error));
        }
        ui.label(RichText::new(tr("Números do intervalo = posição global na fila. DOCX usa figuras, na ordem do documento.")).small().color(palette().muted));
        ui.add(
            egui::TextEdit::singleline(&mut self.filter)
                .hint_text(tr("Filtrar pelo nome do arquivo ou página…"))
                .desired_width(f32::INFINITY),
        );
        let ids: Vec<_> = self
            .pages
            .iter()
            .enumerate()
            .filter(|(_, p)| p.label.to_lowercase().contains(&self.filter.to_lowercase()))
            .map(|(i, _)| i)
            .collect();
        let cols = ((ui.available_width() / 240.).floor() as usize).clamp(1, 5);
        let rows = ids.len().div_ceil(cols);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, 198., rows, |ui, rows| {
                let visible = ids
                    [(rows.start * cols).min(ids.len())..(rows.end * cols).min(ids.len())]
                    .to_vec();
                let prefetch = ids
                    [(rows.end * cols).min(ids.len())..((rows.end + 1) * cols).min(ids.len())]
                    .iter()
                    .chain(
                        ids[(rows.start.saturating_sub(1) * cols).min(ids.len())
                            ..(rows.start * cols).min(ids.len())]
                            .iter(),
                    )
                    .copied()
                    .collect();
                self.request_thumbnails(visible, prefetch);
                for row in rows {
                    ui.horizontal(|ui| {
                        for col in 0..cols {
                            let Some(&i) = ids.get(row * cols + col) else {
                                break;
                            };
                            let w = (ui.available_width() / ((cols - col) as f32) - 8.).max(120.);
                            let focused = self.focus == Some(i);
                            egui::Frame::new()
                                .fill(palette().panel)
                                .stroke(Stroke::new(
                                    if focused { 2.0_f32 } else { 1.0_f32 },
                                    if focused { TEAL } else { palette().border },
                                ))
                                .corner_radius(8.)
                                .inner_margin(10.)
                                .show(ui, |ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width((w - 22.).max(100.));
                                        let tex =
                                            self.thumbs.get(&i).and_then(|t| t.as_ref()).cloned();
                                        let (r, response) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 122.),
                                            egui::Sense::click(),
                                        );
                                        ui.painter().rect_filled(r, 4., palette().canvas);
                                        if let Some(tex) = tex {
                                            let fitted = fit_rect(r, tex.size_vec2());
                                            ui.painter().image(
                                                tex.id(),
                                                fitted,
                                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                                                Color32::WHITE,
                                            );
                                            self.lru.retain(|id| *id != i);
                                            self.lru.push_back(i);
                                        } else {
                                            ui.painter().text(
                                                r.center(),
                                                egui::Align2::CENTER_CENTER,
                                                if self.thumbs.contains_key(&i) {
                                                    tr("Prévia indisponível")
                                                } else {
                                                    tr("Carregando…")
                                                },
                                                egui::FontId::proportional(13.),
                                                palette().muted,
                                            );
                                        }
                                        if response.clicked() {
                                            self.set_focus(i);
                                        }
                                        let mut selected = self.pages[i].selected;
                                        if ui
                                            .add_enabled(
                                                !self.busy,
                                                egui::Checkbox::new(
                                                    &mut selected,
                                                    format!("Item {:03}", i + 1),
                                                ),
                                            )
                                            .changed()
                                        {
                                            self.pages[i].selected = selected;
                                            self.range = range_text(&self.pages);
                                            self.dirty = true;
                                            self.set_focus(i);
                                        }
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(tr(&self.pages[i].label))
                                                    .small()
                                                    .color(palette().muted),
                                            )
                                            .truncate(),
                                        );
                                    });
                                });
                        }
                    });
                }
            });
    }
    fn page_nav(&mut self, ui: &mut egui::Ui) {
        let ids: Vec<_> = self
            .pages
            .iter()
            .enumerate()
            .filter(|(_, p)| p.selected)
            .map(|(i, _)| i)
            .collect();
        if ids.is_empty() {
            return;
        }
        let current = self.focus.filter(|i| ids.contains(i)).unwrap_or(ids[0]);
        if self.focus != Some(current) {
            self.set_focus(current);
        }
        let pos = ids.iter().position(|i| *i == current).unwrap_or(0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(pos > 0 && !self.busy, egui::Button::new("←"))
                .clicked()
            {
                self.set_focus(ids[pos - 1]);
            }
            ui.label(tr(format!("Tela {} de {}", pos + 1, ids.len())));
            if ui
                .add_enabled(pos + 1 < ids.len() && !self.busy, egui::Button::new("→"))
                .clicked()
            {
                self.set_focus(ids[pos + 1]);
            }
        });
        ui.add(
            egui::Label::new(
                RichText::new(tr(&self.pages[current].label))
                    .small()
                    .color(palette().muted),
            )
            .wrap(),
        );
        ui.separator();
    }
    fn crop_controls(&mut self, ui: &mut egui::Ui) {
        self.page_nav(ui);
        self.numeric_controls(ui);
        ui.heading(tr("Enquadramento"));
        ui.label(
            RichText::new(tr("Arraste na página para recortar apenas o display."))
                .color(palette().muted),
        );
        if ui
            .add_enabled(
                !self.busy,
                egui::Button::new(tr("Detectar molduras do lote")),
            )
            .clicked()
        {
            self.snapshot();
            self.dispatch(Task::AutoCrop(self.selected()));
        }
        ui.checkbox(&mut self.lock_aspect, tr("Travar proporção em 16:9"));
        if let Some(i) = self.focus {
            let old = self.pages[i].crop;
            let mut b = old;
            egui::Grid::new("crop-values")
                .num_columns(2)
                .show(ui, |ui| {
                    for (label, v) in [
                        (tr("X (%)"), &mut b.x),
                        (tr("Y (%)"), &mut b.y),
                        (tr("Largura (%)"), &mut b.w),
                        (tr("Altura (%)"), &mut b.h),
                    ] {
                        ui.label(label);
                        let mut n = *v * 100.;
                        if ui
                            .add_enabled(
                                !self.busy,
                                egui::DragValue::new(&mut n).speed(0.1).range(0.0..=100.0),
                            )
                            .changed()
                        {
                            *v = n / 100.;
                        }
                        ui.end_row();
                    }
                });
            if b != old && b.valid() {
                self.snapshot();
                self.pages[i].set_crop(b);
                self.invalidate();
            }
            if ui
                .add_enabled(
                    !self.busy,
                    egui::Button::new(tr("Copiar recorte para selecionadas")),
                )
                .clicked()
            {
                self.snapshot();
                for p in &mut self.pages {
                    if p.selected {
                        p.set_crop(old);
                    }
                }
                self.invalidate();
                self.notice=tr("Enquadramento proporcional aplicado ao lote. Confira páginas de formatos diferentes.").into();
            }
            if ui
                .add_enabled(!self.busy, egui::Button::new(tr("Usar página inteira")))
                .clicked()
            {
                self.snapshot();
                self.pages[i].set_crop(BoxN::default());
                self.invalidate();
            }
        }
        ui.add_space(16.);
        ui.label(
            RichText::new(tr("AJUSTE PRECISO"))
                .small()
                .strong()
                .color(palette().accent),
        );
        ui.label(
            RichText::new(tr(
                "Ctrl + roda: zoom\nBarras de rolagem: navegar\nCtrl + Z: desfazer",
            ))
            .small()
            .color(palette().muted),
        );
    }
    fn review_controls(&mut self, ui: &mut egui::Ui) {
        self.page_nav(ui);
        let all_rows: Vec<_> = self
            .pages
            .iter()
            .filter(|p| p.selected)
            .flat_map(export::tags)
            .collect();
        if ui
            .add_enabled(
                !all_rows.is_empty() && !self.busy,
                egui::Button::new(tr("Salvar lista de tags…")),
            )
            .clicked()
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter(tr("Planilha Excel"), &["xlsx"])
                .add_filter(tr("Texto UTF-8"), &["txt"])
                .set_file_name("Lista_Tags_Original.xlsx")
                .save_file()
            {
                let result = (|| -> anyhow::Result<()> {
                    let bytes = if path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("txt"))
                    {
                        export::tags_text(&all_rows).into_bytes()
                    } else {
                        export::xlsx(&all_rows)?
                    };
                    std::fs::write(&path, bytes)?;
                    Ok(())
                })();
                match result {
                    Ok(()) => self.notice = tr(format!("Tags salvas em {}", path.display())),
                    Err(e) => self.error(tr(format!("Falha ao salvar tags: {e:#}"))),
                }
            }
        }
        if ui
            .add_enabled(
                !self.busy,
                egui::Button::new(
                    RichText::new(tr("Extrair tags do lote (OCR)")).color(Color32::WHITE),
                )
                .fill(TEAL),
            )
            .clicked()
        {
            self.snapshot();
            self.dispatch(Task::Analyze(self.selected()));
        }
        if let Some(i) = self.focus {
            let p = &self.pages[i];
            ui.label(
                RichText::new(tr(format!(
                    "{} tags · {} regiões",
                    export::tags(p).len(),
                    p.regions.len()
                )))
                .strong()
                .color(palette().accent),
            );
            if !p.analyzed {
                ui.colored_label(palette().warning, tr("OCR / revisão ainda pendente"));
            }
            if !p.source.path().exists() {
                ui.colored_label(palette().warning, tr("Arquivo de origem não encontrado"));
            }
            for w in &p.warnings {
                ui.label(RichText::new(tr(w)).small().color(palette().warning));
            }
        }
        ui.separator();
        ui.label(
            RichText::new(tr("UNIDADES DE ENGENHARIA"))
                .small()
                .strong()
                .color(palette().accent),
        );
        let before = self.settings.clone();
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.settings.keep_units, true, tr("Manter"));
            ui.radio_value(&mut self.settings.keep_units, false, tr("Remover"));
        });
        ui.separator();
        ui.label(
            RichText::new(tr("FUNDO DO DISPLAY"))
                .small()
                .strong()
                .color(palette().accent),
        );
        let current = self.settings.background;
        egui::ComboBox::from_id_salt("background")
            .selected_text(bg_name(current))
            .width(250.)
            .show_ui(ui, |ui| {
                for (label, color) in [
                    (tr("Original"), None),
                    (tr("ISA-101 · #D9D9D9"), Some([217, 217, 217])),
                    (tr("PI Vision Dark · #1E1E1E"), Some([30, 30, 30])),
                    (tr("Preto"), Some([0, 0, 0])),
                    (tr("Branco"), Some([255, 255, 255])),
                ] {
                    ui.selectable_value(&mut self.settings.background, color, label);
                }
            });
        ui.horizontal(|ui| {
            if let Some(mut rgb) = self.settings.background {
                if ui.color_edit_button_srgb(&mut rgb).changed() {
                    self.settings.background = Some(rgb);
                    self.hex = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
                }
            }
            let r = ui.add(egui::TextEdit::singleline(&mut self.hex).desired_width(95.));
            if r.changed() {
                if let Some(rgb) = parse_hex(&self.hex) {
                    self.settings.background = Some(rgb);
                }
            }
            if ui
                .selectable_label(self.eyedropper, tr("Conta-gotas"))
                .clicked()
            {
                self.eyedropper = !self.eyedropper;
            }
        });
        ui.checkbox(
            &mut self.settings.contrast,
            tr("Inverter traços neutros no fundo escuro"),
        );
        ui.separator();
        ui.label(
            RichText::new(tr("RESTAURAÇÃO LOCAL · CPU"))
                .small()
                .strong()
                .color(palette().accent),
        );
        ui.checkbox(&mut self.settings.deskew, tr("Corrigir inclinação"));
        ui.checkbox(
            &mut self.settings.denoise,
            tr("Reduzir ruído preservando bordas"),
        );
        ui.checkbox(
            &mut self.settings.sharpness,
            tr("Nitidez adaptativa de textos e linhas"),
        );
        ui.add_enabled(
            self.settings.sharpness,
            egui::Slider::new(&mut self.settings.detail, 0..=100).text(tr("Detalhe")),
        );
        ui.checkbox(&mut self.settings.pdf_supersampling,tr("PDF em alta qualidade (até 600 DPI)")).on_hover_text(tr("Renderiza o PDF em maior resolução na exportação e reduz com Lanczos3. A grade de miniaturas continua leve."));
        ui.label(
            RichText::new(tr(
                "Ajuste o detalhe e compare textos pequenos e linhas com o original.",
            ))
            .small()
            .color(palette().muted),
        );
        if let Some(i) = self.focus {
            let mut angle = self.pages[i].angle;
            if ui
                .add_enabled(
                    !self.busy,
                    egui::Slider::new(&mut angle, -5.0..=5.0).text(tr("° inclinação")),
                )
                .changed()
            {
                self.pages[i].angle = angle;
                self.invalidate();
            }
        }
        ui.label(RichText::new(tr("A qualidade depende da resolução original. Para preservar textos e linhas, use PNG sem perdas na exportação.")).small().color(palette().muted));
        if self.settings != before {
            self.history.push_back(Session {
                version: 1,
                pages: self.pages.clone(),
                settings: before,
            });
            if self.history.len() > 20 {
                self.history.pop_front();
            }
            self.invalidate();
        }
        ui.separator();
        ui.label(
            RichText::new(tr("REVISÃO DE REGIÕES"))
                .small()
                .strong()
                .color(palette().accent),
        );
        ui.checkbox(&mut self.show_boxes, tr("Mostrar caixas de texto"));
        ui.horizontal_wrapped(|ui| {
            for kind in [Kind::Value, Kind::Protect, Kind::Unit, Kind::Tag] {
                if ui
                    .selectable_label(self.draw == Some(kind), tr(format!("+ {}", kind.name())))
                    .clicked()
                {
                    self.draw = if self.draw == Some(kind) {
                        None
                    } else {
                        Some(kind)
                    };
                }
            }
        });
        ui.label(RichText::new(tr("Edite as caixas na imagem ORIGINAL. Arraste para adicionar; clique em uma caixa para editar.")).small().color(palette().muted));
        self.region_editor(ui);
        if let Some(i) = self.focus {
            let mut analyzed = self.pages[i].analyzed;
            if ui
                .add_enabled(
                    !self.busy,
                    egui::Checkbox::new(&mut analyzed, tr("Revisão desta tela concluída")),
                )
                .changed()
            {
                self.snapshot();
                self.pages[i].analyzed = analyzed;
                self.invalidate();
            }
        }
    }
    fn region_editor(&mut self, ui: &mut egui::Ui) {
        if let (Some(i), Some(r)) = (self.focus, self.selected_region) {
            if r < self.pages[i].regions.len() {
                let mut reg = self.pages[i].regions[r].clone();
                let mut changed = false;
                changed |= ui.text_edit_singleline(&mut reg.text).changed();
                egui::ComboBox::from_id_salt("region-kind")
                    .selected_text(tr(reg.kind.name()))
                    .show_ui(ui, |ui| {
                        for k in [
                            Kind::Label,
                            Kind::Tag,
                            Kind::Value,
                            Kind::Unit,
                            Kind::Protect,
                        ] {
                            changed |= ui
                                .selectable_value(&mut reg.kind, k, tr(k.name()))
                                .changed();
                        }
                    });
                if reg.kind == Kind::Value {
                    changed |= ui
                        .checkbox(&mut reg.remove, tr("Remover este valor"))
                        .changed();
                }
                if changed {
                    reg.manual = true;
                    self.snapshot();
                    self.pages[i].regions[r] = reg;
                    self.invalidate();
                }
                if ui.button(tr("Excluir caixa")).clicked() {
                    self.snapshot();
                    self.pages[i].regions.remove(r);
                    self.selected_region = None;
                    self.invalidate();
                }
            }
        }
    }
    fn numeric_controls(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new(tr("VALORES NUMÉRICOS"))
                .strong()
                .color(palette().accent),
        );
        ui.label(
            RichText::new(tr(
                "Marcados: remover. Desmarcados: preservar na imagem normalizada.",
            ))
            .small()
            .color(palette().muted),
        );
        if ui
            .add_enabled(
                !self.busy,
                egui::Button::new(tr("Reconhecer valores do lote (OCR)")),
            )
            .clicked()
        {
            self.snapshot();
            self.dispatch(Task::Analyze(self.selected()));
        }
        let Some(i) = self.focus else {
            return;
        };
        let indices: Vec<_> = self.pages[i]
            .regions
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.numeric_value()
                    && self.pages[i]
                        .crop
                        .contains(r.rect.x + r.rect.w / 2., r.rect.y + r.rect.h / 2.)
            })
            .map(|(j, _)| j)
            .collect();
        if indices.is_empty() {
            ui.label(RichText::new(tr("Execute o OCR para listar os valores numéricos. Você também pode marcar uma área manualmente.")).small().color(palette().muted));
        } else {
            let selected = indices
                .iter()
                .filter(|&&j| self.pages[i].regions[j].remove)
                .count();
            ui.label(tr(format!(
                "{} de {} valores serão removidos",
                selected,
                indices.len()
            )));
            let mut all = None;
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!self.busy, egui::Button::new(tr("Selecionar todos")))
                    .clicked()
                {
                    all = Some(true);
                }
                if ui
                    .add_enabled(!self.busy, egui::Button::new(tr("Nenhum")))
                    .clicked()
                {
                    all = Some(false);
                }
            });
            if let Some(remove) = all {
                self.snapshot();
                for &j in &indices {
                    self.pages[i].regions[j].remove = remove;
                    self.pages[i].regions[j].manual = true;
                }
                self.invalidate();
            }
            egui::ScrollArea::vertical()
                .id_salt("numeric-values")
                .max_height(160.)
                .show(ui, |ui| {
                    for &j in &indices {
                        let region = &self.pages[i].regions[j];
                        let mut remove = region.remove;
                        let response = ui.add_enabled(
                            !self.busy,
                            egui::Checkbox::new(
                                &mut remove,
                                format!("{}  ·  #{}", region.text, j + 1),
                            ),
                        );
                        if response.clicked() {
                            self.selected_region = Some(j);
                        }
                        if response.changed() {
                            self.snapshot();
                            self.pages[i].regions[j].remove = remove;
                            self.pages[i].regions[j].manual = true;
                            self.invalidate();
                        }
                    }
                });
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            for (mode, label) in [
                (None, "Recortar display"),
                (Some(Kind::Value), "Marcar valor"),
                (Some(Kind::Protect), "Preservar área"),
            ] {
                if ui.selectable_label(self.draw == mode, tr(label)).clicked() {
                    self.draw = mode;
                    self.drag = None;
                }
            }
        });
        self.region_editor(ui);
        ui.separator();
    }
    fn canvas(&mut self, ui: &mut egui::Ui, review: bool) {
        ui.heading(tr(if review {
            "Original e normalizada"
        } else {
            "Somente a área do processo"
        }));
        if review {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Visualização"));
                ui.selectable_value(&mut self.review_comparison, false, tr("Dois painéis"));
                ui.selectable_value(&mut self.review_comparison, true, tr("Comparação"));
            });
            if self.review_comparison {
                ui.horizontal(|ui| {
                    ui.label(tr("ORIGINAL"));
                    ui.add(
                        egui::Slider::new(&mut self.comparison_split, 0.0..=1.0)
                            .show_value(false)
                            .text(tr("Comparação")),
                    );
                    ui.label(tr("NORMALIZADA"));
                });
                ui.label(RichText::new(tr("Original à esquerda; normalizada à direita. Mova o comparador para revelar cada imagem do recorte.")).small().color(palette().muted));
            } else {
                ui.label(RichText::new(tr("Imagens completas em painéis independentes. Use Ajustar para ver tudo; +, − ou Ctrl + roda para zoom.")).small().color(palette().muted));
            }
            if let Some(i) = self.focus {
                let rows = export::tags(&self.pages[i]);
                egui::CollapsingHeader::new(tr(format!(
                    "Tags originais · {} ocorrências",
                    rows.len()
                )))
                .default_open(false)
                .show(ui, |ui| {
                    egui::ScrollArea::both()
                        .id_salt("tag-table")
                        .max_height(112.)
                        .show(ui, |ui| {
                            egui::Grid::new("original-tags")
                                .striped(true)
                                .min_col_width(110.)
                                .show(ui, |ui| {
                                    for label in
                                        ["Tag", "Unidade", "Valor original", "X / Y original"]
                                    {
                                        ui.label(RichText::new(tr(label)).strong());
                                    }
                                    ui.end_row();
                                    for row in rows {
                                        if ui.selectable_label(false, &row.tag).clicked() {
                                            self.selected_region =
                                                self.pages[i].regions.iter().position(|r| {
                                                    r.kind == Kind::Tag
                                                        && crate::ocr::normalize_tag(&r.text)
                                                            .as_ref()
                                                            == Some(&row.tag)
                                                });
                                        }
                                        ui.label(&row.unit);
                                        ui.label(&row.value);
                                        ui.label(format!("{:.3} / {:.3}", row.x, row.y));
                                        ui.end_row();
                                    }
                                });
                        });
                });
            }
        } else {
            ui.label(
                RichText::new(tr(if self.draw.is_some() {
                    "Arraste sobre um valor ou área para marcar. Clique em uma caixa para editar."
                } else {
                    "Arraste na página para recortar apenas o display."
                }))
                .small()
                .color(palette().muted),
            );
        }
        if self.preview_inflight {
            ui.label(
                RichText::new(tr("Atualizando prévia…"))
                    .small()
                    .color(palette().muted),
            );
        }
        if !self.preview_error.is_empty() {
            ui.colored_label(palette().warning, tr(&self.preview_error));
        }
        let Some(original) = self.original.clone() else {
            ui.centered_and_justified(|ui| {
                ui.label(tr("A prévia aparecerá aqui."));
            });
            return;
        };
        if review {
            let normalized = self.cleaned.clone().unwrap_or(original.clone());
            if self.review_comparison {
                let before = self.comparison_original.clone().unwrap_or(original);
                let mut image = crate::viewer::comparison(
                    ui,
                    &before,
                    &normalized,
                    &mut self.comparison_view,
                    self.comparison_split,
                );
                image.clip = image.clip.intersect(Rect::from_min_max(
                    image.rect.min,
                    Pos2::new(
                        image.rect.left() + self.comparison_split * image.rect.width(),
                        image.rect.bottom(),
                    ),
                ));
                let frame = self.focus.map(|i| self.pages[i].crop).unwrap_or_default();
                self.original_interaction_in(ui, &image, review, frame);
                return;
            }
            ui.columns(2, |columns| {
                let image = crate::viewer::show(
                    &mut columns[0],
                    "original-view",
                    &tr("ORIGINAL"),
                    &original,
                    &mut self.original_view,
                    true,
                    true,
                );
                self.original_interaction(&columns[0], &image, review);
                if image.expand {
                    self.expanded = Some(false);
                    self.expanded_view.fit();
                }
                let image = crate::viewer::show(
                    &mut columns[1],
                    "normalized-view",
                    &tr("NORMALIZADA"),
                    &normalized,
                    &mut self.normalized_view,
                    true,
                    false,
                );
                if image.expand {
                    self.expanded = Some(true);
                    self.expanded_view.fit();
                }
            });
        } else {
            let image = crate::viewer::show(
                ui,
                "crop-view",
                &tr("ORIGINAL"),
                &original,
                &mut self.original_view,
                true,
                true,
            );
            self.original_interaction(ui, &image, review);
            if image.expand {
                self.expanded = Some(false);
                self.expanded_view.fit();
            }
        }
    }
    fn expanded_image(&mut self, ctx: &egui::Context) {
        let Some(normalized) = self.expanded else {
            return;
        };
        let Some(texture) = (if normalized {
            self.cleaned.clone()
        } else {
            self.original.clone()
        }) else {
            return;
        };
        egui::Modal::new(egui::Id::new("expanded-image")).show(ctx, |ui| {
            let bounds = ctx.content_rect().size() - Vec2::splat(70.);
            ui.set_width(bounds.x.max(300.));
            ui.set_height(bounds.y.max(240.));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr(if normalized {
                        "NORMALIZADA"
                    } else {
                        "ORIGINAL"
                    }))
                    .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(tr("Fechar")).clicked() {
                        self.expanded = None;
                    }
                });
            });
            let image = crate::viewer::show(
                ui,
                "expanded-view",
                &tr(if normalized {
                    "NORMALIZADA"
                } else {
                    "ORIGINAL"
                }),
                &texture,
                &mut self.expanded_view,
                false,
                !normalized,
            );
            if !normalized {
                self.original_interaction(ui, &image, self.step == 2);
            }
        });
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.expanded = None;
        }
    }
    fn original_interaction(
        &mut self,
        ui: &egui::Ui,
        image: &crate::viewer::ImageView,
        review: bool,
    ) {
        self.original_interaction_in(ui, image, review, BoxN::default());
    }
    fn original_interaction_in(
        &mut self,
        ui: &egui::Ui,
        image: &crate::viewer::ImageView,
        review: bool,
        frame: BoxN,
    ) {
        let (rect, response) = (image.rect, &image.response);
        let Some(i) = self.focus else {
            return;
        };
        let page = self.pages[i].clone();
        let painter = ui.painter().with_clip_rect(image.clip.intersect(rect));
        let crop = box_rect(page.crop.local(frame), rect);
        painter.rect_stroke(
            crop,
            0.,
            Stroke::new(1.5_f32, palette().accent),
            StrokeKind::Inside,
        );
        if self.show_boxes {
            for (j, region) in page.regions.iter().enumerate() {
                if !review && !matches!(region.kind, Kind::Value | Kind::Protect) {
                    continue;
                }
                let color = if region.kind == Kind::Value && !region.remove {
                    kind_color(Kind::Protect)
                } else {
                    kind_color(region.kind)
                };
                let bounds = box_rect(region.rect.local(frame), rect);
                if bounds.intersects(rect) {
                    painter.rect_stroke(
                        bounds,
                        1.,
                        Stroke::new(
                            if self.selected_region == Some(j) {
                                3.0_f32
                            } else {
                                1.0_f32
                            },
                            color,
                        ),
                        StrokeKind::Inside,
                    );
                }
            }
        }
        if response.drag_started() && !self.busy {
            self.drag = response
                .interact_pointer_pos()
                .filter(|p| image.clip.contains(*p));
        }
        if let (Some(start), Some(end)) = (self.drag, response.interact_pointer_pos()) {
            if response.dragged() && !self.busy {
                painter.rect_stroke(
                    Rect::from_two_pos(start, end).intersect(rect),
                    0.,
                    Stroke::new(2.0_f32, palette().accent),
                    StrokeKind::Inside,
                );
            }
        }
        if response.drag_stopped() && !self.busy {
            if let (Some(start), Some(end)) = (self.drag.take(), response.interact_pointer_pos()) {
                if start.distance(end) > 6. {
                    let selected = Rect::from_two_pos(start, end)
                        .intersect(rect)
                        .intersect(image.clip);
                    let mut b = BoxN {
                        x: (selected.left() - rect.left()) / rect.width(),
                        y: (selected.top() - rect.top()) / rect.height(),
                        w: selected.width() / rect.width(),
                        h: selected.height() / rect.height(),
                    };
                    let cropping = !review && self.draw.is_none();
                    if cropping && self.lock_aspect {
                        let original = self.original.as_ref().unwrap();
                        b.h = b.w * original.size_vec2().x / original.size_vec2().y * 9. / 16.;
                        if b.y + b.h > 1. {
                            b.h = 1. - b.y;
                            b.w = b.h * original.size_vec2().y / original.size_vec2().x * 16. / 9.;
                        }
                    }
                    if b.valid() {
                        if cropping {
                            self.snapshot();
                            self.pages[i].set_crop(b);
                            self.selected_region = None;
                            self.invalidate();
                        } else if let Some(kind) = self.draw {
                            self.snapshot();
                            self.pages[i].regions.push(Region {
                                manual: true,
                                remove: true,
                                text: if kind == Kind::Tag {
                                    "TAG-000".into()
                                } else {
                                    String::new()
                                },
                                rect: b.global(frame),
                                kind,
                            });
                            self.selected_region = Some(self.pages[i].regions.len() - 1);
                            self.invalidate();
                        }
                    }
                }
            }
        }
        if response.clicked() && !self.busy {
            if let Some(position) = response
                .interact_pointer_pos()
                .filter(|p| image.clip.contains(*p))
            {
                let x =
                    frame.x + ((position.x - rect.left()) / rect.width()).clamp(0., 1.) * frame.w;
                let y =
                    frame.y + ((position.y - rect.top()) / rect.height()).clamp(0., 1.) * frame.h;
                if self.eyedropper {
                    if let Some(pixels) = &self.pixels {
                        let color = pixels
                            .get_pixel(
                                (x * pixels.width() as f32).min((pixels.width() - 1) as f32) as u32,
                                (y * pixels.height() as f32).min((pixels.height() - 1) as f32)
                                    as u32,
                            )
                            .0;
                        self.settings.background = Some(color);
                        self.hex = format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2]);
                        self.eyedropper = false;
                        self.invalidate();
                    }
                } else {
                    self.selected_region = page
                        .regions
                        .iter()
                        .enumerate()
                        .rev()
                        .find(|(_, r)| r.rect.contains(x, y))
                        .map(|(j, _)| j);
                }
            }
        }
    }
    fn export_screen(&mut self, ui: &mut egui::Ui) {
        ui.heading(tr("Pronto para o PI Vision"));
        ui.label(
            RichText::new(tr(
                "Um pacote com os fundos JPG, as tags originais e o registro do processamento.",
            ))
            .color(palette().muted),
        );
        ui.add_space(16.);
        if let Some(report) = self.report.clone() {
            egui::Frame::new()
                .fill(if report.failed > 0 {
                    palette().panel
                } else {
                    palette().success
                })
                .stroke(if report.failed > 0 {
                    Stroke::new(1.0_f32, palette().warning)
                } else {
                    Stroke::NONE
                })
                .corner_radius(10.)
                .inner_margin(22.)
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(tr(if report.failed == 0 {
                            "Pacote gerado com sucesso"
                        } else {
                            "Exportação parcial — confira as falhas"
                        }))
                        .size(22.)
                        .strong()
                        .color(palette().accent),
                    );
                    ui.label(tr(format!(
                        "{} telas  ·  {} tags únicas  ·  {:.2} MB",
                        report.exported,
                        report.tags,
                        report.bytes as f64 / 1_000_000.
                    )));
                    ui.label(
                        RichText::new(tr(format!(
                            "{} de {} telas exportadas; {} não exportadas.",
                            report.exported, report.requested, report.failed
                        )))
                        .strong()
                        .color(if report.failed > 0 {
                            palette().warning
                        } else {
                            palette().accent
                        }),
                    );
                    ui.label(report.path.display().to_string());
                    if ui.button(tr("Abrir pasta de destino")).clicked() {
                        open_folder(report.path.parent().unwrap());
                    }
                    if !report.warnings.is_empty() {
                        ui.label(
                            RichText::new(tr(format!(
                                "{} avisos — confira o manifest.json",
                                report.warnings.len()
                            )))
                            .color(palette().warning),
                        );
                        for w in report.warnings.iter().take(12) {
                            ui.label(RichText::new(tr(w)).small());
                        }
                    }
                });
            ui.add_space(15.);
        }
        let size = self.settings.size();
        let n = self.count();
        let pending = self
            .pages
            .iter()
            .filter(|p| p.selected && !p.analyzed)
            .count();
        ui.horizontal(|ui| {
            stat(ui, tr("TELAS SELECIONADAS"), &n.to_string());
            stat(ui, tr("RESOLUÇÃO"), &format!("{} × {}", size.0, size.1));
            stat(ui, tr("COR DE FUNDO"), &bg_name(self.settings.background));
        });
        ui.add_space(18.);
        if pending > 0 {
            ui.label(RichText::new(tr(format!("{pending} telas serão analisadas por OCR na exportação. Faça a revisão na etapa 3 para conferir as máscaras."))).color(palette().warning));
        }
        ui.label(
            RichText::new(tr("CONTEÚDO DO PACOTE"))
                .small()
                .strong()
                .color(palette().accent),
        );
        if self.settings.output_format.jpeg() {
            ui.label("displays/Tela_0001_Clean.jpg");
        }
        if self.settings.output_format.png() {
            ui.label("displays/Tela_0001_Clean.png");
        }
        if self.settings.txt {
            ui.label("tags/Lista_Tags_Original.txt");
        }
        if self.settings.xlsx {
            ui.label("tags/Lista_Tags_Original.xlsx");
        }
        ui.label("manifest.json + LEIA-ME.txt");
        ui.add_space(15.);
        ui.label(
            RichText::new(tr(
                "Perfil ICC sRGB · JPG 92–95% até 2 MB · PNG sem perdas sem limite de 2 MB",
            ))
            .small()
            .color(palette().muted),
        );
        ui.label(RichText::new(tr("O tamanho é validado. Telas que ultrapassarem o limite ou falharem serão listadas nos avisos.")).small().color(palette().muted));
        ui.add_space(20.);
        if ui
            .add_enabled(
                !self.busy && n > 0,
                egui::Button::new(
                    RichText::new(tr(format!("Exportar {} telas em um ZIP  →", n)))
                        .color(Color32::WHITE)
                        .strong()
                        .size(18.),
                )
                .fill(TEAL)
                .min_size(Vec2::new(270., 52.)),
            )
            .clicked()
        {
            self.choose_export();
        }
    }
    fn choose_export(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(tr("Pacote ZIP"), &["zip"])
            .set_file_name("PI_Vision_Displays.zip")
            .save_file()
        {
            self.report = None;
            self.dispatch(Task::Export(self.selected(), self.settings.clone(), path));
        }
    }
    fn export_controls(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new(tr("LOTE DE EXPORTAÇÃO"))
                .strong()
                .color(palette().accent),
        );
        ui.label(tr(format!(
            "{} de {} telas selecionadas",
            self.count(),
            self.pages.len()
        )));
        ui.label(RichText::new(tr("Todas as telas marcadas serão convertidas no mesmo ZIP, independentemente da tela aberta na revisão.")).small().color(palette().muted));
        let mut choose = None;
        ui.horizontal(|ui| {
            if ui.button(tr("Selecionar todas")).clicked() {
                choose = Some(true);
            }
            if ui.button(tr("Nenhuma")).clicked() {
                choose = Some(false);
            }
        });
        let mut changed = false;
        if let Some(selected) = choose {
            for page in &mut self.pages {
                changed |= page.selected != selected;
                page.selected = selected;
            }
        }
        egui::CollapsingHeader::new(tr("Telas incluídas no lote"))
            .default_open(true)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("export-pages")
                    .max_height(145.)
                    .show(ui, |ui| {
                        for page in &mut self.pages {
                            changed |= ui.checkbox(&mut page.selected, tr(&page.label)).changed();
                        }
                    });
            });
        if changed {
            self.range = range_text(&self.pages);
            self.dirty = true;
            self.report = None;
        }
        ui.separator();
        ui.heading(tr("Saída"));
        ui.add_space(10.);
        ui.label(tr("Resolução do canvas"));
        egui::ComboBox::from_id_salt("resolution")
            .selected_text(
                [
                    "Full HD · 1920 × 1080",
                    "QHD · 2560 × 1440",
                    "4K · 3840 × 2160",
                ][self.settings.resolution.min(2)],
            )
            .show_ui(ui, |ui| {
                for (i, s) in [
                    "Full HD · 1920 × 1080",
                    "QHD · 2560 × 1440",
                    "4K · 3840 × 2160",
                ]
                .iter()
                .enumerate()
                {
                    ui.selectable_value(&mut self.settings.resolution, i, *s);
                }
            });
        ui.label(tr("Formato das imagens"));
        egui::ComboBox::from_id_salt("output_format")
            .selected_text(tr(self.settings.output_format.name()))
            .show_ui(ui, |ui| {
                for format in [OutputFormat::Jpeg, OutputFormat::Png, OutputFormat::Both] {
                    ui.selectable_value(
                        &mut self.settings.output_format,
                        format,
                        tr(format.name()),
                    );
                }
            });
        ui.add_enabled(
            self.settings.output_format.jpeg(),
            egui::Slider::new(&mut self.settings.quality, 92..=95).text(tr("Qualidade JPG")),
        );
        ui.label(RichText::new(tr("Para maior fidelidade em textos pequenos e linhas coloridas, prefira PNG sem perdas. Os arquivos serão maiores.")).small().color(palette().muted));
        ui.separator();
        ui.label(
            RichText::new(tr("LISTA DE TAGS ORIGINAIS"))
                .small()
                .strong()
                .color(palette().accent),
        );
        ui.checkbox(&mut self.settings.txt, tr("Texto UTF-8 (.txt)"));
        ui.checkbox(&mut self.settings.xlsx, tr("Excel (.xlsx) com duas abas"));
        ui.separator();
        ui.label(
            RichText::new(tr("PROCESSAMENTO EM STREAMING"))
                .small()
                .strong()
                .color(palette().accent),
        );
        ui.label(RichText::new(tr("Cada tela é carregada, processada e gravada no ZIP antes da próxima. Cancelar remove o arquivo temporário.")).small().color(palette().muted));
        ui.add_space(15.);
        if ui.button(tr("Salvar sessão de revisão")).clicked() {
            self.save();
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        crate::localization::set_language(self.preferences.language);
        self.receive(ctx);
        if self.ui_smoke.is_none()
            && ctx.input(|i| i.viewport().close_requested())
            && (self.dirty || self.busy)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_close = true;
        }
        if !self.busy && !self.show_about {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Z)) {
                self.undo();
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::S)) {
                self.save();
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::O)) {
                self.dialog_import();
            }
            let paths: Vec<_> = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect()
            });
            if !paths.is_empty() {
                self.import(paths);
            }
        }
        self.top(ctx);
        self.footer(ctx);
        if self.step > 0 {
            egui::SidePanel::right("controls")
                .exact_width(326.)
                .resizable(false)
                .frame(egui::Frame::new().fill(palette().panel).inner_margin(20.))
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.add_enabled_ui(!self.busy, |ui| match self.step {
                            1 => self.crop_controls(ui),
                            2 => self.review_controls(ui),
                            _ => self.export_controls(ui),
                        });
                    });
                });
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette().background)
                    .inner_margin(26.),
            )
            .show(ctx, |ui| match self.step {
                0 => self.selection(ui),
                1 => self.canvas(ui, false),
                2 => self.canvas(ui, true),
                _ => {
                    egui::ScrollArea::vertical()
                        .id_salt("export-summary")
                        .show(ui, |ui| self.export_screen(ui));
                }
            });
        if self.show_errors {
            egui::Window::new(tr("Avisos do processamento"))
                .open(&mut self.show_errors)
                .default_width(680.)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button(tr("Tentar miniaturas novamente")).clicked() {
                            self.thumbs.retain(|_, texture| texture.is_some());
                            self.lru.retain(|id| self.thumbs.contains_key(id));
                            self.visible_thumbs.clear();
                            self.notice =
                                tr("Tentando novamente as miniaturas que falharam.").into();
                        }
                        if ui.button(tr("Limpar avisos")).clicked() {
                            self.errors.clear();
                        }
                    });
                    egui::ScrollArea::vertical()
                        .max_height(500.)
                        .show(ui, |ui| {
                            for e in self.errors.iter().rev() {
                                ui.label(tr(e));
                                ui.separator();
                            }
                        });
                });
        }
        if self.confirm_close {
            egui::Window::new(tr("Encerrar sessão?"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(if self.busy {
                        tr("Há um processamento em andamento. Cancele-o antes de fechar.")
                    } else {
                        tr("Há alterações não salvas nesta sessão.")
                    });
                    ui.horizontal(|ui| {
                        if ui.button(tr("Continuar trabalhando")).clicked() {
                            self.confirm_close = false;
                        }
                        if self.busy {
                            if ui.button(tr("Cancelar processamento")).clicked() {
                                self.cancel.store(true, Ordering::Relaxed);
                                self.confirm_close = false;
                            }
                        } else {
                            if ui.button(tr("Salvar e fechar")).clicked() {
                                self.save();
                                if !self.dirty {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                            }
                            if ui.button(tr("Fechar sem salvar")).clicked() {
                                self.dirty = false;
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                    });
                });
        }
        self.about(ctx);
        if !self.show_about {
            self.expanded_image(ctx);
        }
        self.capture_ui_smoke(ctx);
        if let Some(path) = self.screenshot.clone() {
            if !self.busy
                && !self.preview_inflight
                && self.preview_due.is_none()
                && !self.capture_sent
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                self.capture_sent = true;
            }
            for event in ctx.input(|i| i.events.clone()) {
                if let egui::Event::Screenshot { image, .. } = event {
                    let pixels: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                    let _ = image::save_buffer(
                        &path,
                        &pixels,
                        image.width() as u32,
                        image.height() as u32,
                        image::ColorType::Rgba8,
                    );
                }
            }
        }
    }
}
fn texture(ctx: &egui::Context, name: &str, img: image::DynamicImage) -> TextureHandle {
    let img = img.to_rgba8();
    ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            img.as_raw(),
        ),
        egui::TextureOptions::LINEAR,
    )
}
fn fit_size(available: Vec2, image: Vec2) -> Vec2 {
    image * ((available.x / image.x).min(available.y / image.y)).max(0.05)
}
fn fit_rect(rect: Rect, size: Vec2) -> Rect {
    Rect::from_center_size(rect.center(), fit_size(rect.size(), size))
}
fn box_rect(b: BoxN, canvas: Rect) -> Rect {
    Rect::from_min_size(
        Pos2::new(
            canvas.left() + b.x * canvas.width(),
            canvas.top() + b.y * canvas.height(),
        ),
        Vec2::new(b.w * canvas.width(), b.h * canvas.height()),
    )
}
fn kind_color(k: Kind) -> Color32 {
    match k {
        Kind::Tag => palette().accent,
        Kind::Value => Color32::from_rgb(220, 76, 65),
        Kind::Unit => Color32::from_rgb(199, 151, 21),
        Kind::Protect => Color32::from_rgb(81, 104, 222),
        Kind::Label => Color32::from_rgb(80, 160, 101),
    }
}
fn bg_name(c: Option<[u8; 3]>) -> String {
    match c {
        None => "Original".into(),
        Some([217, 217, 217]) => "ISA-101 · #D9D9D9".into(),
        Some([30, 30, 30]) => "PI Vision Dark · #1E1E1E".into(),
        Some(c) => format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]),
    }
}
fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    Some([
        u8::from_str_radix(&s[0..2], 16).ok()?,
        u8::from_str_radix(&s[2..4], 16).ok()?,
        u8::from_str_radix(&s[4..6], 16).ok()?,
    ])
}
fn stat(ui: &mut egui::Ui, label: impl AsRef<str>, value: &str) {
    egui::Frame::new()
        .fill(palette().panel)
        .corner_radius(8.)
        .stroke(Stroke::new(1.0_f32, palette().border))
        .inner_margin(18.)
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_min_width(155.);
                ui.label(RichText::new(label.as_ref()).small().color(palette().muted));
                ui.label(
                    RichText::new(value)
                        .strong()
                        .size(19.)
                        .color(palette().accent),
                );
            });
        });
}
fn open_folder(path: &std::path::Path) {
    let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
}
