//! Transient review workspace. Drafts are deliberately absent from Session/Page.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Tool {
    #[default]
    Select,
    Rectangle,
    Create(Kind),
    Protect,
}
impl Tool {
    pub fn kind(self) -> Option<Kind> {
        match self {
            Self::Create(kind) => Some(kind),
            Self::Protect => Some(Kind::Protect),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Pane {
    #[default]
    Queue,
    Tags,
    Adjustments,
    Rules,
    Diagnostics,
    Preservation,
}
#[derive(Clone)]
pub(super) enum Action {
    Focus(usize),
    Region(usize, u64, bool),
    Step(usize),
    Advance,
    Save,
    CloseEditor,
    Undo,
    Redo,
    CloseApp,
    Pane(Pane),
    Tool(Tool),
    Return,
    Problem(Box<super::app_review_problems::Problem>),
    RemoveRegion,
    Import(Vec<PathBuf>),
    Open,
    New,
}

#[derive(Clone)]
pub(super) struct Split {
    pub(super) number: String,
    pub(super) unit: String,
    pub(super) number_box: BoxN,
    pub(super) unit_box: BoxN,
}
#[derive(Clone)]
pub(super) struct Draft {
    pub page: usize,
    pub(super) source: Source,
    pub(super) version: Option<SourceVersion>,
    pub(super) crop: BoxN,
    pub base: Option<Region>,
    pub value: Region,
    pub tag: Option<u64>,
    pub unit: Option<u64>,
    pub(super) initial_link: Option<(Option<u64>, Option<u64>)>,
    pub association_changed: bool,
    pub split: Option<Split>,
    pub(super) serial: u64,
}
impl Draft {
    pub fn dirty(&self) -> bool {
        self.base.as_ref() != Some(&self.value) || self.association_changed || self.split.is_some()
    }
    pub(super) fn valid_data(&self) -> bool {
        self.value.rect.valid()
            && (self.value.kind == Kind::Protect || !self.value.text.trim().is_empty())
            && (self.value.kind != Kind::Value
                || crate::numeric::parse_numeric_reading(&self.value.text).is_some())
            && (!matches!(self.value.kind, Kind::Status | Kind::Alarm)
                || crate::numeric::is_dynamic_status_text(&self.value.text)
                || self.value.automatic_indicator())
    }
}
#[derive(Clone)]
pub(super) struct Adjustment {
    pub baseline: Settings,
    pub value: Settings,
    pub rules_text: String,
}
impl Adjustment {
    pub fn dirty(&self) -> bool {
        self.value != self.baseline
            || self.rules_text != self.baseline.interactive_controls.join("\n")
    }
}
pub(super) struct ReturnPoint {
    pub page: usize,
    pub source: Source,
    pub version: Option<SourceVersion>,
    pub crop: BoxN,
    pub region: Option<u64>,
    pub original: crate::viewer::ViewState,
    pub normalized: crate::viewer::ViewState,
    pub comparison: crate::viewer::ViewState,
    pub split: f32,
    pub compare: bool,
    pub scroll: f32,
}
pub(super) struct DraftOcr {
    pub request: u64,
    pub page: usize,
    pub uid: u64,
    pub epoch: u64,
    pub source: Source,
    pub version: Option<SourceVersion>,
    pub crop: BoxN,
    pub value: Region,
    pub serial: u64,
}
pub(super) type RuleCandidates = Vec<(usize, Vec<u64>)>;

#[derive(Default)]
pub(super) struct Workspace {
    pub draft: Option<Draft>,
    pub adjustment: Option<Adjustment>,
    pub tool: Tool,
    pub pane: Pane,
    pub pending: Option<Action>,
    pub returning: Option<ReturnPoint>,
    pub list_scroll: f32,
    pub restore_scroll: bool,
    pub focus_queue: bool,
    pub queue_anchor: Option<(usize, u64)>,
    pub queue_position: usize,
    pub queue_focus: Option<egui::Id>,
    pub editor_focus: bool,
    pub serial: u64,
    pub ocr: Option<DraftOcr>,
    pub problem: Option<(usize, Option<u64>, String)>,
    pub rule_preview: Option<(String, RuleCandidates)>,
    pub validation_job: Option<u64>,
    pub problem_cache: Option<super::app_review_problems::ProblemCache>,
}

impl App {
    pub(super) fn review_draft_dirty(&self) -> bool {
        self.workspace.draft.as_ref().is_some_and(Draft::dirty)
            || self
                .workspace
                .adjustment
                .as_ref()
                .is_some_and(Adjustment::dirty)
    }
    pub(super) fn guard_review(&mut self, action: Action) -> bool {
        if self.review_draft_dirty() {
            if self.workspace.pending.is_none() {
                self.workspace.pending = Some(action);
            }
            true
        } else {
            false
        }
    }
    pub(super) fn draft_changed(&mut self) {
        self.workspace.serial = self.workspace.serial.wrapping_add(1);
        if let Some(draft) = &mut self.workspace.draft {
            draft.serial = self.workspace.serial;
        }
        // A pending result must not move the operator to Export while editing.
        self.validation_request = None;
        self.workflow_cache.set(None);
        self.invalidate_preparation_validation();
    }
    pub(super) fn preview_only(&mut self) {
        self.rev = self.rev.wrapping_add(1);
        self.preview_due = Some(Instant::now() + Duration::from_millis(120));
        self.preview_qa = None;
        self.preview_filters.clear();
    }
    pub(super) fn review_committed(&mut self, page: Option<usize>) {
        if let Some(page) = page.and_then(|id| self.pages.get_mut(id)) {
            page.touch_review();
        }
        self.preparation.dirty = true;
        self.rev = self.rev.wrapping_add(1);
        self.preview_due = Some(Instant::now() + Duration::from_millis(120));
        self.preview_qa = None;
        self.review_validation = None;
        self.validation_request = None;
        self.workflow_cache.set(None);
        self.invalidate_preparation_validation();
        self.dirty = true;
    }
    pub(super) fn rule_preview_key(&self, settings: &Settings) -> String {
        let screens: Vec<_> = self
            .pages
            .iter()
            .filter(|p| p.selected)
            .map(|p| (p.id, p.review_epoch))
            .collect();
        serde_json::to_string(&(
            self.project_generation,
            screens,
            export::review_configuration(&self.selected(), settings),
        ))
        .expect("valid rule preview identity")
    }
    pub(super) fn preview_settings(&self) -> Settings {
        self.workspace
            .adjustment
            .as_ref()
            .map_or_else(|| self.settings.clone(), |d| d.value.clone())
    }
    pub(super) fn open_region_draft(&mut self, page: usize, index: usize) {
        let Some(p) = self.pages.get(page) else {
            return;
        };
        let Some(r) = p.regions.get(index).cloned() else {
            return;
        };
        if self
            .workspace
            .draft
            .as_ref()
            .is_some_and(|d| d.page == page && d.value.uid == r.uid)
        {
            return;
        }
        let link = crate::review::occurrences(p)
            .into_iter()
            .find(|o| o.value == index);
        let tag = link.as_ref().and_then(|o| o.tag).map(|i| p.regions[i].uid);
        let unit = link.and_then(|o| o.unit).map(|i| p.regions[i].uid);
        self.workspace.draft = Some(Draft {
            page,
            source: p.source.clone(),
            version: p.source.version().ok(),
            crop: p.crop,
            base: Some(r.clone()),
            value: r,
            tag,
            unit,
            initial_link: Some((tag, unit)),
            association_changed: false,
            split: None,
            serial: self.workspace.serial,
        });
        self.workspace.pane = Pane::Queue;
        self.workspace.queue_anchor =
            Some((page, self.workspace.draft.as_ref().unwrap().value.uid));
        self.workspace.editor_focus = true;
    }
    pub(super) fn create_region_draft(&mut self, page: usize, kind: Kind, rect: BoxN) {
        if self.guard_review(Action::Tool(Tool::Create(kind))) {
            return;
        }
        let p = &self.pages[page];
        let value = Region {
            manual: true,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: None,
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: String::new(),
            rect,
            kind,
        };
        self.workspace.serial = self.workspace.serial.wrapping_add(1);
        self.workspace.draft = Some(Draft {
            page,
            source: p.source.clone(),
            version: p.source.version().ok(),
            crop: p.crop,
            base: None,
            value,
            tag: None,
            unit: None,
            initial_link: None,
            association_changed: false,
            split: None,
            serial: self.workspace.serial,
        });
        self.workspace.tool = Tool::Select;
        self.draw = None;
        self.drag = None;
        self.selected_region = None;
        self.highlighted_bbox = Some(rect);
        self.workspace.pane = Pane::Queue;
        self.workspace.editor_focus = true;
        self.draft_changed();
    }
    pub(super) fn split_draft(&mut self) -> bool {
        let Some(draft) = self.workspace.draft.as_ref() else {
            return false;
        };
        // Classification is a separate explicit transaction, never a side effect of splitting.
        if draft.value.kind != Kind::Value
            || draft.base.as_ref().is_some_and(|r| r.kind != Kind::Value)
        {
            self.set_notice(
                tr("Aplique a classificação Valor antes de separar a leitura."),
                NoticeKind::Warning,
            );
            return false;
        }
        let Some(reading) = crate::numeric::parse_numeric_reading(&draft.value.text) else {
            return false;
        };
        let Some(unit) = reading.unit_suffix else {
            return false;
        };
        let pixels = self
            .pixels
            .as_ref()
            .filter(|_| self.preview_source_version == draft.version);
        let split =
            crate::processing::reading_geometry(pixels, &draft.value, &reading.numeric_text, &unit);
        let Some((number_box, unit_box)) = split else {
            self.set_notice(
                tr("Não foi possível isolar o número. Confira o texto e os limites da região."),
                NoticeKind::Warning,
            );
            return false;
        };
        self.workspace.draft.as_mut().unwrap().split = Some(Split {
            number: reading.numeric_text,
            unit,
            number_box,
            unit_box,
        });
        self.draft_changed();
        true
    }
    pub(super) fn apply_region_draft(&mut self) -> bool {
        let Some(d) = self.workspace.draft.clone() else {
            return true;
        };
        if !d.valid_data() {
            self.set_notice(
                tr("Confira o texto, o tipo e os limites antes de aplicar."),
                NoticeKind::Warning,
            );
            return false;
        }
        let Some(p) = self.pages.get(d.page) else {
            return false;
        };
        let index = d
            .base
            .as_ref()
            .and_then(|base| p.regions.iter().position(|r| r.uid == base.uid));
        if p.source != d.source
            || p.crop != d.crop
            || p.source.version().ok() != d.version
            || d.base
                .as_ref()
                .is_some_and(|base| index.is_none_or(|i| p.regions[i] != *base))
        {
            self.set_notice(tr("A ocorrência ou a origem mudou. O rascunho foi preservado; confira a análise atual."),NoticeKind::Warning);
            return false;
        }
        if !d.dirty() {
            self.workspace.draft = None;
            return true;
        }
        let association_only = d.base.as_ref() == Some(&d.value) && d.split.is_none();
        let mut value = d.value.clone();
        if !association_only {
            value.manual = true;
        }
        let mut engineering = None;
        if let Some(split) = d.split.clone() {
            engineering = Some(value.split_reading(
                split.number,
                split.unit,
                split.number_box,
                split.unit_box,
            ));
        } else if value.kind == Kind::Value && !association_only {
            value.refresh_numeric_confirmation();
        }
        if !association_only {
            if value.kind == Kind::Value {
                value.removal_requested = true;
                if value.numeric_only && value.numeric_unit_is_separated() {
                    value.review_choice = None;
                    value.remove = true;
                    value.confirm_analysis();
                } else {
                    value.review_choice = Some(ReviewChoice::Pending);
                    value.remove = false;
                }
            } else {
                value.review_choice = None;
                if matches!(value.kind, Kind::Status | Kind::Alarm) {
                    value.choose(ReviewChoice::Remove);
                } else {
                    value.choose(ReviewChoice::Keep);
                }
                value.apply_operational_policy();
            }
        }
        self.snapshot();
        let page = &mut self.pages[d.page];
        let idx = index.unwrap_or(page.regions.len());
        if index.is_some() {
            page.regions[idx] = value.clone();
        } else {
            page.regions.push(value.clone());
        }
        let mut unit_id = d.unit;
        if let Some(mut unit) = engineering {
            let same = page.regions.iter().position(|r| {
                r.kind == Kind::Unit
                    && r.text.eq_ignore_ascii_case(&unit.text)
                    && (r.rect.iou(unit.rect) > 0.5
                        || (r.rect.x - unit.rect.x).abs() < 0.002
                            && (r.rect.y - unit.rect.y).abs() < 0.002)
            });
            if let Some(i) = same {
                unit_id = Some(page.regions[i].uid);
            } else {
                unit.apply_operational_policy();
                unit_id = Some(unit.uid);
                page.regions.push(unit);
            }
        }
        if value.kind != Kind::Value {
            page.readout_links
                .retain(|l| l.value_uid != Some(value.uid));
        }
        if value.kind == Kind::Value {
            page.readout_links.retain(|l| {
                l.value_uid != Some(value.uid)
                    && !(l.value_uid.is_none()
                        && l.value == d.base.as_ref().map_or(value.rect, |b| b.rect))
            });
            let resolve = |uid: Option<u64>, kind| {
                uid.and_then(|id| page.regions.iter().find(|r| r.uid == id && r.kind == kind))
            };
            let tag = resolve(d.tag, Kind::Tag);
            let unit = resolve(unit_id, Kind::Unit);
            page.readout_links.push(crate::review::ReadoutLink {
                value: value.rect,
                value_uid: Some(value.uid),
                tag_uid: tag.map(|r| r.uid),
                unit_uid: unit.map(|r| r.uid),
                tag: tag.map(|r| r.rect),
                unit: unit.map(|r| r.rect),
            });
        }
        for link in &mut page.readout_links {
            for (uid, rect, kind) in [
                (&mut link.tag_uid, &mut link.tag, Kind::Tag),
                (&mut link.unit_uid, &mut link.unit, Kind::Unit),
            ] {
                if *uid == Some(value.uid) {
                    if value.kind == kind {
                        *rect = Some(value.rect);
                    } else {
                        *uid = None;
                        *rect = None;
                    }
                }
            }
        }
        self.selected_region = Some(idx);
        self.highlighted_bbox = Some(value.rect);
        self.workspace.draft = None;
        self.workspace.queue_anchor = Some((d.page, value.uid));
        self.workspace.focus_queue = true;
        self.review_committed(Some(d.page));
        self.set_notice(
            tr("Correção aplicada. Atualizando imagem e verificação de qualidade."),
            NoticeKind::Success,
        );
        true
    }
    pub(super) fn close_review_editor(&mut self) {
        if let Some(d) = &self.workspace.draft {
            self.workspace.queue_anchor = Some((d.page, d.value.uid));
        }
        self.workspace.draft = None;
        self.selected_region = None;
        self.highlighted_bbox = None;
        self.elements.selected.clear();
        self.workspace.focus_queue = true;
        self.workspace.restore_scroll = true;
    }
    pub(super) fn discard_review_drafts(&mut self) {
        let appearance = self.workspace.adjustment.take().is_some();
        self.workspace.draft = None;
        self.workspace.serial = self.workspace.serial.wrapping_add(1);
        if appearance {
            self.preview_only();
        }
    }
    pub(super) fn apply_adjustment(&mut self) -> bool {
        let Some(mut d) = self.workspace.adjustment.clone() else {
            return true;
        };
        let rules = match crate::experion_theme::validate_control_rules(&d.rules_text) {
            Ok(r) => r,
            Err(e) => {
                self.set_notice(tr(e), NoticeKind::Warning);
                return false;
            }
        };
        d.value.interactive_controls = rules;
        if d.baseline != self.settings {
            self.set_notice(tr("Os ajustes confirmados mudaram. Descarte a prévia e abra os ajustes novamente."),NoticeKind::Warning);
            return false;
        }
        if d.value.interactive_controls != d.baseline.interactive_controls
            && self
                .workspace
                .rule_preview
                .as_ref()
                .is_none_or(|(key, _)| *key != self.rule_preview_key(&d.value))
        {
            self.set_notice(
                tr("Confira os candidatos das regras no lote antes de aplicar."),
                NoticeKind::Warning,
            );
            return false;
        }
        if d.value != self.settings {
            let before = self.settings.clone();
            self.snapshot_settings_discrete(&before);
            self.settings = d.value;
            self.review_committed(None);
        }
        self.workspace.adjustment = None;
        self.workspace.rule_preview = None;
        self.workspace.pane = Pane::Queue;
        true
    }
    pub(super) fn perform_review_action(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::Focus(i) => self.set_focus(i),
            Action::Region(p, uid, extend) => {
                if let Some(i) = self
                    .pages
                    .get(p)
                    .and_then(|p| p.regions.iter().position(|r| r.uid == uid))
                {
                    self.select_element(p, i, extend);
                }
            }
            Action::Step(s) => self.go(s),
            Action::Advance => self.advance_workflow(),
            Action::Save => self.save(),
            Action::CloseEditor => self.close_review_editor(),
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            Action::CloseApp => {
                if self.dirty || self.busy {
                    self.confirm_close = true;
                } else {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Action::Pane(p) => {
                self.workspace.pane = p;
                if matches!(p, Pane::Adjustments | Pane::Rules) {
                    self.open_adjustment();
                } else {
                    self.workspace.adjustment = None;
                }
            }
            Action::Tool(t) => self.set_review_tool(t),
            Action::Return => self.return_to_review_context(),
            Action::Problem(p) => self.focus_problem(&p),
            Action::RemoveRegion => self.remove_review_region(),
            Action::Import(paths) => self.import(paths),
            Action::Open => self.open(),
            Action::New => self.new_project(),
        }
        ctx.request_repaint();
    }
    pub(super) fn open_adjustment(&mut self) {
        if self.workspace.adjustment.is_none() {
            self.workspace.adjustment = Some(Adjustment {
                baseline: self.settings.clone(),
                value: self.settings.clone(),
                rules_text: self.settings.interactive_controls.join("\n"),
            });
        }
    }
    pub(super) fn set_review_tool(&mut self, tool: Tool) {
        if self.guard_review(Action::Tool(tool)) {
            return;
        }
        self.workspace.tool = tool;
        self.draw = None;
        self.drag = None;
        self.crop_drag = None;
        if tool != Tool::Select {
            self.review_comparison = false;
        }
    }
    /// Cancel the local gesture without interrupting preparation or OCR jobs.
    pub(super) fn cancel_review_tool(&mut self) -> bool {
        if self.workspace.tool == Tool::Select
            && self.draw.is_none()
            && self.drag.is_none()
            && self.crop_drag.is_none()
        {
            return false;
        }
        self.workspace.tool = Tool::Select;
        if let Some((_, initial)) = self.crop_drag.take() {
            if let Some(page) = self.focus.and_then(|i| self.pages.get_mut(i)) {
                page.crop = initial;
            }
        }
        self.draw = None;
        self.drag = None;
        true
    }
    pub(super) fn recognize_draft(&mut self) {
        let Some(d) = self.workspace.draft.as_ref() else {
            return;
        };
        if self.busy
            || d.value.kind != Kind::Value
            || !d.value.text.trim().is_empty()
            || d.value.numeric_only
            || d.version.is_none()
        {
            return;
        }
        self.workspace.serial = self.workspace.serial.wrapping_add(1);
        let request = self.workspace.serial;
        let task = Task::RecognizeManualPatch {
            request: Some(request),
            page_id: d.page,
            source: d.source.clone(),
            region_idx: usize::MAX,
            region_uid: d.value.uid,
            rect: d.value.rect,
        };
        self.workspace.ocr = Some(DraftOcr {
            request,
            page: d.page,
            uid: d.value.uid,
            epoch: self.pages[d.page].review_epoch,
            source: d.source.clone(),
            version: d.version,
            crop: d.crop,
            value: d.value.clone(),
            serial: d.serial,
        });
        self.dispatch(task);
    }
    pub(super) fn receive_draft_ocr(
        &mut self,
        request: u64,
        page: usize,
        uid: u64,
        rect: BoxN,
        version: Option<SourceVersion>,
        result: Result<worker::ManualPatchResult, String>,
    ) {
        let Some(job) = self
            .workspace
            .ocr
            .as_ref()
            .filter(|job| job.request == request)
        else {
            return;
        };
        let valid = self.workspace.draft.as_ref().is_some_and(|d| {
            d.page == page
                && d.value.uid == uid
                && d.value == job.value
                && d.serial == job.serial
                && d.value.rect == rect
                && d.source == job.source
                && d.crop == job.crop
                && d.version == version
                && version == job.version
                && self.pages.get(page).is_some_and(|p| {
                    p.review_epoch == job.epoch
                        && p.source == job.source
                        && p.crop == job.crop
                        && p.source.version().ok() == version
                })
        }) && job.page == page
            && job.uid == uid
            && !self.cancel.load(Ordering::Relaxed);
        self.workspace.ocr = None;
        self.busy = false;
        if !valid {
            return;
        }
        match result {
            Ok(Some((text, number_box, unit))) => {
                let d = self.workspace.draft.as_mut().unwrap();
                d.value.text = text.clone();
                d.value.number_bbox = Some(number_box);
                d.value.numeric_only = true;
                d.split = unit.map(|(unit, unit_box)| Split {
                    number: text,
                    unit,
                    number_box,
                    unit_box,
                });
                if let Some(split) = &d.split {
                    d.value.text = format!("{} {}", split.number, split.unit);
                }
                self.draft_changed();
                self.set_notice(
                    tr("Texto reconhecido no rascunho. Confira os limites e escolha Aplicar."),
                    NoticeKind::Info,
                );
            }
            Ok(None) => self.set_notice(
                tr("Nenhum número reconhecido nessa caixa. Digite o valor manualmente."),
                NoticeKind::Warning,
            ),
            Err(e) => self.error(e),
        }
    }
    pub(super) fn review_draft_modal(&mut self, ctx: &egui::Context) {
        let Some(action) = self.workspace.pending.clone() else {
            return;
        };
        let mut decision = 0;
        egui::Modal::new(egui::Id::new("review-draft-decision")).show(ctx,|ui|{
            ui.heading(tr("Há uma edição em andamento"));
            ui.label(tr("Aplique a correção, descarte o rascunho ou continue editando. Os dados confirmados permanecem preservados."));
            ui.horizontal_wrapped(|ui|{
                if ui.soft_button(tr("Aplicar e prosseguir")).clicked(){decision=1;}
                if ui.soft_button(tr("Descartar e prosseguir")).clicked(){decision=2;}
                if ui.soft_button(tr("Continuar editando")).clicked(){decision=3;}
            });
        });
        if decision == 3 {
            self.workspace.pending = None;
            self.workspace.editor_focus = true;
        } else if decision == 2
            || decision == 1 && self.apply_region_draft() && self.apply_adjustment()
        {
            self.workspace.pending = None;
            if decision == 2 {
                self.discard_review_drafts();
            }
            self.perform_review_action(action, ctx);
        }
    }
}
