use crate::localization::tr;
#[path = "app_canvas.rs"]
mod app_canvas;
#[path = "app_export_ui.rs"]
mod app_export_ui;
#[path = "app_inventory_ui.rs"]
mod app_inventory_ui;
#[path = "app_privacy_ui.rs"]
mod app_privacy_ui;
#[path = "app_session.rs"]
mod app_session;
#[path = "app_smoke.rs"]
mod app_smoke;
#[path = "help_ui.rs"]
mod help_ui;
use crate::localization::Language;
use crate::preferences::{palette, Preferences, Theme};
use crate::session::Session;
use crate::{
    export::{self, ExportReport},
    model::*,
    ui_kit,
    worker::{self, Message, Task},
};
use app_smoke::UiSmoke;
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, StrokeKind, TextureHandle, Vec2};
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum NoticeKind {
    #[default]
    Info,
    Success,
    Warning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CropHandle {
    N,
    S,
    E,
    W,
    Nw,
    Ne,
    Sw,
    Se,
}

const STEPS: [&str; 4] = [
    "Selecionar telas",
    "Delimitar display",
    "Configurar e revisar",
    "Exportar ZIP",
];

pub struct App {
    show_help: bool,
    help_tab: help_ui::HelpTab,
    help_textures: [Option<TextureHandle>; 4],
    highlighted_bbox: Option<BoxN>,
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
    search_query: String,
    search_last_query: String,
    search_matches: Vec<usize>,
    search_pos: usize,
    search_busy: bool,
    search_rev: u64,
    pending_zoom: Option<(usize, Instant)>,
    undo_coalescing: crate::history::Coalescer,
    scroll_to_page: Option<usize>,
    thumb_zoom: Option<usize>,
    thumb_zoom_tex: Option<(usize, TextureHandle)>,
    thumb_zoom_loading: Option<usize>,
    thumb_zoom_view: crate::viewer::ViewState,
    tx: Sender<Task>,
    rx: Receiver<Message>,
    cancel: Arc<AtomicBool>,
    busy: bool,
    progress: (usize, usize, String),
    thumbs: HashMap<usize, Option<TextureHandle>>,
    lru: VecDeque<usize>,
    visible_thumbs: Vec<usize>,
    original: Option<TextureHandle>,
    preview_source_version: Option<SourceVersion>,
    cleaned: Option<TextureHandle>,
    comparison_original: Option<TextureHandle>,
    review_comparison: bool,
    sync_views: bool,
    comparison_split: f32,
    comparison_view: crate::viewer::ViewState,
    preview_error: String,
    preview_qa: Option<crate::experion_theme::QaGateReport>,
    preview_filters: Vec<String>,
    rev: u64,
    preview_inflight: bool,
    preview_due: Option<Instant>,
    original_view: crate::viewer::ViewState,
    normalized_view: crate::viewer::ViewState,
    expanded_view: crate::viewer::ViewState,
    expanded: Option<bool>,
    show_boxes: bool,
    drag: Option<Pos2>,
    crop_drag: Option<(CropHandle, BoxN)>,
    crop_in_pixels: bool,
    draw: Option<Kind>,
    lock_aspect: bool,
    selected_region: Option<usize>,
    scroll_to_region_editor: bool,
    history: crate::history::History,
    notice: String,
    notice_kind: NoticeKind,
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
    content_rev: u64,
    cached_blocked: Option<(u64, Vec<String>)>,
    cached_has_inventory: Option<(u64, bool)>,
    source_exists_cache: HashMap<PathBuf, (bool, Instant)>,
    text_edit_session: Option<(usize, usize)>,
    demo_temp_paths: Vec<PathBuf>,
}
impl App {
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
            show_about: false,
            app_icon,
            ui_smoke: None,
            pages: vec![],
            settings: Settings::default(),
            show_help: false,
            help_tab: help_ui::HelpTab::default(),
            help_textures: [None, None, None, None],
            highlighted_bbox: None,
            step: 0,
            focus: None,
            range: String::new(),
            range_error: String::new(),
            filter: String::new(),
            search_query: String::new(),
            search_last_query: String::new(),
            search_matches: Vec::new(),
            search_pos: 0,
            search_busy: false,
            search_rev: 0,
            pending_zoom: None,
            undo_coalescing: crate::history::Coalescer::default(),
            scroll_to_page: None,
            thumb_zoom: None,
            thumb_zoom_tex: None,
            thumb_zoom_loading: None,
            thumb_zoom_view: Default::default(),
            tx,
            rx,
            cancel,
            busy: false,
            progress: (0, 0, String::new()),
            thumbs: HashMap::new(),
            lru: VecDeque::new(),
            visible_thumbs: Vec::new(),
            original: None,
            preview_source_version: None,
            cleaned: None,
            comparison_original: None,
            review_comparison: false,
            sync_views: true,
            comparison_split: 0.5,
            comparison_view: Default::default(),
            preview_error: String::new(),
            preview_qa: None,
            preview_filters: vec![],
            rev: 0,
            preview_inflight: false,
            preview_due: None,
            original_view: Default::default(),
            normalized_view: Default::default(),
            expanded_view: Default::default(),
            expanded: None,
            show_boxes: true,
            drag: None,
            crop_drag: None,
            crop_in_pixels: true,
            draw: None,
            lock_aspect: false,
            selected_region: None,
            scroll_to_region_editor: false,
            history: crate::history::History::default(),
            notice: tr("Adicione documentos ou arraste os arquivos para esta janela."),
            notice_kind: NoticeKind::Info,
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
            content_rev: 0,
            cached_blocked: None,
            cached_has_inventory: None,
            source_exists_cache: HashMap::new(),
            text_edit_session: None,
            demo_temp_paths: Vec::new(),
        };
        if !paths.is_empty() {
            app.import(paths);
        }
        if let Some(error) = preferences_error {
            app.error(error);
        }
        app
    }
    fn preferences_controls(&mut self, ui: &mut egui::Ui, compact: bool) {
        let before = self.preferences.clone();
        if compact {
            let p = palette();
            if ui_kit::anim_toggle_pill(
                ui,
                "theme-dark",
                self.preferences.theme == Theme::Dark,
                tr("Escuro"),
                p.accent_alt,
                34.0,
                "Alternar para o tema escuro",
            )
            .clicked()
            {
                self.preferences.theme = Theme::Dark;
            }
            if ui_kit::anim_toggle_pill(
                ui,
                "theme-light",
                self.preferences.theme == Theme::Light,
                tr("Claro"),
                TEAL,
                34.0,
                "Alternar para o tema claro",
            )
            .clicked()
            {
                self.preferences.theme = Theme::Light;
            }
            ui.add_space(4.);
            let combo = egui::ComboBox::from_id_salt(ui.id().with("interface-language"))
                .width(86.)
                .height(34.)
                .selected_text(match self.preferences.language {
                    Language::Portuguese => "pt-BR",
                    Language::English => "en-US",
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
            combo
                .response
                .on_hover_text(tr("Alterar idioma da interface (pt-BR / en-US)"));
        } else {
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
        }
        self.privacy_controls(ui);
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
                            RichText::new(crate::branding::APP_NAME)
                                .size(24.)
                                .strong()
                                .color(palette().text),
                        );
                        ui.label(
                            RichText::new(tr("Extrator offline de displays · JPG e PNG"))
                                .size(16.)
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
                self.preferences_controls(ui, false);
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
    fn focus_region(&mut self, page_idx: usize, reg_idx: usize) {
        if let Some(reg) = self
            .pages
            .get(page_idx)
            .and_then(|p| p.regions.get(reg_idx))
        {
            let rect = reg.rect;
            let crop = self.pages[page_idx].crop;
            let local_b = rect.local(crop);
            self.selected_region = Some(reg_idx);
            self.highlighted_bbox = Some(rect);
            self.scroll_to_region_editor = true;
            self.original_view
                .focus_on(Vec2::new(rect.x + rect.w / 2., rect.y + rect.h / 2.));
            self.normalized_view.focus_on(Vec2::new(
                local_b.x + local_b.w / 2.,
                local_b.y + local_b.h / 2.,
            ));
            self.comparison_view.focus_on(Vec2::new(
                local_b.x + local_b.w / 2.,
                local_b.y + local_b.h / 2.,
            ));
        }
    }
    fn invalidate(&mut self) {
        self.rev += 1;
        self.preview_due = Some(Instant::now() + Duration::from_millis(120));
        self.dirty = true;
        self.bump_content();
    }
    fn bump_content(&mut self) {
        self.content_rev = self.content_rev.wrapping_add(1);
    }
    fn snapshot_settings_coalesced(&mut self, before: &Settings) {
        let key = u64::from(self.settings.denoise_strength != before.denoise_strength)
            | (u64::from(self.settings.dark_boost != before.dark_boost) << 1)
            | (u64::from(self.settings.detail != before.detail) << 2)
            | (u64::from(self.settings.unsharp_radius != before.unsharp_radius) << 3)
            | (u64::from(self.settings.onnx_seg_threshold != before.onnx_seg_threshold) << 4);
        if !self.undo_coalescing.should_snapshot(key) {
            self.dirty = true;
            self.bump_content();
        } else {
            self.push_snapshot(before.clone());
        }
    }
    fn blocked_pages_cached(&mut self) -> &[String] {
        let rev = self.content_rev;
        if self.cached_blocked.as_ref().is_none_or(|(r, _)| *r != rev) {
            let blocked = export::validate_for_export(&self.selected(), &self.settings);
            self.cached_blocked = Some((rev, blocked));
        }
        self.cached_blocked
            .as_ref()
            .map(|(_, v)| v.as_slice())
            .unwrap_or(&[])
    }
    fn has_selected_inventory_cached(&mut self) -> bool {
        let rev = self.content_rev;
        if self.cached_has_inventory.is_none_or(|(r, _)| r != rev) {
            let has = self
                .pages
                .iter()
                .filter(|p| p.selected)
                .any(|p| p.analyzed && !p.regions.is_empty());
            self.cached_has_inventory = Some((rev, has));
        }
        self.cached_has_inventory.map(|(_, v)| v).unwrap_or(false)
    }
    fn source_exists_cached(&mut self, path: &std::path::Path) -> bool {
        let now = Instant::now();
        if let Some((exists, at)) = self.source_exists_cache.get(path) {
            if now.duration_since(*at) < Duration::from_secs(2) {
                return *exists;
            }
        }
        if self.source_exists_cache.len() > 256 {
            self.source_exists_cache.clear();
        }
        let exists = path.exists();
        self.source_exists_cache
            .insert(path.to_path_buf(), (exists, now));
        exists
    }
    fn restore_default_filters(&mut self) {
        self.snapshot();
        self.settings.reset_post_filters();
        self.report = None;
        self.invalidate();
        self.set_notice(
            tr("Filtros de pós-processamento restaurados para o padrão."),
            NoticeKind::Info,
        );
    }
    /// Applies an OCR-confirmed manual numeric patch (value + optional unit) to a placeholder
    /// `Kind::Value` region.
    fn apply_manual_numeric_patch(
        &mut self,
        page_id: usize,
        region_idx: usize,
        text: String,
        number_box: BoxN,
        unit: Option<(String, BoxN)>,
    ) {
        let Some(page) = self.pages.get_mut(page_id) else {
            return;
        };
        let Some(region) = page.regions.get_mut(region_idx) else {
            return;
        };
        region.text = text;
        region.rect = number_box;
        region.number_bbox = Some(number_box);
        region.numeric_only = true;
        region.remove = true;
        region.manual = true;
        if let Some((unit_text, unit_rect)) = unit {
            page.regions.push(Region {
                manual: true,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: None,
                engines_agreed: false,
                text: unit_text,
                rect: unit_rect,
                kind: Kind::Unit,
            });
        }
        if self.focus == Some(page_id) {
            self.highlighted_bbox = Some(number_box);
            self.invalidate();
        } else {
            self.dirty = true;
            self.bump_content();
        }
    }
    /// Turns an existing OCR region that already parses as a number into a confirmed value.
    fn promote_existing_numeric_region(
        &mut self,
        page_idx: usize,
        reg_idx: usize,
        reg_rect: BoxN,
        parsed: crate::numeric::ParsedNumeric,
    ) -> bool {
        if parsed.has_unit_suffix {
            let (Some(pixels), Some(unit_str)) = (&self.pixels, parsed.unit_suffix.clone()) else {
                return false;
            };
            let count = |s: &str| s.chars().filter(|c| !c.is_whitespace()).count();
            let Some((nb, ub)) = crate::processing::split_number_unit_by_ink_projection(
                pixels,
                reg_rect,
                count(&parsed.numeric_text),
                count(&unit_str),
            ) else {
                return false;
            };
            let page = &mut self.pages[page_idx];
            let reg = &mut page.regions[reg_idx];
            reg.kind = Kind::Value;
            reg.text = parsed.numeric_text;
            reg.rect = nb;
            reg.number_bbox = Some(nb);
            reg.numeric_only = true;
            reg.remove = true;
            reg.manual = true;
            page.regions.push(Region {
                manual: true,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: None,
                engines_agreed: false,
                text: unit_str,
                rect: ub,
                kind: Kind::Unit,
            });
        } else {
            let reg = &mut self.pages[page_idx].regions[reg_idx];
            let rect = reg.rect;
            reg.kind = Kind::Value;
            reg.text = parsed.numeric_text;
            reg.number_bbox = Some(rect);
            reg.numeric_only = true;
            reg.remove = true;
            reg.manual = true;
        }
        self.selected_region = Some(reg_idx);
        self.scroll_to_region_editor = true;
        true
    }
    /// Adds an empty manual `Kind::Value` placeholder and asks the worker to recognise it.
    fn enqueue_manual_value_patch(&mut self, page_idx: usize, rect: BoxN) -> usize {
        self.pages[page_idx].regions.push(Region {
            manual: true,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: None,
            engines_agreed: false,
            text: String::new(),
            rect,
            kind: Kind::Value,
        });
        let idx = self.pages[page_idx].regions.len() - 1;
        self.busy = true;
        self.cancel.store(false, Ordering::Relaxed);
        self.progress = (0, 1, tr("Reconhecendo valor…"));
        let _ = self.tx.send(Task::RecognizeManualPatch {
            page_id: self.pages[page_idx].id,
            source: self.pages[page_idx].source.clone(),
            region_idx: idx,
            rect,
        });
        self.set_notice(
            tr("Reconhecendo o valor da área marcada…"),
            NoticeKind::Info,
        );
        idx
    }
    fn set_focus(&mut self, i: usize) {
        if i >= self.pages.len() {
            return;
        }
        if self.focus != Some(i) {
            self.undo_coalescing.reset();
            let dirty = self.dirty;
            self.focus = Some(i);
            self.original = None;
            self.comparison_original = None;
            self.cleaned = None;
            self.pixels = None;
            self.preview_qa = None;
            self.preview_filters.clear();
            self.selected_region = None;
            self.highlighted_bbox = None;
            self.crop_drag = None;
            self.drag = None;
            self.preview_error.clear();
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
            self.undo_coalescing.reset();
            let dirty = self.dirty;
            self.step = step;
            self.draw = None;
            self.drag = None;
            self.crop_drag = None;
            self.original_view.fit();
            self.normalized_view.fit();
            self.comparison_view.fit();
            self.cleaned = None;
            self.comparison_original = None;
            self.preview_qa = None;
            self.preview_filters.clear();
            self.selected_region = None;
            self.highlighted_bbox = None;
            self.pending_zoom = None;
            self.invalidate();
            self.dirty = dirty;
        }
    }
    fn dispatch(&mut self, task: Task) {
        self.cancel.store(false, Ordering::Relaxed);
        self.busy = true;
        self.progress = (0, 1, tr("Preparando…"));
        if self.tx.send(task).is_err() {
            self.busy = false;
            self.error(tr(
                "Não foi possível enviar a tarefa ao processamento. Tente novamente.",
            ));
        }
    }
    fn import(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() || self.busy {
            return;
        }
        let (chosen, is_doc, warn) = classify_import_paths(&paths);
        if chosen.is_empty() {
            self.set_notice(
                tr("Nenhum arquivo PDF, DOCX ou de imagem válido foi selecionado."),
                NoticeKind::Warning,
            );
            return;
        }
        self.snapshot();
        let current_has_doc = self
            .pages
            .iter()
            .any(|p| matches!(p.source, Source::Pdf { .. } | Source::Docx { .. }));
        let replace = is_doc || current_has_doc;
        if replace {
            self.pages.clear();
            self.session_path = None;
            self.reset_project_state();
        }
        if let Some(msg) = warn {
            self.set_notice(tr(msg), NoticeKind::Warning);
        }
        let start = if replace { 0 } else { self.pages.len() };
        self.dispatch(Task::Import(chosen, start));
    }
    fn dialog_import(&mut self) {
        if let Some(files) = rfd::FileDialog::new()
            .add_filter(
                tr("Imagens (múltipla seleção)"),
                &["png", "jpg", "jpeg", "bmp", "tif", "tiff"],
            )
            .add_filter(tr("Documento único (PDF ou DOCX)"), &["pdf", "docx"])
            .pick_files()
        {
            self.import(files);
        }
    }
    fn dialog_import_doc(&mut self) {
        if let Some(file) = rfd::FileDialog::new()
            .add_filter(tr("Documento PDF ou DOCX"), &["pdf", "docx"])
            .pick_file()
        {
            self.import(vec![file]);
        }
    }
    fn dialog_import_images(&mut self) {
        if let Some(files) = rfd::FileDialog::new()
            .add_filter(
                tr("Imagens (múltipla seleção)"),
                &["png", "jpg", "jpeg", "bmp", "tif", "tiff"],
            )
            .pick_files()
        {
            self.import(files);
        }
    }
    fn open_thumb_zoom(&mut self, i: usize) {
        if i >= self.pages.len() {
            return;
        }
        self.set_focus(i);
        self.thumb_zoom = Some(i);
        self.thumb_zoom_view.fit();
        if self.thumb_zoom_tex.as_ref().is_none_or(|(id, _)| *id != i)
            && self.thumb_zoom_loading != Some(i)
        {
            self.thumb_zoom_loading = Some(i);
            let _ = self
                .tx
                .send(Task::LoadZoom(i, self.pages[i].source.clone()));
        }
    }
    fn run_search(&mut self) {
        let q = self.search_query.trim().to_owned();
        if q.is_empty() || self.pages.is_empty() {
            self.search_matches.clear();
            self.search_last_query.clear();
            self.search_pos = 0;
            return;
        }
        self.search_busy = true;
        self.search_pos = 0;
        let _ = self
            .tx
            .send(Task::SearchText(self.pages.clone(), q, self.search_rev));
    }
    fn jump_to_match(&mut self, pos: usize) {
        if self.search_matches.is_empty() {
            return;
        }
        let idx = pos % self.search_matches.len();
        self.search_pos = idx;
        let page_id = self.search_matches[idx];
        if page_id >= self.pages.len() {
            return;
        }
        self.filter.clear();
        self.set_focus(page_id);
        self.scroll_to_page = Some(page_id);
    }
    pub(super) fn set_notice(&mut self, msg: String, kind: NoticeKind) {
        self.notice = msg;
        self.notice_kind = kind;
    }
    pub(super) fn error(&mut self, s: String) {
        self.set_notice(s.clone(), NoticeKind::Warning);
        if self.errors.contains(&s) {
            return;
        }
        self.errors.push(s);
        if self.errors.len() > 200 {
            self.errors.remove(0);
        }
    }
    /// The worker thread died (panic) or its channel closed: unblock the UI and restart it so
    /// the window never stays stuck in `busy` and can still be closed normally.
    fn recover_worker(&mut self, ctx: &egui::Context) {
        self.busy = false;
        self.search_busy = false;
        self.preview_inflight = false;
        self.thumb_zoom_loading = None;
        self.cancel.store(false, Ordering::Relaxed);
        let (tx, rx) = worker::start(ctx.clone(), self.cancel.clone());
        self.tx = tx;
        self.rx = rx;
        self.error(tr(
            "O processamento em segundo plano foi interrompido e reiniciado.",
        ));
        self.invalidate();
    }
    fn receive(&mut self, ctx: &egui::Context) {
        loop {
            let msg = match self.rx.try_recv() {
                Ok(msg) => msg,
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.recover_worker(ctx);
                    break;
                }
            };
            match msg {
                Message::Imported(mut pages, errors) => {
                    let old = self.pages.len();
                    for p in &mut pages {
                        p.selected = false;
                    }
                    self.pages.append(&mut pages);
                    for (idx, p) in self.pages.iter_mut().enumerate() {
                        p.id = idx;
                    }
                    self.range = range_text(&self.pages);
                    self.range_error.clear();
                    self.busy = false;
                    self.visible_thumbs.clear();
                    self.bump_content();
                    if self.focus.is_none() && !self.pages.is_empty() {
                        self.set_focus(old.min(self.pages.len() - 1));
                    }
                    self.set_notice(
                        tr(format!(
                            "{} itens disponíveis. Nenhuma tela selecionada — marque as telas desejadas.",
                            self.pages.len()
                        )),
                        NoticeKind::Info,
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
                Message::ZoomLoaded(id, source, result) => {
                    if self.thumb_zoom_loading == Some(id) {
                        self.thumb_zoom_loading = None;
                    }
                    if self.pages.get(id).is_some_and(|p| p.source == source) {
                        match result {
                            Ok(img) => {
                                self.thumb_zoom_tex =
                                    Some((id, texture(ctx, &format!("thumb-zoom-{id}"), &img)));
                            }
                            Err(e) => {
                                if self.thumb_zoom == Some(id) {
                                    self.thumb_zoom = None;
                                }
                                let msg = tr("Não foi possível ampliar a tela: {}").replacen(
                                    "{}",
                                    &e.to_string(),
                                    1,
                                );
                                self.error(msg);
                            }
                        }
                    }
                }
                Message::SearchResults(query, matches, rev) => {
                    if rev != self.search_rev {
                        continue;
                    }
                    let matches: Vec<usize> = matches
                        .into_iter()
                        .filter(|idx| *idx < self.pages.len())
                        .collect();
                    self.search_busy = false;
                    self.search_last_query = query;
                    self.search_matches = matches;
                    self.search_pos = 0;
                    if self.search_matches.is_empty() {
                        self.set_notice(
                            tr("Nenhum resultado encontrado para a busca no documento."),
                            NoticeKind::Warning,
                        );
                    } else {
                        let total = self.search_matches.len();
                        self.jump_to_match(0);
                        self.set_notice(
                            tr(format!("{total} página(s) encontrada(s) na busca.")),
                            NoticeKind::Success,
                        );
                    }
                }
                Message::Preview(rev, result) => {
                    self.preview_inflight = false;
                    if rev != self.rev {
                        continue;
                    }
                    match result {
                        Ok(crate::worker::PreviewImages {
                            analyzed_page,
                            original: a,
                            source_version,
                            normalized: b,
                            comparison_original,
                            warning,
                            qa_gate,
                            filters_applied,
                        }) => {
                            // OCR and its pixels belong to this exact revision. Apply both together;
                            // an independent Updated message would invalidate and discard the image.
                            if let Some(page) = analyzed_page {
                                if let Some(current) =
                                    self.focus.and_then(|i| self.pages.get_mut(i))
                                {
                                    if current.id == page.id && current.source == page.source {
                                        *current = *page;
                                        self.bump_content();
                                    }
                                }
                            }
                            self.comparison_original = comparison_original
                                .map(|image| texture(ctx, "comparison-before", &image));
                            if self.original.is_none()
                                || self.pixels.is_none()
                                || self.preview_source_version != source_version
                            {
                                self.pixels = Some(a.to_rgb8());
                                self.original = Some(texture(ctx, "preview-before", a.as_ref()));
                                self.preview_source_version = source_version;
                            }
                            self.cleaned =
                                b.as_ref().map(|image| texture(ctx, "preview-after", image));
                            self.preview_error = warning;
                            self.preview_qa = qa_gate;
                            self.preview_filters = filters_applied;
                        }
                        Err(e) => {
                            self.preview_error = e;
                            self.original = None;
                            self.comparison_original = None;
                            self.cleaned = None;
                            self.pixels = None;
                            self.preview_qa = None;
                            self.preview_filters.clear();
                        }
                    }
                }
                Message::ManualPatchRecognized {
                    page_id,
                    source,
                    region_idx,
                    rect,
                    source_version,
                    result,
                } => {
                    let result = match result {
                        Ok(result) => result,
                        Err(error) => {
                            self.busy = false;
                            self.error(error);
                            continue;
                        }
                    };
                    self.busy = false;
                    let valid = self
                        .pages
                        .get(page_id)
                        .filter(|p| p.source == source)
                        .and_then(|p| p.regions.get(region_idx))
                        .is_some_and(|r| {
                            r.kind == Kind::Value
                                && r.rect == rect
                                && r.text.trim().is_empty()
                                && source_version.is_some_and(|v| source.version().ok() == Some(v))
                        });
                    if !valid {
                        continue;
                    }
                    if let Some((text, number_box, unit)) = result {
                        self.apply_manual_numeric_patch(
                            page_id, region_idx, text, number_box, unit,
                        );
                        self.selected_region = Some(region_idx);
                        self.set_notice(
                            tr("Área confirmada por OCR local e marcada para remoção."),
                            NoticeKind::Success,
                        );
                    } else {
                        self.set_notice(tr("Nenhum número reconhecido nessa caixa. Digite o valor manualmente."), NoticeKind::Warning);
                    }
                }
                Message::Updated(page) => {
                    let id = page.id;
                    if let Some(p) = self.pages.get_mut(id) {
                        if p.source == page.source {
                            *p = *page;
                            self.bump_content();
                            if self.focus == Some(id) {
                                self.selected_region = None;
                                self.highlighted_bbox = None;
                            }
                        }
                    }
                    if self.focus == Some(id) {
                        self.invalidate();
                    }
                }
                Message::Progress(i, n, s) => self.progress = (i, n, s),
                Message::Finished => {
                    self.busy = false;
                    if self.cancel.load(Ordering::Relaxed) {
                        self.set_notice(
                            tr("Processamento cancelado. Resultados parciais foram mantidos."),
                            NoticeKind::Warning,
                        );
                    } else {
                        self.set_notice(
                            tr("Processamento concluído. Confira os resultados e eventuais avisos."),
                            NoticeKind::Success,
                        );
                    }
                }
                Message::InventoryExported(result) => {
                    self.busy = false;
                    match result {
                        Ok(path) => self.set_notice(
                            tr(format!("Inventário salvo em {}", path.display())),
                            NoticeKind::Success,
                        ),
                        Err(error) => self.error(error),
                    }
                }
                Message::InventoryImported(result) => {
                    self.busy = false;
                    match result {
                        Ok(pages) => {
                            for page in pages {
                                if let Some(current) = self.pages.get_mut(page.id) {
                                    if current.source == page.source {
                                        *current = page;
                                    }
                                }
                            }
                            self.bump_content();
                            self.invalidate();
                            self.dirty = true;
                            self.report = None;
                            self.set_notice(
                                tr("Inventário importado. Confira as regiões na comparação."),
                                NoticeKind::Success,
                            );
                        }
                        Err(error) => self.error(error),
                    }
                }
                Message::Exported(result) => {
                    self.busy = false;
                    match result {
                        Ok(report) => {
                            let kind = if report.failed > 0 {
                                NoticeKind::Warning
                            } else {
                                NoticeKind::Success
                            };
                            self.set_notice(
                                tr(format!(
                                    "ZIP gerado: {} de {} telas; {} falhas.",
                                    report.exported, report.requested, report.failed
                                )),
                                kind,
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
                            Box::new(p.clone()),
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
        let visible: Vec<usize> = visible
            .into_iter()
            .filter(|i| *i < self.pages.len())
            .collect();
        let prefetch: Vec<usize> = prefetch
            .into_iter()
            .filter(|i| *i < self.pages.len())
            .collect();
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
        let p = palette();
        egui::TopBottomPanel::top("brand")
            .frame(
                egui::Frame::new()
                    .fill(p.header_top)
                    .inner_margin(egui::Margin::symmetric(22, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Image::new(&self.app_icon).fit_to_exact_size(Vec2::splat(36.)));
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(crate::branding::APP_NAME)
                                .size(17.)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        ui.label(
                            RichText::new(tr("Do documento ao display industrial"))
                                .size(11.5)
                                .color(Color32::from_rgb(165, 205, 212)),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("RUST  /  v{}", env!("CARGO_PKG_VERSION")))
                                .size(12.)
                                .color(Color32::from_rgb(165, 195, 210)),
                        );
                        ui.label(
                            RichText::new("●  100% LOCAL")
                                .color(Color32::from_rgb(90, 232, 185))
                                .strong()
                                .size(12.),
                        );
                    });
                });
                let rect = ui.max_rect();
                let stripe_y = rect.bottom() + 8.0;
                let w = rect.width().max(1.0);
                ui.painter().line_segment(
                    [
                        Pos2::new(rect.left(), stripe_y),
                        Pos2::new(rect.left() + w * 0.45, stripe_y),
                    ],
                    Stroke::new(2.5_f32, TEAL),
                );
                ui.painter().line_segment(
                    [
                        Pos2::new(rect.left() + w * 0.45, stripe_y),
                        Pos2::new(rect.left() + w * 0.78, stripe_y),
                    ],
                    Stroke::new(2.5_f32, p.accent_alt),
                );
                ui.painter().line_segment(
                    [
                        Pos2::new(rect.left() + w * 0.78, stripe_y),
                        Pos2::new(rect.right(), stripe_y),
                    ],
                    Stroke::new(2.5_f32, p.emerald),
                );
            });
        egui::TopBottomPanel::top("steps")
            .frame(
                egui::Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .inner_margin(egui::Margin::symmetric(14, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.set_min_height(36.);
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.spacing_mut().interact_size.y = 34.;
                    let count = self.count();
                    let step_colors = [TEAL, p.accent_alt, p.violet, p.emerald];
                    let step_tips = [
                        "Etapa 1: abrir PDF, DOCX ou imagens e marcar páginas",
                        "Etapa 2: recortar somente a área do display e listar números",
                        "Etapa 3: revisar remoção de valores, unidades, fonte e fundo",
                        "Etapa 4: escolher resolução e exportar pacote JPG/PNG",
                    ];
                    for (i, label) in STEPS.iter().enumerate() {
                        let label = tr(label);
                        let active = self.step == i;
                        let enabled = !self.busy && (i == 0 || count > 0);
                        let resp = ui
                            .add_enabled_ui(enabled, |ui| {
                                ui_kit::anim_toggle_pill(
                                    ui,
                                    &format!("nav-step-{i}"),
                                    active,
                                    format!("{}  {label}", i + 1),
                                    step_colors[i],
                                    34.0,
                                    step_tips[i],
                                )
                            })
                            .inner
                            .on_disabled_hover_text(tr("Selecione pelo menos uma tela na etapa 1"));
                        if resp.clicked() {
                            self.go(i);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().interact_size.y = 34.;
                        if ui_kit::anim_toggle_pill(
                            ui,
                            "top-about",
                            self.show_about,
                            tr("Sobre"),
                            p.accent_alt,
                            34.0,
                            "Informações do aplicativo, versão e bibliotecas",
                        )
                        .clicked()
                        {
                            self.show_about = true;
                        }
                        if ui_kit::anim_toggle_pill(
                            ui,
                            "top-help",
                            self.show_help,
                            tr("Ajuda"),
                            p.emerald,
                            34.0,
                            "Guia passo a passo com exemplos e atalhos (F1)",
                        )
                        .clicked()
                        {
                            self.show_help = true;
                        }
                        self.preferences_controls(ui, true);
                    });
                });
            });
    }
    fn footer(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("footer")
            .frame(
                egui::Frame::new()
                    .fill(palette().panel)
                    .stroke(Stroke::new(1.0_f32, palette().border))
                    .inner_margin(egui::Margin::symmetric(22, 10)),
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
                            crate::metrics::memory() as f64 / 1048576.
                        ))
                        .small()
                        .color(palette().muted),
                    );
                    let actions_width = match self.step {
                        3 => 380.0_f32,
                        2 => 395.0_f32,
                        _ => 260.0_f32,
                    };
                    let notice_color = match self.notice_kind {
                        NoticeKind::Info => palette().muted,
                        NoticeKind::Success => palette().accent,
                        NoticeKind::Warning => palette().warning,
                    };
                    ui.add_sized(
                        [(ui.available_width() - actions_width).max(40.), 20.],
                        egui::Label::new(
                            RichText::new(tr(if self.preview_inflight {
                                if self.step == 2 && self.focus.is_some_and(|i| !self.pages[i].analyzed) {
                                    "Reconhecendo valores e tags para aplicar a remoção…"
                                } else {
                                    "Atualizando prévia em alta definição…"
                                }
                            } else { &self.notice })).small().color(notice_color),
                        )
                        .truncate(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let export_blocked =
                            self.step == 3 && !self.blocked_pages_cached().is_empty();
                        if self.step == 3
                            && ui
                                .add_enabled(
                                    !self.busy && self.count() > 0 && !export_blocked,
                                    egui::Button::new(
                                        RichText::new(tr(format!(
                                            "Exportar {} telas",
                                            self.count()
                                        )))
                                        .color(Color32::WHITE),
                                    )
                                    .fill(TEAL),
                                )
                                .on_disabled_hover_text(tr(if self.busy {
                                    "Aguarde o término do processamento em andamento."
                                } else if self.count() == 0 {
                                    "Selecione pelo menos uma tela na etapa 1"
                                } else {
                                    "Conclua a revisão das regiões pendentes antes de exportar."
                                }))
                                .clicked()
                        {
                            self.choose_export();
                        }
                        if self.step < 3
                            && ui
                                .add_enabled(
                                    !self.busy && self.count() > 0,
                                    egui::Button::new(
                                        RichText::new(tr("Avançar  →")).color(Color32::WHITE),
                                    )
                                    .fill(TEAL),
                                )
                                .on_disabled_hover_text(tr(if self.busy {
                                    "Aguarde o término do processamento em andamento."
                                } else {
                                    "Selecione pelo menos uma tela na etapa 1"
                                }))
                                .clicked()
                        {
                            self.go(self.step + 1);
                        }
                        if self.step > 0
                            && ui
                                .add_enabled(!self.busy, egui::Button::new(tr("←  Voltar")))
                                .clicked()
                        {
                            let target = if self.count() == 0 { 0 } else { self.step - 1 };
                            self.go(target);
                        }
                        if self.step == 2
                            && ui
                                .add_enabled(!self.busy, egui::Button::new(tr("Restaurar Padrão")))
                                .on_hover_text(tr(
                                    "Restaura os filtros de pós-processamento para o padrão recomendado",
                                ))
                                .clicked()
                        {
                            self.restore_default_filters();
                        }
                        if !self.errors.is_empty()
                            && ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(tr(format!(
                                            "⚠  {} avisos",
                                            self.errors.len()
                                        )))
                                        .color(palette().warning),
                                    )
                                    .stroke(Stroke::new(1.0_f32, palette().warning)),
                                )
                                .clicked()
                        {
                            self.show_errors = true;
                        }
                    });
                });
            });
    }
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let p = palette();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled_ui(!self.busy, |ui| {
                    ui_kit::anim_button(
                        ui,
                        "tb-add-doc",
                        tr("+  Abrir PDF / DOCX"),
                        p.accent_alt,
                        Color32::WHITE,
                        Vec2::new(0., 34.),
                        "Selecionar um único arquivo PDF ou DOCX (substitui a lista atual)",
                    )
                })
                .inner
                .clicked()
            {
                self.dialog_import_doc();
            }
            if ui
                .add_enabled_ui(!self.busy, |ui| {
                    ui_kit::anim_button(
                        ui,
                        "tb-add-imgs",
                        tr("+  Adicionar imagens"),
                        TEAL,
                        Color32::WHITE,
                        Vec2::new(0., 34.),
                        "Selecionar múltiplos arquivos de imagem (PNG, JPG, BMP, TIFF)",
                    )
                })
                .inner
                .clicked()
            {
                self.dialog_import_images();
            }
            if ui
                .add_enabled(
                    !self.busy,
                    egui::Button::new(tr("Abrir sessão")).min_size(Vec2::new(0., 34.)),
                )
                .on_hover_text(tr("Carregar um projeto salvo (.pivision)"))
                .clicked()
            {
                self.open();
            }
            let save_label = if self.dirty {
                format!("{} ●", tr("Salvar sessão"))
            } else {
                tr("Salvar sessão")
            };
            if ui
                .add_enabled(
                    !self.busy && !self.pages.is_empty(),
                    egui::Button::new(save_label).min_size(Vec2::new(0., 34.)),
                )
                .on_hover_text(tr("Salvar seleção, recortes e revisão atuais (Ctrl+S)"))
                .clicked()
            {
                self.save();
            }
            let undo_label = if self.history.is_empty() {
                tr("Desfazer")
            } else {
                tr(format!("Desfazer ({})", self.history.len()))
            };
            if ui
                .add_enabled(
                    !self.busy && !self.history.is_empty(),
                    egui::Button::new(undo_label).min_size(Vec2::new(0., 34.)),
                )
                .on_hover_text(tr("Desfazer última ação (Ctrl+Z)"))
                .clicked()
            {
                self.undo();
            }
            if !self.pages.is_empty()
                && ui
                    .add_enabled(
                        !self.busy,
                        egui::Button::new(
                            RichText::new(tr("Limpar lista")).color(palette().danger),
                        )
                        .min_size(Vec2::new(0., 34.)),
                    )
                    .on_hover_text(tr("Remover todos os itens da fila atual"))
                    .clicked()
            {
                self.snapshot();
                self.pages.clear();
                self.session_path = None;
                self.reset_project_state();
                self.set_notice(
                    tr("Adicione documentos ou arraste os arquivos para esta janela."),
                    NoticeKind::Info,
                );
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
            ui.add_space(48.);
            egui::Frame::new()
                .fill(palette().panel)
                .stroke(Stroke::new(1.5_f32, palette().border))
                .corner_radius(14.)
                .inner_margin(40.)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width() - 80.);
                    ui.vertical_centered(|ui| {
                        ui.horizontal(|ui| {
                            let badges = ["PDF", "DOCX", "PNG", "JPG", "TIFF"];
                            let badge_colors = [
                                palette().accent_alt,
                                palette().violet,
                                TEAL,
                                palette().emerald,
                                palette().amber,
                            ];
                            let total_w = badges.len() as f32 * 64.;
                            ui.add_space(((ui.available_width() - total_w) * 0.5).max(0.));
                            for (fmt, bcol) in badges.iter().zip(badge_colors.iter()) {
                                egui::Frame::new()
                                    .fill(palette().subtle)
                                    .stroke(Stroke::new(1.0_f32, *bcol))
                                    .corner_radius(6.)
                                    .inner_margin(egui::Margin::symmetric(10, 4))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(*fmt)
                                                .strong()
                                                .size(13.)
                                                .color(*bcol),
                                        );
                                    });
                            }
                        });
                        ui.add_space(16.);
                        ui.label(
                            RichText::new(tr("Arraste seus arquivos para começar"))
                                .size(18.)
                                .strong(),
                        );
                        ui.add_space(4.);
                        ui.label(
                            RichText::new(tr(
                                "Carregue vários arquivos de imagem de uma só vez ou um único arquivo PDF/DOCX. Tudo roda 100% local.",
                            ))
                            .small()
                            .color(palette().muted),
                        );
                        ui.add_space(20.);
                        ui.horizontal(|ui| {
                            if self.busy {
                                ui.disable();
                            }
                            let cta_w = 530.0_f32;
                            ui.add_space(((ui.available_width() - cta_w) * 0.5).max(0.));
                            if ui_kit::anim_button(
                                ui,
                                "empty-doc",
                                tr("Abrir PDF / DOCX…"),
                                palette().accent_alt,
                                Color32::WHITE,
                                Vec2::new(170., 38.),
                                "Selecionar um arquivo PDF ou Word (.docx)",
                            )
                            .clicked()
                            {
                                self.dialog_import_doc();
                            }
                            if ui_kit::anim_button(
                                ui,
                                "empty-imgs",
                                tr("Selecionar imagens…"),
                                TEAL,
                                Color32::WHITE,
                                Vec2::new(170., 38.),
                                "Selecionar múltiplos arquivos PNG, JPG, BMP ou TIFF",
                            )
                            .clicked()
                            {
                                self.dialog_import_images();
                            }
                            if ui
                                .add(
                                    egui::Button::new(tr("Abrir demonstração"))
                                        .min_size(Vec2::new(165., 38.)),
                                )
                                .on_hover_text(tr("Carregar tela industrial de exemplo embutida"))
                                .clicked()
                            {
                                let path = std::env::temp_dir()
                                    .join(format!("PI_Vision_Demo_{}.jpg", std::process::id()));
                                match std::fs::write(
                                    &path,
                                    include_bytes!("../assets/Demo_Separacao.jpg"),
                                ) {
                                    Ok(()) => {
                                        if !self.demo_temp_paths.contains(&path) {
                                            self.demo_temp_paths.push(path.clone());
                                        }
                                        self.import(vec![path]);
                                    }
                                    Err(e) => self.error(e.to_string()),
                                }
                            }
                        });
                    });
                });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Intervalo:"));
            ui_kit::help_tip(
                ui,
                "Selecione páginas individuais ou intervalos separados por vírgula (ex.: 1, 3-5).",
            );
            let r = ui.add_enabled(
                !self.busy,
                egui::TextEdit::singleline(&mut self.range)
                    .hint_text("1, 3-5")
                    .desired_width(210.),
            );
            if r.changed() {
                match parse_range(&self.range, self.pages.len()) {
                    Ok(ids) => {
                        self.snapshot_coalesced();
                        for (i, p) in self.pages.iter_mut().enumerate() {
                            p.selected = ids.contains(&i);
                        }
                        self.range_error.clear();
                        self.dirty = true;
                        self.bump_content();
                    }
                    Err(e) => self.range_error = e.to_string(),
                }
            }
            if ui
                .add_enabled_ui(!self.busy, |ui| {
                    ui_kit::anim_button(
                        ui,
                        "sel-all-pages",
                        tr("Todas"),
                        palette().inactive,
                        palette().text,
                        Vec2::ZERO,
                        "Marcar todas as páginas/telas carregadas",
                    )
                })
                .inner
                .clicked()
            {
                self.snapshot();
                for p in &mut self.pages {
                    p.selected = true;
                }
                self.range = range_text(&self.pages);
                self.range_error.clear();
                self.dirty = true;
                self.bump_content();
            }
            if ui
                .add_enabled_ui(!self.busy, |ui| {
                    ui_kit::anim_toggle_pill(
                        ui,
                        "sel-none-pages",
                        self.count() == 0,
                        tr("Nenhuma"),
                        palette().accent_alt,
                        30.0,
                        "Desmarcar todas as páginas/telas",
                    )
                })
                .inner
                .clicked()
            {
                self.snapshot();
                for p in &mut self.pages {
                    p.selected = false;
                }
                self.range.clear();
                self.range_error.clear();
                self.dirty = true;
                self.bump_content();
            }
            if self.count() == 0 {
                ui.label(
                    RichText::new(tr(
                        "Seleção inicial: nenhuma página marcada — informe o intervalo ou clique nos cartões.",
                    ))
                    .small()
                    .color(palette().accent),
                );
            }
        });
        if !self.range_error.is_empty() {
            ui.colored_label(palette().warning, tr(&self.range_error));
        }
        ui.label(RichText::new(tr("Números do intervalo = posição global na fila. DOCX usa figuras, na ordem do documento.")).small().color(palette().muted));

        ui.horizontal_wrapped(|ui| {
            let p = palette();
            ui.label(tr("Buscar no documento:"));
            ui_kit::help_tip(
                ui,
                "Pesquisa texto dentro do PDF ou ao redor das figuras do DOCX e leva direto à miniatura da página.",
            );
            let search_resp = ui.add_enabled(
                !self.busy && !self.search_busy,
                egui::TextEdit::singleline(&mut self.search_query)
                    .hint_text(tr("Buscar texto no PDF ou DOCX…"))
                    .desired_width(240.),
            );
            let enter_pressed =
                search_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui
                .add_enabled_ui(
                    !self.busy && !self.search_busy && !self.search_query.trim().is_empty(),
                    |ui| {
                        ui_kit::anim_button(
                            ui,
                            "search-go",
                            tr("Buscar"),
                            p.accent_alt,
                            Color32::WHITE,
                            Vec2::ZERO,
                            "Pesquisar texto nas páginas do PDF/DOCX e ir para a correspondência",
                        )
                    },
                )
                .inner
                .clicked()
                || enter_pressed
            {
                self.run_search();
            }
            if ui
                .add_enabled(!self.search_matches.is_empty(), egui::Button::new(tr("← Anterior")))
                .on_hover_text(tr("Ir para a página correspondente anterior"))
                .clicked()
            {
                let len = self.search_matches.len();
                let prev = if self.search_pos == 0 {
                    len - 1
                } else {
                    self.search_pos - 1
                };
                self.jump_to_match(prev);
            }
            if ui
                .add_enabled(!self.search_matches.is_empty(), egui::Button::new(tr("Próximo →")))
                .on_hover_text(tr("Ir para a próxima página correspondente"))
                .clicked()
            {
                let next = self.search_pos + 1;
                self.jump_to_match(next);
            }
            if self.search_busy {
                ui.spinner();
                ui.label(RichText::new(tr("Buscando…")).small().color(p.muted));
            } else if !self.search_matches.is_empty() {
                ui.label(
                    RichText::new(tr(format!(
                        "{} de {} página(s)",
                        self.search_pos + 1,
                        self.search_matches.len()
                    )))
                    .small()
                    .strong()
                    .color(p.amber),
                );
            } else if !self.search_last_query.is_empty() {
                ui.label(
                    RichText::new(tr("Sem resultados"))
                        .small()
                        .color(p.warning),
                );
            }
            if (!self.search_query.is_empty() || !self.search_last_query.is_empty())
                && ui
                    .small_button("×")
                    .on_hover_text(tr("Limpar busca"))
                    .clicked()
            {
                self.search_query.clear();
                self.search_last_query.clear();
                self.search_matches.clear();
                self.search_pos = 0;
                self.search_busy = false;
                self.search_rev = self.search_rev.wrapping_add(1);
            }
        });

        let filter_lc = self.filter.to_lowercase();
        let ids: Vec<_> = self
            .pages
            .iter()
            .enumerate()
            .filter(|(_, p)| p.label.to_lowercase().contains(&filter_lc))
            .map(|(i, _)| i)
            .collect();
        ui.horizontal(|ui| {
            let filter_w =
                (ui.available_width() - if self.filter.is_empty() { 0. } else { 170. }).max(120.);
            ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .hint_text(tr("Filtrar pelo nome do arquivo ou página…"))
                    .desired_width(filter_w),
            )
            .on_hover_text(tr(
                "Filtra miniaturas pelo nome do arquivo ou número de página",
            ));
            if !self.filter.is_empty() {
                if ui
                    .small_button("×")
                    .on_hover_text(tr("Limpar filtro"))
                    .clicked()
                {
                    self.filter.clear();
                }
                ui.label(
                    RichText::new(tr(format!(
                        "Exibindo {} de {}",
                        ids.len(),
                        self.pages.len()
                    )))
                    .small()
                    .color(palette().muted),
                );
            }
        });
        let cols = ((ui.available_width() / 240.).floor() as usize).clamp(1, 5);
        let rows = ids.len().div_ceil(cols);
        let mut scroll_area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        if let Some(target_id) = self.scroll_to_page.take() {
            if let Some(pos) = ids.iter().position(|&id| id == target_id) {
                let row_idx = pos / cols;
                scroll_area = scroll_area.vertical_scroll_offset((row_idx as f32 * 208.0).max(0.0));
            }
        }
        scroll_area.show_rows(ui, 208., rows, |ui, rows| {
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
                            let is_selected = self.pages[i].selected;
                            let is_match = self.search_matches.contains(&i);
                            egui::Frame::new()
                                .fill(palette().panel)
                                .stroke(Stroke::new(
                                    if focused || is_match {
                                        2.5_f32
                                    } else if is_selected {
                                        1.5_f32
                                    } else {
                                        1.0_f32
                                    },
                                    if focused {
                                        TEAL
                                    } else if is_match {
                                        palette().amber
                                    } else if is_selected {
                                        palette().accent
                                    } else {
                                        palette().border
                                    },
                                ))
                                .corner_radius(10.)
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
                                        ui.painter().rect_filled(r, 6., palette().canvas);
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
                                        if is_match {
                                            let tag_rect = Rect::from_min_size(
                                                Pos2::new(r.left() + 6., r.top() + 6.),
                                                Vec2::new(78., 20.),
                                            );
                                            ui.painter().rect_filled(
                                                tag_rect,
                                                5.,
                                                palette().amber,
                                            );
                                            ui.painter().text(
                                                tag_rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                tr("Encontrado"),
                                                egui::FontId::proportional(11.),
                                                Color32::WHITE,
                                            );
                                        }
                                        if response.hovered() {
                                            let zoom_pill = Rect::from_min_size(
                                                Pos2::new(r.right() - 70., r.bottom() - 26.),
                                                Vec2::new(64., 20.),
                                            );
                                            ui.painter().rect_filled(
                                                zoom_pill,
                                                5.,
                                                Color32::from_black_alpha(175),
                                            );
                                            ui.painter().text(
                                                zoom_pill.center(),
                                                egui::Align2::CENTER_CENTER,
                                                tr("Ampliar"),
                                                egui::FontId::proportional(11.),
                                                Color32::WHITE,
                                            );
                                        }
                                        if is_selected {
                                            let badge_center =
                                                Pos2::new(r.right() - 14., r.top() + 14.);
                                            ui.painter().circle_filled(badge_center, 10., TEAL);
                                            let check_stroke = Stroke::new(2.0_f32, Color32::WHITE);
                                            ui.painter().line_segment(
                                                [
                                                    badge_center + Vec2::new(-4.5, 0.2),
                                                    badge_center + Vec2::new(-1.2, 3.5),
                                                ],
                                                check_stroke,
                                            );
                                            ui.painter().line_segment(
                                                [
                                                    badge_center + Vec2::new(-1.2, 3.5),
                                                    badge_center + Vec2::new(4.8, -3.5),
                                                ],
                                                check_stroke,
                                            );
                                        }
                                        if response.double_clicked() && !self.busy {
                                            self.pending_zoom = None;
                                            self.thumb_zoom = None;
                                            if !self.pages[i].selected {
                                                self.snapshot();
                                                self.pages[i].selected = true;
                                                self.range = range_text(&self.pages);
                                                self.dirty = true;
                                                self.bump_content();
                                            }
                                            self.set_focus(i);
                                            self.go(1);
                                        } else if response.clicked() {
                                            // Delay the enlarge-modal slightly so a double-click
                                            // (open in crop step) is not swallowed by the modal.
                                            let wait = Duration::from_millis(340);
                                            self.pending_zoom = Some((i, Instant::now() + wait));
                                            response.ctx.request_repaint_after(wait);
                                        }
                                        let label_tip = format!(
                                            "{}\n{}",
                                            self.pages[i].label,
                                            tr("Clique para ampliar em tela cheia · Duplo clique para abrir no enquadramento")
                                        );
                                        response.on_hover_text(label_tip);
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
                                            self.snapshot();
                                            self.pages[i].selected = selected;
                                            self.range = range_text(&self.pages);
                                            self.dirty = true;
                                            self.bump_content();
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
    fn thumb_zoom_modal(&mut self, ctx: &egui::Context) {
        let Some(id) = self.thumb_zoom else {
            return;
        };
        if id >= self.pages.len() || self.show_about || self.show_help || self.confirm_close {
            return;
        }
        let tex_opt = self
            .thumb_zoom_tex
            .as_ref()
            .filter(|(tid, _)| *tid == id)
            .map(|(_, t)| t.clone())
            .or_else(|| self.thumbs.get(&id).and_then(|t| t.clone()));
        let mut close = false;
        let mut nav_target = None;
        let mut jump_to_crop = false;
        egui::Modal::new(egui::Id::new("thumb-zoom-modal"))
            .frame(
                egui::Frame::new()
                    .fill(palette().panel)
                    .corner_radius(14.)
                    .stroke(Stroke::new(1.5_f32, palette().accent))
                    .inner_margin(18.),
            )
            .show(ctx, |ui| {
                let bounds = ctx.content_rect().size() - Vec2::splat(64.);
                ui.set_width(bounds.x.max(420.));
                ui.set_height(bounds.y.max(320.));
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Item {:03} · {}", id + 1, self.pages[id].label))
                            .strong()
                            .size(16.)
                            .color(palette().accent),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui_kit::anim_button(
                            ui,
                            "tz-close",
                            tr("Fechar"),
                            palette().inactive,
                            palette().text,
                            Vec2::new(88., 30.),
                            "Fechar visualização ampliada (Esc)",
                        )
                        .clicked()
                        {
                            close = true;
                        }
                        if ui_kit::anim_button(
                            ui,
                            "tz-crop",
                            tr("Abrir no enquadramento →"),
                            TEAL,
                            Color32::WHITE,
                            Vec2::new(0., 30.),
                            "Selecionar esta página e ir para a Etapa 2",
                        )
                        .clicked()
                        {
                            jump_to_crop = true;
                        }
                        let mut sel = self.pages[id].selected;
                        if ui
                            .add_enabled(
                                !self.busy,
                                egui::Checkbox::new(&mut sel, tr("Selecionar esta tela")),
                            )
                            .on_hover_text(tr(
                                "Inclui ou remove esta página no lote de processamento",
                            ))
                            .changed()
                        {
                            self.snapshot();
                            self.pages[id].selected = sel;
                            self.range = range_text(&self.pages);
                            self.dirty = true;
                            self.bump_content();
                        }
                        if ui
                            .add_enabled(
                                id + 1 < self.pages.len(),
                                egui::Button::new(tr("Próxima →")),
                            )
                            .on_hover_text(tr("Visualizar próxima página"))
                            .clicked()
                        {
                            nav_target = Some(id + 1);
                        }
                        if ui
                            .add_enabled(id > 0, egui::Button::new(tr("← Anterior")))
                            .on_hover_text(tr("Visualizar página anterior"))
                            .clicked()
                        {
                            nav_target = Some(id - 1);
                        }
                    });
                });
                ui.separator();
                if let Some(tex) = tex_opt {
                    crate::viewer::show(
                        ui,
                        "thumb-zoom-view",
                        &tr("VISUALIZAÇÃO AMPLIADA"),
                        &tex,
                        &mut self.thumb_zoom_view,
                        false,
                        false,
                    );
                } else {
                    ui.centered_and_justified(|ui| {
                        ui.spinner();
                        ui.label(tr("Carregando imagem em alta resolução…"));
                    });
                }
            });
        if close {
            self.thumb_zoom = None;
        } else if jump_to_crop && !self.busy {
            self.thumb_zoom = None;
            if !self.pages[id].selected {
                self.snapshot();
                self.pages[id].selected = true;
                self.range = range_text(&self.pages);
                self.dirty = true;
                self.bump_content();
            }
            self.set_focus(id);
            self.go(1);
        } else if let Some(next_id) = nav_target {
            self.open_thumb_zoom(next_id);
        }
    }
    pub(super) fn section_card(
        ui: &mut egui::Ui,
        title: &str,
        add_contents: impl FnOnce(&mut egui::Ui),
    ) {
        egui::Frame::new()
            .fill(palette().subtle)
            .stroke(Stroke::new(1.0_f32, palette().border))
            .corner_radius(8.)
            .inner_margin(10.)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if !title.is_empty() {
                    ui.label(
                        RichText::new(tr(title))
                            .small()
                            .strong()
                            .color(palette().accent),
                    );
                    ui.add_space(4.);
                }
                add_contents(ui);
            });
        ui.add_space(6.);
    }
    fn selected_page_ids(&self) -> Vec<usize> {
        self.pages
            .iter()
            .enumerate()
            .filter(|(_, p)| p.selected)
            .map(|(i, _)| i)
            .collect()
    }
    fn step_selected_page(&mut self, delta: isize) {
        let ids = self.selected_page_ids();
        if ids.is_empty() {
            return;
        }
        let current = self.focus.filter(|i| ids.contains(i)).unwrap_or(ids[0]);
        let pos = ids.iter().position(|i| *i == current).unwrap_or(0);
        let next = (pos as isize + delta).clamp(0, ids.len() as isize - 1) as usize;
        self.set_focus(ids[next]);
    }
    pub(super) fn page_nav(&mut self, ui: &mut egui::Ui) {
        let ids = self.selected_page_ids();
        if ids.is_empty() {
            return;
        }
        let current = self.focus.filter(|i| ids.contains(i)).unwrap_or(ids[0]);
        if self.focus != Some(current) {
            self.set_focus(current);
        }
        let pos = ids.iter().position(|i| *i == current).unwrap_or(0);
        egui::Frame::new()
            .fill(palette().subtle)
            .stroke(Stroke::new(1.0_f32, palette().border))
            .corner_radius(8.)
            .inner_margin(10.)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(pos > 0 && !self.busy, egui::Button::new("←"))
                        .on_hover_text("Alt+← / PgUp")
                        .clicked()
                    {
                        self.set_focus(ids[pos - 1]);
                    }
                    ui.label(
                        RichText::new(tr(format!("Tela {} de {}", pos + 1, ids.len()))).strong(),
                    );
                    if ui
                        .add_enabled(pos + 1 < ids.len() && !self.busy, egui::Button::new("→"))
                        .on_hover_text("Alt+→ / PgDn")
                        .clicked()
                    {
                        self.set_focus(ids[pos + 1]);
                    }
                });
                if self.pages[current].analyzed {
                    ui.label(
                        RichText::new(tr("●  OCR concluído"))
                            .small()
                            .color(palette().accent),
                    );
                } else {
                    ui.label(
                        RichText::new(tr("OCR pendente"))
                            .small()
                            .color(palette().warning),
                    );
                }
                ui.add(
                    egui::Label::new(
                        RichText::new(tr(&self.pages[current].label))
                            .small()
                            .color(palette().muted),
                    )
                    .wrap(),
                );
            });
        ui.add_space(6.);
    }
    fn crop_controls(&mut self, ui: &mut egui::Ui) {
        self.page_nav(ui);
        Self::section_card(ui, "Enquadramento", |ui| {
            ui.label(
                RichText::new(tr("Arraste na página para recortar apenas o display."))
                    .small()
                    .color(palette().muted),
            );
            if ui
                .add_enabled_ui(!self.busy, |ui| {
                    ui_kit::anim_button(
                        ui,
                        "crop-detect-batch",
                        tr("Detectar molduras do lote"),
                        TEAL,
                        Color32::WHITE,
                        Vec2::new(ui.available_width(), 34.),
                        "Detecta automaticamente a área útil do display removendo bordas brancas e cabeçalhos",
                    )
                })
                .inner
                .clicked()
            {
                self.snapshot();
                self.dispatch(Task::AutoCrop(self.selected()));
            }
            ui_kit::checkbox_tip(
                ui,
                &mut self.lock_aspect,
                "Travar proporção em 16:9",
                "Mantém a proporção 16:9 ao arrastar os cantos ou bordas do recorte",
            );
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Unidade")).small().color(palette().muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui_kit::help_tip(
                        ui,
                        "Alterna a edição numérica entre pixels inteiros (px) e porcentagem (%)",
                    );
                    ui.selectable_value(&mut self.crop_in_pixels, false, "%")
                        .on_hover_text(tr("Coordenadas em porcentagem (%)"));
                    ui.selectable_value(&mut self.crop_in_pixels, true, "px")
                        .on_hover_text(tr("Coordenadas exatas em pixels (px)"));
                });
            });
            if let Some(i) = self.focus {
                let old = self.pages[i].crop;
                let mut b = old;
                let dims = self
                    .original
                    .as_ref()
                    .map(|t| (t.size()[0].max(1) as f32, t.size()[1].max(1) as f32));
                let (img_w, img_h) = dims.unwrap_or((1., 1.));
                if self.crop_in_pixels && dims.is_some() {
                    let mut px_x = (b.x * img_w).round();
                    let mut px_y = (b.y * img_h).round();
                    let mut px_w = (b.w * img_w).round().max(1.);
                    let mut px_h = (b.h * img_h).round().max(1.);
                    let mut edited_px = false;
                    egui::Grid::new("crop-values-px")
                        .num_columns(2)
                        .show(ui, |ui| {
                            for (label, val, max_v, min_v) in [
                                (tr("X (px)"), &mut px_x, (img_w - 1.).max(0.), 0.),
                                (tr("Y (px)"), &mut px_y, (img_h - 1.).max(0.), 0.),
                                (tr("Largura (px)"), &mut px_w, img_w, 1.),
                                (tr("Altura (px)"), &mut px_h, img_h, 1.),
                            ] {
                                ui.label(label);
                                if ui
                                    .add_enabled(
                                        !self.busy,
                                        egui::DragValue::new(val)
                                            .speed(0.5)
                                            .range(min_v..=max_v)
                                            .suffix(" px"),
                                    )
                                    .changed()
                                {
                                    edited_px = true;
                                }
                                ui.end_row();
                            }
                        });
                    if edited_px {
                        px_x = px_x.clamp(0., (img_w - 1.).max(0.));
                        px_y = px_y.clamp(0., (img_h - 1.).max(0.));
                        px_w = px_w.clamp(1., (img_w - px_x).max(1.));
                        px_h = px_h.clamp(1., (img_h - px_y).max(1.));
                        b = BoxN {
                            x: px_x / img_w,
                            y: px_y / img_h,
                            w: px_w / img_w,
                            h: px_h / img_h,
                        };
                    }
                } else {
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
                                        egui::DragValue::new(&mut n)
                                            .speed(0.05)
                                            .fixed_decimals(2)
                                            .range(0.0..=100.0),
                                    )
                                    .changed()
                                {
                                    *v = n / 100.;
                                }
                                ui.end_row();
                            }
                        });
                }
                if b != old {
                    // Keep 16:9 when locked, then keep the box inside the page whichever
                    // field (X/Y/W/H, px or %) was edited.
                    if self.lock_aspect && dims.is_some() {
                        let ratio = (img_w / img_h) * 9. / 16.;
                        if (b.w - old.w).abs() > f32::EPSILON {
                            b.w = b.w.min((1.0 - b.x).max(0.001));
                            b.h = b.w * ratio;
                        } else if (b.h - old.h).abs() > f32::EPSILON {
                            b.h = b.h.min((1.0 - b.y).max(0.001));
                            b.w = b.h / ratio;
                        }
                        if b.x + b.w > 1.0 {
                            b.w = (1.0 - b.x).max(0.001);
                            b.h = b.w * ratio;
                        }
                        if b.y + b.h > 1.0 {
                            b.h = (1.0 - b.y).max(0.001);
                            b.w = b.h / ratio;
                        }
                    }
                    b.w = b.w.min((1.0 - b.x).max(0.001));
                    b.h = b.h.min((1.0 - b.y).max(0.001));
                }
                if b != old && b.valid() {
                    self.snapshot_coalesced();
                    self.pages[i].set_crop(b);
                    self.selected_region = None;
                    self.highlighted_bbox = None;
                    self.invalidate();
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !self.busy && self.pixels.is_some(),
                            egui::Button::new(tr("Remover bordas brancas")),
                        )
                        .on_hover_text(tr("Ajusta as 4 bordas removendo margens brancas externas"))
                        .clicked()
                    {
                        if let Some(rgb) = &self.pixels {
                            let img = image::DynamicImage::ImageRgb8(rgb.clone());
                            let trimmed = crate::processing::trim_margin(&img, old);
                            if trimmed.valid() && trimmed != old {
                                self.snapshot();
                                self.pages[i].set_crop(trimmed);
                                self.selected_region = None;
                                self.highlighted_bbox = None;
                                self.invalidate();
                                self.set_notice(
                                    tr("Bordas brancas removidas do recorte atual."),
                                    NoticeKind::Success,
                                );
                            }
                        }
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
                        self.selected_region = None;
                        self.highlighted_bbox = None;
                        self.invalidate();
                        self.set_notice(
                            tr("Enquadramento proporcional aplicado ao lote. Confira páginas de formatos diferentes."),
                            NoticeKind::Success,
                        );
                    }
                    if ui
                        .add_enabled(!self.busy, egui::Button::new(tr("Usar página inteira")))
                        .clicked()
                    {
                        self.snapshot();
                        self.pages[i].set_crop(BoxN::default());
                        self.selected_region = None;
                        self.highlighted_bbox = None;
                        self.invalidate();
                    }
                });
            }
        });
        Self::section_card(ui, "Ferramenta do mouse", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (mode, label) in [
                    (None, "Recortar display"),
                    (Some(Kind::Value), "Marcar valor"),
                    (Some(Kind::Protect), "Preservar área"),
                ] {
                    if ui.selectable_label(self.draw == mode, tr(label)).clicked() {
                        self.draw = mode;
                        self.drag = None;
                        self.eyedropper = false;
                    }
                }
            });
            self.region_editor(ui);
        });
        ui.label(
            RichText::new(tr("AJUSTE PRECISO"))
                .small()
                .strong()
                .color(palette().accent),
        );
        ui.label(
            RichText::new(tr(
                "Ctrl+roda: zoom · Space+arrastar: mover · Ctrl+0: ajustar · Ctrl+Z: desfazer",
            ))
            .small()
            .color(palette().muted),
        );
    }
    fn review_controls(&mut self, ui: &mut egui::Ui) {
        self.page_nav(ui);
        let has_inventory = self.has_selected_inventory_cached();
        Self::section_card(ui, "Análise e tags", |ui| {
            if ui
                .add_enabled(
                    !self.busy,
                    egui::Button::new(
                        RichText::new(tr("Extrair tags do lote (OCR)")).color(Color32::WHITE),
                    )
                    .fill(TEAL)
                    .min_size(Vec2::new(ui.available_width(), 32.)),
                )
                .clicked()
            {
                self.snapshot();
                self.dispatch(Task::Analyze(self.selected()));
            }
            self.inventory_buttons(ui, has_inventory);
            if let Some(i) = self.focus {
                let src_path = self.pages[i].source.path().to_path_buf();
                let src_exists = self.source_exists_cached(&src_path);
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
                if !src_exists {
                    ui.colored_label(palette().warning, tr("Arquivo de origem não encontrado"));
                }
                for w in &p.warnings {
                    ui.label(RichText::new(tr(w)).small().color(palette().warning));
                }
            }
        });
        let before = self.settings.clone();
        Self::section_card(ui, "Configurações do display", |ui| {
            ui_kit::section_heading_tip(
                ui,
                "PRESETS RÁPIDOS",
                "Aplica rapidamente combinações recomendadas para PI Vision #C0C0C0, PDFs escaneados/JPGs ou estilo original.",
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(tr("Padrão AVEVA PI Vision #C0C0C0"))
                    .on_hover_text(tr(
                        "Ativa limpeza completa Experion → PI Vision com resolução 3072×1806 e filtros automáticos",
                    ))
                    .clicked()
                {
                    self.settings.apply_preset_pi_vision();
                    self.report = None;
                }
                if ui
                    .button(tr("PDF Escaneado / JPG"))
                    .on_hover_text(tr(
                        "Ativa Denoise Bilateral e Dark-Boost para recuperar capturas escaneadas ou JPGs comprimidos",
                    ))
                    .clicked()
                {
                    self.settings.apply_preset_scanned_pdf();
                    self.report = None;
                }
                if ui
                    .button(tr("Original"))
                    .on_hover_text(tr(
                        "Mantém o estilo original sem alteração de paleta, preservando controles e fundo",
                    ))
                    .clicked()
                {
                    self.settings.apply_preset_original();
                    self.report = None;
                }
            });
            ui.label(
                RichText::new(
                    self.settings
                        .applied_filters_summary(self.settings.background, false)
                        .into_iter()
                        .map(tr)
                        .collect::<Vec<_>>()
                        .join(" · "),
                )
                .small()
                .color(palette().accent),
            );
            ui.separator();
            ui_kit::section_heading_tip(
                ui,
                "REMOÇÃO NA IMAGEM NORMALIZADA",
                "Controle quais elementos dinâmicos e bordas de alarme são apagados preservando fundo, tubulações, tags e símbolos.",
            );
            let rm_val_resp = ui_kit::checkbox_tip(
                ui,
                &mut self.settings.remove_values,
                "Remover valores numéricos",
                "Apaga apenas a tinta dos números marcados (com confirmação de limites), mantendo fundo, bordas e símbolos.",
            );
            let rm_unit_resp = ui_kit::checkbox_tip(
                ui,
                &mut self.settings.remove_units,
                "Remover unidades de engenharia (bar, %, kg, etc.)",
                "Quando marcado, também apaga unidades de engenharia reconhecidas (bar, %, °C, kg, etc.). Desmarque para mantê-las.",
            );
            egui::ComboBox::from_id_salt("value-placeholder")
                .selected_text(tr(match self.settings.value_placeholder {
                    ValuePlaceholder::Off => "Sem placeholder",
                    ValuePlaceholder::Outline => "Caixa neutra contornada",
                    ValuePlaceholder::Filled => "Caixa neutra preenchida",
                }))
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.settings.value_placeholder,
                        ValuePlaceholder::Off,
                        tr("Sem placeholder"),
                    );
                    ui.selectable_value(
                        &mut self.settings.value_placeholder,
                        ValuePlaceholder::Outline,
                        tr("Caixa neutra contornada"),
                    );
                    ui.selectable_value(
                        &mut self.settings.value_placeholder,
                        ValuePlaceholder::Filled,
                        tr("Caixa neutra preenchida"),
                    );
                });
            if self.settings.value_placeholder != ValuePlaceholder::Off {
                ui.horizontal(|ui| {
                    ui.label(tr("Cor neutra do placeholder"));
                    if ui
                        .color_edit_button_srgb(&mut self.settings.placeholder_color)
                        .changed()
                    {
                        self.settings.placeholder_color =
                            [crate::processing::luma(self.settings.placeholder_color); 3];
                    }
                });
            }
            let _rm_status_resp = ui_kit::checkbox_tip(
                ui,
                &mut self.settings.remove_dynamic_status,
                "Remover status digitais e alertas dinâmicos (OFF/ON, triângulos, SIM)",
                "Remove status dinâmicos confirmados e indicadores de alerta. Os identificadores PSD/HIPPS/ESD e limites L/LL/H/HH seguem a política explícita de preservação abaixo.",
            );
            let _rm_borders_resp = ui_kit::checkbox_tip(
                ui,
                &mut self.settings.remove_colored_borders,
                "Remover bordas coloridas de alarme (azul/ciano, amarelo, vermelho)",
                "Apaga molduras coloridas de destaque/alarme ao redor de indicadores, válvulas, barras de nível e abas, preservando bordas cinzas, tubulações e selos estáticos.",
            );
            let _ = (rm_unit_resp, rm_val_resp);
            if let Some(page) = self
                .focus
                .and_then(|i| self.pages.get(i))
                .filter(|p| p.analyzed)
            {
                let selected = page
                    .regions
                    .iter()
                    .filter(|r| r.authorized_for_removal())
                    .count();
                let pending = page
                    .regions
                    .iter()
                    .filter(|r| r.numeric_value() && !r.remove)
                    .count();
                ui.label(
                    RichText::new(tr(format!(
                        "{} valores marcados para remoção · {} candidatos para revisar",
                        selected, pending
                    )))
                    .small()
                    .color(palette().muted),
                );
            }
            ui.add_space(4.);
            ui_kit::section_heading_tip(
                ui,
                "PADRÃO EXPERION PKS / ISA-101",
                "Opções adicionais para telas coloridas/azuis e janelas pop-up do Experion.",
            );
            ui_kit::checkbox_tip(
                ui,
                &mut self.settings.experion_monochrome,
                "Converter paleta colorida → Experion monocromático (ISA-101)",
                "Converte fundos coloridos para #C0C0C0, tubulações para #5F5F5F e caixas/vasos para cinza neutro #DDDDDD/#D2D2D2.",
            );
            ui_kit::checkbox_tip(
                ui,
                &mut self.settings.preserve_static_labels,
                "Preservar rótulos estáticos e limites",
                "Mantém identificadores e limites L/LL/H/HH; nunca apaga selos PSD/HIPPS/ESD.",
            );
            egui::ComboBox::from_id_salt("safety-seals")
                .selected_text(tr(match self.settings.safety_seals {
                    crate::safety::SealPolicy::Preserve => "Preservar selos PSD/HIPPS/ESD",
                    crate::safety::SealPolicy::Neutralize => {
                        "Neutralizar cor dos selos (com registro)"
                    }
                }))
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.settings.safety_seals,
                        crate::safety::SealPolicy::Preserve,
                        tr("Preservar selos PSD/HIPPS/ESD"),
                    );
                    ui.selectable_value(
                        &mut self.settings.safety_seals,
                        crate::safety::SealPolicy::Neutralize,
                        tr("Neutralizar cor dos selos (com registro)"),
                    );
                });
            ui_kit::checkbox_tip(
                ui,
                &mut self.settings.trim_system_chrome,
                "Remover barras do sistema / bordas de pop-up",
                "Remove banner superior de alarmes/rodapé do HMI e ícones/botão X de janelas pop-up.",
            );
            ui_kit::checkbox_tip(
                ui,
                &mut self.settings.clean_experion_controls,
                "Remover controles interativos do Experion (SHOW *, CTRL:* / LOCAL/REMOTE)",
                "Remove botões e seletores exclusivos do Experion no canto superior direito (como SHOW * e CTRL: LOCAL | REMOTE), evitando estados ativos no fundo do PI Vision.",
            );
            ui.separator();
            ui_kit::section_heading_tip(ui, "SEGMENTAÇÃO ONNX v10", "Protege elementos estáticos e complementa a limpeza. O OCR e as heurísticas continuam ativos.");
            ui.horizontal_wrapped(|ui| {
                for mode in [
                    crate::model::OnnxSegMode::Auto,
                    crate::model::OnnxSegMode::ForceOn,
                    crate::model::OnnxSegMode::Off,
                ] {
                    ui.selectable_value(&mut self.settings.onnx_seg_mode, mode, tr(mode.name()));
                }
            });
            ui.label(
                RichText::new(tr(crate::hmi_seg::status_label()))
                    .small()
                    .color(palette().muted),
            );
            ui.label(RichText::new(tr("Confiança mínima do modelo")).small());
            ui.add_enabled_ui(
                self.settings.onnx_seg_mode != crate::model::OnnxSegMode::Off,
                |ui| {
                    ui_kit::gradient_value_slider(
                        ui,
                        &mut self.settings.onnx_seg_threshold,
                        0.5..=0.95,
                        0.01,
                        "",
                    );
                },
            );
            ui.separator();
            ui_kit::section_heading_tip(
                ui,
                "FUNDO DO DISPLAY",
                "Aplica cor de fundo global (Original, ISA-101, PI Vision Dark ou personalizada).",
            );
            let current = self.settings.background;
            egui::ComboBox::from_id_salt("background")
                .selected_text(tr(bg_name(current)))
                .width(240.)
                .show_ui(ui, |ui| {
                    for (label, color) in [
                        (tr("Original"), None),
                        (tr("ISA-101 · #D9D9D9"), Some([217, 217, 217])),
                        (tr("PI Vision Dark · #1E1E1E"), Some([30, 30, 30])),
                        (tr("Experion PKS Silver · #C0C0C0"), Some([192, 192, 192])),
                    ] {
                        ui.selectable_value(&mut self.settings.background, color, label);
                    }
                });
            if current != self.settings.background {
                self.hex = self
                    .settings
                    .background
                    .map(|c| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]))
                    .unwrap_or_default();
            }
            ui.horizontal(|ui| {
                if let Some(mut rgb) = self.settings.background {
                    if ui.color_edit_button_srgb(&mut rgb).changed() {
                        self.settings.background = Some(rgb);
                        self.hex = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
                    }
                }
                let r = ui.add(egui::TextEdit::singleline(&mut self.hex).desired_width(90.));
                if r.changed() {
                    if let Some(rgb) = parse_hex(&self.hex) {
                        self.settings.background = Some(rgb);
                    }
                }
                if ui
                    .selectable_label(self.eyedropper, tr("Conta-gotas"))
                    .on_hover_text(tr(
                        "Clique na imagem ORIGINAL para capturar uma cor de fundo",
                    ))
                    .clicked()
                {
                    self.eyedropper = !self.eyedropper;
                    if self.eyedropper {
                        self.draw = None;
                        self.drag = None;
                    }
                }
            });
            ui_kit::checkbox_tip(
                ui,
                &mut self.settings.contrast,
                "Inverter traços neutros no fundo escuro",
                "Converte textos e traços pretos/escuros para claro quando o fundo escolhido é escuro.",
            );
            ui.separator();
            ui_kit::section_heading_tip(
                ui,
                "RESOLUÇÃO DE EXPORTAÇÃO",
                "Define a resolução alvo dos arquivos exportados (PI Vision, Experion, Full HD, QHD ou 4K).",
            );
            self.resolution_selector(ui, true);
        });
        Self::section_card(ui, "PÓS-PROCESSAMENTO · AJUSTES AVANÇADOS", |ui| {
            let smoke_advanced = self.ui_smoke.as_ref().is_some_and(|smoke| smoke.stage == 9);
            let advanced = egui::CollapsingHeader::new(tr("Ajustes Avançados"))
                .default_open(false)
                .open(smoke_advanced.then_some(true))
                .show(ui, |ui| {
                    ui_kit::checkbox_tip(
                        ui,
                        &mut self.settings.denoise,
                        "Denoise Bilateral (preserva linhas e tracejados)",
                        "Recomendado apenas para PDFs escaneados ou JPGs com ruído de compressão; suaviza granulação mantendo tracejados (- - -) intactos.",
                    );
                    ui_kit::checkbox_tip(ui, &mut self.settings.background_snap, "Uniformizar fundo", "Uniformiza apenas pixels a até quatro níveis da cor de fundo selecionada, após os demais filtros.");
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr("Intensidade Bilateral")).small());
                        ui_kit::help_tip(
                            ui,
                            "Intensidade do filtro Bilateral após a limpeza OCR (0 a 100%)",
                        );
                    });
                    ui.add_enabled_ui(self.settings.denoise, |ui| ui_kit::percent_slider(ui, &mut self.settings.denoise_strength));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr("Reforço de escuros (Dark-Boost)")).small());
                        ui_kit::help_tip(
                            ui,
                            "Escurece suavemente apenas traços e textos escuros (luminância < 110) sem alterar o fundo #C0C0C0 nem o interior dos faceplates.",
                        );
                    });
                    ui_kit::percent_slider(ui, &mut self.settings.dark_boost);
                    ui_kit::checkbox_tip(
                        ui,
                        &mut self.settings.sharpness,
                        "Ajuste fino de Nitidez (Unsharp Mask)",
                        "Realça bordas e tags após o redimensionamento com teto seguro contra halos brancos.",
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr("Força")).small());
                        ui_kit::help_tip(ui, "Força do Unsharp Mask (0 a 100%)");
                    });
                    ui.add_enabled_ui(self.settings.sharpness, |ui| ui_kit::percent_slider(ui, &mut self.settings.detail));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr("Raio (σ)")).small());
                        ui_kit::help_tip(ui, "Raio sigma do Unsharp Mask (0.5 a 2.0 px)");
                    });
                    ui.add_enabled_ui(self.settings.sharpness, |ui| ui_kit::gradient_value_slider(ui, &mut self.settings.unsharp_radius, 0.5..=2.0, 0.1, " px"));
                    ui_kit::checkbox_tip(
                        ui,
                        &mut self.settings.deskew,
                        "Corrigir inclinação",
                        "Compensa pequenas inclinações detectadas no alinhamento do documento digitalizado.",
                    );
                    ui.label(tr("PDF vetorial em alta qualidade (até 600 DPI)"));
                    if let Some(i) = self.focus {
                        let mut angle = self.pages[i].angle;
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(tr("° inclinação")).small());
                            ui_kit::help_tip(ui, "Ajuste manual fino de rotação em graus (-5° a +5°)");
                        });
                        let resp =
                            ui.add_enabled_ui(!self.busy, |ui| ui_kit::gradient_value_slider(ui, &mut angle, -5.0..=5.0, 0.1, "°")).inner;
                        if resp.changed() {
                            self.snapshot_coalesced();
                            self.pages[i].angle = angle;
                            self.pages[i].manual_angle = true;
                            self.invalidate();
                        }
                    }
                    if ui
                        .button(tr("Restaurar Padrão"))
                        .on_hover_text(tr(
                            "Restaura os filtros de pós-processamento para o padrão recomendado",
                        ))
                        .clicked()
                    {
                        self.settings.reset_post_filters();
                    }
                });
            if smoke_advanced {
                advanced
                    .header_response
                    .scroll_to_me(Some(egui::Align::TOP));
            }
            ui.label(
                RichText::new(tr(
                    "Prévia em alta definição, sem reduzir a tela antes da limpeza. OCR automático na primeira revisão da página.",
                ))
                .small()
                .color(palette().muted),
            );
        });
        Self::section_card(ui, "QA REVIEW · QA GATE", |ui| {
            let p = palette();
            if let Some(ref qa) = self.preview_qa {
                if qa.passed {
                    ui.label(
                        RichText::new(tr("✓ Aprovado no QA Gate · sem resíduos saturados"))
                            .small()
                            .strong()
                            .color(p.accent),
                    );
                } else {
                    for reason in &qa.reasons {
                        if ui
                            .button(
                                RichText::new(format!("⚠ {} — {}", tr(reason), tr("comparar →")))
                                    .small()
                                    .color(p.warning),
                            )
                            .clicked()
                        {
                            self.review_comparison = true;
                            self.comparison_split = 0.5;
                        }
                    }
                }
                ui.label(
                    RichText::new(format!(
                        "R:{} · Y:{} · C:{} px",
                        qa.red_pixels, qa.yellow_pixels, qa.cyan_pixels
                    ))
                    .small()
                    .color(p.muted),
                );
            } else {
                ui.label(
                    RichText::new(tr("Aguardando cálculo do QA Gate na prévia…"))
                        .small()
                        .color(p.muted),
                );
            }
            if !self.preview_filters.is_empty() {
                ui.label(
                    RichText::new(
                        self.preview_filters
                            .iter()
                            .map(crate::localization::tr)
                            .collect::<Vec<_>>()
                            .join(" · "),
                    )
                    .small()
                    .color(p.muted),
                );
            }
        });
        if self.settings != before {
            // Slider drags edit the settings every frame: coalesce them into ONE undo step, but
            // every discrete change (checkbox, preset, combo) gets its own entry.
            let mut discrete_probe = self.settings.clone();
            discrete_probe.denoise_strength = before.denoise_strength;
            discrete_probe.dark_boost = before.dark_boost;
            discrete_probe.detail = before.detail;
            discrete_probe.unsharp_radius = before.unsharp_radius;
            discrete_probe.onnx_seg_threshold = before.onnx_seg_threshold;
            if discrete_probe == before {
                self.snapshot_settings_coalesced(&before);
            } else {
                self.snapshot_settings_discrete(&before);
            }
            if self.settings.background != before.background {
                if let Some(rgb) = self.settings.background {
                    self.hex = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
                }
            }
            self.report = None;
            self.invalidate();
        }
        Self::section_card(ui, "REVISÃO DE REGIÕES", |ui| {
            let p = palette();
            ui_kit::checkbox_tip(
                ui,
                &mut self.show_boxes,
                "Mostrar caixas de texto",
                "Exibe ou oculta as marcações coloridas de OCR sobre a imagem ORIGINAL.",
            );
            ui.horizontal_wrapped(|ui| {
                for (kind, label) in [
                    (Kind::Tag, "Tag"),
                    (Kind::Value, "Remover"),
                    (Kind::Unit, "Unidade"),
                    (Kind::Status, "Status"),
                    (Kind::Alarm, "Limite / Alarme"),
                    (Kind::Interlock, "Interlock / Selo"),
                    (Kind::Protect, "Proteger"),
                    (Kind::Label, "Rótulo"),
                ] {
                    let (dot_rect, _) =
                        ui.allocate_exact_size(Vec2::splat(10.), egui::Sense::hover());
                    ui.painter()
                        .circle_filled(dot_rect.center(), 4.5, kind_color(kind));
                    ui.label(RichText::new(tr(label)).small().color(p.muted));
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (kind, tip) in [
                    (
                        Kind::Value,
                        "Arraste sobre um número na imagem ORIGINAL para marcá-lo para remoção.",
                    ),
                    (
                        Kind::Status,
                        "Arraste sobre um indicador de status dinâmico (OFF, OFFLINE, SIM) na imagem ORIGINAL.",
                    ),
                    (
                        Kind::Protect,
                        "Arraste sobre uma área na imagem ORIGINAL para protegê-la permanentemente.",
                    ),
                    (
                        Kind::Unit,
                        "Arraste sobre uma unidade de engenharia na imagem ORIGINAL.",
                    ),
                    (
                        Kind::Tag,
                        "Arraste sobre um identificador/tag de instrumento na imagem ORIGINAL.",
                    ),
                ] {
                    if ui
                        .selectable_label(self.draw == Some(kind), tr(format!("+ {}", kind.name())))
                        .on_hover_text(tr(tip))
                        .clicked()
                    {
                        self.draw = if self.draw == Some(kind) {
                            None
                        } else {
                            Some(kind)
                        };
                        self.drag = None;
                        self.eyedropper = false;
                    }
                }
            });
            if let Some(kind) = self.draw {
                egui::Frame::new()
                    .fill(p.subtle)
                    .stroke(Stroke::new(1.0_f32, kind_color(kind)))
                    .corner_radius(6.)
                    .inner_margin(6.)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(
                                    tr("Modo desenho ativo: {} — arraste na imagem ORIGINAL")
                                        .replacen("{}", &tr(kind.name()), 1),
                                )
                                .small()
                                .strong()
                                .color(kind_color(kind)),
                            );
                            if ui.small_button(tr("Cancelar (Esc)")).clicked() {
                                self.draw = None;
                            }
                        });
                    });
            }
            if let Some(page) = self.focus.and_then(|idx| self.pages.get(idx)) {
                let in_crop = page
                    .regions
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| {
                        page.crop
                            .contains(r.rect.x + r.rect.w / 2., r.rect.y + r.rect.h / 2.)
                    })
                    .collect::<Vec<_>>();
                let removed_n = in_crop
                    .iter()
                    .filter(|(_, r)| r.authorized_for_removal())
                    .count();
                let review_n = in_crop
                    .iter()
                    .filter(|(_, r)| r.kind == Kind::Value && !r.remove && r.numeric_only)
                    .count();
                let blocking = in_crop
                    .iter()
                    .find(|(_, r)| r.blocks_export())
                    .map(|(j, _)| *j);
                ui.label(
                    RichText::new(
                        tr("{} a remover · {} aguardando revisão")
                            .replacen("{}", &removed_n.to_string(), 1)
                            .replacen("{}", &review_n.to_string(), 1),
                    )
                    .small()
                    .color(p.muted),
                );
                if let (Some(page_idx), Some(block_idx)) = (self.focus, blocking) {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tr("⚠ Há área sem confirmação numérica"))
                                .small()
                                .strong()
                                .color(p.warning),
                        );
                        if ui.small_button(tr("Revisar bloqueio →")).clicked() {
                            self.focus_region(page_idx, block_idx);
                        }
                    });
                }
            }
            ui.label(
                RichText::new(tr(
                    "Edite as caixas na imagem ORIGINAL. Arraste para adicionar; clique em uma caixa para editar.",
                ))
                .small()
                .color(p.muted),
            );
            self.region_editor(ui);
        });
    }
    pub(super) fn resolution_selector(&mut self, ui: &mut egui::Ui, compact: bool) {
        let before_settings = self.settings.clone();
        let before = self.settings.resolution;
        ui.horizontal_wrapped(|ui| {
            for resolution in OutputResolution::ALL {
                ui.selectable_value(
                    &mut self.settings.resolution,
                    resolution,
                    tr(resolution.name(compact)),
                );
            }
        });
        let (w, h) = self.settings.size();
        ui.label(
            RichText::new(format!("{w} × {h} px"))
                .small()
                .color(palette().muted),
        );
        if self.settings.resolution != before {
            self.snapshot_settings_discrete(&before_settings);
            self.report = None;
        }
    }

    fn region_editor(&mut self, ui: &mut egui::Ui) {
        if let (Some(i), Some(r)) = (self.focus, self.selected_region) {
            if r < self.pages[i].regions.len() {
                ui.add_space(4.);
                let resp = egui::Frame::new()
                    .fill(palette().panel)
                    .stroke(Stroke::new(1.5_f32, palette().accent))
                    .corner_radius(6.)
                    .inner_margin(8.)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr(format!("Região #{} selecionada", r + 1)))
                                    .small()
                                    .strong()
                                    .color(palette().accent),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .small_button("×")
                                    .on_hover_text(tr("Fechar edição da região (Esc)"))
                                    .clicked()
                                {
                                    self.selected_region = None;
                                    self.highlighted_bbox = None;
                                }
                            });
                        });
                        let mut reg = self.pages[i].regions[r].clone();
                        let prev_kind = reg.kind;
                        let mut changed = false;
                        let mut close_after = false;
                        let text_resp = ui.text_edit_singleline(&mut reg.text);
                        let text_changed = text_resp.changed();
                        if text_resp.lost_focus() {
                            self.text_edit_session = None;
                        }
                        changed |= text_changed;
                        egui::ComboBox::from_id_salt("region-kind")
                            .selected_text(tr(reg.kind.name()))
                            .show_ui(ui, |ui| {
                                for k in [
                                    Kind::Label,
                                    Kind::Tag,
                                    Kind::Value,
                                    Kind::Unit,
                                    Kind::Status,
                                    Kind::Alarm,
                                    Kind::Interlock,
                                    Kind::Protect,
                                ] {
                                    changed |= ui
                                        .selectable_value(&mut reg.kind, k, tr(k.name()))
                                        .changed();
                                }
                            });
                        if prev_kind != Kind::Value && reg.kind == Kind::Value {
                            reg.remove = true;
                        }
                        if prev_kind != Kind::Status && reg.kind == Kind::Status {
                            reg.remove = true;
                        }
                        if reg.kind == Kind::Value {
                            changed |= ui
                                .checkbox(&mut reg.remove, tr("Remover este valor"))
                                .changed();
                            if reg.numeric_only {
                                ui.label(
                                    RichText::new(tr("● Limites numéricos confirmados"))
                                        .small()
                                        .color(palette().accent),
                                );
                            } else if reg.remove {
                                ui.label(
                                    RichText::new(tr(
                                        "⚠ Sem confirmação numérica — bloqueia exportação",
                                    ))
                                    .small()
                                    .color(palette().warning),
                                );
                                ui.label(
                                    RichText::new(tr(
                                        "Informe o número (ex.: 28, -0.00, NaN) para confirmar a remoção por máscara de tinta.",
                                    ))
                                    .small()
                                    .color(palette().muted),
                                );
                            } else {
                                ui.label(
                                    RichText::new(tr("Região preservada (não será apagada)"))
                                        .small()
                                        .color(palette().muted),
                                );
                            }
                            if !reg.numeric_only {
                                if let Some(parsed) = crate::numeric::parse_numeric_reading(&reg.text) {
                                    if parsed.has_unit_suffix {
                                        if let Some(unit_str) = parsed.unit_suffix.clone() {
                                            if let Some(pixels) = &self.pixels {
                                                let num_c = parsed
                                                    .numeric_text
                                                    .chars()
                                                    .filter(|c| !c.is_whitespace())
                                                    .count();
                                                let unit_c = unit_str
                                                    .chars()
                                                    .filter(|c| !c.is_whitespace())
                                                    .count();
                                                if ui
                                                    .button(tr("Separar número e unidade"))
                                                    .on_hover_text(tr(
                                                        "Divide automaticamente número e unidade usando os pixels da imagem.",
                                                    ))
                                                    .clicked()
                                                {
                                                    if let Some((nb, ub)) =
                                                        crate::processing::split_number_unit_by_ink_projection(
                                                            pixels, reg.rect, num_c, unit_c,
                                                        )
                                                    {
                                                        self.snapshot();
                                                        let mut unit_reg = reg.clone();
                                                        unit_reg.kind = Kind::Unit;
                                                        unit_reg.text = unit_str;
                                                        unit_reg.rect = ub;
                                                        unit_reg.remove = false;
                                                        unit_reg.numeric_only = false;
                                                        unit_reg.number_bbox = None;
                                                        unit_reg.manual = true;

                                                        reg.text = parsed.numeric_text;
                                                        reg.rect = nb;
                                                        reg.number_bbox = Some(nb);
                                                        reg.numeric_only = true;
                                                        reg.remove = true;
                                                        reg.manual = true;
                                                        self.pages[i].regions[r] = reg.clone();
                                                        self.pages[i].regions.push(unit_reg);
                                                        self.highlighted_bbox = Some(nb);
                                                        self.invalidate();
                                                        changed = false;
                                                    } else {
                                                        self.set_notice(
                                                            tr("Não foi possível separar número e unidade pelos pixels."),
                                                            NoticeKind::Warning,
                                                        );
                                                    }
                                                }
                                            }
                                        }
                                    }
                                } else if reg.text.trim().is_empty()
                                    && ui
                                        .add_enabled(
                                            !self.busy,
                                            egui::Button::new(tr("Reconhecer texto (OCR)")),
                                        )
                                        .on_hover_text(tr(
                                            "Executa OCR local na caixa selecionada para preencher e validar o valor.",
                                        ))
                                        .clicked()
                                {
                                    self.busy = true;
                                    self.cancel.store(false, Ordering::Relaxed);
                                    let _ = self.tx.send(Task::RecognizeManualPatch {
                                        page_id: self.pages[i].id,
                                        source: self.pages[i].source.clone(),
                                        region_idx: r,
                                        rect: reg.rect,
                                    });
                                }
                            }
                        } else if reg.kind == Kind::Status {
                            changed |= ui
                                .checkbox(&mut reg.remove, tr("Remover este status"))
                                .changed();
                            let status_msg = if reg.remove && self.settings.remove_dynamic_status {
                                "Status dinâmico será apagado preservando a caixa"
                            } else {
                                "Status preservado na imagem normalizada"
                            };
                            ui.label(
                                RichText::new(tr(status_msg))
                                    .small()
                                    .color(palette().muted),
                            );
                        } else if reg.kind == Kind::Unit {
                            let unit_msg = if self.settings.remove_units {
                                "Unidade será removida (opção global ativa)"
                            } else {
                                "Unidade preservada (mude para Proteger para manter sempre)"
                            };
                            ui.label(
                                RichText::new(tr(unit_msg))
                                    .small()
                                    .color(palette().muted),
                            );
                        }
                        if changed {
                            reg.manual = true;
                            reg.refresh_numeric_confirmation();
                            let text_only = text_changed && reg.kind == prev_kind;
                            if text_only && self.text_edit_session == Some((i, r)) {
                                self.dirty = true;
                                self.bump_content();
                            } else {
                                self.snapshot();
                                self.text_edit_session = if text_only { Some((i, r)) } else { None };
                            }
                            self.pages[i].regions[r] = reg;
                            self.invalidate();
                        }
                        if ui
                            .button(
                                RichText::new(tr("Excluir caixa (Del)")).color(palette().danger),
                            )
                            .clicked()
                        {
                            self.snapshot();
                            self.pages[i].regions.remove(r);
                            close_after = true;
                            self.invalidate();
                        }
                        if close_after {
                            self.selected_region = None;
                            self.highlighted_bbox = None;
                        }
                    });
                if self.scroll_to_region_editor {
                    resp.response.scroll_to_me(Some(egui::Align::Center));
                    self.scroll_to_region_editor = false;
                }
            }
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        for path in &self.demo_temp_paths {
            let _ = std::fs::remove_file(path);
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
        let modal_open = self.show_about
            || self.show_help
            || self.confirm_close
            || self.thumb_zoom.is_some()
            || self.show_errors
            || self.expanded.is_some();
        if !ctx.wants_keyboard_input()
            && (matches!(self.step, 1 | 2) || modal_open)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Num0))
        {
            self.original_view.fit();
            self.normalized_view.fit();
            self.comparison_view.fit();
            self.expanded_view.fit();
            self.thumb_zoom_view.fit();
        }
        if let Some((pending, due)) = self.pending_zoom {
            if Instant::now() >= due {
                self.pending_zoom = None;
                if !self.busy && !modal_open {
                    self.open_thumb_zoom(pending);
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(60));
            }
        }
        if !self.busy && !modal_open {
            if !ctx.wants_keyboard_input()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Z))
            {
                self.undo();
            }
            if !self.pages.is_empty()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::S))
            {
                self.save();
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::O)) {
                self.dialog_import();
            }
            if !ctx.wants_keyboard_input() && matches!(self.step, 1 | 2) {
                if ctx.input_mut(|i| {
                    i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft)
                        || i.consume_key(egui::Modifiers::NONE, egui::Key::PageUp)
                }) {
                    self.step_selected_page(-1);
                }
                if ctx.input_mut(|i| {
                    i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowRight)
                        || i.consume_key(egui::Modifiers::NONE, egui::Key::PageDown)
                }) {
                    self.step_selected_page(1);
                }
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Delete)) {
                    if let (Some(i), Some(r)) = (self.focus, self.selected_region) {
                        if self.pages.get(i).is_some_and(|p| r < p.regions.len()) {
                            self.snapshot();
                            self.pages[i].regions.remove(r);
                            self.selected_region = None;
                            self.highlighted_bbox = None;
                            self.invalidate();
                        }
                    }
                }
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
        if !self.busy
            && !self.show_about
            && !self.confirm_close
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F1))
        {
            self.show_help = !self.show_help;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            if self.confirm_close {
                self.confirm_close = false;
            } else if self.show_about {
                self.show_about = false;
            } else if self.busy {
                // Escape never interrupts a running job; use the "Cancelar" button.
            } else if self.show_help {
                self.show_help = false;
            } else if self.thumb_zoom.is_some() {
                self.thumb_zoom = None;
            } else if self.expanded.is_some() {
                self.expanded = None;
            } else if self.show_errors {
                self.show_errors = false;
            } else if self.draw.is_some()
                || self.eyedropper
                || self.drag.is_some()
                || self.crop_drag.is_some()
            {
                if let Some((_, init)) = self.crop_drag.take() {
                    // Abort an in-progress crop drag: put the crop back exactly as it was.
                    if let Some(page) = self.focus.and_then(|i| self.pages.get_mut(i)) {
                        page.crop = init;
                    }
                }
                self.draw = None;
                self.eyedropper = false;
                self.drag = None;
            } else if self.selected_region.is_some() || self.highlighted_bbox.is_some() {
                self.selected_region = None;
                self.highlighted_bbox = None;
            }
        }
        self.top(ctx);
        self.footer(ctx);
        if self.step > 0 {
            egui::SidePanel::left("controls")
                .default_width(316.)
                .min_width(280.)
                .max_width(380.)
                .resizable(true)
                .frame(
                    egui::Frame::new()
                        .fill(palette().panel)
                        .stroke(Stroke::new(1.0_f32, palette().border))
                        .inner_margin(16.),
                )
                .show(ctx, |ui| {
                    ui.set_max_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .max_width(ui.available_width())
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_max_width(ui.available_width());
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
                    .inner_margin(if self.step == 2 {
                        egui::Margin::symmetric(10, 16)
                    } else {
                        egui::Margin::same(22)
                    }),
            )
            .show(ctx, |ui| match self.step {
                0 => self.selection(ui),
                1 => self.canvas(ui, false),
                2 => self.canvas(ui, true),
                _ => {
                    egui::ScrollArea::vertical()
                        .id_salt("export-summary")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_max_width(ui.available_width());
                            self.export_screen(ui);
                        });
                }
            });
        if !self.busy && !modal_open && ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let screen = ctx.content_rect();
            egui::Area::new(egui::Id::new("drop-overlay"))
                .order(egui::Order::Foreground)
                .fixed_pos(screen.min)
                .show(ctx, |ui| {
                    ui.set_min_size(screen.size());
                    let painter = ui.painter();
                    painter.rect_filled(screen, 0., Color32::from_black_alpha(135));
                    let card = Rect::from_center_size(screen.center(), Vec2::new(420., 150.));
                    painter.rect_filled(card, 14., palette().panel);
                    painter.rect_stroke(
                        card,
                        14.,
                        Stroke::new(2.0_f32, palette().accent),
                        StrokeKind::Inside,
                    );
                    painter.text(
                        card.center() - Vec2::new(0., 16.),
                        egui::Align2::CENTER_CENTER,
                        tr("Solte os arquivos para importar"),
                        egui::FontId::proportional(20.),
                        palette().accent,
                    );
                    painter.text(
                        card.center() + Vec2::new(0., 18.),
                        egui::Align2::CENTER_CENTER,
                        tr("PDF, DOCX, PNG, JPG, BMP ou TIFF"),
                        egui::FontId::proportional(13.),
                        palette().muted,
                    );
                });
        }
        if self.show_errors {
            let mut show_errors = self.show_errors;
            egui::Window::new(tr("Avisos do processamento"))
                .open(&mut show_errors)
                .default_width(680.)
                .fade_in(false)
                .fade_out(false)
                .frame(
                    egui::Frame::window(&ctx.style())
                        .fill(palette().panel)
                        .stroke(Stroke::new(1.0_f32, palette().border)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button(tr("Tentar miniaturas novamente")).clicked() {
                            self.thumbs.retain(|_, texture| texture.is_some());
                            self.lru.retain(|id| self.thumbs.contains_key(id));
                            self.visible_thumbs.clear();
                            self.set_notice(
                                tr("Tentando novamente as miniaturas que falharam."),
                                NoticeKind::Info,
                            );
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
            self.show_errors = show_errors;
        }
        if self.confirm_close {
            egui::Modal::new(egui::Id::new("confirm-close-modal"))
                .frame(
                    egui::Frame::window(&ctx.style())
                        .fill(palette().panel)
                        .stroke(Stroke::new(1.0_f32, palette().border))
                        .inner_margin(18.),
                )
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(tr("Encerrar sessão?"))
                            .strong()
                            .size(17.)
                            .color(palette().text),
                    );
                    ui.add_space(6.);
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
        self.help_window(ctx);
        if !self.show_about && !self.show_help {
            self.thumb_zoom_modal(ctx);
            self.expanded_image(ctx);
        }
        self.capture_ui_smoke(ctx);
        if ctx.input(|i| i.pointer.any_released()) {
            self.undo_coalescing.reset();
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
                    if let Err(error) = app_smoke::save_rgba_screenshot(&path, &image) {
                        self.error(format!("Falha ao salvar captura de tela: {error}"));
                    }
                    self.screenshot = None;
                    self.capture_sent = false;
                    break;
                }
            }
        }
    }
}
fn texture(ctx: &egui::Context, name: &str, img: &image::DynamicImage) -> TextureHandle {
    let img = img.to_rgba8();
    ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            img.as_raw(),
        ),
        // Fit smoothly, but inspect magnified source pixels without bilinear blur.
        egui::TextureOptions {
            magnification: egui::TextureFilter::Nearest,
            minification: egui::TextureFilter::Linear,
            mipmap_mode: Some(egui::TextureFilter::Linear),
            ..egui::TextureOptions::default()
        },
    )
}
fn fit_size(available: Vec2, image: Vec2) -> Vec2 {
    let scale = (available.x / image.x.max(1.)).min(available.y / image.y.max(1.));
    image
        * if scale.is_finite() {
            scale.max(0.001)
        } else {
            1.
        }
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
        Kind::Alarm | Kind::Interlock => palette().accent,
        Kind::Status => Color32::from_rgb(138, 75, 175),
        Kind::Protect => Color32::from_rgb(81, 104, 222),
        Kind::Label => Color32::from_rgb(80, 160, 101),
    }
}
fn bg_name(c: Option<[u8; 3]>) -> String {
    match c {
        None => "Original".into(),
        Some([217, 217, 217]) => "ISA-101 · #D9D9D9".into(),
        Some([30, 30, 30]) => "PI Vision Dark · #1E1E1E".into(),
        Some([192, 192, 192]) => "Experion PKS Silver · #C0C0C0".into(),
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
    stat_colored(ui, label, value, palette().accent);
}
fn stat_colored(ui: &mut egui::Ui, label: impl AsRef<str>, value: &str, color: Color32) {
    egui::Frame::new()
        .fill(palette().panel)
        .corner_radius(8.)
        .stroke(Stroke::new(1.0_f32, palette().border))
        .inner_margin(16.)
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_min_width(145.);
                ui.label(RichText::new(label.as_ref()).small().color(palette().muted));
                ui.label(RichText::new(value).strong().size(18.).color(color));
            });
        });
}

