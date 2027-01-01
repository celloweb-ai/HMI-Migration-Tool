use crate::localization::tr;
use crate::ui_kit::{ComboExt, FrameExt, HoverHelp, NeumorphicUi};
#[path = "app_cache_ui.rs"]
mod app_cache_ui;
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
#[path = "app_review_editor.rs"]
mod app_review_editor;
#[path = "app_review_problems.rs"]
mod app_review_problems;
#[path = "app_review_ui.rs"]
mod app_review_ui;
#[path = "app_review_workspace.rs"]
mod app_review_workspace;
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
#[cfg(test)]
#[path = "app_review_workspace_tests.rs"]
mod review_workspace_tests;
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
    shell: ShellState,
    project: ProjectState,
    flow: WorkflowState,
    selection: PageSelection,
    search: PageSearch,
    thumbnails: Thumbnails,
    worker: WorkerState,
    preview: PreviewState,
    views: DisplayViews,
    crop: CropState,
    review: ReviewState,
    history: EditHistory,
    feedback: Feedback,
    export: ExportState,
    cache: ProjectCache,
}

struct ShellState {
    show_help: bool,
    help: help_ui::HelpState,
    preferences: Preferences,
    preferences_path: Option<PathBuf>,
    show_about: bool,
    app_icon: TextureHandle,
    diagnostics: app_smoke::Diagnostics,
    confirm_close: bool,
    demo_temp_paths: Vec<PathBuf>,
}

#[derive(Default)]
struct ProjectState {
    pages: Vec<Page>,
    settings: Settings,
    session_path: Option<PathBuf>,
    session_revisions: HashMap<PathBuf, crate::session::DiskRevision>,
    dirty: bool,
    saved_content: Option<[u8; 32]>,
    content_rev: u64,
}

#[derive(Default)]
struct WorkflowState {
    step: usize,
    reached: usize,
    paint_checks: std::cell::RefCell<Option<app_workflow::PaintChecks>>,
    limit_cache: std::cell::Cell<Option<([u8; 32], usize)>>,
    review_validation: Option<worker::ValidatedReview>,
    validation_request: Option<u64>,
    preparation: app_preparation::Preparation,
}

#[derive(Default)]
struct PageSelection {
    focus: Option<usize>,
    range: String,
    range_error: String,
    filter: String,
    scroll_to_page: Option<usize>,
}

#[derive(Default)]
struct PageSearch {
    query: String,
    last_query: String,
    matches: Vec<usize>,
    position: usize,
    busy: bool,
    revision: u64,
}

impl PageSearch {
    /// Keep what the operator typed, but reject results for the previous request.
    fn discard_results(&mut self) {
        *self = Self {
            query: std::mem::take(&mut self.query),
            revision: self.revision.wrapping_add(1),
            ..Self::default()
        };
    }
}

#[derive(Default)]
struct Thumbnails {
    images: HashMap<usize, Option<TextureHandle>>,
    revisions: HashMap<usize, worker::ImageRevision>,
    lru: VecDeque<usize>,
    visible: Vec<usize>,
    pending_zoom: Option<(usize, Instant)>,
    zoom: Option<usize>,
    zoom_texture: Option<(usize, worker::ImageRevision, TextureHandle)>,
    zoom_loading: Option<usize>,
    zoom_view: crate::viewer::ViewState,
}

impl Thumbnails {
    fn discard_requests(&mut self) {
        self.pending_zoom = None;
        self.zoom_loading = None;
        // Only missing keys need new requests. A cached None is a completed error.
        self.visible.clear();
    }
}

