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
const MUTED: Color32 = Color32::from_rgb(93, 114, 120);
const CANVAS: Color32 = Color32::from_rgb(232, 238, 239);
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
pub struct App {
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
    preview_error: String,
    rev: u64,
    preview_inflight: bool,
    preview_due: Option<Instant>,
    zoom: f32,
    split: f32,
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
        let mut app = Self {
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
            preview_error: String::new(),
            rev: 0,
            preview_inflight: false,
            preview_due: None,
            zoom: 1.,
            split: 0.5,
            show_boxes: true,
            drag: None,
            draw: None,
            lock_aspect: false,
            selected_region: None,
            history: VecDeque::new(),
            notice: "Adicione documentos ou arraste os arquivos para esta janela.".into(),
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
        app
    }
    fn selected(&self) -> Vec<Page> {
        self.pages.iter().filter(|p| p.selected).cloned().collect()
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
            self.cleaned = None;
            self.selected_region = None;
            self.focus = self.focus.filter(|i| *i < self.pages.len());
            if self.focus.is_none() && !self.pages.is_empty() {
                self.focus = Some(0);
            }
            self.invalidate();
            self.notice = "Última alteração desfeita.".into();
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
            self.cleaned = None;
            self.selected_region = None;
            self.zoom = 1.;
            self.invalidate();
            self.dirty = dirty;
        }
    }
    fn go(&mut self, step: usize) {
        if self.step != step {
            let dirty = self.dirty;
            self.step = step;
            self.draw = None;
            self.invalidate();
            self.dirty = dirty;
        }
    }
    fn dispatch(&mut self, task: Task) {
        self.cancel.store(false, Ordering::Relaxed);
        self.busy = true;
        self.progress = (0, 1, "Preparando…".into());
        let _ = self.tx.send(task);
    }
    fn import(&mut self, paths: Vec<PathBuf>) {
        self.snapshot();
        self.dispatch(Task::Import(paths, self.pages.len()));
    }
    fn dialog_import(&mut self) {
        if let Some(files) = rfd::FileDialog::new()
            .add_filter(
                "Documentos e telas",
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
                .add_filter("Sessão PI Vision", &["pivision"])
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
                    self.notice =
                        "Sessão salva. Os arquivos de origem permanecem nos caminhos originais."
                            .into();
                }
                Err(e) => self.error(format!("Erro ao salvar: {e:#}")),
            }
        }
    }
    fn open(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Sessão PI Vision", &["pivision"])
            .pick_file()
        {
            let result = (|| -> anyhow::Result<Session> {
                if path.metadata()?.len() > 50 * 1024 * 1024 {
                    anyhow::bail!("Sessão excede 50 MiB");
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
                    anyhow::bail!("Sessão inválida/incompatível");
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
                    self.notice = "Sessão aberta.".into();
                }
                Err(e) => self.error(format!("Erro ao abrir: {e:#}")),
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
                    self.notice = format!(
                        "{} itens disponíveis. Selecione as telas desejadas.",
                        self.pages.len()
                    );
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
                            self.error(format!(
                                "Miniaturas de {}: {e}",
                                source
                                    .path()
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                            ));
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
                            self.pixels = Some(a.to_rgb8());
                            self.original = Some(texture(ctx, "preview-before", a));
                            self.cleaned = Some(texture(ctx, "preview-after", b));
                            self.preview_error.clear();
                        }
                        Err(e) => {
                            self.preview_error = e;
                            self.original = None;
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
                        "Processamento concluído. Confira os resultados e eventuais avisos.".into();
                }
                Message::Exported(result) => {
                    self.busy = false;
                    match result {
                        Ok(report) => {
                            self.notice = format!(
                                "ZIP gerado: {} telas, {} tags únicas.",
                                report.exported, report.tags
                            );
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
                    egui::Frame::new()
                        .fill(TEAL)
                        .corner_radius(6.)
                        .inner_margin(10.)
                        .show(ui, |ui| {
                            ui.label(RichText::new("PI").size(23.).strong().color(Color32::WHITE));
                        });
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("VISION EXTRACTOR")
                                .size(19.)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        ui.label(
                            RichText::new("Do documento ao display industrial")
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
        egui::TopBottomPanel::top("steps")
            .frame(
                egui::Frame::new()
                    .fill(Color32::WHITE)
                    .inner_margin(egui::Margin::symmetric(26, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (i, label) in STEPS.iter().enumerate() {
                        let active = self.step == i;
                        let text = RichText::new(format!("{}   {label}", i + 1))
                            .color(if active { Color32::WHITE } else { MUTED })
                            .strong();
                        let button = egui::Button::new(text)
                            .fill(if active {
                                TEAL
                            } else {
                                Color32::from_rgb(242, 246, 246)
                            })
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
                    .fill(Color32::WHITE)
                    .inner_margin(egui::Margin::symmetric(26, 12)),
            )
            .show(ctx, |ui| {
                if self.busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(&self.progress.2);
                        if ui.button("Cancelar").clicked() {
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
                        RichText::new(format!(
                            "{} selecionadas / {} itens",
                            self.count(),
                            self.pages.len()
                        ))
                        .strong()
                        .color(TEAL),
                    );
                    ui.separator();
                    ui.label(
                        RichText::new(format!(
                            "RAM {:.0} MiB",
                            crate::metrics::memory().0 as f64 / 1048576.
                        ))
                        .small()
                        .color(MUTED),
                    );
                    ui.add(
                        egui::Label::new(RichText::new(&self.notice).small().color(MUTED))
                            .truncate(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.step < 3 {
                            if ui
                                .add_enabled(
                                    !self.busy && self.count() > 0,
                                    egui::Button::new(
                                        RichText::new("Avançar  →").color(Color32::WHITE),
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
                                .add_enabled(!self.busy, egui::Button::new("←  Voltar"))
                                .clicked()
                        {
                            self.go(self.step - 1);
                        }
                        if !self.errors.is_empty()
                            && ui.button(format!("{} avisos", self.errors.len())).clicked()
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
                    egui::Button::new(RichText::new("+  Adicionar arquivos").color(Color32::WHITE))
                        .fill(TEAL),
                )
                .clicked()
            {
                self.dialog_import();
            }
            if ui
                .add_enabled(!self.busy, egui::Button::new("Abrir sessão"))
                .clicked()
            {
                self.open();
            }
            if ui
                .add_enabled(
                    !self.busy && !self.pages.is_empty(),
                    egui::Button::new("Salvar sessão"),
                )
                .clicked()
            {
                self.save();
            }
            if ui
                .add_enabled(
                    !self.busy && !self.history.is_empty(),
                    egui::Button::new("Desfazer"),
                )
                .clicked()
            {
                self.undo();
            }
        });
    }
    fn selection(&mut self, ui: &mut egui::Ui) {
        ui.heading("Suas telas, em um só lugar");
        ui.label(
            RichText::new(
                "PDF, imagens do Word e capturas de supervisório. Os originais são preservados.",
            )
            .color(MUTED),
        );
        ui.add_space(8.);
        self.toolbar(ui);
        ui.add_space(6.);
        if self.pages.is_empty() {
            ui.add_space(65.);
            egui::Frame::new()
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(173, 198, 201)))
                .corner_radius(14.)
                .inner_margin(44.)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width() - 90.);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("PDF  +  DOCX  +  JPG")
                                .size(28.)
                                .color(TEAL)
                                .strong(),
                        );
                        ui.add_space(12.);
                        ui.label("Arraste seus arquivos para começar");
                        ui.label(
                            RichText::new(
                                "Sem Word, sem Acrobat, sem enviar documentos para a nuvem.",
                            )
                            .small()
                            .color(MUTED),
                        );
                        ui.add_space(20.);
                        if ui.button("Escolher arquivos…").clicked() {
                            self.dialog_import();
                        }
                        if ui.button("Abrir demonstração").clicked() {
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
            ui.label("Intervalo:");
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
                .add_enabled(!self.busy, egui::Button::new("Todas"))
                .clicked()
            {
                for p in &mut self.pages {
                    p.selected = true;
                }
                self.range = range_text(&self.pages);
            }
            if ui
                .add_enabled(!self.busy, egui::Button::new("Nenhuma"))
                .clicked()
            {
                for p in &mut self.pages {
                    p.selected = false;
                }
                self.range.clear();
            }
        });
        if !self.range_error.is_empty() {
            ui.colored_label(Color32::from_rgb(170, 83, 22), &self.range_error);
        }
        ui.label(RichText::new("Números do intervalo = posição global na fila. DOCX usa figuras, na ordem do documento.").small().color(MUTED));
        ui.add(
            egui::TextEdit::singleline(&mut self.filter)
                .hint_text("Filtrar pelo nome do arquivo ou página…")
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
                                .fill(Color32::WHITE)
                                .stroke(Stroke::new(
                                    if focused { 2.0_f32 } else { 1.0_f32 },
                                    if focused {
                                        TEAL
                                    } else {
                                        Color32::from_rgb(213, 225, 227)
                                    },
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
                                        ui.painter().rect_filled(r, 4., CANVAS);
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
                                                    "Prévia indisponível"
                                                } else {
                                                    "Carregando…"
                                                },
                                                egui::FontId::proportional(13.),
                                                MUTED,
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
                                                RichText::new(&self.pages[i].label)
                                                    .small()
                                                    .color(MUTED),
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
            ui.label(format!("Tela {} de {}", pos + 1, ids.len()));
            if ui
                .add_enabled(pos + 1 < ids.len() && !self.busy, egui::Button::new("→"))
                .clicked()
            {
                self.set_focus(ids[pos + 1]);
            }
        });
        ui.add(
            egui::Label::new(
                RichText::new(&self.pages[current].label)
                    .small()
                    .color(MUTED),
            )
            .wrap(),
        );
        ui.separator();
    }
    fn crop_controls(&mut self, ui: &mut egui::Ui) {
        self.page_nav(ui);
        ui.heading("Enquadramento");
        ui.label(RichText::new("Arraste na página para recortar apenas o display.").color(MUTED));
        if ui
            .add_enabled(!self.busy, egui::Button::new("Detectar molduras do lote"))
            .clicked()
        {
            self.snapshot();
            self.dispatch(Task::AutoCrop(self.selected()));
        }
        ui.checkbox(&mut self.lock_aspect, "Travar proporção em 16:9");
        if let Some(i) = self.focus {
            let old = self.pages[i].crop;
            let mut b = old;
            egui::Grid::new("crop-values")
                .num_columns(2)
                .show(ui, |ui| {
                    for (label, v) in [
                        ("X (%)", &mut b.x),
                        ("Y (%)", &mut b.y),
                        ("Largura (%)", &mut b.w),
                        ("Altura (%)", &mut b.h),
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
                    egui::Button::new("Copiar recorte para selecionadas"),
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
                self.notice="Enquadramento proporcional aplicado ao lote. Confira páginas de formatos diferentes.".into();
            }
            if ui
                .add_enabled(!self.busy, egui::Button::new("Usar página inteira"))
                .clicked()
            {
                self.snapshot();
                self.pages[i].set_crop(BoxN::default());
                self.invalidate();
            }
        }
        ui.add_space(16.);
        ui.label(RichText::new("AJUSTE PRECISO").small().strong().color(TEAL));
        ui.label(
            RichText::new("Ctrl + roda: zoom\nBarras de rolagem: navegar\nCtrl + Z: desfazer")
                .small()
                .color(MUTED),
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
                egui::Button::new("Salvar lista de tags…"),
            )
            .clicked()
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Planilha Excel", &["xlsx"])
                .add_filter("Texto UTF-8", &["txt"])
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
                    Ok(()) => self.notice = format!("Tags salvas em {}", path.display()),
                    Err(e) => self.error(format!("Falha ao salvar tags: {e:#}")),
                }
            }
        }
        if ui
            .add_enabled(
                !self.busy,
                egui::Button::new(
                    RichText::new("Extrair tags do lote (OCR)").color(Color32::WHITE),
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
                RichText::new(format!(
                    "{} tags · {} regiões",
                    export::tags(p).len(),
                    p.regions.len()
                ))
                .strong()
                .color(TEAL),
            );
            if !p.analyzed {
                ui.colored_label(
                    Color32::from_rgb(170, 83, 22),
                    "OCR / revisão ainda pendente",
                );
            }
            if !p.source.path().exists() {
                ui.colored_label(
                    Color32::from_rgb(170, 83, 22),
                    "Arquivo de origem não encontrado",
                );
            }
            for w in &p.warnings {
                ui.label(
                    RichText::new(w)
                        .small()
                        .color(Color32::from_rgb(170, 83, 22)),
                );
            }
        }
        ui.separator();
        ui.label(
            RichText::new("UNIDADES DE ENGENHARIA")
                .small()
                .strong()
                .color(TEAL),
        );
        let before = self.settings.clone();
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.settings.keep_units, true, "Manter");
            ui.radio_value(&mut self.settings.keep_units, false, "Remover");
        });
        ui.separator();
        ui.label(
            RichText::new("FUNDO DO DISPLAY")
                .small()
                .strong()
                .color(TEAL),
        );
        let current = self.settings.background;
        egui::ComboBox::from_id_salt("background")
            .selected_text(bg_name(current))
            .width(250.)
            .show_ui(ui, |ui| {
                for (label, color) in [
                    ("Original", None),
                    ("ISA-101 · #D9D9D9", Some([217, 217, 217])),
                    ("PI Vision Dark · #1E1E1E", Some([30, 30, 30])),
                    ("Preto", Some([0, 0, 0])),
                    ("Branco", Some([255, 255, 255])),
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
                .selectable_label(self.eyedropper, "Conta-gotas")
                .clicked()
            {
                self.eyedropper = !self.eyedropper;
            }
        });
        ui.checkbox(
            &mut self.settings.contrast,
            "Inverter traços neutros no fundo escuro",
        );
        ui.separator();
        ui.label(
            RichText::new("RESTAURAÇÃO LOCAL · CPU")
                .small()
                .strong()
                .color(TEAL),
        );
        ui.checkbox(&mut self.settings.deskew, "Corrigir inclinação");
        ui.checkbox(
            &mut self.settings.denoise,
            "Reduzir ruído preservando bordas",
        );
        ui.checkbox(
            &mut self.settings.sharpness,
            "Nitidez adaptativa de textos e linhas",
        );
        ui.add_enabled(
            self.settings.sharpness,
            egui::Slider::new(&mut self.settings.detail, 0..=100).text("Detalhe"),
        );
        ui.checkbox(&mut self.settings.pdf_supersampling,"PDF em alta qualidade (até 600 DPI)").on_hover_text("Renderiza o PDF em maior resolução na exportação e reduz com Lanczos3. A grade de miniaturas continua leve.");
        ui.label(
            RichText::new("Ajuste o detalhe e compare textos pequenos e linhas com o original.")
                .small()
                .color(MUTED),
        );
        if let Some(i) = self.focus {
            let mut angle = self.pages[i].angle;
            if ui
                .add_enabled(
                    !self.busy,
                    egui::Slider::new(&mut angle, -5.0..=5.0).text("° inclinação"),
                )
                .changed()
            {
                self.pages[i].angle = angle;
                self.invalidate();
            }
        }
        ui.label(RichText::new("A qualidade depende da resolução original. Para preservar textos e linhas, use PNG sem perdas na exportação.").small().color(MUTED));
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
            RichText::new("REVISÃO DE REGIÕES")
                .small()
                .strong()
                .color(TEAL),
        );
        ui.checkbox(&mut self.show_boxes, "Mostrar caixas de texto");
        ui.horizontal_wrapped(|ui| {
            for kind in [Kind::Value, Kind::Protect, Kind::Unit, Kind::Tag] {
                if ui
                    .selectable_label(self.draw == Some(kind), format!("+ {}", kind.name()))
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
        ui.label(RichText::new("Edite as caixas no lado ORIGINAL. Arraste para adicionar; clique para editar. Leve o comparador ao fim para ver o original inteiro.").small().color(MUTED));
        if let (Some(i), Some(r)) = (self.focus, self.selected_region) {
            if r < self.pages[i].regions.len() {
                let mut reg = self.pages[i].regions[r].clone();
                let mut changed = false;
                changed |= ui.text_edit_singleline(&mut reg.text).changed();
                egui::ComboBox::from_id_salt("region-kind")
                    .selected_text(reg.kind.name())
                    .show_ui(ui, |ui| {
                        for k in [
                            Kind::Label,
                            Kind::Tag,
                            Kind::Value,
                            Kind::Unit,
                            Kind::Protect,
                        ] {
                            changed |= ui.selectable_value(&mut reg.kind, k, k.name()).changed();
                        }
                    });
                if changed {
                    self.snapshot();
                    self.pages[i].regions[r] = reg;
                    self.invalidate();
                }
                if ui.button("Excluir caixa").clicked() {
                    self.snapshot();
                    self.pages[i].regions.remove(r);
                    self.selected_region = None;
                    self.invalidate();
                }
            }
        }
        if let Some(i) = self.focus {
            let mut analyzed = self.pages[i].analyzed;
            if ui
                .add_enabled(
                    !self.busy,
                    egui::Checkbox::new(&mut analyzed, "Revisão desta tela concluída"),
                )
                .changed()
            {
                self.snapshot();
                self.pages[i].analyzed = analyzed;
                self.invalidate();
            }
        }
    }
    fn canvas(&mut self, ui: &mut egui::Ui, review: bool) {
        ui.horizontal(|ui| {
            ui.heading(if review {
                "Revisar antes de exportar"
            } else {
                "Somente a área do processo"
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Ajustar").clicked() {
                    self.zoom = 1.;
                }
                ui.label(format!("{:.0}%", self.zoom * 100.));
            });
        });
        if review {
            if let Some(i) = self.focus {
                let rows = export::tags(&self.pages[i]);
                egui::CollapsingHeader::new(format!("Tags originais · {} ocorrências", rows.len()))
                    .default_open(true)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("tag-table")
                            .max_height(112.)
                            .show(ui, |ui| {
                                egui::Grid::new("original-tags")
                                    .striped(true)
                                    .min_col_width(130.)
                                    .show(ui, |ui| {
                                        for h in
                                            ["Tag", "Unidade", "Valor original", "X / Y original"]
                                        {
                                            ui.label(RichText::new(h).strong().color(TEAL));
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
                                if self.pages[i].regions.is_empty() {
                                    ui.label(
                                        RichText::new(
                                            "Execute o OCR ou adicione regiões manualmente.",
                                        )
                                        .small()
                                        .color(MUTED),
                                    );
                                }
                            });
                    });
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new("ORIGINAL").small().strong().color(MUTED));
                ui.add(
                    egui::Slider::new(&mut self.split, 0.0..=1.0)
                        .show_value(false)
                        .text("Comparação"),
                );
                ui.label(RichText::new("PROCESSADO").small().strong().color(TEAL));
            });
        }
        if self.preview_inflight {
            ui.label(RichText::new("Atualizando prévia…").small().color(MUTED));
        }
        if !self.preview_error.is_empty() {
            ui.colored_label(Color32::from_rgb(170, 83, 22), &self.preview_error);
        }
        let Some(original) = self.original.clone() else {
            ui.centered_and_justified(|ui| {
                ui.label("A prévia aparecerá aqui.");
            });
            return;
        };
        let cleaned = self.cleaned.clone().unwrap_or(original.clone());
        let available = ui.available_size();
        let base = fit_size(available - Vec2::splat(28.), original.size_vec2());
        let ctrl_scroll = ui.input(|i| {
            if i.modifiers.ctrl {
                i.smooth_scroll_delta.y
            } else {
                0.
            }
        });
        if ctrl_scroll != 0. && ui.rect_contains_pointer(ui.max_rect()) {
            self.zoom = (self.zoom * (ctrl_scroll * 0.002).exp()).clamp(0.25, 5.);
        }
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let size = base * self.zoom;
                let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
                ui.painter().rect_filled(rect, 0., CANVAS);
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.));
                ui.painter().image(original.id(), rect, uv, Color32::WHITE);
                if review {
                    let clip = Rect::from_min_max(
                        Pos2::new(rect.left() + rect.width() * self.split, rect.top()),
                        rect.max,
                    );
                    ui.painter()
                        .with_clip_rect(clip.intersect(ui.clip_rect()))
                        .image(cleaned.id(), rect, uv, Color32::WHITE);
                    let x = clip.left();
                    ui.painter().line_segment(
                        [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
                        Stroke::new(2.0_f32, TEAL),
                    );
                }
                if let Some(i) = self.focus {
                    let page = self.pages[i].clone();
                    let frame = if review { page.crop } else { BoxN::default() };
                    if !review {
                        let r = box_rect(page.crop, rect);
                        let p = ui.painter();
                        p.rect_filled(
                            Rect::from_min_max(rect.min, Pos2::new(rect.right(), r.top())),
                            0.,
                            Color32::from_black_alpha(120),
                        );
                        p.rect_filled(
                            Rect::from_min_max(Pos2::new(rect.left(), r.bottom()), rect.max),
                            0.,
                            Color32::from_black_alpha(120),
                        );
                        p.rect_filled(
                            Rect::from_min_max(
                                Pos2::new(rect.left(), r.top()),
                                Pos2::new(r.left(), r.bottom()),
                            ),
                            0.,
                            Color32::from_black_alpha(120),
                        );
                        p.rect_filled(
                            Rect::from_min_max(
                                Pos2::new(r.right(), r.top()),
                                Pos2::new(rect.right(), r.bottom()),
                            ),
                            0.,
                            Color32::from_black_alpha(120),
                        );
                        p.rect_stroke(r, 0., Stroke::new(2.0_f32, TEAL), StrokeKind::Inside);
                    }
                    if review && self.show_boxes {
                        for (j, r) in page.regions.iter().enumerate() {
                            let b = box_rect(r.rect.local(frame), rect).intersect(rect);
                            let color = kind_color(r.kind);
                            let original_clip=Rect::from_min_max(rect.min,Pos2::new(rect.left()+self.split*rect.width(),rect.bottom())).intersect(ui.clip_rect());
                            ui.painter().with_clip_rect(original_clip).rect_stroke(
                                b,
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
                    if response.drag_started() && !self.busy {
                        self.drag = response.interact_pointer_pos();
                    }
                    if let (Some(start), Some(end)) = (self.drag, response.interact_pointer_pos()) {
                        if response.dragged() && !self.busy {
                            ui.painter().rect_stroke(
                                Rect::from_two_pos(start, end).intersect(rect),
                                0.,
                                Stroke::new(2.0_f32, TEAL),
                                StrokeKind::Inside,
                            );
                        }
                    }
                    if response.drag_stopped() && !self.busy {
                        if let (Some(start), Some(end)) =
                            (self.drag.take(), response.interact_pointer_pos())
                        {
                            if start.distance(end) > 6. {
                                let selected = Rect::from_two_pos(start, end).intersect(rect);
                                let mut b = BoxN {
                                    x: (selected.left() - rect.left()) / rect.width(),
                                    y: (selected.top() - rect.top()) / rect.height(),
                                    w: selected.width() / rect.width(),
                                    h: selected.height() / rect.height(),
                                };
                                if !review && self.lock_aspect {
                                    b.h = b.w * original.size_vec2().x / original.size_vec2().y
                                        * 9.
                                        / 16.;
                                    if b.y + b.h > 1. {
                                        b.h = 1. - b.y;
                                        b.w = b.h * original.size_vec2().y / original.size_vec2().x
                                            * 16.
                                            / 9.;
                                    }
                                }
                                if b.valid() {
                                    if !review {
                                        self.snapshot();
                                        self.pages[i].set_crop(b);
                                        self.invalidate();
                                } else if let Some(kind) = self.draw {
                                    if selected.right()>rect.left()+self.split*rect.width(){self.notice="Adicione caixas sobre o ORIGINAL. Mova o comparador para revelar a área desejada.".into();return;}
                                        self.snapshot();
                                        self.pages[i].regions.push(Region {
                                            text: if kind == Kind::Tag {
                                                "TAG-000".into()
                                            } else {
                                                String::new()
                                            },
                                            rect: b.global(frame),
                                            kind,
                                        });
                                        self.selected_region =
                                            Some(self.pages[i].regions.len() - 1);
                                        self.invalidate();
                                    }
                                }
                            }
                        }
                    }
                    if response.clicked() && !self.busy {
                        if let Some(pos) = response.interact_pointer_pos() {
                            let x = (pos.x - rect.left()) / rect.width();
                            let y = (pos.y - rect.top()) / rect.height();
                            if self.eyedropper {
                                if let Some(pixels) = &self.pixels {
                                    let p = pixels
                                        .get_pixel(
                                            (x * pixels.width() as f32)
                                                .clamp(0., (pixels.width() - 1) as f32)
                                                as u32,
                                            (y * pixels.height() as f32)
                                                .clamp(0., (pixels.height() - 1) as f32)
                                                as u32,
                                        )
                                        .0;
                                    self.settings.background = Some(p);
                                    self.hex = format!("#{:02X}{:02X}{:02X}", p[0], p[1], p[2]);
                                    self.eyedropper = false;
                                    self.invalidate();
                                }
                            } else if review && x<=self.split {
                                let global = BoxN { x, y, w: 0., h: 0. }.global(frame);
                                self.selected_region = page
                                    .regions
                                    .iter()
                                    .enumerate()
                                    .rev()
                                    .find(|(_, r)| r.rect.contains(global.x, global.y))
                                    .map(|(j, _)| j);
                            }
                        }
                    }
                }
            });
    }
    fn export_screen(&mut self, ui: &mut egui::Ui) {
        ui.heading("Pronto para o PI Vision");
        ui.label(
            RichText::new(
                "Um pacote com os fundos JPG, as tags originais e o registro do processamento.",
            )
            .color(MUTED),
        );
        ui.add_space(16.);
        if let Some(report) = self.report.clone() {
            egui::Frame::new()
                .fill(Color32::from_rgb(226, 245, 237))
                .corner_radius(10.)
                .inner_margin(22.)
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Pacote gerado com sucesso")
                            .size(22.)
                            .strong()
                            .color(TEAL),
                    );
                    ui.label(format!(
                        "{} telas  ·  {} tags únicas  ·  {:.2} MB",
                        report.exported,
                        report.tags,
                        report.bytes as f64 / 1_000_000.
                    ));
                    ui.label(report.path.display().to_string());
                    if ui.button("Abrir pasta de destino").clicked() {
                        open_folder(report.path.parent().unwrap());
                    }
                    if !report.warnings.is_empty() {
                        ui.label(
                            RichText::new(format!(
                                "{} avisos — confira o manifest.json",
                                report.warnings.len()
                            ))
                            .color(Color32::from_rgb(170, 83, 22)),
                        );
                        for w in report.warnings.iter().take(12) {
                            ui.label(RichText::new(w).small());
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
            stat(ui, "TELAS SELECIONADAS", &n.to_string());
            stat(ui, "RESOLUÇÃO", &format!("{} × {}", size.0, size.1));
            stat(ui, "COR DE FUNDO", &bg_name(self.settings.background));
        });
        ui.add_space(18.);
        if pending > 0 {
            ui.label(RichText::new(format!("{pending} telas serão analisadas por OCR na exportação. Faça a revisão na etapa 3 para conferir as máscaras.")).color(Color32::from_rgb(170,83,22)));
        }
        ui.label(
            RichText::new("CONTEÚDO DO PACOTE")
                .small()
                .strong()
                .color(TEAL),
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
            RichText::new(
                "Perfil ICC sRGB · JPG 92–95% até 2 MB · PNG sem perdas sem limite de 2 MB",
            )
            .small()
            .color(MUTED),
        );
        ui.label(RichText::new("O tamanho é validado. Telas que ultrapassarem o limite ou falharem serão listadas nos avisos.").small().color(MUTED));
        ui.add_space(20.);
        if ui
            .add_enabled(
                !self.busy && n > 0,
                egui::Button::new(
                    RichText::new("Gerar pacote ZIP  →")
                        .color(Color32::WHITE)
                        .strong()
                        .size(18.),
                )
                .fill(TEAL)
                .min_size(Vec2::new(270., 52.)),
            )
            .clicked()
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Pacote ZIP", &["zip"])
                .set_file_name("PI_Vision_Displays.zip")
                .save_file()
            {
                self.report = None;
                self.dispatch(Task::Export(self.selected(), self.settings.clone(), path));
            }
        }
    }
    fn export_controls(&mut self, ui: &mut egui::Ui) {
        ui.heading("Saída");
        ui.add_space(10.);
        ui.label("Resolução do canvas");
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
        ui.label("Formato das imagens");
        egui::ComboBox::from_id_salt("output_format")
            .selected_text(self.settings.output_format.name())
            .show_ui(ui, |ui| {
                for format in [OutputFormat::Jpeg, OutputFormat::Png, OutputFormat::Both] {
                    ui.selectable_value(&mut self.settings.output_format, format, format.name());
                }
            });
        ui.add_enabled(
            self.settings.output_format.jpeg(),
            egui::Slider::new(&mut self.settings.quality, 92..=95).text("Qualidade JPG"),
        );
        ui.label(RichText::new("Para maior fidelidade em textos pequenos e linhas coloridas, prefira PNG sem perdas. Os arquivos serão maiores.").small().color(MUTED));
        ui.separator();
        ui.label(
            RichText::new("LISTA DE TAGS ORIGINAIS")
                .small()
                .strong()
                .color(TEAL),
        );
        ui.checkbox(&mut self.settings.txt, "Texto UTF-8 (.txt)");
        ui.checkbox(&mut self.settings.xlsx, "Excel (.xlsx) com duas abas");
        ui.separator();
        ui.label(
            RichText::new("PROCESSAMENTO EM STREAMING")
                .small()
                .strong()
                .color(TEAL),
        );
        ui.label(RichText::new("Cada tela é carregada, processada e gravada no ZIP antes da próxima. Cancelar remove o arquivo temporário.").small().color(MUTED));
        ui.add_space(15.);
        if ui.button("Salvar sessão de revisão").clicked() {
            self.save();
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.receive(ctx);
        if ctx.input(|i| i.viewport().close_requested()) && (self.dirty || self.busy) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_close = true;
        }
        if !self.busy {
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
                .frame(egui::Frame::new().fill(Color32::WHITE).inner_margin(20.))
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
                    .fill(Color32::from_rgb(245, 248, 248))
                    .inner_margin(26.),
            )
            .show(ctx, |ui| match self.step {
                0 => self.selection(ui),
                1 => self.canvas(ui, false),
                2 => self.canvas(ui, true),
                _ => self.export_screen(ui),
            });
        if self.show_errors {
            egui::Window::new("Avisos do processamento")
                .open(&mut self.show_errors)
                .default_width(680.)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("Tentar miniaturas novamente").clicked() {
                            self.thumbs.retain(|_, texture| texture.is_some());
                            self.lru.retain(|id| self.thumbs.contains_key(id));
                            self.visible_thumbs.clear();
                            self.notice = "Tentando novamente as miniaturas que falharam.".into();
                        }
                        if ui.button("Limpar avisos").clicked() {
                            self.errors.clear();
                        }
                    });
                    egui::ScrollArea::vertical()
                        .max_height(500.)
                        .show(ui, |ui| {
                            for e in self.errors.iter().rev() {
                                ui.label(e);
                                ui.separator();
                            }
                        });
                });
        }
        if self.confirm_close {
            egui::Window::new("Encerrar sessão?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(if self.busy {
                        "Há um processamento em andamento. Cancele-o antes de fechar."
                    } else {
                        "Há alterações não salvas nesta sessão."
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Continuar trabalhando").clicked() {
                            self.confirm_close = false;
                        }
                        if self.busy {
                            if ui.button("Cancelar processamento").clicked() {
                                self.cancel.store(true, Ordering::Relaxed);
                                self.confirm_close = false;
                            }
                        } else {
                            if ui.button("Salvar e fechar").clicked() {
                                self.save();
                                if !self.dirty {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                            }
                            if ui.button("Fechar sem salvar").clicked() {
                                self.dirty = false;
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                    });
                });
        }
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
        Kind::Tag => TEAL,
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
fn stat(ui: &mut egui::Ui, label: &str, value: &str) {
    egui::Frame::new()
        .fill(Color32::WHITE)
        .corner_radius(8.)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(218, 230, 232)))
        .inner_margin(18.)
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_min_width(155.);
                ui.label(RichText::new(label).small().color(MUTED));
                ui.label(RichText::new(value).strong().size(19.).color(TEAL));
            });
        });
}
fn open_folder(path: &std::path::Path) {
    let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
}
