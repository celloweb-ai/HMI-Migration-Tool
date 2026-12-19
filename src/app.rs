use crate::localization::tr;
use crate::ui_kit::{ComboExt, FrameExt, HoverHelp, NeumorphicUi};
#[path = "app_canvas.rs"]
mod app_canvas;
#[path = "app_elements.rs"]
mod app_elements;
#[path = "app_export_ui.rs"]
mod app_export_ui;
#[path = "app_inventory_ui.rs"]
mod app_inventory_ui;
#[path = "app_preparation.rs"]
mod app_preparation;
#[path = "app_privacy_ui.rs"]
mod app_privacy_ui;
#[path = "app_review_ui.rs"]
mod app_review_ui;
#[path = "app_session.rs"]
mod app_session;
#[path = "app_smoke.rs"]
mod app_smoke;
#[path = "app_workflow.rs"]
mod app_workflow;
#[path = "help_ui.rs"]
mod help_ui;
#[cfg(test)]
#[path = "app_regression.rs"]
mod regression;
use crate::localization::Language;
use crate::preferences::{palette, Preferences, Theme};
use crate::session::Session;
use crate::{
    export::{self, ExportReport},
    model::*,
    ui_kit,
    worker::{self, Message, Task},
};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, StrokeKind, TextureHandle, Vec2};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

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

const STEPS: [&str; 4] = ["Selecionar telas", "Delimitar", "Revisar", "Exportar"];