struct WorkerState {
    tx: worker::TaskSender,
    rx: worker::MessageReceiver,
    project_generation: u64,
    pending_import: Option<(bool, Option<&'static str>)>,
    cancel: Arc<AtomicBool>,
    busy: bool,
    foreground_ocr: bool,
    foreground_ocr_progress: crate::ocr::progress::Progress,
    progress: (usize, usize, String),
    failures: u8,
}

#[derive(Default)]
struct PreviewState {
    original: Option<TextureHandle>,
    source_version: Option<SourceVersion>,
    geometry: Option<crate::processing::ImageGeometry>,
    cleaned: Option<TextureHandle>,
    comparison_original: Option<TextureHandle>,
    error: String,
    diagnostics: String,
    qa: Option<crate::experion_theme::QaGateReport>,
    filters: Vec<String>,
    pixels: Option<Arc<image::DynamicImage>>,
    revision: u64,
    inflight: bool,
    due: Option<Instant>,
}

impl PreviewState {
    // A successful render can include technical notes for the diagnostics panel.
    // They are not errors and never describe a subsequent revision.
    fn rendered(&mut self, diagnostics: String) {
        self.error.clear();
        self.diagnostics = diagnostics;
    }
    /// A focus change invalidates the images and their source as a unit. The
    /// worker may still be finishing the previous preview on the same channel.
    fn clear_images(&mut self) {
        *self = Self {
            revision: self.revision,
            due: self.due,
            inflight: self.inflight,
            ..Self::default()
        };
    }
}

struct DisplayViews {
    original: crate::viewer::ViewState,
    normalized: crate::viewer::ViewState,
    expanded_view: crate::viewer::ViewState,
    expanded: Option<bool>,
    comparison: bool,
    synced: bool,
    split: f32,
    comparison_view: crate::viewer::ViewState,
}

#[derive(Default)]
struct CropBatch {
    total: usize,
    applied: usize,
    inconclusive: usize,
    failures: usize,
    first_problem: Option<String>,
}

struct CropState {
    drag: Option<Pos2>,
    resize: Option<(CropHandle, BoxN)>,
    in_pixels: bool,
    snapshot_pending: bool,
    batch: CropBatch,
}

#[derive(Default)]
struct ReviewState {
    selected_region: Option<usize>,
    highlighted_bbox: Option<BoxN>,
    elements: app_elements::ElementReview,
    workspace: app_review_workspace::Workspace,
}

#[derive(Default)]
struct EditHistory {
    undo: crate::history::History,
    redo: crate::history::History,
    coalescing: crate::history::Coalescer,
    text_edit_session: Option<(usize, usize)>,
}

#[derive(Default)]
struct Feedback {
    notice: String,
    notice_kind: NoticeKind,
    errors: Vec<String>,
    show_errors: bool,
}

#[derive(Default)]
struct ExportState {
    report: Option<ExportReport>,
    last_error: Option<String>,
    cached_current: Option<([u8; 32], bool)>,
}

#[derive(Default)]
struct ProjectCache {
    has_inventory: Option<(u64, bool)>,
    tag_count: Option<(u64, usize, usize)>,
    tag_rows: Option<(u64, usize, Arc<Vec<export::TagRow>>)>,
    tag_geometry: Option<crate::processing::ImageGeometry>,
    source_exists: HashMap<PathBuf, (bool, Instant)>,
}

impl Default for DisplayViews {
    fn default() -> Self {
        Self {
            original: Default::default(),
            normalized: Default::default(),
            expanded_view: Default::default(),
            expanded: None,
            comparison: false,
            synced: true,
            split: 0.5,
            comparison_view: Default::default(),
        }
    }
}

impl Default for CropState {
    fn default() -> Self {
        Self {
            drag: None,
            resize: None,
            in_pixels: true,
            snapshot_pending: false,
            batch: CropBatch::default(),
        }
    }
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
        app.shell.preferences_path = Some(preferences_path);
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
            shell: ShellState {
                preferences,
                preferences_path: None,
                show_about: false,
                app_icon,
                diagnostics: app_smoke::Diagnostics::new(screenshot),
                show_help: false,
                help: Default::default(),
                confirm_close: false,
                demo_temp_paths: Vec::new(),
            },
            project: Default::default(),
            flow: Default::default(),
            selection: Default::default(),
            search: Default::default(),
            thumbnails: Default::default(),
            worker: WorkerState {
                tx,
                rx,
                cancel,
                project_generation: 0,
                pending_import: None,
                busy: false,
                foreground_ocr: false,
                foreground_ocr_progress: Default::default(),
                progress: Default::default(),
                failures: 0,
            },
            preview: Default::default(),
            views: Default::default(),
            crop: Default::default(),
            review: Default::default(),
            history: Default::default(),
            feedback: Feedback {
                notice: tr("Adicione documentos ou arraste os arquivos para esta janela."),
                ..Default::default()
            },
            export: Default::default(),
            cache: Default::default(),
        }
    }
    fn preferences_controls(&mut self, ui: &mut egui::Ui) {
        let before = self.shell.preferences.clone();
        ui.horizontal(|ui| {
            ui.label(tr("Idioma"));
            // The preferences menu already owns the popup. A nested combo
            // can close it before the selected value reaches this frame.
            for (language, label) in [
                (Language::Portuguese, "Português (Brasil)"),
                (Language::English, "English (US)"),
            ] {
                ui.soft_selectable_value(&mut self.shell.preferences.language, language, label)
                    .help_on_hover(tr("Alterar idioma da interface (pt-BR / en-US)"));
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr("Tema"));
            ui.soft_selectable_value(&mut self.shell.preferences.theme, Theme::Light, tr("Claro"))
                .help_on_hover(tr("Alternar para o tema claro"));
            ui.soft_selectable_value(&mut self.shell.preferences.theme, Theme::Dark, tr("Escuro"))
                .help_on_hover(tr("Alternar para o tema escuro"));
        });
        self.cache_controls(ui);
        if before != self.shell.preferences {
            self.shell.preferences.apply(ui.ctx());
            // The header was painted before the selection in this frame.
            ui.ctx().request_repaint();
            if let Some(path) = &self.shell.preferences_path {
                if let Err(error) = self.shell.preferences.save(path) {
                    self.error(format!("Não foi possível salvar as preferências: {error}"));
                }
            }
        }
    }
    fn about(&mut self, ctx: &egui::Context) {
        if !self.shell.show_about || self.shell.confirm_close {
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
                    ui.add(
                        egui::Image::new(&self.shell.app_icon).fit_to_exact_size(Vec2::splat(88.)),
                    );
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
                ui.label(
                    RichText::new(tr(
                        "Idioma, tema e armazenamento local estão em Preferências.",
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
                    self.shell.show_about = false;
                }
            });
    }
    fn selected(&self) -> Vec<Page> {
        selected_pages(&self.project.pages)
    }
    fn count(&self) -> usize {
        self.project.pages.iter().filter(|p| p.selected).count()
    }
    fn focus_region(&mut self, page_idx: usize, reg_idx: usize) {
        if let Some((rect, uid)) = self
            .project
            .pages
            .get(page_idx)
            .and_then(|p| p.regions.get(reg_idx))
            .map(|r| (r.rect, r.uid))
        {
            if (self.selection.focus != Some(page_idx)
                || self
                    .review
                    .workspace
                    .adjustment
                    .as_ref()
                    .is_some_and(|d| d.dirty())
                || self
                    .review
                    .workspace
                    .draft
                    .as_ref()
                    .is_some_and(|d| d.value.uid != uid))
                && self.guard_review(app_review_workspace::Action::Region(page_idx, uid))
            {
                return;
            }
            if self.selection.focus != Some(page_idx) {
                self.set_focus(page_idx);
            }
            if self.selection.focus != Some(page_idx) {
                return;
            }
            self.review.selected_region = Some(reg_idx);
            self.review.elements.selected_uid = Some(uid);
            self.review.highlighted_bbox = Some(rect);
            self.open_region_draft(page_idx, reg_idx);
            self.align_region_views(rect);
            if self.preview.geometry.is_none() {
                self.review.elements.pending_focus = Some(uid);
            }
        }
    }
    fn align_region_views(&mut self, rect: BoxN) {
        self.views
            .original
            .focus_on(Vec2::new(rect.x + rect.w / 2., rect.y + rect.h / 2.));
        if let Some(mapped) = self
            .preview
            .geometry
            .and_then(|geometry| geometry.map_rect(rect))
        {
            let center = Vec2::new(mapped.x + mapped.w / 2., mapped.y + mapped.h / 2.);
            self.views.normalized.focus_on(center);
            self.views.comparison_view.focus_on(center);
        }
    }
    fn set_preview_geometry(&mut self, geometry: Option<crate::processing::ImageGeometry>) {
        if self.preview.geometry != geometry {
            self.views.normalized.invalidate_alignment();
        }
        self.preview.geometry = geometry;
    }
    fn align_pending_region(&mut self) {
        if self.preview.geometry.is_none() {
            return;
        }
        if let Some((page, rect)) = self.review.elements.pending_bounds.take() {
            if self.selection.focus == Some(page) {
                self.align_region_views(rect);
            }
        }
        let Some(uid) = self.review.elements.pending_focus.take() else {
            return;
        };
        if let Some(rect) = self
            .selection
            .focus
            .and_then(|p| self.project.pages.get(p))
            .and_then(|p| p.regions.iter().find(|r| r.uid == uid))
            .map(|r| r.rect)
        {
            self.align_region_views(rect);
        }
    }
    fn invalidate(&mut self) {
        self.invalidate_view();
        self.project.dirty = true;
    }
    fn invalidate_view(&mut self) {
        if let Some(page) = self
            .selection
            .focus
            .and_then(|id| self.project.pages.get_mut(id))
        {
            page.touch_review();
        }
        self.flow.preparation.dirty = true;
        self.preview_only();
        self.bump_content();
    }
    fn bump_content(&mut self) {
        self.invalidate_paint_checks();
        if self.flow.step == 0 {
            // All selection paths (range, grid and zoom) commit via bump_content.
            self.review.workspace.returning = None;
            self.invalidate_preparation_validation();
            self.flow.validation_request = None;
            self.flow.preparation.dirty = true;
        }
        self.review.workspace.problem_cache = None;
        self.project.content_rev = self.project.content_rev.wrapping_add(1);
    }
    fn tag_count(&mut self, index: usize) -> usize {
        if self
            .cache
            .tag_count
            .as_ref()
            .is_none_or(|(rev, i, _)| *rev != self.project.content_rev || *i != index)
        {
            self.cache.tag_count = Some((
                self.project.content_rev,
                index,
                export::tag_names(&self.project.pages[index]).count(),
            ));
        }
        self.cache
            .tag_count
            .as_ref()
            .map_or(0, |(_, _, count)| *count)
    }
    fn tag_rows(&mut self, index: usize) -> Arc<Vec<export::TagRow>> {
        let geometry = self.preview.geometry;
        if self
            .cache
            .tag_rows
            .as_ref()
            .is_none_or(|(rev, i, _)| *rev != self.project.content_rev || *i != index)
            || self.cache.tag_geometry != geometry
        {
            self.cache.tag_geometry = geometry;
            self.cache.tag_rows = Some((
                self.project.content_rev,
                index,
                Arc::new(geometry.map_or_else(Vec::new, |g| {
                    export::output_tags(&self.project.pages[index], &g)
                })),
            ));
        }
        Arc::clone(
            &self
                .cache
                .tag_rows
                .as_ref()
                .expect("Tag rows were initialized")
                .2,
        )
    }
    fn has_selected_inventory_cached(&mut self) -> bool {
        let rev = self.project.content_rev;
        if self.cache.has_inventory.is_none_or(|(r, _)| r != rev) {
            let has = self
                .project
                .pages
                .iter()
                .filter(|p| p.selected)
                .any(|p| p.analyzed && !p.regions.is_empty());
            self.cache.has_inventory = Some((rev, has));
        }
        self.cache.has_inventory.map(|(_, v)| v).unwrap_or(false)
    }
    fn source_exists_cached(&mut self, path: &std::path::Path) -> bool {
        let now = Instant::now();
        if let Some((exists, at)) = self.cache.source_exists.get(path) {
            if now.duration_since(*at) < Duration::from_secs(2) {
                return *exists;
            }
        }
        if self.cache.source_exists.len() > 256 {
            self.cache.source_exists.clear();
        }
        let exists = path.exists();
        self.cache
            .source_exists
            .insert(path.to_path_buf(), (exists, now));
        exists
    }

    fn set_focus(&mut self, i: usize) {
        if self.selection.focus != Some(i)
            && self.guard_review(app_review_workspace::Action::Focus(i))
        {
            return;
        }
        self.change_page(i);
    }
    // Also used by read-only inspection of the candidates of the current
    // station rule. That operation stays inside the same settings draft.
    fn change_page(&mut self, i: usize) {
        if i >= self.project.pages.len() {
            return;
        }
        if self.selection.focus != Some(i) {
            self.review.workspace.deferred_problem = None;
            self.cancel_crop_gesture();
            self.worker.failures = 0;
            let _ = self.send_task(Task::PrioritizePreparation(i));
            self.review.elements = self.review.elements.for_next_page();
            self.review.workspace.draft = None;
            self.history.coalescing.reset();
            self.selection.focus = Some(i);
            self.preview.clear_images();
            self.review.selected_region = None;
            self.review.highlighted_bbox = None;
            self.views.original.fit();
            self.views.normalized.fit();
            self.views.comparison_view.fit();
            self.views.expanded_view.fit();
            self.preview_only();
        }
    }
    fn go(&mut self, step: usize) {
        if step != self.flow.step && self.guard_review(app_review_workspace::Action::Step(step)) {
            return;
        }
        self.invalidate_paint_checks();
        self.flow.limit_cache.set(None);
        if !self.navigation_allowed(step) {
            self.set_notice(self.transition_reason(step), NoticeKind::Warning);
            return;
        }
        if self.flow.step != step {
            self.cancel_crop_gesture();
            self.worker.failures = 0;
            self.history.coalescing.reset();
            if self.flow.step == 2 {
                self.invalidate_preparation_validation();
                self.flow.validation_request = None;
                self.review.workspace.deferred_problem = None;
                self.clear_candidate_focus();
                self.review.workspace.adjustment = None;
                self.review.workspace.rule_preview = None;
            }
            self.flow.step = step;
            self.review.workspace.draft = None;
            self.views.original.fit();
            self.views.normalized.fit();
            self.views.comparison_view.fit();
            self.preview.cleaned = None;
            self.preview.geometry = None;
            self.preview.comparison_original = None;
            self.preview.qa = None;
            self.preview.filters.clear();
            self.review.selected_region = None;
            self.review.highlighted_bbox = None;
            self.thumbnails.pending_zoom = None;
            if step == 2 {
                self.reset_review_presentation();
            }
            self.preview_only();
        }
        if step == 2 {
            self.start_preparation(false);
        }
    }
    fn send_task(&mut self, task: Task) -> bool {
        if self
            .worker
            .tx
            .send((self.worker.project_generation, task))
            .is_ok()
        {
            return true;
        }
        self.worker.busy = false;
        self.preview.inflight = false;
        self.search.busy = false;
        self.thumbnails.zoom_loading = None;
        self.error(tr(
            "Não foi possível enviar a tarefa ao processamento. Tente novamente.",
        ));
        false
    }
    fn dispatch(&mut self, task: Task) {
        if self.worker.busy {
            return;
        }
        self.worker.cancel.store(false, Ordering::Relaxed);
        self.crop.snapshot_pending = matches!(&task, Task::AutoCrop(_));
        self.crop.batch = CropBatch::default();
        if let Task::AutoCrop(pages) = &task {
            self.crop.batch.total = pages.len();
        }
        self.worker.foreground_ocr = matches!(&task, Task::RecognizeDraft { .. });
        self.worker.foreground_ocr_progress = Default::default();
        self.worker.busy = true;
        self.worker.progress = (0, 1, tr("Preparando…"));
        self.send_task(task);
    }
    fn import(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() || self.worker.busy {
            return;
        }
        if self.guard_review(app_review_workspace::Action::Import(paths.clone())) {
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
            .project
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
        let start = if replace { 0 } else { self.project.pages.len() };
        self.worker.pending_import = Some((replace, warn));
        self.dispatch(Task::Import(
            chosen,
            start,
            if replace { 0 } else { self.project.pages.len() },
        ));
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
        let path = crate::preferences::unique_temp_path(&std::env::temp_dir().join("hmi-demo"))
            .with_extension("jpg");
        match crate::preferences::write_new(&path, include_bytes!("../assets/Demo_Separacao.jpg")) {
            Ok(()) => {
                if !self.shell.demo_temp_paths.contains(&path) {
                    self.shell.demo_temp_paths.push(path.clone());
                }
                self.import(vec![path]);
            }
            Err(error) => self.error(error.to_string()),
        }
    }
    fn open_thumb_zoom(&mut self, i: usize) {
        if i >= self.project.pages.len() {
            return;
        }
        self.set_focus(i);
        self.thumbnails.zoom = Some(i);
        self.thumbnails.zoom_view.fit();
        if self
            .thumbnails
            .zoom_texture
            .as_ref()
            .is_none_or(|(id, key, _)| {
                *id != i || *key != worker::image_revision(&self.project.pages[i].source)
            })
            && self.thumbnails.zoom_loading != Some(i)
        {
            self.thumbnails.zoom_loading = Some(i);
            let _ = self.send_task(Task::LoadZoom(i, self.project.pages[i].source.clone()));
        }
    }
    fn run_search(&mut self) {
        let q = self.search.query.trim().to_owned();
        if q.is_empty() || self.project.pages.is_empty() {
            self.search.matches.clear();
            self.search.last_query.clear();
            self.search.position = 0;
            return;
        }
        self.search.busy = true;
        self.search.position = 0;
        let _ = self.send_task(Task::SearchText(
            self.project.pages.clone(),
            q,
            self.search.revision,
        ));
    }
    fn jump_to_match(&mut self, pos: usize) {
        if self.search.matches.is_empty() {
            return;
        }
        let idx = pos % self.search.matches.len();
        self.search.position = idx;
        let page_id = self.search.matches[idx];
        if page_id >= self.project.pages.len() {
            return;
        }
        self.selection.filter.clear();
        self.set_focus(page_id);
        self.selection.scroll_to_page = Some(page_id);
    }
    pub(super) fn set_notice(&mut self, msg: String, kind: NoticeKind) {
        self.feedback.notice = msg;
        self.feedback.notice_kind = kind;
    }
    pub(super) fn error(&mut self, s: String) {
        self.set_notice(s.clone(), NoticeKind::Warning);
        if self.feedback.errors.contains(&s) {
            return;
        }
        self.feedback.errors.push(s);
        if self.feedback.errors.len() > 200 {
            self.feedback.errors.remove(0);
        }
    }
    /// The worker thread died (panic) or its channel closed: unblock the UI and restart it so
    /// the window never stays stuck in `busy` and can still be closed normally.
    fn recover_worker(&mut self, ctx: &egui::Context) {
        self.interrupt_preparation();
        self.crop.snapshot_pending = false;
        self.review.workspace.validation_job = None;
        self.flow.validation_request = None;
        self.review.workspace.ocr = None;
        self.worker.pending_import = None;
        self.worker.foreground_ocr = false;
        self.worker.foreground_ocr_progress = Default::default();
        self.worker.progress = Default::default();
        self.thumbnails.pending_zoom = None;
        self.thumbnails.images.retain(|_, image| image.is_some());
        self.worker.busy = false;
        self.search.busy = false;
        self.preview.inflight = false;
        self.thumbnails.zoom_loading = None;
        self.worker.cancel.store(false, Ordering::Relaxed);
        if self.worker.failures == 0 {
            self.thumbnails.visible.clear();
        }
        let (tx, rx) = worker::start(ctx.clone(), self.worker.cancel.clone());
        self.worker.tx = tx;
        self.worker.rx = rx;
        self.worker.failures = self.worker.failures.saturating_add(1);
        if self.worker.failures >= 2 {
            self.preview.due = None;
            self.cancel_analysis();
            self.error(tr("O processamento falhou novamente. A repetição automática foi suspensa. Tente novamente."));
        } else {
            self.error(tr(
                "O processamento em segundo plano foi interrompido e reiniciado.",
            ));
            self.preview_only();
        }
    }
    fn receive(&mut self, ctx: &egui::Context) {
        loop {
            let msg = match self.worker.rx.try_recv() {
                Ok((generation, msg)) => {
                    if generation != self.worker.project_generation {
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
            if matches!(
                &msg,
                Message::Preview(_, Ok(_))
                    | Message::Prepared(_, _, _, Ok(_))
                    | Message::Imported(..)
                    | Message::Finished
                    | Message::Exported(Ok(_))
            ) {
                self.worker.failures = 0;
            }
            if !matches!(
                &msg,
                Message::Progress(..)
                    | Message::OcrProgress(..)
                    | Message::DraftProgress(..)
                    | Message::Thumbnail(..)
                    | Message::ZoomLoaded(..)
            ) {
                self.invalidate_paint_checks();
                crate::ocr::invalidate_recognition_identity();
                self.review.workspace.problem_cache = None;
            }
            match msg {
                Message::Imported(mut pages, errors) => {
                    self.worker.busy = false;
                    let Some((replace, warning)) = self.worker.pending_import.take() else {
                        continue;
                    };
                    let total = pages.len().saturating_add(if replace {
                        0
                    } else {
                        self.project.pages.len()
                    });
                    if pages.is_empty()
                        || self.worker.cancel.load(Ordering::Relaxed)
                        || total > crate::session::MAX_PAGES
                    {
                        for error in errors {
                            self.error(error);
                        }
                        if total > crate::session::MAX_PAGES {
                            self.error(tr("Projeto excede 10.000 páginas"));
                        }
                        if self.worker.cancel.load(Ordering::Relaxed) {
                            self.set_notice(
                                tr("Importação cancelada. O projeto anterior foi mantido."),
                                NoticeKind::Info,
                            );
                        }
                        continue;
                    }
                    self.snapshot();
                    if replace {
                        self.project.pages.clear();
                        self.project.session_path = None;
                        self.reset_project_state();
                    }
                    let old = self.project.pages.len();
                    for p in &mut pages {
                        p.selected = false;
                    }
                    self.project.pages.append(&mut pages);
                    for (idx, p) in self.project.pages.iter_mut().enumerate() {
                        p.id = idx;
                    }
                    self.selection.range = range_text(&self.project.pages);
                    self.selection.range_error.clear();
                    self.worker.busy = false;
                    // The header derives guidance from the current selection and step.
                    // Clear the old prompt before navigation can emit a new warning.
                    if let Some(msg) = warning {
                        self.set_notice(tr(msg), NoticeKind::Warning);
                    } else {
                        self.set_notice(String::new(), NoticeKind::Info);
                    }
                    self.go(0);
                    self.thumbnails.visible.clear();
                    self.bump_content();
                    if self.selection.focus.is_none() && !self.project.pages.is_empty() {
                        self.set_focus(old.min(self.project.pages.len() - 1));
                    }
                    for e in errors {
                        self.error(e);
                    }
                }
                Message::Thumbnail(id, source, revision, result) => {
                    if self
                        .project
                        .pages
                        .get(id)
                        .is_none_or(|p| p.source != source)
                    {
                        continue;
                    }
                    if !self.thumbnails.visible.contains(&id) {
                        continue;
                    }
                    if revision != self.refresh_image_revision(id, &source) {
                        self.thumbnails.visible.clear();
                        continue;
                    }
                    self.thumbnails.revisions.insert(id, revision);
                    match result {
                        Ok(img) => {
                            let tex = ctx.load_texture(
                                format!("thumb-{id}"),
                                img,
                                egui::TextureOptions::LINEAR,
                            );
                            self.thumbnails.images.insert(id, Some(tex));
                        }
                        Err(e) => {
                            self.thumbnails.images.insert(id, None);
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
                    self.thumbnails.lru.retain(|old| *old != id);
                    self.thumbnails.lru.push_back(id);
                    self.trim_thumbnails();
                }
                Message::ZoomLoaded(id, source, revision, result) => {
                    if self.thumbnails.zoom_loading != Some(id) {
                        continue;
                    }
                    self.thumbnails.zoom_loading = None;
                    if self.thumbnails.zoom == Some(id)
                        && self
                            .project
                            .pages
                            .get(id)
                            .is_some_and(|p| p.source == source)
                    {
                        if revision != self.refresh_image_revision(id, &source) {
                            self.open_thumb_zoom(id);
                            continue;
                        }
                        match result {
                            Ok(img) => {
                                self.thumbnails.zoom_texture = Some((
                                    id,
                                    revision,
                                    texture(ctx, &format!("thumb-zoom-{id}"), img),
                                ));
                            }
                            Err(e) => {
                                if self.thumbnails.zoom == Some(id) {
                                    self.thumbnails.zoom = None;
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
                    if rev != self.search.revision {
                        continue;
                    }
                    let matches: Vec<usize> = matches
                        .into_iter()
                        .filter(|idx| *idx < self.project.pages.len())
                        .collect();
                    self.search.busy = false;
                    self.search.last_query = query;
                    self.search.matches = matches;
                    self.search.position = 0;
                    if self.search.matches.is_empty() {
                        self.set_notice(
                            tr("Nenhum resultado encontrado para a busca no documento."),
                            NoticeKind::Warning,
                        );
                    } else {
                        let total = self.search.matches.len();
                        self.jump_to_match(0);
                        self.set_notice(
                            tr(format!("{total} página(s) encontrada(s) na busca.")),
                            NoticeKind::Success,
                        );
                    }
                }
                Message::Preview(rev, result) => {
                    self.preview.inflight = false;
                    if rev != self.preview.revision {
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
                            if let Some(version) = source_version {
                                if self
                                    .selection
                                    .focus
                                    .and_then(|i| self.project.pages.get(i))
                                    .and_then(|p| p.source.version().ok())
                                    != Some(version)
                                {
                                    self.invalidate_view();
                                    continue;
                                }
                            }
                            self.set_preview_geometry(geometry);
                            // OCR and its pixels belong to this exact revision. Apply both together;
                            // an independent Updated message would invalidate and discard the image.
                            if let Some(page) =
                                analyzed_page.filter(|_| self.review.workspace.adjustment.is_none())
                            {
                                if let Some(current) = self
                                    .selection
                                    .focus
                                    .and_then(|i| self.project.pages.get_mut(i))
                                {
                                    if current.id == page.id && current.source == page.source {
                                        *current = *page;
                                        self.project.dirty = true;
                                        self.bump_content();
                                    }
                                }
                            }
                            self.preview.comparison_original = comparison_original
                                .map(|image| texture(ctx, "comparison-before", image));
                            if self.preview.original.is_none()
                                || self.preview.pixels.is_none()
                                || self.preview.source_version != source_version
                            {
                                self.preview.pixels = Some(a.pixels);
                                self.preview.original =
                                    Some(texture(ctx, "preview-before", a.image));
                                self.preview.source_version = source_version;
                            }
                            self.preview.cleaned =
                                b.map(|image| texture(ctx, "preview-after", image));
                            self.preview.rendered(warning);
                            self.preview.qa = qa_gate;
                            self.preview.filters = filters_applied;
                            self.align_pending_region();
                        }
                        Err(e) => {
                            self.preview.clear_images();
                            self.preview.error = e;
                        }
                    }
                }
                Message::ControlCandidates(configuration, result) => {
                    self.worker.busy = false;
                    if let Some(d) = self.review.workspace.adjustment.as_ref() {
                        if configuration == self.rule_preview_key(&d.value) {
                            match result {
                                Ok(candidates) => {
                                    self.review.workspace.rule_preview =
                                        Some((configuration, candidates))
                                }
                                Err(e) => self.error(e),
                            }
                        }
                    }
                }
                Message::DraftRecognized {
                    request,
                    page_id,
                    region_uid,
                    rect,
                    source_version,
                    result,
                } => {
                    self.receive_draft_ocr(
                        request,
                        page_id,
                        region_uid,
                        rect,
                        source_version,
                        result,
                    );
                }
                Message::Prepared(ticket, id, input, result) => {
                    self.receive_prepared(ctx, ticket, id, input, result)
                }
                Message::PreparationStarted(ticket, id) => self.preparation_started(ticket, id),
                Message::PreparationPhase(ticket, id, phase) => {
                    self.preparation_phase(ticket, id, phase)
                }
                Message::OcrProgress(ticket, id, detail) => {
                    self.preparation_progress(ticket, id, detail)
                }
                Message::DraftProgress(request, detail) => {
                    if self
                        .review
                        .workspace
                        .ocr
                        .as_ref()
                        .is_some_and(|job| job.request == request)
                        && !self.worker.cancel.load(Ordering::Relaxed)
                    {
                        self.worker.foreground_ocr_progress.update(detail);
                    }
                }
                Message::FigureSuggested(id, source, old, result) => {
                    self.worker.busy = false;
                    if self.worker.cancel.load(Ordering::Relaxed)
                        || !self
                            .project
                            .pages
                            .get(id)
                            .is_some_and(|p| p.source == source && p.crop == old)
                    {
                        continue;
                    }
                    match result {
                        Ok((version,_)) if source.version().ok()!=Some(version)=>self.set_notice(tr("A origem mudou. Solicite outra sugestão."),NoticeKind::Warning),
                        Ok((_,Some(rect)))=>{
                            if old!=rect {
                                self.snapshot();
                                self.project.pages[id].set_crop(rect);
                                self.review.selected_region=None;
                                self.review.highlighted_bbox=None;
                                self.invalidate();
                            }
                            self.set_notice(tr("Confira a figura e as margens antes de confirmar. Ctrl+Z desfaz o recorte."),NoticeKind::Info);
                        }
                        Ok((_,None))=>self.set_notice(tr("Sem sugestão segura. O recorte foi mantido. Ajuste as bordas manualmente."),NoticeKind::Warning),
                        Err(error)=>self.error(error),
                    }
                }
                Message::Updated(id, source, old, result) => {
                    // An inconclusive or obsolete suggestion must never reset a manual crop.
                    const LOW_CONFIDENCE: &str =
                        "Moldura não identificada com confiança. Ajuste o recorte manualmente.";
                    let Some(current) = self.project.pages.get(id) else {
                        continue;
                    };
                    let label = current.label.clone();
                    let candidate = match result {
                        Ok((version, _))
                            if current.source != source
                                || current.crop != old
                                || source.version().ok() != Some(version) =>
                        {
                            Err(tr("A origem mudou. Solicite outra sugestão."))
                        }
                        Ok((_, Some(rect))) if rect.valid() && rect != BoxN::default() => Ok(rect),
                        Ok(_) => {
                            self.crop.batch.inconclusive += 1;
                            let message = format!("{label} · {}", tr("Sem sugestão segura. O recorte foi mantido. Ajuste as bordas manualmente."));
                            self.crop
                                .batch
                                .first_problem
                                .get_or_insert_with(|| message.clone());
                            self.error(message);
                            continue;
                        }
                        Err(err) => Err(err),
                    };
                    let crop = match candidate {
                        Ok(crop) => crop,
                        Err(message) => {
                            let error = format!("{label} · {message}");
                            self.crop.batch.failures += 1;
                            self.crop
                                .batch
                                .first_problem
                                .get_or_insert_with(|| error.clone());
                            self.error(error);
                            continue;
                        }
                    };
                    self.crop.batch.applied += 1;
                    if current.crop == crop && !current.warnings.iter().any(|w| w == LOW_CONFIDENCE)
                    {
                        continue;
                    }
                    if std::mem::take(&mut self.crop.snapshot_pending) {
                        self.snapshot();
                    }
                    let current = &mut self.project.pages[id];
                    current.set_crop(crop);
                    current.warnings.retain(|w| w != LOW_CONFIDENCE);
                    self.flow.preparation.dirty = true;
                    self.project.dirty = true;
                    self.bump_content();
                    if self.selection.focus == Some(id) {
                        self.review.selected_region = None;
                        self.review.highlighted_bbox = None;
                        self.preview_only();
                    }
                }
                Message::Progress(i, n, s) => self.worker.progress = (i, n, s),
                Message::Finished => {
                    self.crop.snapshot_pending = false;
                    self.worker.busy = false;
                    let batch = std::mem::take(&mut self.crop.batch);
                    let cancelled = batch
                        .total
                        .saturating_sub(batch.applied + batch.inconclusive + batch.failures);
                    if cancelled > 0 || batch.first_problem.is_some() {
                        let mut summary = format!(
                            "{} {} · {} {} · {} {} · {} {}",
                            tr("Recortes aplicados"),
                            batch.applied,
                            tr("Sem sugestão"),
                            batch.inconclusive,
                            tr("Falhas"),
                            batch.failures,
                            tr("Canceladas"),
                            cancelled,
                        );
                        if let Some(first) = batch.first_problem {
                            summary.push_str(" · ");
                            summary.push_str(&first);
                        }
                        if batch.applied == 0 && batch.failures > 0 {
                            self.error(summary);
                        } else {
                            self.set_notice(summary, NoticeKind::Warning);
                        }
                    } else {
                        self.set_notice(
                            tr("Processamento concluído. Confira os resultados e eventuais avisos."),
                            NoticeKind::Success,
                        );
                    }
                }
                Message::InventoryExported(result) => {
                    self.worker.busy = false;
                    match result {
                        Ok(path) => self.set_notice(
                            tr(format!("Inventário salvo em {}", path.display())),
                            NoticeKind::Success,
                        ),
                        Err(error) => self.error(error),
                    }
                }
                Message::InventoryImported(result) => {
                    self.worker.busy = false;
                    if self.worker.cancel.load(Ordering::Relaxed) {
                        self.set_notice(tr("Inventário cancelado"), NoticeKind::Info);
                        continue;
                    }
                    match result {
                        Ok(edits) => {
                            if edits.is_empty() {
                                self.set_notice(
                                    tr("Inventário sem alterações na revisão."),
                                    NoticeKind::Info,
                                );
                                continue;
                            }
                            // Check the entire transaction before taking an undo
                            // snapshot or replacing any of the reviewed regions.
                            if edits.iter().any(|edit| {
                                self.project
                                    .pages
                                    .get(edit.before.id)
                                    .is_none_or(|page| !edit.still_current(page))
                            }) {
                                self.error(tr("A revisão mudou durante a importação. Nenhuma correção foi aplicada. Confira as telas e importe novamente."));
                                continue;
                            }
                            self.snapshot();
                            for edit in edits {
                                let current = &mut self.project.pages[edit.before.id];
                                for (old, new) in current.regions.iter().zip(&edit.regions) {
                                    if old != new {
                                        current.ocr_reclassifications.remove(&old.uid);
                                    }
                                }
                                current.regions = edit.regions;
                                current.readout_links = edit.readout_links;
                                current.touch_review();
                            }
                            self.review_committed(None);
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
                    self.worker.busy = false;
                    match result {
                        Ok(report) => {
                            let kind = if report.qa_warning_screens > 0 {
                                NoticeKind::Warning
                            } else {
                                NoticeKind::Success
                            };
                            self.set_notice(
                                tr(format!(
                                    "ZIP gerado com {} de {} telas · {} com avisos de QA",
                                    report.exported, report.requested, report.qa_warning_screens
                                )),
                                kind,
                            );
                            self.export.cached_current = None;
                            self.export.last_error = None;
                            self.export.report = Some(report);
                        }
                        Err(e) => {
                            self.export.last_error = Some(e.clone());
                            self.error(e);
                        }
                    }
                }
                Message::Error(e) => self.error(e),
            }
        }
        self.schedule_preparation();
        // Background preparation may finish while a foreground task owns dispatch.
        // Retry the preserved validation intent after consuming foreground results.
        self.finish_prepared_validation();
        if self.preview.due.is_some_and(|t| t <= Instant::now())
            && !self.preview.inflight
            && !self.worker.busy
        {
            self.preview.due = None;
            if matches!(self.flow.step, 1 | 2) {
                if let Some(i) = self.selection.focus {
                    if let Some(p) = self
                        .project
                        .pages
                        .get(i)
                        .filter(|_| self.flow.step != 2 || !self.preparation_pending(i))
                    {
                        self.preview.inflight = true;
                        let _ = self.send_task(Task::Preview(
                            Box::new(p.clone()),
                            self.preview_settings(),
                            self.preview.revision,
                            self.flow.step < 2 || !self.preparation_ready(i) || p.needs_ocr(),
                        ));
                    }
                }
            }
        }
        if let Some(t) = self
            .preview
            .due
            .filter(|_| !self.preview.inflight && !self.worker.busy)
        {
            ctx.request_repaint_after(t.saturating_duration_since(Instant::now()));
        }
    }
    fn trim_thumbnails(&mut self) {
        let budget = 40.max(self.thumbnails.visible.len());
        while self.thumbnails.images.len() > budget {
            let Some(index) = self
                .thumbnails
                .lru
                .iter()
                .position(|id| !self.thumbnails.visible.contains(id))
            else {
                break;
            };
            if let Some(id) = self.thumbnails.lru.remove(index) {
                self.thumbnails.images.remove(&id);
                self.thumbnails.revisions.remove(&id);
            }
        }
    }
    fn request_thumbnails(&mut self, visible: Vec<usize>, prefetch: Vec<usize>) {
        let visible: Vec<usize> = visible
            .into_iter()
            .filter(|i| *i < self.project.pages.len())
            .collect();
        let prefetch: Vec<usize> = prefetch
            .into_iter()
            .filter(|i| *i < self.project.pages.len())
            .collect();
        let mut stale = false;
        for id in &visible {
            if self
                .thumbnails
                .revisions
                .get(id)
                .is_some_and(|v| *v != self.paint_image_revision(*id))
            {
                self.thumbnails.images.remove(id);
                self.thumbnails.revisions.remove(id);
                stale = true;
            }
        }
        if stale {
            self.thumbnails.visible.clear();
        }
        if self.worker.busy || self.thumbnails.visible == visible {
            return;
        }
        let missing = visible
            .iter()
            .filter(|id| !self.thumbnails.images.contains_key(id))
            .map(|id| self.project.pages[*id].clone())
            .collect();
        let prefetch = prefetch
            .into_iter()
            .filter(|id| !self.thumbnails.images.contains_key(id))
            .map(|id| self.project.pages[id].clone())
            .collect();
        self.thumbnails.visible = visible;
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
                                egui::Image::new(&self.shell.app_icon)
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
                                self.open_user_guide();
                                ui.close();
                            }
                            for (topic, label) in [
                                (help_ui::ReviewHelp::Preservation, "O que é preservado?"),
                                (help_ui::ReviewHelp::Rules, "Regras da estação"),
                                (help_ui::ReviewHelp::Diagnostics, "Diagnóstico"),
                            ] {
                                if ui.soft_button(tr(label)).clicked() {
                                    self.open_review_help(topic);
                                    ui.close();
                                }
                            }
                            if ui.soft_button(tr("Sobre")).clicked() {
                                self.shell.show_about = true;
                                ui.close();
                            }
                            if ui
                                .soft_add_enabled(
                                    !self.worker.busy,
                                    egui::Button::new(tr("Abrir demonstração")),
                                )
                                .clicked()
                            {
                                ui.close();
                                self.load_demo();
                            }
                        });
                        ui.menu_button(tr("Preferências"), |ui| {
                            self.preferences_controls(ui);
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
                ui.horizontal(|ui| {
                    ui.set_min_height(36.);
                    ui.spacing_mut().item_spacing.x = 9.;
                    ui.spacing_mut().interact_size.y = 34.;
                    let step_tips = [
                        "Etapa 1: abrir PDF, DOCX ou imagens e marcar páginas",
                        "Etapa 2: delimitar e confirmar a área do display",
                        "Etapa 3: conferir a imagem e resolver somente as pendências de análise",
                        "Etapa 4: conferir o pacote e salvar imagens e tags em Excel no ZIP",
                    ];
                    for (i, label) in STEPS.iter().enumerate() {
                        let active = self.flow.step == i;
                        let enabled = self.navigation_allowed(i);
                        let response = ui
                            .add_enabled_ui(enabled, |ui| {
                                ui_kit::workflow_step(
                                    ui,
                                    active,
                                    format!(
                                        "{} {} · {}",
                                        if active {
                                            "→"
                                        } else if i < self.workflow_limit() && i < self.flow.reached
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
                                self.flow.step + 1,
                                STEPS.len()
                            )))
                            .small()
                            .color(p.muted),
                        );
                    });
                });
                ui.add_space(6.);
                ui.label(
                    RichText::new(tr(self.workflow_instruction()))
                        .strong()
                        .color(p.accent),
                );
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
                let review_status=if self.flow.step==2 {Some(self.review_footer_status())}else{None};
                let ocr_active = self.ocr_activity();
                if let Some((label, completed, total)) = &ocr_active {
                    ui.horizontal(|ui| {
                        ui_kit::ocr_activity(ui, label, *completed, *total, self.ocr_detail());
                        if ui.soft_button(tr("Cancelar análise"))
                            .help_on_hover(tr("Interrompe o reconhecimento em andamento. Os resultados já concluídos são preservados para retomar depois."))
                            .clicked() {
                            self.cancel_analysis();
                        }
                    });
                }
                if self.worker.busy && ocr_active.is_none() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr(&self.worker.progress.2));
                        if ui.soft_button(tr("Cancelar")).clicked() {
                            self.worker.cancel.store(true, Ordering::Relaxed);
                        }
                    });
                    ui.add(
                        egui::ProgressBar::new(
                            self.worker.progress.0 as f32 / self.worker.progress.1.max(1) as f32,
                        )
                        .desired_height(5.),
                    );
                }
                if self.flow.step==2 {
                    let problems=self.batch_problems();
                    let blockers=problems.iter().filter(|p|p.origin==app_review_problems::Origin::UnsafeRemoval).count();
                    if problems.iter().any(|p|p.origin==app_review_problems::Origin::Integrity) {
                        ui.label(RichText::new(tr("Exportação bloqueada por dano à imagem.")).strong().color(palette().warning));
                    } else if blockers > 0 {
                        let text = if blockers==1 {tr("1 remoção bloqueia a exportação")} else {tr(format!("{} remoções bloqueiam a exportação",blockers))};
                        ui.label(RichText::new(text).strong().color(palette().warning));
                    } else if !problems.is_empty(){ui.horizontal_wrapped(|ui|{
                        let text=if problems.len()==1 {tr("1 aviso no lote")} else {tr(format!("{} avisos no lote",problems.len()))};
                        ui.label(RichText::new(text).strong());
                        if ui.soft_small_button(tr("Revisar avisos")).clicked(){self.remember_review_context();self.focus_problem(&problems[0]);}
                    });}
                }
                ui.horizontal(|ui| {
                    let show_status = ui.available_width() >= 650.;
                    if show_status {
                    ui.label(
                        RichText::new(tr(format!(
                            "Seleção · {} de {}",
                            self.count(),
                            self.project.pages.len()
                        )))
                        .strong()
                        .color(palette().accent),
                    );
                    }
                    let actions_width = match self.flow.step {
                        2 => 395.0_f32,
                        3 => 430.0_f32,
                        _ => 260.0_f32,
                    };
                    let notice_color = match self.feedback.notice_kind {
                        NoticeKind::Info => palette().muted,
                        NoticeKind::Success => palette().accent,
                        NoticeKind::Warning => palette().warning,
                    };
                    if show_status { ui.add_sized(
                        [(ui.available_width() - actions_width).max(40.), 20.],
                        egui::Label::new(
                            RichText::new(tr(if self.preview.inflight {
                                if self.flow.step == 2 && self.ocr_activity().is_some()
                                {
                                    "Reconhecendo valores e tags para aplicar a remoção…"
                                } else {
                                    "Atualizando prévia em alta definição…"
                                }
                            } else if self.feedback.notice_kind==NoticeKind::Warning {
                                &self.feedback.notice
                            } else {
                                review_status.as_deref().unwrap_or(&self.feedback.notice)
                            }))
                            .small()
                            .color(notice_color),
                        )
                        .truncate(),
                    ); }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let next_tip = if self.worker.busy {
                            "Aguarde o término do processamento ou cancele a tarefa em andamento."
                        } else if self.flow.step == 2 && self.preparation_paused() {
                            "Retoma a preparação sem repetir as telas prontas."
                        } else if self.flow.step == 2 && self.review_preparing() {
                            "A validação começará quando todas as telas estiverem prontas."
                        } else if self.count() == 0 {
                            "Selecione pelo menos uma tela para continuar."
                        } else {
                            match self.flow.step {
                                0 => "Abre o enquadramento das telas selecionadas. A seleção pode ser alterada ao voltar.",
                                1 => "Confirma os recortes e inicia automaticamente o OCR necessário. A tela em foco é preparada primeiro.",
                                2 => "Verifica o lote e abre o resumo da exportação. Os avisos de QA permanecem disponíveis para revisão.",
                                _ => "Escolha onde salvar o ZIP com PNG sem perdas, JPG de qualidade 100 e Tags.xlsx. A revisão precisa continuar válida.",
                            }
                        };
                        if self.flow.step < 3 {
                        let action_label = self.advance_label();
                        let prompt_advance = self.flow.step < 2 || self.review.workspace.pane == app_review_workspace::Pane::Queue
                            && self.review.workspace.draft.is_none()
                            && (self.preparation_paused() || !self.review_preparing()
                                && self.local_review().decisions.is_empty());
                        let next_response=ui
                            .soft_add_enabled(
                                !self.worker.busy && self.count() > 0 && !(self.flow.step==2&&self.validation_waiting()),
                                egui::Button::new(
                                    RichText::new(tr(action_label))
                                    .color(ui_kit::contrast_text(palette().accent)),
                                )
                                .fill(palette().accent),
                            )
                            .help_on_hover(tr(next_tip));
                        if prompt_advance {
                            ui_kit::prompt_action(ui, &next_response);
                        }
                        if self.flow.step==2&&self.review.workspace.focus_queue&&self.review.workspace.draft.is_none()&&self.review.workspace.pending.is_none()&&!self.queue_contains_rows(){next_response.request_focus();self.review.workspace.focus_queue=false;}
                        if next_response.clicked() {
                            self.advance_workflow();
                        }
                        } else {
                            self.export_action(ui);
                        }
                        if self.flow.step > 0
                            && ui
                                .soft_add_enabled(!self.worker.busy, egui::Button::new(tr("←  Voltar")))
                                .help_on_hover(tr("Retorna à etapa anterior preservando a seleção, os recortes e as análises válidas. Aguarde o processamento em andamento para navegar."))
                                .clicked()
                        {
                            let target = if self.count() == 0 { 0 } else { self.flow.step - 1 };
                            self.go(target);
                        }
                        if !self.feedback.errors.is_empty()
                            && ui
                                .soft_add(
                                    egui::Button::new(
                                        RichText::new(if self.feedback.errors.len() == 1 {
                                            tr("⚠  1 aviso")
                                        } else {
                                            tr(format!("⚠  {} avisos", self.feedback.errors.len()))
                                        })
                                        .color(palette().warning),
                                    )
                                    .stroke(Stroke::new(1.0_f32, palette().warning)),
                                )
                                .clicked()
                        {
                            self.feedback.show_errors = true;
                        }
                    });
                });
            });
    }
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        if !self.project.pages.is_empty()
            && ui
                .soft_add_enabled(
                    !self.worker.busy,
                    egui::Button::new(tr("Adicionar arquivos")),
                )
                .clicked()
        {
            self.dialog_import();
        }
    }
    fn file_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button(tr("Arquivo"), |ui| {
            ui.add_enabled_ui(!self.worker.busy, |ui| {
                if ui.soft_button(tr("Adicionar arquivos")).clicked() {
                    ui.close();
                    self.dialog_import();
                }
                if ui.soft_button(tr("Abrir sessão")).clicked() {
                    ui.close();
                    self.open();
                }
                let label = if self.project.dirty {
                    tr("Salvar sessão ●")
                } else {
                    tr("Salvar sessão")
                };
                if ui
                    .soft_add_enabled(!self.project.pages.is_empty(), egui::Button::new(label))
                    .clicked()
                {
                    ui.close();
                    self.save();
                }
                if ui
                    .soft_add_enabled(
                        !self.history.undo.is_empty(),
                        egui::Button::new(tr(format!("Desfazer ({})", self.history.undo.len())))
                            .shortcut_text("Ctrl+Z"),
                    )
                    .clicked()
                {
                    ui.close();
                    self.undo();
                }
                if ui
                    .soft_add_enabled(
                        !self.history.redo.is_empty(),
                        egui::Button::new(tr("Refazer")).shortcut_text("Ctrl+Y"),
                    )
                    .clicked()
                {
                    ui.close();
                    self.redo();
                }
                ui.separator();
                let has_inventory = self.has_selected_inventory_cached();
                self.inventory_buttons(ui, has_inventory);
                ui.separator();
                if ui.soft_button(tr("Nova sessão")).clicked() {
                    ui.close();
                    self.new_project();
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
        if self.project.pages.is_empty() {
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
                            if self.worker.busy {
                                ui.disable();
                            }
                            ui.add_space(((ui.available_width()-190.)*0.5).max(0.));
                            let add = ui.soft_button(tr("Adicionar arquivos"));
                            ui_kit::prompt_action(ui, &add);
                            if add.clicked() {self.dialog_import();}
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
                !self.worker.busy,
                egui::TextEdit::singleline(&mut self.selection.range).margin(egui::Margin::symmetric(10, 6))
                    .hint_text("1, 3-5")
                    .desired_width(210.),
            ).help_on_hover(tr("Selecione pelas posições exibidas: 1, 3-5 inclui a primeira tela e as telas 3 a 5. A lista mostra o resultado da seleção."));
            if r.changed() {
                match parse_range(&self.selection.range, self.project.pages.len()) {
                    Ok(ids) => {
                        self.snapshot_coalesced(u64::MAX);
                        for (i, p) in self.project.pages.iter_mut().enumerate() {
                            p.selected = ids.contains(&i);
                        }
                        self.selection.range_error.clear();
                        self.project.dirty = true;
                        self.bump_content();
                    }
                    Err(e) => self.selection.range_error = e.to_string(),
                }
            }
            if ui
                .add_enabled_ui(!self.worker.busy, |ui| {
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
                for p in &mut self.project.pages {
                    p.selected = true;
                }
                self.selection.range = range_text(&self.project.pages);
                self.selection.range_error.clear();
                self.project.dirty = true;
                self.bump_content();
            }
            if ui
                .add_enabled_ui(!self.worker.busy, |ui| {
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
                for p in &mut self.project.pages {
                    p.selected = false;
                }
                self.selection.range.clear();
                self.selection.range_error.clear();
                self.project.dirty = true;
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
        if !self.selection.range_error.is_empty() {
            ui.colored_label(palette().warning, tr(&self.selection.range_error));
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
                !self.worker.busy && !self.search.busy,
                egui::TextEdit::singleline(&mut self.search.query).margin(egui::Margin::symmetric(10, 6))
                    .hint_text(tr("Buscar texto no PDF ou DOCX…"))
                    .desired_width(240.),
            ).help_on_hover(tr("Digite um texto para localizar páginas do PDF ou figuras do DOCX. Pressione Enter ou Buscar; o filtro por nome é separado."));
            let enter_pressed =
                search_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui
                .add_enabled_ui(
                    !self.worker.busy && !self.search.busy && !self.search.query.trim().is_empty(),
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
                .soft_add_enabled(!self.search.matches.is_empty(), egui::Button::new(tr("← Anterior")))
                .help_on_hover(tr("Ir para a página correspondente anterior"))
                .clicked()
            {
                let len = self.search.matches.len();
                let prev = if self.search.position == 0 {
                    len - 1
                } else {
                    self.search.position - 1
                };
                self.jump_to_match(prev);
            }
            if ui
                .soft_add_enabled(!self.search.matches.is_empty(), egui::Button::new(tr("Próximo →")))
                .help_on_hover(tr("Ir para a próxima página correspondente"))
                .clicked()
            {
                let next = self.search.position + 1;
                self.jump_to_match(next);
            }
            if self.search.busy {
                ui.spinner();
                ui.label(RichText::new(tr("Buscando…")).small().color(p.muted));
            } else if !self.search.matches.is_empty() {
                ui.label(
                    RichText::new(tr(format!(
                        "{} de {} página(s)",
                        self.search.position + 1,
                        self.search.matches.len()
                    )))
                    .small()
                    .strong()
                    .color(p.amber),
                );
            } else if !self.search.last_query.is_empty() {
                ui.label(
                    RichText::new(tr("Sem resultados"))
                        .small()
                        .color(p.warning),
                );
            }
            if (!self.search.query.is_empty() || !self.search.last_query.is_empty())
                && ui
                    .soft_small_button("×")
                    .help_on_hover(tr("Limpar busca"))
                    .clicked()
            {
                self.search.query.clear();
                self.search.discard_results();
            }
        });

        let filter_lc = self.selection.filter.to_lowercase();
        let ids: Vec<_> = self
            .project
            .pages
            .iter()
            .enumerate()
            .filter(|(_, p)| p.label.to_lowercase().contains(&filter_lc))
            .map(|(i, _)| i)
            .collect();
        ui.horizontal(|ui| {
            let filter_w = (ui.available_width()
                - if self.selection.filter.is_empty() {
                    0.
                } else {
                    170.
                })
            .max(120.);
            ui.soft_input_enabled(
                true,
                egui::TextEdit::singleline(&mut self.selection.filter)
                    .margin(egui::Margin::symmetric(10, 6))
                    .hint_text(tr("Filtrar pelo nome do arquivo ou página…"))
                    .desired_width(filter_w),
            )
            .help_on_hover(tr(
                "Filtra miniaturas pelo nome do arquivo ou número de página",
            ));
            if !self.selection.filter.is_empty() {
                if ui
                    .soft_small_button("×")
                    .help_on_hover(tr("Limpar filtro"))
                    .clicked()
                {
                    self.selection.filter.clear();
                }
                ui.label(
                    RichText::new(tr(format!(
                        "Exibindo {} de {}",
                        ids.len(),
                        self.project.pages.len()
                    )))
                    .small()
                    .color(palette().muted),
                );
            }
        });
        let cols = ((ui.available_width() / 240.).floor() as usize).clamp(1, 5);
        let rows = ids.len().div_ceil(cols);
        let mut scroll_area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        if let Some(target_id) = self.selection.scroll_to_page.take() {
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
                            let focused = self.selection.focus == Some(i);
                            let is_selected = self.project.pages[i].selected;
                            let is_match = self.search.matches.contains(&i);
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
                                            self.thumbnails.images.get(&i).and_then(|t| t.as_ref()).cloned();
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
                                            self.thumbnails.lru.retain(|id| *id != i);
                                            self.thumbnails.lru.push_back(i);
                                        } else {
                                            ui.painter().text(
                                                r.center(),
                                                egui::Align2::CENTER_CENTER,
                                                if self.thumbnails.images.contains_key(&i) {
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
                                        if response.double_clicked() && !self.worker.busy {
                                            self.thumbnails.pending_zoom = None;
                                            self.thumbnails.zoom = None;
                                            if !self.project.pages[i].selected {
                                                self.snapshot();
                                                self.project.pages[i].selected = true;
                                                self.selection.range = range_text(&self.project.pages);
                                                self.project.dirty = true;
                                                self.bump_content();
                                            }
                                            self.set_focus(i);
                                            self.advance_workflow();
                                        } else if response.clicked() {
                                            // Delay the enlarge-modal slightly so a double-click
                                            // (open in crop step) is not swallowed by the modal.
                                            let wait = Duration::from_millis(340);
                                            self.thumbnails.pending_zoom = Some((i, Instant::now() + wait));
                                            response.ctx.request_repaint_after(wait);
                                        }
                                        let label_tip = format!(
                                            "{}\n{}",
                                            tr(&self.project.pages[i].label),
                                            tr("Clique para ampliar em tela cheia · Duplo clique para abrir no enquadramento")
                                        );
                                        response.help_on_hover(label_tip);
                                        let mut selected = self.project.pages[i].selected;
                                        if ui
                                            .add_enabled(
                                                !self.worker.busy,
                                                egui::Checkbox::new(
                                                    &mut selected,
                                                    format!("Item {:03}", i + 1),
                                                ),
                                            )
                                            .changed()
                                        {
                                            self.snapshot();
                                            self.project.pages[i].selected = selected;
                                            self.selection.range = range_text(&self.project.pages);
                                            self.project.dirty = true;
                                            self.bump_content();
                                            self.set_focus(i);
                                        }
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(tr(&self.project.pages[i].label))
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
        let Some(id) = self.thumbnails.zoom else {
            return;
        };
        if id >= self.project.pages.len()
            || self.shell.show_about
            || self.shell.show_help
            || self.shell.confirm_close
        {
            return;
        }
        let revision = self.paint_image_revision(id);
        if self
            .thumbnails
            .zoom_texture
            .as_ref()
            .is_some_and(|(tid, key, _)| *tid == id && *key != revision)
        {
            self.thumbnails.zoom_texture = None;
            self.open_thumb_zoom(id);
        }
        let tex_opt = self
            .thumbnails
            .zoom_texture
            .as_ref()
            .filter(|(tid, key, _)| *tid == id && *key == revision)
            .map(|(_, _, t)| t.clone())
            .or_else(|| {
                self.thumbnails
                    .images
                    .get(&id)
                    .filter(|_| self.thumbnails.revisions.get(&id) == Some(&revision))
                    .and_then(|t| t.clone())
            });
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
                        RichText::new(format!(
                            "Item {:03} · {}",
                            id + 1,
                            tr(&self.project.pages[id].label)
                        ))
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
                        let mut sel = self.project.pages[id].selected;
                        if ui
                            .add_enabled(
                                !self.worker.busy,
                                egui::Checkbox::new(&mut sel, tr("Selecionar esta tela")),
                            )
                            .help_on_hover(tr(
                                "Inclui ou remove esta página no lote de processamento",
                            ))
                            .changed()
                        {
                            self.snapshot();
                            self.project.pages[id].selected = sel;
                            self.selection.range = range_text(&self.project.pages);
                            self.project.dirty = true;
                            self.bump_content();
                        }
                        if ui
                            .soft_add_enabled(
                                id + 1 < self.project.pages.len(),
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
                        &mut self.thumbnails.zoom_view,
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
            self.thumbnails.zoom = None;
        } else if jump_to_crop && !self.worker.busy {
            self.thumbnails.zoom = None;
            if !self.project.pages[id].selected {
                self.snapshot();
                self.project.pages[id].selected = true;
                self.selection.range = range_text(&self.project.pages);
                self.project.dirty = true;
                self.bump_content();
            }
            self.set_focus(id);
            self.flow.reached = self.flow.reached.max(1);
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
        self.project
            .pages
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
        let current = self
            .selection
            .focus
            .filter(|i| ids.contains(i))
            .unwrap_or(ids[0]);
        let pos = ids.iter().position(|i| *i == current).unwrap_or(0);
        let next = (pos as isize + delta).clamp(0, ids.len() as isize - 1) as usize;
        self.set_focus(ids[next]);
    }
    pub(super) fn page_nav(&mut self, ui: &mut egui::Ui) {
        let ids = self.selected_page_ids();
        if ids.is_empty() {
            return;
        }
        let current = self
            .selection
            .focus
            .filter(|i| ids.contains(i))
            .unwrap_or(ids[0]);
        if self.selection.focus != Some(current) {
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
                        .soft_add_enabled(pos > 0 && !self.worker.busy, egui::Button::new("←"))
                        .help_on_hover("Alt+← / PgUp")
                        .clicked()
                    {
                        self.set_focus(ids[pos - 1]);
                    }
                    ui.label(
                        RichText::new(tr(format!("Tela {} de {}", pos + 1, ids.len()))).strong(),
                    );
                    if ui
                        .soft_add_enabled(
                            pos + 1 < ids.len() && !self.worker.busy,
                            egui::Button::new("→"),
                        )
                        .help_on_hover("Alt+→ / PgDn")
                        .clicked()
                    {
                        self.set_focus(ids[pos + 1]);
                    }
                });
                if self.project.pages[current].analyzed {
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
                        RichText::new(tr(&self.project.pages[current].label))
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
            let confirmed = self.confirmed_count();
            let total = self.count();
            ui.label(if total == 1 {
                tr(format!("{confirmed} de 1 recorte conferido"))
            } else {
                tr(format!("{confirmed} de {total} recortes conferidos"))
            });
            let Some(i) = self
                .selection
                .focus
                .filter(|&i| self.project.pages.get(i).is_some_and(|page| page.selected))
            else {
                return;
            };
            let pdf = matches!(self.project.pages[i].source, Source::Pdf { .. });
            let hint = if pdf {
                "Usa os limites da imagem principal no PDF. Confira se há notas, legendas ou outras telas fora do recorte."
            } else {
                "Localiza a moldura do display apenas na tela atual."
            };
            if ui
                .add_enabled_ui(!self.worker.busy, |ui| {
                    ui_kit::anim_button(
                        ui,
                        "crop-suggest-current",
                        tr("Sugerir recorte"),
                        palette().accent,
                        Color32::WHITE,
                        Vec2::new(ui.available_width(), 34.),
                        hint,
                    )
                })
                .inner
                .clicked()
            {
                let page = &self.project.pages[i];
                self.dispatch(Task::SuggestFigure(i, page.source.clone(), page.crop));
            }
            ui.label(
                RichText::new(tr(
                    "Confira o título e as margens desta tela. Ajuste as bordas se precisar.",
                ))
                .small()
                .color(palette().muted),
            );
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
                        ui.soft_selectable_value(&mut self.crop.in_pixels, false, "%")
                            .help_on_hover(tr("Coordenadas em porcentagem (%)"));
                        ui.soft_selectable_value(&mut self.crop.in_pixels, true, "px")
                            .help_on_hover(tr("Coordenadas exatas em pixels (px)"));
                    });
                });
                    let old = self.project.pages[i].crop;
                let mut b = old;
                let dims = self.preview.original
                    .as_ref()
                    .map(|t| (t.size()[0].max(1) as f32, t.size()[1].max(1) as f32));
                let (img_w, img_h) = dims.unwrap_or((1., 1.));
                if self.crop.in_pixels && dims.is_some() {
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
                                        !self.worker.busy,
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
                                        !self.worker.busy,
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
                    self.snapshot_coalesced(i as u64 * 2);
                    self.project.pages[i].set_crop(b);
                    self.review.selected_region = None;
                    self.review.highlighted_bbox = None;
                    self.invalidate();
                }
                let mut angle = self.project.pages[i].angle;
                ui.label(tr("Correção manual da inclinação"));
                if ui
                    .add_enabled_ui(!self.worker.busy, |ui| {
                        ui_kit::gradient_value_slider(ui, &mut angle, -5.0..=5.0, 0.1, "°")
                            .help_on_hover(tr("Ajusta a inclinação da tela em graus. Use apenas se as linhas da origem estiverem inclinadas; a rotação reamostra a imagem e exige nova conferência do recorte."))
                    })
                    .inner
                    .changed()
                {
                    self.snapshot_coalesced(i as u64 * 2 + 1);
                    self.project.pages[i].angle = angle;
                    self.project.pages[i].manual_angle = true;
                    self.invalidate();
                }
            });
            let old = self.project.pages[i].crop;
            ui.horizontal_wrapped(|ui| {
                if (total > 1 || pdf) && ui
                    .soft_add_enabled(
                        !self.worker.busy,
                        egui::Button::new(tr(if total > 1 {
                            "Detectar molduras do lote"
                        } else {
                            "Detectar moldura"
                        })),
                    )
                    .help_on_hover(tr("Detecta automaticamente a área útil do display removendo bordas brancas e cabeçalhos"))
                    .clicked()
                {
                    self.dispatch(Task::AutoCrop(self.selected()));
                }
                if total > 1 && ui
                    .soft_add_enabled(
                        !self.worker.busy,
                        egui::Button::new(tr("Copiar recorte para selecionadas")),
                    )
                    .help_on_hover(tr("Aplica o enquadramento proporcional desta tela às telas selecionadas. Confira as páginas com formatos ou margens diferentes antes de confirmar os recortes."))
                    .clicked()
                {
                    self.snapshot();
                    for p in &mut self.project.pages {
                        if p.selected {
                            p.set_crop(old);
                        }
                    }
                    self.review.selected_region = None;
                    self.review.highlighted_bbox = None;
                    self.invalidate();
                    self.set_notice(
                        tr("Enquadramento proporcional aplicado ao lote. Confira páginas de formatos diferentes."),
                        NoticeKind::Success,
                    );
                }
                if ui
                    .soft_add_enabled(!self.worker.busy, egui::Button::new(tr("Usar página inteira")))
                    .help_on_hover(tr("Substitui o recorte atual pela página completa. Use quando a origem já contém apenas o sinótico; Ctrl+Z restaura o recorte anterior."))
                    .clicked()
                {
                    self.snapshot();
                    self.project.pages[i].set_crop(BoxN::default());
                    self.review.selected_region = None;
                    self.review.highlighted_bbox = None;
                    self.invalidate();
                }
            });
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
}

impl Drop for App {
    fn drop(&mut self) {
        self.worker.cancel.store(true, Ordering::Relaxed);
        for path in &self.shell.demo_temp_paths {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        crate::localization::set_language(self.shell.preferences.language);
        self.receive(ctx);
        self.begin_paint_checks();
        self.element_shortcuts(ctx);
        if self.shell.diagnostics.smoke.is_none()
            && ctx.input(|i| i.viewport().close_requested())
            && (self.project.dirty || self.worker.busy || self.review_draft_dirty())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if !self.guard_review(app_review_workspace::Action::CloseApp) {
                self.shell.confirm_close = true;
            }
        }
        let modal_open = self.shell.show_about
            || self.shell.show_help
            || self.shell.confirm_close
            || self.thumbnails.zoom.is_some()
            || self.feedback.show_errors
            || self.views.expanded.is_some()
            || self.review.workspace.pending.is_some();
        if !ctx.wants_keyboard_input()
            && (matches!(self.flow.step, 1 | 2) || modal_open)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Num0))
        {
            self.views.original.fit();
            self.views.normalized.fit();
            self.views.comparison_view.fit();
            self.views.expanded_view.fit();
            self.thumbnails.zoom_view.fit();
        }
        if let Some((pending, due)) = self.thumbnails.pending_zoom {
            if Instant::now() >= due {
                self.thumbnails.pending_zoom = None;
                if !self.worker.busy && !modal_open {
                    self.open_thumb_zoom(pending);
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(60));
            }
        }
        if !self.worker.busy && !modal_open {
            // A selected review row is a focusable button. Return focus to it
            // without swallowing global undo, redo or validation shortcuts.
            let shortcuts = !ctx.wants_keyboard_input()
                || (self.flow.step == 2
                    && !egui::Popup::is_any_open(ctx)
                    && self
                        .review
                        .workspace
                        .queue_focus
                        .is_some_and(|row| ctx.memory(|m| m.has_focus(row))));
            if shortcuts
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
            if shortcuts
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Enter))
            {
                self.advance_workflow();
            }
            if shortcuts && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Z)) {
                self.undo();
            }
            if !self.project.pages.is_empty()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::S))
            {
                self.save();
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::O)) {
                self.dialog_import();
            }
            if !ctx.wants_keyboard_input() && matches!(self.flow.step, 1 | 2) {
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
        if !self.shell.show_about && !self.shell.confirm_close {
            help_ui::handle_shortcuts(ctx, &mut self.shell.show_help, &mut self.shell.help);
        }
        ui_kit::dismiss_help_on_escape(ctx);
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            if self.shell.confirm_close {
                self.shell.confirm_close = false;
            } else if self.shell.show_about {
                self.shell.show_about = false;
            } else if self.review.workspace.pending.is_some() {
                self.review.workspace.pending = None;
                self.review.workspace.editor_focus = self.review.workspace.draft.is_some();
            } else if self.thumbnails.zoom.is_some() {
                self.thumbnails.zoom = None;
            } else if self.views.expanded.is_some() {
                self.views.expanded = None;
            } else if self.feedback.show_errors {
                self.feedback.show_errors = false;
            } else if self.cancel_crop_gesture() {
                // A local gesture can be cancelled while a background job continues.
            } else if self.worker.busy {
                // Escape never interrupts a running job; use the "Cancelar" button.
            } else if (self.review.workspace.draft.is_some()
                || self.review.selected_region.is_some()
                || self.review.highlighted_bbox.is_some()
                || self.review.workspace.pixel_problem.is_some())
                && !self.guard_review(app_review_workspace::Action::CloseEditor)
            {
                self.close_review_editor();
            }
        }
        self.top(ctx);
        self.footer(ctx);
        if self.flow.step == 1 || self.flow.step == 2 && !self.review.workspace.collapsed {
            egui::SidePanel::left("controls")
                .default_width(300.)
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
                    if self.flow.step == 2 {
                        self.review_controls(ui);
                        return;
                    }
                    egui::ScrollArea::vertical()
                        .max_width(ui.available_width())
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_max_width(ui.available_width());
                            ui.add_enabled_ui(!self.worker.busy, |ui| self.crop_controls(ui));
                        });
                });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(palette().background).inner_margin(
                if self.flow.step == 2 {
                    egui::Margin::symmetric(10, 16)
                } else {
                    egui::Margin::same(22)
                },
            ))
            .show(ctx, |ui| match self.flow.step {
                0 => self.selection(ui),
                1 => self.canvas(ui, false),
                2 => self.canvas(ui, true),
                3 => self.export_page(ui),
                _ => {}
            });
        if !self.worker.busy && !modal_open && ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let screen = ctx.content_rect();
            let hint = ctx.input(|i| {
                let paths = i
                    .raw
                    .hovered_files
                    .iter()
                    .map(|f| f.path.clone())
                    .collect::<Option<Vec<_>>>();
                paths
                    .as_deref()
                    .map(drop_hint)
                    .unwrap_or("Solte os arquivos para importar")
            });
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
                        tr(hint),
                        egui::FontId::proportional(18.),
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
        if self.feedback.show_errors {
            let mut show_errors = self.feedback.show_errors;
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
                            self.thumbnails
                                .images
                                .retain(|_, texture| texture.is_some());
                            self.thumbnails
                                .lru
                                .retain(|id| self.thumbnails.images.contains_key(id));
                            self.thumbnails.visible.clear();
                            self.set_notice(
                                tr("Tentando novamente as miniaturas que falharam."),
                                NoticeKind::Info,
                            );
                        }
                        if ui.soft_button(tr("Limpar avisos")).clicked() {
                            self.feedback.errors.clear();
                        }
                    });
                    egui::ScrollArea::vertical()
                        .max_height(500.)
                        .show(ui, |ui| {
                            for e in self.feedback.errors.iter().rev() {
                                ui.label(tr(e));
                                ui.separator();
                            }
                        });
                });
            self.feedback.show_errors = show_errors;
        }
        if self.shell.confirm_close {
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
                    ui.label(if self.worker.busy {
                        tr("Há um processamento em andamento. Cancele-o antes de fechar.")
                    } else {
                        tr("Há alterações não salvas nesta sessão.")
                    });
                    ui.horizontal(|ui| {
                        if ui.soft_button(tr("Continuar trabalhando")).clicked() {
                            self.shell.confirm_close = false;
                        }
                        if self.worker.busy {
                            if ui.soft_button(tr("Cancelar processamento")).clicked() {
                                self.worker.cancel.store(true, Ordering::Relaxed);
                                self.shell.confirm_close = false;
                            }
                        } else {
                            if ui.soft_button(tr("Salvar e fechar")).clicked() {
                                self.save();
                                if !self.project.dirty {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                            }
                            if ui.soft_button(tr("Fechar sem salvar")).clicked() {
                                self.project.dirty = false;
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                    });
                });
        }
        self.review_draft_modal(ctx);
        self.about(ctx);
        self.help_window(ctx);
        if !self.shell.show_about && !self.shell.show_help {
            self.thumb_zoom_modal(ctx);
            self.expanded_image(ctx);
        }
        if self.shell.diagnostics.smoke.is_some() {
            self.capture_ui_smoke(ctx);
        }
        if ctx.input(|i| i.pointer.any_released()) {
            self.history.coalescing.reset();
        }
        if let Some(path) = self.shell.diagnostics.screenshot.clone() {
            let ready = !self.worker.busy && !self.preview.inflight && self.preview.due.is_none();
            if let Some(image) = self.shell.diagnostics.capture.poll(ctx, ready) {
                if let Err(error) = app_smoke::save_rgba_screenshot(&path, &image) {
                    self.error(format!("Falha ao salvar captura de tela: {error}"));
                }
                self.shell.diagnostics.screenshot = None;
            }
        }
    }
}
fn texture(ctx: &egui::Context, name: &str, img: egui::ColorImage) -> TextureHandle {
    ctx.load_texture(
        name,
        img,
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
fn drop_hint(paths: &[PathBuf]) -> &'static str {
    match classify_import_paths(paths) {
        (chosen, _, _) if chosen.is_empty() => "Formato sem suporte",
        (_, true, Some(_)) => "Só o primeiro documento será importado",
        (_, true, None) => "Solte para importar o documento",
        (_, false, Some(_)) => "Só as imagens aceitas serão importadas",
        _ => "Solte para importar as imagens",
    }
}

#[test]
fn drop_preview_matches_the_files_the_importer_will_accept() {
    let hint = |names: &[&str]| drop_hint(&names.iter().map(PathBuf::from).collect::<Vec<_>>());
    assert_eq!(hint(&["other.dat"]), "Formato sem suporte");
    assert_eq!(
        hint(&["other.dat", "a.png"]),
        "Só as imagens aceitas serão importadas"
    );
    assert_eq!(
        hint(&["a.png", "doc.PDF"]),
        "Só o primeiro documento será importado"
    );
    assert_eq!(hint(&["a.png", "b.tif"]), "Solte para importar as imagens");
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
    let warn = (imgs.len() < paths.len())
        .then_some("Arquivos sem suporte foram ignorados. Confira as imagens selecionadas.");
    (imgs, false, warn)
}

fn explorer_command(
    root: &std::path::Path,
    path: &std::path::Path,
) -> Option<std::process::Command> {
    if !root.is_absolute() || !path.is_dir() {
        return None;
    }
    let mut cmd = std::process::Command::new(root.join("explorer.exe"));
    cmd.arg(std::path::absolute(path).ok()?);
    Some(cmd)
}

fn open_folder(path: &std::path::Path) {
    if let Some(mut cmd) =
        std::env::var_os("SystemRoot").and_then(|root| explorer_command(root.as_ref(), path))
    {
        let _ = cmd.spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_guidance_follows_selection_and_crop_without_losing_warnings() {
        let ctx = egui::Context::default();
        let (mut app, out, _work) = regression::app(&ctx);
        let src = regression::source("import-guidance");
        app.import(vec![src.path().to_owned()]);
        out.send((
            app.worker.project_generation,
            Message::Imported(vec![Page::new(0, "A".into(), src.clone())], vec![]),
        ))
        .unwrap();
        app.receive(&ctx);
        assert!(app.feedback.notice.is_empty());
        assert_eq!(
            app.workflow_instruction(),
            "Selecione pelo menos uma tela para delimitar."
        );
        app.project.pages[0].selected = true;
        app.advance_workflow();
        assert_eq!(app.flow.step, 1);
        assert!(app.feedback.notice.is_empty());
        app.error("Invalid image".into());
        app.go(0);
        app.advance_workflow();
        assert_eq!(app.feedback.notice_kind, NoticeKind::Warning);
        assert_eq!(app.feedback.notice, "Invalid image");

        for (language, selection, crop, warning) in [
            (
                Language::Portuguese,
                "Seleção · 1 de 1",
                "0 de 1 recorte conferido",
                "⚠  1 aviso",
            ),
            (
                Language::English,
                "Selection · 1 of 1",
                "0 of 1 crop reviewed",
                "⚠  1 warning",
            ),
        ] {
            crate::localization::set_language(language);
            let frame = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360., 900.))),
                    ..Default::default()
                },
                |ctx| {
                    app.footer(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| app.crop_controls(ui));
                },
            );
            for label in [selection, crop, warning] {
                assert_eq!(
                    regression::ux_text_centers(&frame.shapes, label).len(),
                    1,
                    "{label}"
                );
            }
        }
        crate::localization::set_language(Language::Portuguese);
        std::fs::remove_file(src.path()).unwrap();
    }

    #[test]
    fn mixed_file_drop_reports_unsupported_entries_without_losing_valid_images() {
        let paths = vec![PathBuf::from("ok.PNG"), PathBuf::from("notes.txt")];
        let (chosen, _, warning) = classify_import_paths(&paths);
        assert_eq!(chosen, &paths[..1]);
        assert!(warning.is_some());
    }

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