fn classify_import_paths(paths: &[PathBuf]) -> (Vec<PathBuf>, bool, Option<&'static str>) {
    let is_doc_ext = |p: &std::path::Path| {
        p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf") || e.eq_ignore_ascii_case("docx"))
    };
    let is_img_ext = |p: &std::path::Path| {
        p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "bmp" | "tif" | "tiff"
            )
        })
    };
    if let Some(first_doc) = paths.iter().find(|p| is_doc_ext(p)) {
        let warn = if paths.len() > 1 {
            Some("Apenas um arquivo PDF ou DOCX pode ser carregado por vez. O primeiro documento selecionado foi carregado.")
        } else {
            None
        };
        return (vec![first_doc.clone()], true, warn);
    }
    let imgs: Vec<PathBuf> = paths.iter().filter(|p| is_img_ext(p)).cloned().collect();
    (imgs, false, None)
}

fn open_folder(path: &std::path::Path) {
    let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_doc_vs_multi_image_import_classification() {
        let imgs = vec![
            PathBuf::from("a.png"),
            PathBuf::from("b.jpg"),
            PathBuf::from("c.tiff"),
        ];
        let (chosen_imgs, is_doc, warn) = classify_import_paths(&imgs);
        assert!(!is_doc);
        assert!(warn.is_none());
        assert_eq!(chosen_imgs.len(), 3);

        let mixed = vec![
            PathBuf::from("a.png"),
            PathBuf::from("first.pdf"),
            PathBuf::from("second.docx"),
        ];
        let (chosen_doc, is_doc2, warn2) = classify_import_paths(&mixed);
        assert!(is_doc2);
        assert!(warn2.is_some());
        assert_eq!(chosen_doc, vec![PathBuf::from("first.pdf")]);

        let single_docx = vec![PathBuf::from("manual.docx")];
        let (chosen_docx, is_doc3, warn3) = classify_import_paths(&single_docx);
        assert!(is_doc3);
        assert!(warn3.is_none());
        assert_eq!(chosen_docx, vec![PathBuf::from("manual.docx")]);
    }
}