pub struct App {
    show_help: bool,
    help: help_ui::HelpState,
    highlighted_bbox: Option<BoxN>,
    preferences: Preferences,
    preferences_path: Option<PathBuf>,
    show_about: bool,
    app_icon: TextureHandle,
    diagnostics: app_smoke::Diagnostics,
    pages: Vec<Page>,
    settings: Settings,
    step: usize,
    workflow_reached: usize,
    workflow_cache: std::cell::Cell<Option<(u64, usize)>>,
    review_validation: Option<worker::ValidatedReview>,
    validation_request: Option<u64>,
    preparation: app_preparation::Preparation,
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
    tx: worker::TaskSender,
    rx: worker::MessageReceiver,
    project_generation: u64,
    pending_import: Option<bool>,
    cancel: Arc<AtomicBool>,
    busy: bool,
    foreground_ocr: bool,
    progress: (usize, usize, String),
    thumbs: HashMap<usize, Option<TextureHandle>>,
    lru: VecDeque<usize>,
    visible_thumbs: Vec<usize>,
    original: Option<TextureHandle>,
    preview_source_version: Option<SourceVersion>,
    preview_geometry: Option<crate::processing::ImageGeometry>,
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
    selected_region: Option<usize>,
    elements: app_elements::ElementReview,
    scroll_to_region_editor: bool,
    history: crate::history::History,
    redo_history: crate::history::History,
    notice: String,
    notice_kind: NoticeKind,
    errors: Vec<String>,
    show_errors: bool,
    report: Option<ExportReport>,
    cached_export_current: Option<(u64, bool)>,
    pixels: Option<image::RgbImage>,
    session_path: Option<PathBuf>,
    dirty: bool,
    confirm_close: bool,
    content_rev: u64,
    cached_has_inventory: Option<(u64, bool)>,
    cached_tag_count: Option<(u64, usize, usize)>,
    cached_tag_rows: Option<(u64, usize, Arc<Vec<export::TagRow>>)>,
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
        ctx.set_fonts(ui_kit::embedded_fonts());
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
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = worker::start(ctx.clone(), cancel.clone());
        let mut app = Self::with_worker(ctx, preferences, screenshot, tx, rx, cancel);
        app.preferences_path = Some(preferences_path);
        if !paths.is_empty() {
            app.import(paths);
        }
        if let Some(error) = preferences_error {
            app.error(error);
        }
        app
    }
    fn with_worker(
        ctx: &egui::Context,
        preferences: Preferences,
        screenshot: Option<PathBuf>,
        tx: worker::TaskSender,
        rx: worker::MessageReceiver,
        cancel: Arc<AtomicBool>,
    ) -> Self {
        let icon = crate::branding::icon();
        let app_icon = ctx.load_texture(
            "application-icon",
            egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            ),
            egui::TextureOptions::LINEAR,
        );
        Self {
            preferences,
            preferences_path: None,
            show_about: false,
            app_icon,
            diagnostics: app_smoke::Diagnostics::new(screenshot),
            pages: vec![],
            settings: Settings::default(),
            show_help: false,
            help: help_ui::HelpState::default(),
            highlighted_bbox: None,
            step: 0,
            workflow_reached: 0,
            workflow_cache: Default::default(),
            review_validation: None,
            validation_request: None,
            preparation: Default::default(),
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
            project_generation: 0,
            pending_import: None,
            cancel,
            busy: false,
            foreground_ocr: false,
            progress: (0, 0, String::new()),
            thumbs: HashMap::new(),
            lru: VecDeque::new(),
            visible_thumbs: Vec::new(),
            original: None,
            preview_source_version: None,
            preview_geometry: None,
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
            selected_region: None,
            elements: Default::default(),
            scroll_to_region_editor: false,
            history: crate::history::History::default(),
            redo_history: crate::history::History::default(),
            notice: tr("Adicione documentos ou arraste os arquivos para esta janela."),
            notice_kind: NoticeKind::Info,
            errors: vec![],
            show_errors: false,
            report: None,
            cached_export_current: None,
            pixels: None,
            session_path: None,
            dirty: false,
            confirm_close: false,
            content_rev: 0,
            cached_has_inventory: None,
            cached_tag_count: None,
            cached_tag_rows: None,
            source_exists_cache: HashMap::new(),
            text_edit_session: None,
            demo_temp_paths: Vec::new(),
        }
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
                palette().accent,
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
                .soft_show_ui(ui, |ui| {
                    ui.soft_selectable_value(
                        &mut self.preferences.language,
                        Language::Portuguese,
                        "Português (Brasil) · pt-BR",
                    );
                    ui.soft_selectable_value(
                        &mut self.preferences.language,
                        Language::English,
                        "English (US) · en-US",
                    );
                });
            combo
                .response
                .help_on_hover(tr("Alterar idioma da interface (pt-BR / en-US)"));
        } else {
            ui.horizontal(|ui| {
                ui.label(tr("Idioma"));
                egui::ComboBox::from_id_salt(ui.id().with("interface-language"))
                    .width(195.)
                    .selected_text(match self.preferences.language {
                        Language::Portuguese => "Português (Brasil) · pt-BR",
                        Language::English => "English (US) · en-US",
                    })
                    .soft_show_ui(ui, |ui| {
                        ui.soft_selectable_value(
                            &mut self.preferences.language,
                            Language::Portuguese,
                            "Português (Brasil) · pt-BR",
                        );
                        ui.soft_selectable_value(
                            &mut self.preferences.language,
                            Language::English,
                            "English (US) · en-US",
                        );
                    })
                    .response
                    .help_on_hover(tr("Alterar idioma da interface (pt-BR / en-US)"));
                ui.separator();
                ui.label(tr("Tema"));
                ui.soft_selectable_value(&mut self.preferences.theme, Theme::Light, tr("Claro"))
                    .help_on_hover(tr("Alternar para o tema claro"));
                ui.soft_selectable_value(&mut self.preferences.theme, Theme::Dark, tr("Escuro"))
                    .help_on_hover(tr("Alternar para o tema escuro"));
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
                    .soft_add_sized(
                        [ui.available_width(), 40.],
                        egui::Button::new(
                            RichText::new(tr("Fechar"))
                                .strong()
                                .color(ui_kit::contrast_text(palette().accent)),
                        )
                        .fill(palette().accent),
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
        if let Some((rect, uid)) = self
            .pages
            .get(page_idx)
            .and_then(|p| p.regions.get(reg_idx))
            .map(|r| (r.rect, r.uid))
        {
            if self.focus != Some(page_idx) {
                self.set_focus(page_idx);
            }
            self.selected_region = Some(reg_idx);
            self.elements.selected.clear();
            self.elements.selected.insert(reg_idx);
            self.elements.candidates = None;
            self.highlighted_bbox = Some(rect);
            self.scroll_to_region_editor = true;
            self.align_region_views(rect);
            if self.preview_geometry.is_none() {
                self.elements.pending_focus = Some(uid);
            }
        }
    }
    fn align_region_views(&mut self, rect: BoxN) {
        self.original_view
            .focus_on(Vec2::new(rect.x + rect.w / 2., rect.y + rect.h / 2.));
        if let Some(mapped) = self
            .preview_geometry
            .and_then(|geometry| geometry.map_rect(rect))
        {
            let center = Vec2::new(mapped.x + mapped.w / 2., mapped.y + mapped.h / 2.);
            self.normalized_view.focus_on(center);
            self.comparison_view.focus_on(center);
        }
    }
    fn set_preview_geometry(&mut self, geometry: Option<crate::processing::ImageGeometry>) {
        if self.preview_geometry != geometry {
            self.normalized_view.invalidate_alignment();
        }
        self.preview_geometry = geometry;
    }
    fn align_pending_region(&mut self) {
        if self.preview_geometry.is_none() {
            return;
        }
        let Some(uid) = self.elements.pending_focus.take() else {
            return;
        };
        if let Some(rect) = self
            .focus
            .and_then(|p| self.pages.get(p))
            .and_then(|p| p.regions.iter().find(|r| r.uid == uid))
            .map(|r| r.rect)
        {
            self.align_region_views(rect);
        }
    }
    fn invalidate(&mut self) {
        self.invalidate_view();
        self.dirty = true;
    }
    fn invalidate_view(&mut self) {
        if let Some(page) = self.focus.and_then(|id| self.pages.get_mut(id)) {
            page.touch_review();
        }
        self.preparation.dirty = true;
        self.rev += 1;
        self.preview_due = Some(Instant::now() + Duration::from_millis(120));
        self.bump_content();
    }
    fn bump_content(&mut self) {
        self.content_rev = self.content_rev.wrapping_add(1);
    }
    fn tag_count(&mut self, index: usize) -> usize {
        if self
            .cached_tag_count
            .as_ref()
            .is_none_or(|(rev, i, _)| *rev != self.content_rev || *i != index)
        {
            self.cached_tag_count = Some((
                self.content_rev,
                index,
                export::tag_names(&self.pages[index]).count(),
            ));
        }
        self.cached_tag_count
            .as_ref()
            .map_or(0, |(_, _, count)| *count)
    }
    fn tag_rows(&mut self, index: usize) -> Arc<Vec<export::TagRow>> {
        if self
            .cached_tag_rows
            .as_ref()
            .is_none_or(|(rev, i, _)| *rev != self.content_rev || *i != index)
        {
            self.cached_tag_rows = Some((
                self.content_rev,
                index,
                Arc::new(export::tags(&self.pages[index])),
            ));
        }
        Arc::clone(
            &self
                .cached_tag_rows
                .as_ref()
                .expect("Tag rows were initialized")
                .2,
        )
    }
    fn snapshot_settings_coalesced(&mut self, before: &Settings) {
        let key = u64::from(self.settings.denoise_strength != before.denoise_strength)
            | (u64::from(self.settings.dark_boost != before.dark_boost) << 1)
            | (u64::from(self.settings.detail != before.detail) << 2)
            | (u64::from(self.settings.unsharp_radius != before.unsharp_radius) << 3);
        if !self.undo_coalescing.should_snapshot(key) {
            self.dirty = true;
            self.bump_content();
        } else {
            self.push_snapshot(before.clone());
        }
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
        region.choose(ReviewChoice::Remove);
        if let Some((unit_text, unit_rect)) = unit {
            page.regions.push(Region {
                manual: true,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: None,
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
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
            reg.choose(ReviewChoice::Remove);
            page.regions.push(Region {
                manual: true,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: None,
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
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
            reg.choose(ReviewChoice::Remove);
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
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: String::new(),
            rect,
            kind: Kind::Value,
        });
        let idx = self.pages[page_idx].regions.len() - 1;
        self.busy = true;
        self.cancel.store(false, Ordering::Relaxed);
        self.progress = (0, 1, tr("Reconhecendo valor…"));
        if !self.send_task(Task::RecognizeManualPatch {
            page_id: self.pages[page_idx].id,
            source: self.pages[page_idx].source.clone(),
            region_idx: idx,
            region_uid: self.pages[page_idx].regions[idx].uid,
            rect,
        }) {
            return idx;
        }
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
            let _ = self.send_task(Task::PrioritizePreparation(i));
            self.elements = self.elements.for_next_page();
            self.undo_coalescing.reset();
            self.focus = Some(i);
            self.original = None;
            self.comparison_original = None;
            self.cleaned = None;
            self.preview_geometry = None;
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
            self.invalidate_view();
        }
    }
    fn go(&mut self, step: usize) {
        if !self.navigation_allowed(step) {
            self.set_notice(self.transition_reason(step), NoticeKind::Warning);
            return;
        }
        if self.step != step {
            self.undo_coalescing.reset();
            self.step = step;
            self.draw = None;
            self.drag = None;
            self.crop_drag = None;
            self.original_view.fit();
            self.normalized_view.fit();
            self.comparison_view.fit();
            self.cleaned = None;
            self.preview_geometry = None;
            self.comparison_original = None;
            self.preview_qa = None;
            self.preview_filters.clear();
            self.selected_region = None;
            self.highlighted_bbox = None;
            self.pending_zoom = None;
            self.invalidate_view();
        }
        if step == 2 {
            self.start_preparation(false);
        }
    }
    fn send_task(&mut self, task: Task) -> bool {
        if self.tx.send((self.project_generation, task)).is_ok() {
            return true;
        }
        self.busy = false;
        self.preview_inflight = false;
        self.search_busy = false;
        self.thumb_zoom_loading = None;
        self.error(tr(
            "Não foi possível enviar a tarefa ao processamento. Tente novamente.",
        ));
        false
    }
    fn dispatch(&mut self, task: Task) {
        if self.busy {
            return;
        }
        self.cancel.store(false, Ordering::Relaxed);
        self.foreground_ocr = matches!(&task, Task::RecognizeManualPatch { .. });
        self.busy = true;
        self.progress = (0, 1, tr("Preparando…"));
        self.send_task(task);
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
        let current_has_doc = self
            .pages
            .iter()
            .any(|p| matches!(p.source, Source::Pdf { .. } | Source::Docx { .. }));
        let replace = is_doc || current_has_doc;
        if replace && !self.allow_project_replacement() {
            return;
        }
        if let Some(msg) = warn {
            self.set_notice(tr(msg), NoticeKind::Warning);
        }
        let start = if replace { 0 } else { self.pages.len() };
        self.pending_import = Some(replace);
        self.dispatch(Task::Import(chosen, start));
    }
    fn dialog_import(&mut self) {
        if let Some(files) = rfd::FileDialog::new()
            .add_filter(
                tr("Arquivos aceitos (PDF, DOCX e imagens)"),
                crate::ingest::SUPPORTED_EXTENSIONS,
            )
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
    fn load_demo(&mut self) {
        let path = std::env::temp_dir().join(format!("PI_Vision_Demo_{}.jpg", std::process::id()));
        match std::fs::write(&path, include_bytes!("../assets/Demo_Separacao.jpg")) {
            Ok(()) => {
                if !self.demo_temp_paths.contains(&path) {
                    self.demo_temp_paths.push(path.clone());
                }
                self.import(vec![path]);
            }
            Err(error) => self.error(error.to_string()),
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
            let _ = self.send_task(Task::LoadZoom(i, self.pages[i].source.clone()));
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
        let _ = self.send_task(Task::SearchText(self.pages.clone(), q, self.search_rev));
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
        self.interrupt_preparation();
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
                Ok((generation, msg)) => {
                    if generation != self.project_generation {
                        continue;
                    }
                    msg
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.recover_worker(ctx);
                    break;
                }
            };
            match msg {
                Message::Imported(mut pages, errors) => {
                    self.busy = false;
                    let Some(replace) = self.pending_import.take() else {
                        continue;
                    };
                    let total =
                        pages
                            .len()
                            .saturating_add(if replace { 0 } else { self.pages.len() });
                    if pages.is_empty()
                        || self.cancel.load(Ordering::Relaxed)
                        || total > crate::session::MAX_PAGES
                    {
                        for error in errors {
                            self.error(error);
                        }
                        if total > crate::session::MAX_PAGES {
                            self.error(tr("Projeto excede 10.000 páginas"));
                        }
                        if self.cancel.load(Ordering::Relaxed) {
                            self.set_notice(
                                tr("Importação cancelada. O projeto anterior foi mantido."),
                                NoticeKind::Info,
                            );
                        }
                        continue;
                    }
                    self.snapshot();
                    if replace {
                        self.pages.clear();
                        self.session_path = None;
                        self.reset_project_state();
                    }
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
                    self.go(0);
                    self.visible_thumbs.clear();
                    self.bump_content();
                    if self.focus.is_none() && !self.pages.is_empty() {
                        self.set_focus(old.min(self.pages.len() - 1));
                    }
                    self.set_notice(
                        tr(format!(
                            "{} itens disponíveis. Marque as telas que deseja incluir no lote.",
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
                    match result.map(|images| *images) {
                        Ok(crate::worker::PreviewImages {
                            geometry,
                            analyzed_page,
                            original: a,
                            source_version,
                            normalized: b,
                            comparison_original,
                            warning,
                            qa_gate,
                            filters_applied,
                        }) => {
                            self.set_preview_geometry(geometry);
                            // OCR and its pixels belong to this exact revision. Apply both together;
                            // an independent Updated message would invalidate and discard the image.
                            if let Some(page) = analyzed_page {
                                if let Some(current) =
                                    self.focus.and_then(|i| self.pages.get_mut(i))
                                {
                                    if current.id == page.id && current.source == page.source {
                                        *current = *page;
                                        self.dirty = true;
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
                            self.align_pending_region();
                        }
                        Err(e) => {
                            self.preview_error = e;
                            self.original = None;
                            self.comparison_original = None;
                            self.cleaned = None;
                            self.preview_geometry = None;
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
                    region_uid,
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
                                && r.uid == region_uid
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
                Message::Prepared(ticket, id, input, result) => {
                    self.receive_prepared(ctx, ticket, id, input, result)
                }
                Message::PreparationStarted(ticket, id) => self.preparation_started(ticket, id),
                Message::PreparationPhase(ticket, id, phase) => {
                    self.preparation_phase(ticket, id, phase)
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
                            let changed = pages.iter().any(|p| {
                                self.pages.get(p.id).is_some_and(|old| {
                                    old.source == p.source && old.regions != p.regions
                                })
                            });
                            if !changed {
                                self.set_notice(
                                    tr("Inventário sem alterações na revisão."),
                                    NoticeKind::Info,
                                );
                                continue;
                            }
                            self.snapshot();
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
                            self.set_notice(
                                tr("Inventário importado. Confira as regiões na comparação."),
                                NoticeKind::Success,
                            );
                        }
                        Err(error) => self.error(error),
                    }
                }
                Message::ReviewValidated(revision, result) => {
                    self.receive_validation(revision, result)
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
                            self.cached_export_current = None;
                            self.report = Some(report);
                        }
                        Err(e) => self.error(e),
                    }
                }
                Message::Error(e) => self.error(e),
            }
        }
        self.schedule_preparation();
        if self.preview_due.is_some_and(|t| t <= Instant::now())
            && !self.preview_inflight
            && !self.busy
        {
            self.preview_due = None;
            if matches!(self.step, 1 | 2) {
                if let Some(i) = self.focus {
                    if let Some(p) = self
                        .pages
                        .get(i)
                        .filter(|_| self.step != 2 || !self.preparation_pending(i))
                    {
                        self.preview_inflight = true;
                        let _ = self.send_task(Task::Preview(
                            Box::new(p.clone()),
                            self.settings.clone(),
                            self.rev,
                            self.step < 2 || !self.preparation_ready(i),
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
        let _ = self.send_task(Task::Thumbnails(missing, prefetch));
    }
    fn top(&mut self, ctx: &egui::Context) {
        let p = palette();
        egui::TopBottomPanel::top("brand")
            .frame(
                egui::Frame::new()
                    .fill(p.header_top)
                    .inner_margin(egui::Margin::symmetric(22, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    egui::Frame::new()
                        .fill(p.panel)
                        .corner_radius(14.)
                        .inner_margin(7.)
                        .soft_show(ui, |ui| {
                            ui.add(
                                egui::Image::new(&self.app_icon)
                                    .fit_to_exact_size(Vec2::splat(32.)),
                            );
                        });
                    ui.add_space(4.);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(crate::branding::APP_NAME)
                                .size(20.)
                                .strong()
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new(tr("Do documento ao display industrial"))
                                .size(12.)
                                .color(p.muted),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().interact_size.y = 34.;
                        ui.menu_button(tr("Ajuda"), |ui| {
                            if ui.soft_button(tr("Guia de uso")).clicked() {
                                self.show_help = true;
                                ui.close();
                            }
                            if ui.soft_button(tr("Sobre")).clicked() {
                                self.show_about = true;
                                ui.close();
                            }
                            if ui
                                .soft_add_enabled(
                                    !self.busy,
                                    egui::Button::new(tr("Abrir demonstração")),
                                )
                                .clicked()
                            {
                                ui.close();
                                self.load_demo();
                            }
                        });
                        ui.menu_button(tr("Preferências"), |ui| {
                            self.preferences_controls(ui, false);
                        });
                        self.file_menu(ui);
                        ui.label(
                            RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                .size(12.)
                                .color(p.muted),
                        );
                        egui::Frame::new()
                            .fill(p.subtle)
                            .corner_radius(12.)
                            .inner_margin(egui::Margin::symmetric(12, 6))
                            .soft_show(ui, |ui| {
                                ui.label(
                                    RichText::new("●  100% LOCAL")
                                        .color(p.emerald)
                                        .strong()
                                        .size(11.),
                                );
                            });
                    });
                });
            });
        egui::TopBottomPanel::top("steps")
            .frame(
                egui::Frame::new()
                    .fill(p.background)
                    .inner_margin(egui::Margin::symmetric(22, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.set_min_height(36.);
                    ui.spacing_mut().item_spacing.x = 9.;
                    ui.spacing_mut().interact_size.y = 34.;
                    let step_tips = [
                        "Etapa 1: abrir PDF, DOCX ou imagens e marcar páginas",
                        "Etapa 2: recortar somente a área do display e listar números",
                        "Etapa 3: conferir a imagem e resolver somente as pendências de análise",
                        "Etapa 4: conferir o pacote e salvar PNG, JPG e tags em Excel no ZIP",
                    ];
                    for (i, label) in STEPS.iter().enumerate() {
                        let active = self.step == i;
                        let enabled = self.navigation_allowed(i);
                        let response = ui
                            .add_enabled_ui(enabled, |ui| {
                                ui_kit::anim_toggle_pill(
                                    ui,
                                    &format!("nav-step-{i}"),
                                    active,
                                    format!(
                                        "{} {} · {}",
                                        if active {
                                            "→"
                                        } else if i < self.workflow_limit()
                                            && i < self.workflow_reached
                                        {
                                            "OK"
                                        } else {
                                            "—"
                                        },
                                        i + 1,
                                        tr(label)
                                    ),
                                    p.accent,
                                    34.,
                                    step_tips[i],
                                )
                            })
                            .inner
                            .on_disabled_hover_text(self.transition_reason(i));
                        if response.clicked() {
                            self.go(i);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(tr(format!(
                                "Etapa {} de {}",
                                self.step + 1,
                                STEPS.len()
                            )))
                            .small()
                            .color(p.muted),
                        );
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
                let ocr_active = self.ocr_activity();
                if let Some((label, completed, total)) = &ocr_active {
                    ui.horizontal(|ui| {
                        ui_kit::ocr_activity(ui, label, *completed, *total);
                        if ui.soft_button(tr("Cancelar análise"))
                            .help_on_hover(tr("Interrompe o reconhecimento em andamento. Os resultados já concluídos são preservados para retomar depois."))
                            .clicked() {
                            self.cancel_analysis();
                        }
                    });
                }
                if self.busy && ocr_active.is_none() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr(&self.progress.2));
                        if ui.soft_button(tr("Cancelar")).clicked() {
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
                    let actions_width = match self.step {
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
                                if self.step == 2
                                    && self.focus.is_some_and(|i| !self.pages[i].analyzed)
                                {
                                    "Reconhecendo valores e tags para aplicar a remoção…"
                                } else {
                                    "Atualizando prévia em alta definição…"
                                }
                            } else {
                                &self.notice
                            }))
                            .small()
                            .color(notice_color),
                        )
                        .truncate(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let next_tip = if self.busy {
                            "Aguarde o término do processamento ou cancele a tarefa em andamento."
                        } else if self.count() == 0 {
                            "Selecione pelo menos uma tela para continuar."
                        } else {
                            match self.step {
                                0 => "Abre o enquadramento das telas selecionadas. A seleção pode ser alterada ao voltar.",
                                1 => "Confirma os recortes e inicia automaticamente o OCR necessário. A tela em foco é preparada primeiro.",
                                2 => "Verifica a revisão e abre o resumo da exportação. Se houver um bloqueio, localiza a tela e a região que precisam de correção.",
                                _ => "Escolha onde salvar o ZIP com PNG sem perdas, JPG de qualidade 100 e Tags.xlsx. A revisão precisa continuar válida.",
                            }
                        };
                        if ui
                            .soft_add_enabled(
                                !self.busy && self.count() > 0,
                                egui::Button::new(
                                    RichText::new(tr(match self.step {
                                        0 => "Delimitar telas",
                                        1 => "Confirmar recortes",
                                        2 => "Validar e continuar",
                                        _ => "Exportar ZIP",
                                    }))
                                    .color(ui_kit::contrast_text(palette().accent)),
                                )
                                .fill(palette().accent),
                            )
                            .help_on_hover(tr(next_tip))
                            .clicked()
                        {
                            self.advance_workflow();
                        }
                        if self.step > 0
                            && ui
                                .soft_add_enabled(!self.busy, egui::Button::new(tr("←  Voltar")))
                                .help_on_hover(tr("Retorna à etapa anterior preservando a seleção, os recortes e as análises válidas. Aguarde o processamento em andamento para navegar."))
                                .clicked()
                        {
                            let target = if self.count() == 0 { 0 } else { self.step - 1 };
                            self.go(target);
                        }
                        if !self.errors.is_empty()
                            && ui
                                .soft_add(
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
        if !self.pages.is_empty()
            && ui
                .soft_add_enabled(!self.busy, egui::Button::new(tr("Adicionar arquivos")))
                .clicked()
        {
            self.dialog_import();
        }
    }
    fn file_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button(tr("Arquivo"), |ui| {
            ui.add_enabled_ui(!self.busy, |ui| {
                if ui.soft_button(tr("Adicionar arquivos")).clicked() {
                    ui.close();
                    self.dialog_import();
                }
                if ui.soft_button(tr("Abrir sessão")).clicked() {
                    ui.close();
                    self.open();
                }
                let label = if self.dirty {
                    tr("Salvar sessão ●")
                } else {
                    tr("Salvar sessão")
                };
                if ui
                    .soft_add_enabled(!self.pages.is_empty(), egui::Button::new(label))
                    .clicked()
                {
                    ui.close();
                    self.save();
                }
                if ui
                    .soft_add_enabled(
                        !self.history.is_empty(),
                        egui::Button::new(tr(format!("Desfazer ({})", self.history.len()))),
                    )
                    .clicked()
                {
                    ui.close();
                    self.undo();
                }
                if ui
                    .soft_add_enabled(
                        !self.redo_history.is_empty(),
                        egui::Button::new(tr("Refazer")),
                    )
                    .clicked()
                {
                    ui.close();
                    self.redo();
                }
                ui.separator();
                if ui.soft_button(tr("Nova sessão")).clicked() {
                    ui.close();
                    if self.allow_project_replacement() {
                        self.snapshot();
                        self.pages.clear();
                        self.settings = Settings::default();
                        self.session_path = None;
                        self.reset_project_state();
                        self.dirty = false;
                    }
                }
            });
        });
    }
    fn selection(&mut self, ui: &mut egui::Ui) {
        ui.heading(tr("Preparação de sinóticos para migração"));
        ui.label(
            RichText::new(tr(
                "Importe arquivos PDF, DOCX ou imagens para preparar as telas para o PI Vision. Os arquivos de origem são preservados.",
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
                .soft_show(ui, |ui| {
                    ui.set_min_width(ui.available_width() - 80.);
                    ui.vertical_centered(|ui| {
                        ui.horizontal(|ui| {
                            let badges = ["PDF", "DOCX", "PNG", "JPG", "TIFF"];
                            let badge_colors = [
                                palette().accent_alt,
                                palette().violet,
                                palette().accent,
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
                                    .soft_show(ui, |ui| {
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
                            ui.add_space(((ui.available_width()-190.)*0.5).max(0.));
                            if ui.soft_button(tr("Adicionar arquivos")).clicked() {self.dialog_import();}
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
            let r = ui.soft_input_enabled(
                !self.busy,
                egui::TextEdit::singleline(&mut self.range).margin(egui::Margin::symmetric(10, 6))
                    .hint_text("1, 3-5")
                    .desired_width(210.),
            ).help_on_hover(tr("Selecione pelas posições exibidas: 1, 3-5 inclui a primeira tela e as telas 3 a 5. A lista mostra o resultado da seleção."));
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
            let search_resp = ui.soft_input_enabled(
                !self.busy && !self.search_busy,
                egui::TextEdit::singleline(&mut self.search_query).margin(egui::Margin::symmetric(10, 6))
                    .hint_text(tr("Buscar texto no PDF ou DOCX…"))
                    .desired_width(240.),
            ).help_on_hover(tr("Digite um texto para localizar páginas do PDF ou figuras do DOCX. Pressione Enter ou Buscar; o filtro por nome é separado."));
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
                .soft_add_enabled(!self.search_matches.is_empty(), egui::Button::new(tr("← Anterior")))
                .help_on_hover(tr("Ir para a página correspondente anterior"))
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
                .soft_add_enabled(!self.search_matches.is_empty(), egui::Button::new(tr("Próximo →")))
                .help_on_hover(tr("Ir para a próxima página correspondente"))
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
                    .soft_small_button("×")
                    .help_on_hover(tr("Limpar busca"))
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
            ui.soft_input_enabled(
                true,
                egui::TextEdit::singleline(&mut self.filter)
                    .margin(egui::Margin::symmetric(10, 6))
                    .hint_text(tr("Filtrar pelo nome do arquivo ou página…"))
                    .desired_width(filter_w),
            )
            .help_on_hover(tr(
                "Filtra miniaturas pelo nome do arquivo ou número de página",
            ));
            if !self.filter.is_empty() {
                if ui
                    .soft_small_button("×")
                    .help_on_hover(tr("Limpar filtro"))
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
                                        palette().accent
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
                                .soft_show(ui, |ui| {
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
                                            ui.painter().circle_filled(badge_center, 10., palette().accent);
                                            let check_stroke = Stroke::new(2.0_f32, ui_kit::contrast_text(palette().accent));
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
                                            self.advance_workflow();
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
                                        response.help_on_hover(label_tip);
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
                            palette().accent,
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
                            .help_on_hover(tr(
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
                            .soft_add_enabled(
                                id + 1 < self.pages.len(),
                                egui::Button::new(tr("Próxima →")),
                            )
                            .help_on_hover(tr("Visualizar próxima página"))
                            .clicked()
                        {
                            nav_target = Some(id + 1);
                        }
                        if ui
                            .soft_add_enabled(id > 0, egui::Button::new(tr("← Anterior")))
                            .help_on_hover(tr("Visualizar página anterior"))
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
            self.workflow_reached = self.workflow_reached.max(1);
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
            .corner_radius(14.)
            .inner_margin(10.)
            .soft_show(ui, |ui| {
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
            .corner_radius(14.)
            .inner_margin(10.)
            .soft_show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if ui
                        .soft_add_enabled(pos > 0 && !self.busy, egui::Button::new("←"))
                        .help_on_hover("Alt+← / PgUp")
                        .clicked()
                    {
                        self.set_focus(ids[pos - 1]);
                    }
                    ui.label(
                        RichText::new(tr(format!("Tela {} de {}", pos + 1, ids.len()))).strong(),
                    );
                    if ui
                        .soft_add_enabled(pos + 1 < ids.len() && !self.busy, egui::Button::new("→"))
                        .help_on_hover("Alt+→ / PgDn")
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
            let confirmed = self
                .pages
                .iter()
                .filter(|p| p.selected && p.crop_confirmed())
                .count();
            ui.label(tr(format!(
                "{} de {} recortes conferidos",
                confirmed,
                self.count()
            )));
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
                        palette().accent,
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
            ui.label(tr("Barras da estação são retiradas automaticamente; o título do sinótico é preservado."))
                .help_on_hover(tr("Delimite o display real. A preparação reconhece as faixas da estação e mantém o título; confira na comparação se os limites do processo foram preservados."));
            ui.collapsing(tr("Precisão e inclinação"), |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("Unidade")).small().color(palette().muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui_kit::help_tip(
                        ui,
                        "Alterna a edição numérica entre pixels inteiros (px) e porcentagem (%)",
                    );
                        ui.soft_selectable_value(&mut self.crop_in_pixels, false, "%")
                            .help_on_hover(tr("Coordenadas em porcentagem (%)"));
                        ui.soft_selectable_value(&mut self.crop_in_pixels, true, "px")
                            .help_on_hover(tr("Coordenadas exatas em pixels (px)"));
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
                                        .soft_input_enabled(
                                            !self.busy,
                                            egui::DragValue::new(val)
                                                .speed(0.5)
                                                .range(min_v..=max_v)
                                                .suffix(" px"),
                                        )
                                        .help_on_hover(tr("Posição ou tamanho do recorte em pixels da origem. Arraste o valor ou clique para digitar; o recorte deve permanecer dentro da página."))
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
                                        .soft_input_enabled(
                                            !self.busy,
                                            egui::DragValue::new(&mut n)
                                                .speed(0.05)
                                                .fixed_decimals(2)
                                                .range(0.0..=100.0),
                                        )
                                        .help_on_hover(tr("Posição ou tamanho do recorte em porcentagem da página. X e Y indicam o canto superior esquerdo; largura e altura delimitam o conteúdo."))
                                        .changed()
                                    {
                                        *v = n / 100.;
                                    }
                                    ui.end_row();
                                }
                            });
                    }
                    if b != old {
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
                    let mut angle = self.pages[i].angle;
                    ui.label(tr("Correção manual da inclinação"));
                    if ui
                        .add_enabled_ui(!self.busy, |ui| {
                            ui_kit::gradient_value_slider(ui, &mut angle, -5.0..=5.0, 0.1, "°")
                                .help_on_hover(tr("Ajusta a inclinação da tela em graus. Use apenas se as linhas da origem estiverem inclinadas; a rotação reamostra a imagem e exige nova conferência do recorte."))
                        })
                        .inner
                        .changed()
                    {
                        self.snapshot_coalesced();
                        self.pages[i].angle = angle;
                        self.pages[i].manual_angle = true;
                        self.invalidate();
                    }
                }
            });
            if let Some(i) = self.focus {
                let old = self.pages[i].crop;
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .soft_add_enabled(
                            !self.busy && self.count() > 1,
                            egui::Button::new(tr("Copiar recorte para selecionadas")),
                        )
                        .help_on_hover(tr("Aplica o enquadramento proporcional desta tela às telas selecionadas. Confira as páginas com formatos ou margens diferentes antes de confirmar os recortes."))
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
                        .soft_add_enabled(!self.busy, egui::Button::new(tr("Usar página inteira")))
                        .help_on_hover(tr("Substitui o recorte atual pela página completa. Use quando a origem já contém apenas o sinótico; Ctrl+Z restaura o recorte anterior."))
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
                    if ui
                        .soft_selectable_label(self.draw == mode, tr(label))
                        .help_on_hover(tr(match mode {
                            None => "Arraste as alças para delimitar o display ou desenhe um novo recorte sobre a origem.",
                            Some(Kind::Value) => "Desenhe uma caixa em torno de uma leitura. O número precisa ser reconhecido ou corrigido antes da retirada automática; a unidade é preservada.",
                            _ => "Desenhe sobre a área que deve ser preservada. Essa proteção impede a limpeza dos pixels e pode ser desfeita com Ctrl+Z.",
                        }))
                        .clicked()
                    {
                        self.draw = mode;
                        self.drag = None;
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

    fn region_editor(&mut self, ui: &mut egui::Ui) {
        if let (Some(i), Some(r)) = (self.focus, self.selected_region) {
            if r < self.pages[i].regions.len() {
                ui.add_space(4.);
                let resp = egui::Frame::new()
                    .fill(palette().panel)
                    .stroke(Stroke::new(1.5_f32, palette().accent))
                    .corner_radius(6.)
                    .inner_margin(8.)
                    .soft_show(ui, |ui| {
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
                                    .soft_small_button("×")
                                    .help_on_hover(tr("Fechar edição da região (Esc)"))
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
                        let text_resp = ui.text_edit_singleline(&mut reg.text).help_on_hover(tr("Corrige o texto reconhecido nesta região. A planilha de tags usa o texto corrigido; a retirada da leitura exige confirmação numérica."));
                        if text_resp.has_focus() {self.elements.keyboard=false;}
                        let text_changed = text_resp.changed();
                        if text_resp.lost_focus() {
                            self.text_edit_session = None;
                        }
                        changed |= text_changed;
                        egui::ComboBox::from_id_salt("region-kind")
                            .selected_text(tr(reg.kind.name()))
                            .soft_show_ui(ui, |ui| {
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
                                        .soft_selectable_value(&mut reg.kind, k, tr(k.name()))
                                        .changed();
                                }
                            }).response.help_on_hover(tr("Corrige a classificação da região. Tags, unidades, rótulos e áreas Proteger são preservados; leituras confirmadas e indicadores operacionais seguem a limpeza automática."));
                        if prev_kind != Kind::Value && reg.kind == Kind::Value {
                            reg.remove = true;
                        }
                        if prev_kind != Kind::Status && reg.kind == Kind::Status {
                            reg.remove = true;
                        }
                        if reg.kind == Kind::Unit {
                            ui.label(tr("Unidade sempre preservada no sinótico e na planilha."));
                        }
                        if reg.kind == Kind::Value {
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
                                                    .soft_button(tr("Separar número e unidade"))
                                                    .help_on_hover(tr(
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
                                                        let unit_reg = reg.split_reading(parsed.numeric_text, unit_str, nb, ub);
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
                                        .soft_add_enabled(
                                            !self.busy,
                                            egui::Button::new(tr("Reconhecer texto (OCR)")),
                                        )
                                        .help_on_hover(tr(
                                            "Executa OCR local na caixa selecionada para preencher e validar o valor.",
                                        ))
                                        .clicked()
                                {
                                    self.busy = true;
                                    self.foreground_ocr = true;
                                    self.progress = (0, 1, tr("Reconhecendo região selecionada"));
                                    self.cancel.store(false, Ordering::Relaxed);
                                    let _ = self.send_task(Task::RecognizeManualPatch {
                                        page_id: self.pages[i].id,
                                        source: self.pages[i].source.clone(),
                                        region_idx: r,
                                        region_uid: reg.uid,
                                        rect: reg.rect,
                                    });
                                }
                            }
                        } else if matches!(reg.kind, Kind::Status | Kind::Alarm) {
                            ui.label(tr("Indicadores operacionais reconhecidos são retirados automaticamente."));
                        }
                        if reg.review_choice == Some(ReviewChoice::Pending) || reg.blocks_export() {
                            let mut confirmed = reg.clone();
                            confirmed.manual = true;
                            confirmed.refresh_numeric_confirmation();
                            let valid = confirmed.confirm_analysis();
                            if ui.soft_add_enabled(valid && !self.busy, egui::Button::new(tr("Confirmar análise corrigida")))
                                .help_on_hover(tr("Conclui a correção desta pendência. Confira o texto e a caixa; leituras confirmadas seguem a limpeza automática e as unidades permanecem. Se indisponível, corrija o reconhecimento ou separe a unidade primeiro."))
                                .clicked() {
                                reg = confirmed;
                                changed = true;
                            }
                        }
                        if changed {
                            if reg.remove != self.pages[i].regions[r].remove {
                                reg.choose(if reg.remove {ReviewChoice::Remove}else{ReviewChoice::Keep});
                            }
                            reg.manual = true;
                            reg.refresh_numeric_confirmation();
                            reg.apply_operational_policy();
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
                            .soft_button(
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
        self.element_shortcuts(ctx);
        self.element_candidates(ctx);
        if self.diagnostics.smoke.is_none()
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
                && ctx.input_mut(|i| {
                    i.consume_key(egui::Modifiers::CTRL, egui::Key::Y)
                        || i.consume_key(
                            egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
                            egui::Key::Z,
                        )
                })
            {
                self.redo();
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Enter)) {
                self.advance_workflow();
            }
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
        if !self.show_about && !self.confirm_close {
            help_ui::handle_shortcuts(ctx, &mut self.show_help);
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            if self.confirm_close {
                self.confirm_close = false;
            } else if self.show_about {
                self.show_about = false;
            } else if self.busy {
                // Escape never interrupts a running job; use the "Cancelar" button.
            } else if self.thumb_zoom.is_some() {
                self.thumb_zoom = None;
            } else if self.expanded.is_some() {
                self.expanded = None;
            } else if self.show_errors {
                self.show_errors = false;
            } else if self.draw.is_some() || self.drag.is_some() || self.crop_drag.is_some() {
                if let Some((_, init)) = self.crop_drag.take() {
                    // Abort an in-progress crop drag: put the crop back exactly as it was.
                    if let Some(page) = self.focus.and_then(|i| self.pages.get_mut(i)) {
                        page.crop = init;
                    }
                }
                self.draw = None;

                self.drag = None;
            } else if self.selected_region.is_some() || self.highlighted_bbox.is_some() {
                self.selected_region = None;
                self.highlighted_bbox = None;
            }
        }
        self.top(ctx);
        self.footer(ctx);
        if matches!(self.step, 1 | 2) {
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
                                _ => {}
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
                3 => self.export_page(ui),
                _ => {}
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
                        if ui.soft_button(tr("Tentar miniaturas novamente")).clicked() {
                            self.thumbs.retain(|_, texture| texture.is_some());
                            self.lru.retain(|id| self.thumbs.contains_key(id));
                            self.visible_thumbs.clear();
                            self.set_notice(
                                tr("Tentando novamente as miniaturas que falharam."),
                                NoticeKind::Info,
                            );
                        }
                        if ui.soft_button(tr("Limpar avisos")).clicked() {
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
                        if ui.soft_button(tr("Continuar trabalhando")).clicked() {
                            self.confirm_close = false;
                        }
                        if self.busy {
                            if ui.soft_button(tr("Cancelar processamento")).clicked() {
                                self.cancel.store(true, Ordering::Relaxed);
                                self.confirm_close = false;
                            }
                        } else {
                            if ui.soft_button(tr("Salvar e fechar")).clicked() {
                                self.save();
                                if !self.dirty {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                            }
                            if ui.soft_button(tr("Fechar sem salvar")).clicked() {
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
        if self.diagnostics.smoke.is_some() {
            self.capture_ui_smoke(ctx);
        }
        if ctx.input(|i| i.pointer.any_released()) {
            self.undo_coalescing.reset();
        }
        if let Some(path) = self.diagnostics.screenshot.clone() {
            if !self.busy
                && !self.preview_inflight
                && self.preview_due.is_none()
                && !self.diagnostics.capture_sent
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                self.diagnostics.capture_sent = true;
            }
            for event in ctx.input(|i| i.events.clone()) {
                if let egui::Event::Screenshot { image, .. } = event {
                    if let Err(error) = app_smoke::save_rgba_screenshot(&path, &image) {
                        self.error(format!("Falha ao salvar captura de tela: {error}"));
                    }
                    self.diagnostics.screenshot = None;
                    self.diagnostics.capture_sent = false;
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
