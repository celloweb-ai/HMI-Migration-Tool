//! Transient review workspace. Drafts are deliberately absent from Session/Page.
use super::*;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Pane {
    #[default]
    Queue,
    Tags,
    Adjustments,
    Rules,
}
#[derive(Clone)]
pub(super) enum Action {
    Focus(usize),
    Region(usize, u64),
    Step(usize),
    Advance,
    Save,
    CloseEditor,
    Undo,
    Redo,
    CloseApp,
    Pane(Pane),
    Return,
    Problem(Box<super::app_review_problems::Problem>),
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
    pub base: Region,
    pub value: Region,
    pub tag: Option<u64>,
    pub unit: Option<u64>,
    pub(super) role: crate::review::ReadoutRole,
    pub(super) initial_role: crate::review::ReadoutRole,
    pub(super) association_filter: [String; 2],
    pub(super) initial_link: Option<(Option<u64>, Option<u64>)>,
    pub association_changed: bool,
    pub split: Option<Split>,
    pub(super) serial: u64,
}

/// One action for the current draft. Linking and classifying cannot promise
/// pixel removal, even when the editable field happens to be a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Treatment {
    Invalid,
    Link,
    Unchanged,
    Classify,
    Pending,
    Remove,
    Keep,
}

impl Draft {
    pub(super) fn text_id(&self) -> egui::Id {
        egui::Id::new(("region-draft-text", self.page, self.value.uid))
    }
    pub fn dirty(&self) -> bool {
        self.base != self.value || self.association_changed || self.split.is_some()
    }
    fn association_only(&self) -> bool {
        self.association_changed && self.base == self.value && self.split.is_none()
    }
    fn unchanged_manual(&self) -> bool {
        !self.dirty() && self.base.manual && self.base.review_choice != Some(ReviewChoice::Pending)
    }
    // The recognition engine knows additional proved states, including valve
    // percentages. They may be inspected without treating a new spelling as
    // established evidence or rewriting the decision in the session.
    fn recognized_status(&self) -> bool {
        !self.dirty()
            && !self.base.manual
            && self.base.kind == Kind::Status
            && self.base.independently_confirmed
            && self.base.remove
            && self.base.rect.valid()
            && !self.base.text.trim().is_empty()
            && !matches!(
                self.base.review_choice,
                Some(ReviewChoice::Pending | ReviewChoice::Keep)
            )
            && !crate::safety::is_safety(&self.base)
            && !self.valid_data()
    }
    pub(super) fn pending_compound(&self) -> bool {
        self.value.kind == Kind::Value
            && self.split.is_none()
            && crate::numeric::parse_numeric_reading(&self.value.text)
                .is_some_and(|r| r.has_unit_suffix)
    }
    pub(super) fn treatment(&self) -> Treatment {
        if self.recognized_status() {
            Treatment::Unchanged
        } else if !self.valid_data() {
            Treatment::Invalid
        } else if self.association_only() {
            Treatment::Link
        } else if self.unchanged_manual() {
            Treatment::Unchanged
        } else if self.pending_compound() {
            if self.base.kind == Kind::Value {
                Treatment::Pending
            } else {
                Treatment::Classify
            }
        } else if self.requests_removal() {
            Treatment::Remove
        } else {
            Treatment::Keep
        }
    }
    pub(super) fn action_label(&self) -> &'static str {
        match self.treatment() {
            Treatment::Invalid => "Revisar texto",
            Treatment::Link => "Aplicar vínculo",
            Treatment::Unchanged => "Fechar revisão",
            Treatment::Pending => "Salvar como pendente",
            Treatment::Classify => "Confirmar classificação",
            Treatment::Remove => "Remover da imagem",
            Treatment::Keep => "Manter na imagem",
        }
    }
    // Keeping an uncertain original must be possible without inventing OCR proof.
    pub(super) fn can_keep_element(&self) -> bool {
        self.base.rect.valid()
            && match self.treatment() {
                Treatment::Remove | Treatment::Pending => true,
                Treatment::Invalid => !self.dirty(),
                Treatment::Unchanged => self.base.remove || self.base.removal_requested,
                _ => false,
            }
    }
    pub(super) fn can_restore_removal(&self) -> bool {
        self.treatment() == Treatment::Unchanged
            && !self.base.remove
            && self.valid_data()
            && self.requests_removal()
    }
    pub(super) fn outcome(&self) -> &'static str {
        match self.treatment() {
            Treatment::Invalid if self.base.drops_unit_suffix(&self.value.text) => {
                "Mantenha a unidade no texto e use Separar valor e unidade."
            }
            Treatment::Invalid if self.value.kind == Kind::Value => {
                "Confira o número ou corrija a classificação."
            }
            Treatment::Invalid => "Confira o texto e a classificação desta ocorrência.",
            Treatment::Link => "Sem alteração na imagem. Confira o vínculo do inventário.",
            Treatment::Unchanged if self.recognized_status() => {
                if self.value.text.trim().ends_with('%') {
                    "O valor é removido e o sinal de porcentagem permanece."
                } else {
                    "O estado dinâmico já tem remoção confirmada."
                }
            }
            Treatment::Unchanged => "A decisão já está aplicada.",
            Treatment::Classify => "Confirme a classificação Valor antes de separar a leitura.",
            Treatment::Pending => {
                "O número e a unidade ocupam a mesma região. Separe para preservar a unidade."
            }
            Treatment::Remove => match self.value.kind {
                Kind::Value => "Remover apenas o valor. A unidade e os contornos ficam na imagem.",
                _ => "Remover o estado dinâmico e manter o texto fixo.",
            },
            Treatment::Keep => match self.value.kind {
                Kind::Unit => "Manter a unidade junto ao campo.",
                Kind::Protect => "Manter a área protegida.",
                Kind::Tag | Kind::Interlock => "Manter o identificador e o contorno.",
                _ => "Manter o texto e os limites fixos.",
            },
        }
    }
    pub(super) fn action_help(&self) -> &'static str {
        match self.treatment() {
            Treatment::Link => "Atualiza apenas o vínculo no inventário. A decisão sobre a leitura permanece a mesma.",
            Treatment::Pending | Treatment::Classify => "Salva a leitura como pendente. Separe o valor da unidade para confirmar a remoção.",
            Treatment::Remove | Treatment::Keep => "O original é preservado. Confira a imagem normalizada após a atualização.",
            _ => self.outcome(),
        }
    }
    /// The button and the saved transaction must describe the same operation.
    /// Active alarm letters follow the same policy as printed alarm limits.
    pub(super) fn requests_removal(&self) -> bool {
        if self.association_only() || self.pending_compound() {
            return false;
        }
        !crate::safety::preserved_alarm_limit(&self.value)
            && !crate::safety::preserved_badge(&self.value)
            && !crate::safety::override_badge(&self.value.text)
            && crate::safety::semantic_kind(&self.value.text) != Some(Kind::Interlock)
            && (matches!(self.value.kind, Kind::Value | Kind::Status)
                || (self.value.kind == Kind::Alarm
                    && crate::numeric::is_dynamic_status_text(&self.value.text)))
    }
    pub(super) fn valid_data(&self) -> bool {
        self.value.rect.valid()
            && !self.base.drops_unit_suffix(&self.value.text)
            && (self.value.kind == Kind::Protect || !self.value.text.trim().is_empty())
            && (self.value.kind != Kind::Value
                || crate::numeric::parse_numeric_reading(&self.value.text).is_some())
            && (!matches!(self.value.kind, Kind::Status | Kind::Alarm)
                || crate::numeric::is_dynamic_status_text(&self.value.text)
                || crate::safety::preserved_alarm_limit(&self.value)
                || crate::safety::preserved_badge(&self.value)
                || (self.base.kind == Kind::Status
                    && self.value.independently_confirmed
                    && self.value.text.trim().eq_ignore_ascii_case("NORMAL"))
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
    pub pane: Pane,
    pub all: bool,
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
    pub collapsed: bool,
    pub draft: Option<Draft>,
    pub adjustment: Option<Adjustment>,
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
    pub pixel_problem: Option<super::app_review_problems::Problem>,
    pub deferred_problem: Option<Box<super::app_review_problems::Problem>>,
    pub last_treatment: Option<(usize, u64)>,
    pub rule_preview: Option<(String, RuleCandidates)>,
    pub validation_job: Option<u64>,
    pub problem_cache: Option<super::app_review_problems::ProblemCache>,
}

impl Workspace {
    pub(super) fn enter_pane(&mut self, pane: Pane) {
        self.deferred_problem = None;
        self.collapsed = false;
        self.pane = pane;
        if matches!(pane, Pane::Queue | Pane::Tags) {
            self.adjustment = None;
            self.rule_preview = None;
        }
    }
}

impl App {
    pub(super) fn review_draft_dirty(&self) -> bool {
        self.review
            .workspace
            .draft
            .as_ref()
            .is_some_and(Draft::dirty)
            || self
                .review
                .workspace
                .adjustment
                .as_ref()
                .is_some_and(Adjustment::dirty)
    }
    pub(super) fn guard_review(&mut self, action: Action) -> bool {
        if self.review_draft_dirty() {
            if self.review.workspace.pending.is_none() {
                self.review.workspace.pending = Some(action);
            }
            true
        } else {
            false
        }
    }
    pub(super) fn draft_changed(&mut self) {
        self.review.workspace.serial = self.review.workspace.serial.wrapping_add(1);
        if let Some(draft) = &mut self.review.workspace.draft {
            draft.serial = self.review.workspace.serial;
        }
        // A pending result must not move the operator to Export while editing.
        self.flow.validation_request = None;
        self.invalidate_paint_checks();
        self.flow.limit_cache.set(None);
        self.invalidate_preparation_validation();
    }
    pub(super) fn clear_normalized(&mut self) {
        self.preview.diagnostics.clear();
        self.preview.error.clear();
        self.preview.cleaned = None;
        self.preview.comparison_original = None;
        self.preview.qa = None;
        self.preview.filters.clear();
        self.set_preview_geometry(None);
        if self.views.expanded == Some(true) {
            self.views.expanded = None;
        }
    }
    pub(super) fn preview_only(&mut self) {
        self.clear_normalized();
        self.preview.revision = self.preview.revision.wrapping_add(1);
        self.preview.due = Some(Instant::now() + Duration::from_millis(120));
    }
    pub(super) fn review_committed(&mut self, page: Option<usize>) {
        if let Some(page) = page.and_then(|id| self.project.pages.get_mut(id)) {
            page.touch_review();
        }
        if page.is_some() {
            self.bump_content();
        }
        self.review.workspace.problem_cache = None;
        self.flow.preparation.dirty = true;
        self.preview_only();
        self.flow.review_validation = None;
        self.flow.validation_request = None;
        self.invalidate_paint_checks();
        self.flow.limit_cache.set(None);
        self.invalidate_preparation_validation();
        self.project.dirty = true;
    }
    pub(super) fn rule_preview_key(&self, settings: &Settings) -> String {
        let screens: Vec<_> = self
            .project
            .pages
            .iter()
            .filter(|p| p.selected)
            .map(|p| (p.id, p.review_epoch))
            .collect();
        format!(
            "{}:{screens:?}:{}",
            self.worker.project_generation,
            export::review_configuration(&self.selected(), settings)
        )
    }
    pub(super) fn preview_settings(&self) -> Settings {
        self.review
            .workspace
            .adjustment
            .as_ref()
            .map_or_else(|| self.project.settings.clone(), |d| d.value.clone())
    }
    pub(super) fn open_region_draft(&mut self, page: usize, index: usize) {
        let Some(p) = self.project.pages.get(page) else {
            return;
        };
        let Some(r) = p.regions.get(index).cloned() else {
            return;
        };
        self.review.workspace.enter_pane(Pane::Queue);
        if self
            .review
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
        let role = link.as_ref().map(|o| o.role).unwrap_or_default();
        let unit = link.and_then(|o| o.unit).map(|i| p.regions[i].uid);
        // A broken UID is distinct from a deliberately blank association. Keep it
        // only in the baseline, so applying the resolved selection can clear it
        // without touching the operator's previous pixel decision. Legacy links
        // matched by rectangle still start with their resolved selection.
        let initial_link = p
            .readout_links
            .iter()
            .rfind(|raw| r.kind == Kind::Value && raw.value_uid == Some(r.uid))
            .map_or((tag, unit), |raw| {
                (tag.or(raw.tag_uid), unit.or(raw.unit_uid))
            });
        let mut value = r.clone();
        if value.kind == Kind::ActiveAlarm && p.needs_ocr() {
            value.independently_confirmed = false;
        }
        self.review.workspace.draft = Some(Draft {
            page,
            source: p.source.clone(),
            version: p.source.version().ok(),
            crop: p.crop,
            base: r.clone(),
            value,
            tag,
            unit,
            role,
            initial_role: role,
            association_filter: Default::default(),
            initial_link: Some(initial_link),
            association_changed: initial_link != (tag, unit),
            split: None,
            serial: self.review.workspace.serial,
        });
        self.review.workspace.queue_anchor = Some((page, r.uid));
        self.review.workspace.editor_focus = true;
    }
    pub(super) fn split_draft(&mut self) -> bool {
        let Some(draft) = self.review.workspace.draft.as_ref() else {
            return false;
        };
        // Classification is a separate explicit transaction, never a side effect of splitting.
        if draft.value.kind != Kind::Value || draft.base.kind != Kind::Value {
            self.set_notice(
                tr("Confirme a classificação Valor antes de separar a leitura."),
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
            .preview
            .pixels
            .as_deref()
            .filter(|_| self.preview.source_version == draft.version);
        // Imported images are opaque RGB. Other decoded formats are needed
        // only for an explicit split and are never copied while painting.
        let converted = pixels
            .filter(|img| img.as_rgb8().is_none())
            .map(image::DynamicImage::to_rgb8);
        let pixels = pixels
            .and_then(image::DynamicImage::as_rgb8)
            .or(converted.as_ref());
        let split =
            crate::processing::reading_geometry(pixels, &draft.value, &reading.numeric_text, &unit);
        let Some((number_box, unit_box)) = split else {
            self.set_notice(
                tr("Não foi possível isolar o número. Confira o texto e os limites da região."),
                NoticeKind::Warning,
            );
            return false;
        };
        let Some(d) = self.review.workspace.draft.as_mut() else {
            return false;
        };
        d.split = Some(Split {
            number: reading.numeric_text,
            unit,
            number_box,
            unit_box,
        });
        self.draft_changed();
        true
    }
    pub(super) fn apply_region_draft(&mut self) -> bool {
        self.commit_review_choice(None)
    }
    pub(super) fn commit_review_choice(&mut self, explicit: Option<ReviewChoice>) -> bool {
        let Some(mut d) = self.review.workspace.draft.clone() else {
            return true;
        };
        if d.value.text != d.base.text || d.value.kind != d.base.kind || d.value.rect != d.base.rect
        {
            // Also enforce the editor's evidence invalidation at the transaction
            // boundary, so a non-UI caller cannot carry proof onto a new glyph.
            d.value.independently_confirmed = false;
        }
        let keep = explicit == Some(ReviewChoice::Keep);
        if match explicit {
            Some(ReviewChoice::Keep) => !d.can_keep_element(),
            Some(ReviewChoice::Remove) => {
                !d.can_restore_removal() && d.treatment() != Treatment::Remove
            }
            Some(ReviewChoice::Pending) => true,
            None => d.treatment() == Treatment::Invalid,
        } {
            self.set_notice(
                tr("Confira o texto, o tipo e os limites antes de aplicar."),
                NoticeKind::Warning,
            );
            return false;
        }
        let Some(p) = self.project.pages.get(d.page) else {
            return false;
        };
        if d.value.kind == Kind::ActiveAlarm && p.needs_ocr() {
            d.value.independently_confirmed = false;
        }
        let index = p.regions.iter().position(|r| r.uid == d.base.uid);
        if p.source != d.source
            || p.crop != d.crop
            || p.source.version().ok() != d.version
            || index.is_none_or(|i| p.regions[i] != d.base)
        {
            self.set_notice(tr("A ocorrência ou a origem mudou. O rascunho foi preservado; confira a análise atual."),NoticeKind::Warning);
            return false;
        }
        if explicit.is_none() && d.treatment() == Treatment::Unchanged {
            self.close_review_editor();
            return true;
        }
        let association_only = d.association_only();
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
        } else if value.kind == Kind::Value && !association_only && !keep {
            value.refresh_numeric_confirmation();
        }
        if keep {
            value.choose(ReviewChoice::Keep);
        } else if !association_only {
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
                if d.requests_removal() {
                    if value.kind == Kind::Alarm {
                        value.kind = Kind::Status;
                    }
                    value.choose(ReviewChoice::Remove);
                } else {
                    value.choose(ReviewChoice::Keep);
                }
                value.apply_operational_policy();
            }
        }
        let Some(idx) = index else {
            return false;
        };
        self.snapshot();
        let page = &mut self.project.pages[d.page];
        page.regions[idx] = value.clone();
        if !association_only {
            page.clear_ocr_reclassification(value.uid);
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
        if value.kind == Kind::Value && (!keep || d.dirty()) {
            page.readout_links.retain(|l| {
                l.value_uid != Some(value.uid) && !(l.value_uid.is_none() && l.value == d.base.rect)
            });
            let resolve = |uid: Option<u64>, kind| {
                uid.and_then(|id| page.regions.iter().find(|r| r.uid == id && r.kind == kind))
            };
            let tag = resolve(d.tag, Kind::Tag);
            let unit = resolve(unit_id, Kind::Unit);
            page.readout_links.push(crate::review::ReadoutLink {
                role: d.role,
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
        self.review.selected_region = Some(idx);
        self.review.highlighted_bbox = Some(value.rect);
        self.review.workspace.draft = None;
        self.review.workspace.queue_anchor = Some((d.page, value.uid));
        self.review.workspace.last_treatment = Some((d.page, value.uid));
        self.review.workspace.focus_queue = true;
        self.review_committed(Some(d.page));
        let (notice, kind) = if association_only {
            (
                "Vínculo atualizado. A decisão sobre a leitura foi mantida.",
                NoticeKind::Success,
            )
        } else if value.review_choice == Some(ReviewChoice::Pending) {
            (
                "Leitura pendente. Separe o valor da unidade para confirmar a remoção.",
                NoticeKind::Warning,
            )
        } else if value.remove {
            (
                "Remoção solicitada na imagem normalizada. Confira o resultado. Ctrl+Z desfaz.",
                NoticeKind::Info,
            )
        } else {
            (
                "Preservação confirmada na imagem normalizada. Ctrl+Z desfaz.",
                NoticeKind::Success,
            )
        };
        self.set_notice(tr(notice), kind);
        true
    }
    pub(super) fn close_review_editor(&mut self) {
        self.review.workspace.deferred_problem = None;
        self.review.elements.pending_focus = None;
        self.review.elements.pending_bounds = None;
        self.review.workspace.pixel_problem = None;
        self.review.workspace.problem = None;
        if let Some(d) = &self.review.workspace.draft {
            self.review.workspace.queue_anchor = Some((d.page, d.value.uid));
        }
        self.review.workspace.draft = None;
        self.review.selected_region = None;
        self.review.highlighted_bbox = None;
        self.review.elements.selected_uid = None;
        self.review.workspace.focus_queue = true;
        self.review.workspace.restore_scroll = true;
    }
    pub(super) fn discard_review_drafts(&mut self) {
        self.clear_candidate_focus();
        let appearance = self.review.workspace.adjustment.take().is_some();
        self.review.workspace.draft = None;
        self.review.workspace.serial = self.review.workspace.serial.wrapping_add(1);
        if appearance {
            self.preview_only();
        }
    }
    pub(super) fn apply_adjustment(&mut self) -> bool {
        let Some(mut d) = self.review.workspace.adjustment.clone() else {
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
        if d.baseline != self.project.settings {
            self.set_notice(tr("Os ajustes confirmados mudaram. Descarte a prévia e abra os ajustes novamente."),NoticeKind::Warning);
            return false;
        }
        if d.value.interactive_controls != d.baseline.interactive_controls
            && self
                .review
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
        if d.value != self.project.settings {
            let before = self.project.settings.clone();
            self.snapshot_settings_discrete(&before);
            self.project.settings = d.value;
            self.review_committed(None);
        }
        self.clear_candidate_focus();
        self.review.workspace.enter_pane(Pane::Queue);
        true
    }
    pub(super) fn perform_review_action(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::Focus(i) => self.set_focus(i),
            Action::Region(p, uid) => {
                if let Some(i) = self
                    .project
                    .pages
                    .get(p)
                    .and_then(|p| p.regions.iter().position(|r| r.uid == uid))
                {
                    self.select_element(p, i);
                }
            }
            Action::Step(s) => self.go(s),
            Action::Advance => self.advance_workflow(),
            Action::Save => self.save(),
            Action::CloseEditor => self.close_review_editor(),
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            Action::CloseApp => {
                if self.project.dirty || self.worker.busy {
                    self.shell.confirm_close = true;
                } else {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Action::Pane(p) => self.open_review_pane(p),
            Action::Return => self.return_to_review_context(),
            Action::Problem(p) => self.follow_review_problem(p),
            Action::Import(paths) => self.import(paths),
            Action::Open => self.open(),
            Action::New => self.new_project(),
        }
        ctx.request_repaint();
    }
    pub(super) fn open_adjustment(&mut self) {
        if self.review.workspace.adjustment.is_none() {
            self.review.workspace.adjustment = Some(Adjustment {
                baseline: self.project.settings.clone(),
                value: self.project.settings.clone(),
                rules_text: self.project.settings.interactive_controls.join("\n"),
            });
        }
    }
    pub(super) fn recognize_draft(&mut self) {
        let Some(d) = self.review.workspace.draft.as_ref() else {
            return;
        };
        if self.worker.busy
            || d.value.kind != Kind::Value
            || !d.value.text.trim().is_empty()
            || d.value.numeric_only
            || d.version.is_none()
        {
            return;
        }
        self.review.workspace.serial = self.review.workspace.serial.wrapping_add(1);
        let request = self.review.workspace.serial;
        let task = Task::RecognizeDraft {
            request,
            page_id: d.page,
            source: d.source.clone(),
            region_uid: d.value.uid,
            rect: d.value.rect,
        };
        self.review.workspace.ocr = Some(DraftOcr {
            request,
            page: d.page,
            uid: d.value.uid,
            epoch: self.project.pages[d.page].review_epoch,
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
        result: Result<worker::DraftOcrResult, String>,
    ) {
        let Some(job) = self
            .review
            .workspace
            .ocr
            .as_ref()
            .filter(|job| job.request == request)
        else {
            return;
        };
        let valid = self.review.workspace.draft.as_ref().is_some_and(|d| {
            d.page == page
                && d.value.uid == uid
                && d.value == job.value
                && d.serial == job.serial
                && d.value.rect == rect
                && d.source == job.source
                && d.crop == job.crop
                && d.version == version
                && version == job.version
                && self.project.pages.get(page).is_some_and(|p| {
                    p.review_epoch == job.epoch
                        && p.source == job.source
                        && p.crop == job.crop
                        && p.source.version().ok() == version
                })
        }) && job.page == page
            && job.uid == uid
            && !self.worker.cancel.load(Ordering::Relaxed);
        self.review.workspace.ocr = None;
        self.worker.busy = false;
        if !valid {
            return;
        }
        match result {
            Ok(Some((text, number_box, unit))) => {
                let Some(d) = self.review.workspace.draft.as_mut() else {
                    return;
                };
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
                if self.selection.focus == Some(page) && self.flow.step == 2 {
                    self.views.comparison = false;
                    self.views.expanded = None;
                }
                self.draft_changed();
                self.set_notice(
                    tr("Texto reconhecido no rascunho. Confira a leitura e confirme em Remover."),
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
        let Some(action) = self.review.workspace.pending.clone() else {
            return;
        };
        let history = match &action {
            Action::Undo => Some("Descartar edição e desfazer"),
            Action::Redo => Some("Descartar edição e refazer"),
            _ => None,
        };
        let mut decision = 0;
        egui::Modal::new(egui::Id::new("review-draft-decision")).show(ctx,|ui|{
            ui.heading(tr("Há uma edição em andamento"));
            if history.is_some() {
                ui.label(tr("O histórico contém apenas as alterações confirmadas. Aplicar uma nova edição apaga as opções de refazer."));
            } else {
                ui.label(tr("Aplique a correção, descarte o rascunho ou continue editando. Os dados confirmados permanecem preservados."));
            }
            ui.horizontal_wrapped(|ui|{
                if history.is_none() {
                    let treatment = self.review.workspace.draft.as_ref().map(Draft::treatment);
                    let label = match treatment {
                        Some(Treatment::Remove) => "Remover e prosseguir",
                        Some(Treatment::Keep) => "Manter e prosseguir",
                        Some(Treatment::Pending | Treatment::Classify) => "Salvar como pendente e prosseguir",
                        _ => "Aplicar e prosseguir",
                    };
                    let enabled = treatment != Some(Treatment::Invalid) && self.review.workspace.ocr.is_none();
                    if ui.soft_add_enabled(enabled, egui::Button::new(tr(label))).clicked(){decision=1;}
                }
                if ui.soft_button(tr(history.unwrap_or("Descartar e prosseguir"))).clicked(){decision=2;}
                if ui.soft_button(tr("Continuar editando")).clicked(){decision=3;}
            });
        });
        if decision == 3 {
            self.review.workspace.pending = None;
            self.review.workspace.editor_focus = true;
        } else if decision == 2
            || decision == 1 && self.apply_region_draft() && self.apply_adjustment()
        {
            self.review.workspace.pending = None;
            if decision == 2 {
                self.discard_review_drafts();
            }
            self.perform_review_action(action, ctx);
        }
    }
}
